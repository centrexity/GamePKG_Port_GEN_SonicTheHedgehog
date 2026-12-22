// Genesis VDP model (Phase 1).
//
// Register-level state mirroring what the game writes to the
// hardware: VRAM/CRAM/VSRAM, the 24 VDP registers, the
// control/data port protocol, DMA (immediate fill/copy plus
// the queued 68k->VDP transfers the game applies at VBlank),
// and a scanline software renderer producing the 320x224
// RGBA framebuffer.
//
// Rendering scope: plane A, plane B, window plane (replacing
// plane A in its region), sprites (link list, column-major
// tiles, flips, per-line count/pixel limits), horizontal
// scroll (full-screen / per-8-lines / per-line), vertical
// scroll (full-screen / per-2-cells), backdrop color,
// palette, priority compositing, and shadow/highlight.
//
// Accuracy notes for later reference-capture verification:
// the RGB level tables and the shadow/highlight corner cases
// (backdrop intensity, operator interaction with transparent
// layers) follow the documented hardware behaviour as
// understood now; they are pinned by unit tests and must be
// checked against emulator reference frames once the ROM and
// an emulator are available (see PLAN.md).

use crate::video::{FrameBuffer, SCREEN_H, SCREEN_W};

pub const VRAM_SIZE: usize = 64 * 1024;
pub const CRAM_ENTRIES: usize = 64;
pub const VSRAM_ENTRIES: usize = 40;

// DMA destination kinds (control-port code register values
// with the DMA bit stripped).
pub const DMA_DST_VRAM: u8 = 1;
pub const DMA_DST_CRAM: u8 = 3;
pub const DMA_DST_VSRAM: u8 = 5;

// One queued 68k -> VDP DMA transfer. The game builds a queue
// of these during the frame and the VBlank handler executes
// them (ProcessDMAQueue in the original); modelling the queue
// keeps art-update timing identical: nothing queued during a
// frame is visible until the next VBlank applies it.
pub struct DmaEntry {
    pub src_addr: u32, // 68k bus address (ROM or work RAM)
    pub dst_addr: u16, // VDP address
    pub len_words: u16,
    pub dst_kind: u8,
}

impl Clone for DmaEntry {
    fn clone(&self) -> DmaEntry {
        DmaEntry {
            src_addr: self.src_addr,
            dst_addr: self.dst_addr,
            len_words: self.len_words,
            dst_kind: self.dst_kind,
        }
    }
}

impl Copy for DmaEntry {}

pub const DMA_QUEUE_CAP: usize = 32;

pub struct DmaQueue {
    pub entries: [DmaEntry; DMA_QUEUE_CAP],
    pub count: usize,
    pub overflowed: bool,
}

impl DmaQueue {
    pub fn new() -> DmaQueue {
        DmaQueue {
            entries: [DmaEntry {
                src_addr: 0,
                dst_addr: 0,
                len_words: 0,
                dst_kind: DMA_DST_VRAM,
            }; DMA_QUEUE_CAP],
            count: 0,
            overflowed: false,
        }
    }

    pub fn queue(&mut self, entry: DmaEntry) {
        if self.count >= DMA_QUEUE_CAP {
            self.overflowed = true;
            return;
        }
        self.entries[self.count] = entry;
        self.count = self.count + 1;
    }

    pub fn clear(&mut self) {
        self.count = 0;
        self.overflowed = false;
    }
}

// RGB output levels for the 3-bit-per-channel CRAM values.
// Normal intensity follows the commonly measured Genesis
// levels; shadow is roughly half, highlight is half plus
// half full-scale. To be calibrated against reference
// captures (PLAN.md).
const LEVELS_NORMAL: [u8; 8] = [0, 52, 87, 116, 144, 172, 206, 255];
const LEVELS_SHADOW: [u8; 8] = [0, 26, 43, 58, 72, 86, 103, 127];
const LEVELS_HIGHLIGHT: [u8; 8] = [128, 154, 171, 186, 200, 214, 231, 255];

pub const INTENSITY_SHADOW: u8 = 0;
pub const INTENSITY_NORMAL: u8 = 1;
pub const INTENSITY_HIGHLIGHT: u8 = 2;

pub struct Vdp {
    // Vec-backed (always VRAM_SIZE bytes in normal use).
    pub vram: Vec<u8>,
    pub cram: [u16; CRAM_ENTRIES],
    pub vsram: [u16; VSRAM_ENTRIES],
    pub regs: [u8; 24],
    // Control port state: a pending first word waiting for
    // the second word of a longword command.
    ctrl_pending: Option<u16>,
    // Decoded command: code register (6 bits) and address.
    code: u8,
    addr: u16,
    // DMA fill state: armed by a DMA control command in fill
    // mode, executed by the next data-port write.
    dma_fill_armed: bool,
    // Sprite overflow / collision status bits (status word
    // bits 7 and 5), set during render.
    pub sprite_overflow: bool,
    pub sprite_collision: bool,
    // Waterline palette split (LZ/SBZ3): scanlines at or
    // below waterline_row use cram_under instead of cram.
    // -1 = no split. Set by the game each frame.
    pub waterline_row: i32,
    pub cram_under: [u16; CRAM_ENTRIES],
}

impl Vdp {
    pub fn new() -> Vdp {
        let mut vdp = Vdp {
            vram: vec![0u8; VRAM_SIZE],
            cram: [0u16; CRAM_ENTRIES],
            vsram: [0u16; VSRAM_ENTRIES],
            regs: [0u8; 24],
            ctrl_pending: None,
            code: 0,
            addr: 0,
            dma_fill_armed: false,
            sprite_overflow: false,
            sprite_collision: false,
            waterline_row: -1,
            cram_under: [0u16; CRAM_ENTRIES],
        };
        // Power-on-ish defaults the game sets early anyway:
        // display on, H40, plane size 64x32, auto-increment 2.
        vdp.regs[1] = 0x44; // display enable + VInt enable
        vdp.regs[12] = 0x81; // H40
        vdp.regs[16] = 0x01; // 64 wide x 32 tall
        vdp.regs[15] = 2;
        vdp
    }

    pub fn write_register(&mut self, reg: u8, value: u8) {
        if (reg as usize) < self.regs.len() {
            self.regs[reg as usize] = value;
        }
    }

    pub fn read_register(&self, reg: u8) -> u8 {
        if (reg as usize) < self.regs.len() {
            self.regs[reg as usize]
        } else {
            0
        }
    }

    // Control port word write. Register writes are a single
    // word (10RRRRR VVVVVVVV). Address commands are two words:
    //   word1: CD1 CD0 A13..A0
    //   word2: 00000000 CD5 CD4 CD3 CD2 00 A15 A14
    // A completed command with the DMA bit (CD5) set starts
    // DMA according to register 23's mode bits; the caller
    // services 68k->VDP transfers via the queue, fill/copy
    // execute here.
    pub fn write_control(&mut self, word: u16) {
        if word & 0xC000 == 0x8000 {
            // Register write (also cancels a pending command,
            // as on hardware the first word is reinterpreted).
            self.ctrl_pending = None;
            self.write_register(((word >> 8) & 0x1F) as u8, (word & 0xFF) as u8);
            return;
        }
        match self.ctrl_pending {
            None => {
                self.ctrl_pending = Some(word);
            }
            Some(first) => {
                self.ctrl_pending = None;
                let cd10 = (first >> 14) & 0x3;
                let cd52 = (word >> 4) & 0xF;
                self.code = ((cd52 << 2) | cd10) as u8;
                self.addr = ((first & 0x3FFF) | ((word & 0x3) << 14)) as u16;
                if self.code & 0x20 != 0 && self.regs[1] & 0x10 != 0 {
                    self.start_dma();
                }
            }
        }
    }

    fn dma_length(&self) -> u32 {
        let len = ((self.regs[20] as u32) << 8) | (self.regs[19] as u32);
        if len == 0 {
            0x10000
        } else {
            len
        }
    }

    fn start_dma(&mut self) {
        let mode = self.regs[23] >> 6;
        if mode == 2 {
            // VRAM fill: waits for the data-port write that
            // supplies the fill byte.
            self.dma_fill_armed = true;
        } else if mode == 3 {
            // VRAM copy: source is a VRAM address in
            // registers 21/22.
            let mut src = ((self.regs[22] as u32) << 8) | (self.regs[21] as u32);
            let mut dst = self.addr as u32;
            let len = self.dma_length();
            let mut i: u32 = 0;
            while i < len {
                let byte = self.vram[(src & 0xFFFF) as usize];
                self.vram[(dst & 0xFFFF) as usize] = byte;
                src = src.wrapping_add(1);
                dst = dst.wrapping_add(self.regs[15] as u32);
                i = i + 1;
            }
            self.addr = (dst & 0xFFFF) as u16;
        }
        // Modes 0/1 (68k -> VDP) are serviced through the DMA
        // queue at VBlank; see queue_dma_from_regs.
    }

    // Build a queue entry from the current DMA registers, the
    // way the game's queue routine does. Source address is
    // registers 21-23 (low 7 bits of 23) shifted left by 1.
    pub fn queue_dma_from_regs(&self, queue: &mut DmaQueue) {
        let src = (((self.regs[23] as u32) & 0x7F) << 17)
            | ((self.regs[22] as u32) << 9)
            | ((self.regs[21] as u32) << 1);
        let len = self.dma_length();
        queue.queue(DmaEntry {
            src_addr: src,
            dst_addr: self.addr,
            len_words: (len & 0xFFFF) as u16,
            dst_kind: self.code & 0x0F,
        });
    }

    // Apply every queued transfer. Source bytes resolve
    // against the ROM image (0x000000-0x3FFFFF) and work RAM
    // (0xFF0000-0xFFFFFF, mirrored); anything else reads 0.
    // Destination writes honour the auto-increment register.
    pub fn apply_dma_queue(&mut self, queue: &mut DmaQueue, rom: &[u8], ram: &[u8]) {
        let mut e: usize = 0;
        while e < queue.count {
            let entry = queue.entries[e];
            let len = if entry.len_words == 0 {
                0x10000u32
            } else {
                entry.len_words as u32
            };
            let mut dst = entry.dst_addr as u32;
            let mut i: u32 = 0;
            while i < len {
                let src = entry.src_addr.wrapping_add(i * 2);
                let word = read_bus_word(rom, ram, src);
                self.write_vdp_word(entry.dst_kind, (dst & 0xFFFF) as u16, word);
                dst = dst.wrapping_add(self.regs[15] as u32);
                i = i + 1;
            }
            e = e + 1;
        }
        queue.clear();
    }

    fn write_vdp_word(&mut self, kind: u8, addr: u16, word: u16) {
        match kind {
            DMA_DST_CRAM => {
                let idx = ((addr >> 1) & 0x3F) as usize;
                self.cram[idx] = word & 0x0EEE;
            }
            DMA_DST_VSRAM => {
                let idx = ((addr >> 1) % (VSRAM_ENTRIES as u16)) as usize;
                self.vsram[idx] = word & 0x07FF;
            }
            _ => {
                // VRAM: byte order is big-endian; an odd
                // address swaps the bytes on hardware.
                let a = addr as usize;
                if addr & 1 == 0 {
                    self.vram[a] = (word >> 8) as u8;
                    self.vram[(a + 1) & 0xFFFF] = (word & 0xFF) as u8;
                } else {
                    self.vram[a] = (word & 0xFF) as u8;
                    self.vram[(a + 1) & 0xFFFF] = (word >> 8) as u8;
                }
            }
        }
    }

    fn read_vdp_word(&self, kind: u8, addr: u16) -> u16 {
        match kind {
            8 => self.cram[((addr >> 1) & 0x3F) as usize],
            4 => self.vsram[((addr >> 1) % (VSRAM_ENTRIES as u16)) as usize],
            _ => {
                let a = addr as usize;
                ((self.vram[a] as u16) << 8) | (self.vram[(a + 1) & 0xFFFF] as u16)
            }
        }
    }

    pub fn write_data(&mut self, word: u16) {
        if self.dma_fill_armed {
            self.dma_fill_armed = false;
            // The written word's high byte is the fill byte;
            // the first byte is written at the current address
            // through the normal path, the rest by DMA.
            let fill = (word >> 8) as u8;
            let len = self.dma_length();
            let mut dst = self.addr as u32;
            let mut i: u32 = 0;
            while i < len {
                self.vram[(dst & 0xFFFF) as usize] = fill;
                dst = dst.wrapping_add(self.regs[15] as u32);
                i = i + 1;
            }
            self.addr = (dst & 0xFFFF) as u16;
            return;
        }
        let kind = match self.code & 0x0F {
            3 => DMA_DST_CRAM,
            5 => DMA_DST_VSRAM,
            _ => DMA_DST_VRAM,
        };
        self.write_vdp_word(kind, self.addr, word);
        self.addr = self.addr.wrapping_add(self.regs[15] as u16);
    }

    pub fn read_data(&mut self) -> u16 {
        let word = self.read_vdp_word(self.code & 0x0F, self.addr);
        self.addr = self.addr.wrapping_add(self.regs[15] as u16);
        word
    }

    // Status word: bit 9 FIFO empty (always here), bit 7
    // sprite overflow, bit 5 sprite collision, bit 3 VBlank
    // (reported by the caller through `in_vblank`), bit 1 DMA
    // busy (never: transfers complete at VBlank), bit 0 PAL.
    pub fn read_status(&self, in_vblank: bool) -> u16 {
        let mut status: u16 = 0x0200;
        if self.sprite_overflow {
            status = status | 0x0080;
        }
        if self.sprite_collision {
            status = status | 0x0020;
        }
        if in_vblank {
            status = status | 0x0008;
        }
        status
    }

    fn plane_a_base(&self) -> usize {
        ((self.regs[2] as usize) & 0x38) << 10
    }

    fn plane_b_base(&self) -> usize {
        ((self.regs[4] as usize) & 0x07) << 13
    }

    fn window_base(&self) -> usize {
        let mask = if self.h40() { 0x3C } else { 0x3E };
        ((self.regs[3] as usize) & mask) << 10
    }

    fn sprite_base(&self) -> usize {
        let mask = if self.h40() { 0x7E } else { 0x7F };
        ((self.regs[5] as usize) & mask) << 9
    }

    fn hscroll_base(&self) -> usize {
        ((self.regs[13] as usize) & 0x3F) << 10
    }

    pub fn h40(&self) -> bool {
        self.regs[12] & 0x01 != 0
    }

    pub fn display_enabled(&self) -> bool {
        self.regs[1] & 0x40 != 0
    }

    pub fn shadow_highlight(&self) -> bool {
        self.regs[12] & 0x08 != 0
    }

    fn plane_cells(&self) -> (usize, usize) {
        let w = match self.regs[16] & 0x03 {
            0 => 32,
            1 => 64,
            _ => 128,
        };
        let h = match (self.regs[16] >> 4) & 0x03 {
            0 => 32,
            1 => 64,
            _ => 128,
        };
        (w, h)
    }

    fn cram_rgb(&self, palette: usize, index: usize, intensity: u8) -> (u8, u8, u8) {
        let c = self.cram[(palette & 3) * 16 + (index & 15)];
        let r = ((c >> 1) & 7) as usize;
        let g = ((c >> 5) & 7) as usize;
        let b = ((c >> 9) & 7) as usize;
        let levels = match intensity {
            INTENSITY_SHADOW => &LEVELS_SHADOW,
            INTENSITY_HIGHLIGHT => &LEVELS_HIGHLIGHT,
            _ => &LEVELS_NORMAL,
        };
        (levels[r], levels[g], levels[b])
    }

    fn backdrop(&self) -> (u8, u8, u8) {
        let palette = ((self.regs[7] >> 4) & 3) as usize;
        let index = (self.regs[7] & 15) as usize;
        let intensity = if self.shadow_highlight() {
            INTENSITY_SHADOW
        } else {
            INTENSITY_NORMAL
        };
        self.cram_rgb(palette, index, intensity)
    }

    // One tile pixel: tile index, in-tile x/y (already
    // flipped by the caller). Returns the palette index.
    fn tile_pixel(&self, tile: usize, x: usize, y: usize) -> u8 {
        let offset = (tile & 0x7FF) * 32 + y * 4 + x / 2;
        let byte = self.vram[offset & 0xFFFF];
        if x & 1 == 0 {
            byte >> 4
        } else {
            byte & 15
        }
    }

    // Sample a scrolling plane at screen (x, y). Returns
    // (palette, index, priority) or None when transparent.
    fn plane_pixel(
        &self,
        base: usize,
        hscroll: i32,
        vscroll: i32,
        x: usize,
        y: usize,
    ) -> Option<(usize, usize, bool)> {
        let (cells_w, cells_h) = self.plane_cells();
        let plane_w = (cells_w * 8) as i32;
        let plane_h = (cells_h * 8) as i32;
        let sx = (x as i32 - hscroll).rem_euclid(plane_w) as usize;
        let sy = (y as i32 + vscroll).rem_euclid(plane_h) as usize;
        let entry_addr = base + ((sy / 8) * cells_w + (sx / 8)) * 2;
        let entry = ((self.vram[entry_addr & 0xFFFF] as u16) << 8)
            | (self.vram[(entry_addr + 1) & 0xFFFF] as u16);
        self.entry_pixel(entry, sx % 8, sy % 8)
    }

    fn entry_pixel(
        &self,
        entry: u16,
        mut tx: usize,
        mut ty: usize,
    ) -> Option<(usize, usize, bool)> {
        if entry & 0x0800 != 0 {
            tx = 7 - tx;
        }
        if entry & 0x1000 != 0 {
            ty = 7 - ty;
        }
        let index = self.tile_pixel((entry & 0x7FF) as usize, tx, ty) as usize;
        if index == 0 {
            None
        } else {
            Some((
                ((entry >> 13) & 3) as usize,
                index,
                entry & 0x8000 != 0,
            ))
        }
    }

    // Window plane sample: no scroll, name table is 64 cells
    // wide in H40 (32 in H32), 32 tall.
    fn window_pixel(&self, x: usize, y: usize) -> Option<(usize, usize, bool)> {
        let cells_w = if self.h40() { 64 } else { 32 };
        let entry_addr = self.window_base() + ((y / 8) * cells_w + (x / 8)) * 2;
        let entry = ((self.vram[entry_addr & 0xFFFF] as u16) << 8)
            | (self.vram[(entry_addr + 1) & 0xFFFF] as u16);
        self.entry_pixel(entry, x % 8, y % 8)
    }

    fn in_window(&self, x: usize, y: usize) -> bool {
        let hpos = ((self.regs[17] & 0x1F) as usize) * 16;
        let in_h = if self.regs[17] & 0x80 != 0 {
            x >= hpos
        } else {
            x < hpos
        };
        let vpos = ((self.regs[18] & 0x1F) as usize) * 8;
        let in_v = if self.regs[18] & 0x80 != 0 {
            y >= vpos
        } else {
            y < vpos
        };
        // Hardware: the window covers the union of the
        // horizontal and vertical regions.
        in_h || in_v
    }

    fn hscroll_for_line(&self, y: usize) -> (i32, i32) {
        let mode = self.regs[11] & 0x03;
        let entry = match mode {
            2 => y / 8,
            3 => y,
            _ => 0,
        };
        let addr = self.hscroll_base() + entry * 4;
        let a = ((self.vram[addr & 0xFFFF] as u16) << 8)
            | (self.vram[(addr + 1) & 0xFFFF] as u16);
        let b = ((self.vram[(addr + 2) & 0xFFFF] as u16) << 8)
            | (self.vram[(addr + 3) & 0xFFFF] as u16);
        // 10-bit signed offsets.
        (sign_extend_10(a), sign_extend_10(b))
    }

    fn vscroll_for(&self, x: usize) -> (i32, i32) {
        if self.regs[11] & 0x04 != 0 {
            let col = (x / 16).min(19);
            (
                sign_extend_10(self.vsram[col * 2]),
                sign_extend_10(self.vsram[col * 2 + 1]),
            )
        } else {
            (
                sign_extend_10(self.vsram[0]),
                sign_extend_10(self.vsram[1]),
            )
        }
    }

    // Collect the sprites intersecting scanline y, in link
    // order, honouring the per-line sprite and pixel limits.
    // Writes (sprite index) into `out`, returns the count.
    fn sprites_on_line(&mut self, y: usize, out: &mut [usize; 20]) -> usize {
        let max_sprites = if self.h40() { 20 } else { 16 };
        let max_pixels = if self.h40() { 320 } else { 256 };
        let mut count: usize = 0;
        let mut pixels: usize = 0;
        let mut index: usize = 0;
        let mut visited: usize = 0;
        loop {
            if visited >= 80 {
                break;
            }
            visited = visited + 1;
            let base = self.sprite_base() + index * 8;
            let sy = ((((self.vram[base & 0xFFFF] as u16) << 8)
                | (self.vram[(base + 1) & 0xFFFF] as u16))
                & 0x3FF) as i32
                - 128;
            let size = self.vram[(base + 2) & 0xFFFF];
            let link = self.vram[(base + 3) & 0xFFFF] as usize;
            let height = (((size & 0x03) as i32) + 1) * 8;
            let width = ((((size >> 2) & 0x03) as i32) + 1) * 8;
            if (y as i32) >= sy && (y as i32) < sy + height {
                if count >= max_sprites || pixels >= max_pixels {
                    self.sprite_overflow = true;
                } else {
                    out[count] = index;
                    count = count + 1;
                    pixels = pixels + width as usize;
                }
            }
            if link == 0 {
                break;
            }
            index = link & 0x7F;
        }
        count
    }

    // Sample one sprite at screen (x, y); the caller has
    // already established the sprite covers this line.
    fn sprite_pixel(
        &self,
        index: usize,
        x: usize,
        y: usize,
    ) -> Option<(usize, usize, bool)> {
        let base = self.sprite_base() + index * 8;
        let sy = ((((self.vram[base & 0xFFFF] as u16) << 8)
            | (self.vram[(base + 1) & 0xFFFF] as u16))
            & 0x3FF) as i32
            - 128;
        let size = self.vram[(base + 2) & 0xFFFF];
        let entry = ((self.vram[(base + 4) & 0xFFFF] as u16) << 8)
            | (self.vram[(base + 5) & 0xFFFF] as u16);
        let sx = ((((self.vram[(base + 6) & 0xFFFF] as u16) << 8)
            | (self.vram[(base + 7) & 0xFFFF] as u16))
            & 0x1FF) as i32
            - 128;
        let w_cells = ((size >> 2) & 0x03) as usize + 1;
        let h_cells = (size & 0x03) as usize + 1;
        let mut px = x as i32 - sx;
        let mut py = y as i32 - sy;
        if px < 0 || py < 0 || px >= (w_cells * 8) as i32 || py >= (h_cells * 8) as i32 {
            return None;
        }
        if entry & 0x0800 != 0 {
            px = (w_cells * 8) as i32 - 1 - px;
        }
        if entry & 0x1000 != 0 {
            py = (h_cells * 8) as i32 - 1 - py;
        }
        // Sprite tiles are column-major.
        let cell_x = (px as usize) / 8;
        let cell_y = (py as usize) / 8;
        let tile = (entry & 0x7FF) as usize + cell_x * h_cells + cell_y;
        let index = self.tile_pixel(tile, (px as usize) % 8, (py as usize) % 8) as usize;
        if index == 0 {
            None
        } else {
            Some((
                ((entry >> 13) & 3) as usize,
                index,
                entry & 0x8000 != 0,
            ))
        }
    }

    // Render one frame into the framebuffer.
    //
    // Fast path (full-screen vertical scroll, the mode the
    // game uses): each plane is expanded cell-by-cell into a
    // scanline buffer, sprites are stamped into a scanline
    // buffer, then pixels composite from the buffers. Output
    // is identical to the per-pixel path, which remains for
    // 2-cell vertical scroll mode. Frame-time standard:
    // zero frames over 10 ms, so this is the hot loop.
    pub fn render(&mut self, fb: &mut FrameBuffer) {
        let backdrop = self.backdrop();
        fb.clear(backdrop.0, backdrop.1, backdrop.2);
        if !self.display_enabled() {
            return;
        }
        let width = if self.h40() { SCREEN_W } else { 256 };
        let x_offset = (SCREEN_W - width) / 2;
        let sh = self.shadow_highlight();
        let two_cell_vscroll = self.regs[11] & 0x04 != 0;
        // Palette resolved once per frame: [intensity][palette][index].
        let mut pal_table = [[[(0u8, 0u8, 0u8); 16]; 4]; 3];
        let mut inten: usize = 0;
        while inten < 3 {
            let mut pal: usize = 0;
            while pal < 4 {
                let mut idx: usize = 0;
                while idx < 16 {
                    pal_table[inten][pal][idx] =
                        self.cram_rgb(pal, idx, inten as u8);
                    idx = idx + 1;
                }
                pal = pal + 1;
            }
            inten = inten + 1;
        }
        let mut pal_table_under = pal_table;
        if self.waterline_row >= 0 {
            let saved = self.cram;
            self.cram = self.cram_under;
            let mut inten: usize = 0;
            while inten < 3 {
                let mut pal: usize = 0;
                while pal < 4 {
                    let mut idx: usize = 0;
                    while idx < 16 {
                        pal_table_under[inten][pal][idx] =
                            self.cram_rgb(pal, idx, inten as u8);
                        idx = idx + 1;
                    }
                    pal = pal + 1;
                }
                inten = inten + 1;
            }
            self.cram = saved;
        }
        let mut y: usize = 0;
        while y < SCREEN_H {
            let (hscroll_a, hscroll_b) = self.hscroll_for_line(y);
            let mut line_sprites = [0usize; 20];
            let sprite_count = self.sprites_on_line(y, &mut line_sprites);
            if two_cell_vscroll {
                let mut x: usize = 0;
                while x < width {
                    let (vscroll_a, vscroll_b) = self.vscroll_for(x);
                    let plane_b = self.plane_pixel(
                        self.plane_b_base(),
                        hscroll_b,
                        vscroll_b,
                        x,
                        y,
                    );
                    let plane_a = if self.in_window(x, y) {
                        self.window_pixel(x, y)
                    } else {
                        self.plane_pixel(
                            self.plane_a_base(),
                            hscroll_a,
                            vscroll_a,
                            x,
                            y,
                        )
                    };
                    let mut sprite: Option<(usize, usize, bool)> = None;
                    let mut s: usize = 0;
                    while s < sprite_count {
                        if let Some(p) = self.sprite_pixel(line_sprites[s], x, y) {
                            if sprite.is_none() {
                                sprite = Some(p);
                            } else {
                                self.sprite_collision = true;
                            }
                        }
                        s = s + 1;
                    }
                    let rgb = self.composite(plane_a, plane_b, sprite, sh);
                    fb.set_pixel(x + x_offset, y, rgb.0, rgb.1, rgb.2);
                    x = x + 1;
                }
                y = y + 1;
                continue;
            }
            // Fast path.
            let vscroll_a = sign_extend_10(self.vsram[0]);
            let vscroll_b = sign_extend_10(self.vsram[1]);
            let mut line_a: [Option<(usize, usize, bool)>; SCREEN_W] = [None; SCREEN_W];
            let mut line_b: [Option<(usize, usize, bool)>; SCREEN_W] = [None; SCREEN_W];
            let mut line_s: [Option<(usize, usize, bool)>; SCREEN_W] = [None; SCREEN_W];
            self.plane_line(self.plane_b_base(), hscroll_b, vscroll_b, y, width, &mut line_b);
            self.plane_line(self.plane_a_base(), hscroll_a, vscroll_a, y, width, &mut line_a);
            // Window replaces plane A where in_window().
            let hpos = ((self.regs[17] & 0x1F) as usize) * 16;
            let vpos = ((self.regs[18] & 0x1F) as usize) * 8;
            let in_v = if self.regs[18] & 0x80 != 0 { y >= vpos } else { y < vpos };
            if in_v {
                self.window_line(y, width, 0, width, &mut line_a);
            } else if self.regs[17] & 0x80 != 0 {
                if hpos < width {
                    self.window_line(y, width, hpos, width, &mut line_a);
                }
            } else if hpos > 0 {
                self.window_line(y, width, 0, hpos.min(width), &mut line_a);
            }
            // Sprites: stamp in reverse link order so the
            // first sprite in link order wins; count opaque
            // overlaps for the collision flag.
            let mut occupancy = [0u8; SCREEN_W];
            let mut s: usize = sprite_count;
            while s > 0 {
                s = s - 1;
                self.stamp_sprite_line(
                    line_sprites[s],
                    y,
                    width,
                    &mut line_s,
                    &mut occupancy,
                );
            }
            let mut x: usize = 0;
            while x < width {
                if occupancy[x] >= 2 {
                    self.sprite_collision = true;
                }
                let table = if self.waterline_row >= 0 && (y as i32) >= self.waterline_row {
                    &pal_table_under
                } else {
                    &pal_table
                };
                let rgb = self.composite_table(line_a[x], line_b[x], line_s[x], sh, table);
                let i = (y * SCREEN_W + x + x_offset) * 4;
                fb.rgba[i] = rgb.0;
                fb.rgba[i + 1] = rgb.1;
                fb.rgba[i + 2] = rgb.2;
                fb.rgba[i + 3] = 255;
                x = x + 1;
            }
            y = y + 1;
        }
    }

    // Expand one tile row (8 pixels) of an entry into out
    // starting at x, honouring flips. Returns pixels written.
    fn entry_row(
        &self,
        entry: u16,
        ty: usize,
        out: &mut [Option<(usize, usize, bool)>; SCREEN_W],
        x: usize,
        tx0: usize,
        run: usize,
    ) {
        let mut row = ty;
        if entry & 0x1000 != 0 {
            row = 7 - row;
        }
        let tile = (entry & 0x7FF) as usize;
        let base = (tile * 32 + row * 4) & 0xFFFF;
        let palette = ((entry >> 13) & 3) as usize;
        let priority = entry & 0x8000 != 0;
        let flip_x = entry & 0x0800 != 0;
        let mut k: usize = 0;
        while k < run {
            let mut tx = tx0 + k;
            if flip_x {
                tx = 7 - tx;
            }
            let byte = self.vram[(base + tx / 2) & 0xFFFF];
            let index = if tx & 1 == 0 {
                (byte >> 4) as usize
            } else {
                (byte & 15) as usize
            };
            out[x + k] = if index == 0 {
                None
            } else {
                Some((palette, index, priority))
            };
            k = k + 1;
        }
    }

    // Expand one scrolling-plane scanline into `out`.
    fn plane_line(
        &self,
        base: usize,
        hscroll: i32,
        vscroll: i32,
        y: usize,
        width: usize,
        out: &mut [Option<(usize, usize, bool)>; SCREEN_W],
    ) {
        let (cells_w, cells_h) = self.plane_cells();
        let plane_w = (cells_w * 8) as i32;
        let plane_h = (cells_h * 8) as i32;
        let sy = (y as i32 + vscroll).rem_euclid(plane_h) as usize;
        let cell_y = sy / 8;
        let ty = sy % 8;
        let mut x: usize = 0;
        while x < width {
            let sx = (x as i32 - hscroll).rem_euclid(plane_w) as usize;
            let cell_x = sx / 8;
            let tx0 = sx % 8;
            let entry_addr = base + (cell_y * cells_w + cell_x) * 2;
            let entry = ((self.vram[entry_addr & 0xFFFF] as u16) << 8)
                | (self.vram[(entry_addr + 1) & 0xFFFF] as u16);
            let run = (8 - tx0).min(width - x);
            self.entry_row(entry, ty, out, x, tx0, run);
            x = x + run;
        }
    }

    // Expand window-plane pixels for x in [x0, x1) into `out`.
    fn window_line(
        &self,
        y: usize,
        _width: usize,
        x0: usize,
        x1: usize,
        out: &mut [Option<(usize, usize, bool)>; SCREEN_W],
    ) {
        let cells_w = if self.h40() { 64 } else { 32 };
        let mut x = x0;
        while x < x1 {
            let entry_addr = self.window_base() + ((y / 8) * cells_w + (x / 8)) * 2;
            let entry = ((self.vram[entry_addr & 0xFFFF] as u16) << 8)
                | (self.vram[(entry_addr + 1) & 0xFFFF] as u16);
            let run = (8 - (x % 8)).min(x1 - x);
            self.entry_row(entry, y % 8, out, x, x % 8, run);
            x = x + run;
        }
    }

    // Stamp one sprite's scanline row into `out`, counting
    // opaque pixels in `occupancy` for collision detection.
    fn stamp_sprite_line(
        &self,
        index: usize,
        y: usize,
        width: usize,
        out: &mut [Option<(usize, usize, bool)>; SCREEN_W],
        occupancy: &mut [u8; SCREEN_W],
    ) {
        let base = self.sprite_base() + index * 8;
        let sy = ((((self.vram[base & 0xFFFF] as u16) << 8)
            | (self.vram[(base + 1) & 0xFFFF] as u16))
            & 0x3FF) as i32
            - 128;
        let size = self.vram[(base + 2) & 0xFFFF];
        let entry = ((self.vram[(base + 4) & 0xFFFF] as u16) << 8)
            | (self.vram[(base + 5) & 0xFFFF] as u16);
        let sx = ((((self.vram[(base + 6) & 0xFFFF] as u16) << 8)
            | (self.vram[(base + 7) & 0xFFFF] as u16))
            & 0x1FF) as i32
            - 128;
        let w_cells = ((size >> 2) & 0x03) as usize + 1;
        let h_cells = (size & 0x03) as usize + 1;
        let mut py = y as i32 - sy;
        if py < 0 || py >= (h_cells * 8) as i32 {
            return;
        }
        if entry & 0x1000 != 0 {
            py = (h_cells * 8) as i32 - 1 - py;
        }
        let cell_y = (py as usize) / 8;
        let ty = (py as usize) % 8;
        let mut px: i32 = 0;
        while px < (w_cells * 8) as i32 {
            let screen_x = sx + px;
            if screen_x >= 0 && (screen_x as usize) < width {
                let mut tx = px;
                if entry & 0x0800 != 0 {
                    tx = (w_cells * 8) as i32 - 1 - px;
                }
                let cell_x = (tx as usize) / 8;
                let tile = (entry & 0x7FF) as usize + cell_x * h_cells + cell_y;
                let index_px =
                    self.tile_pixel(tile, (tx as usize) % 8, ty) as usize;
                if index_px != 0 {
                    let sxu = screen_x as usize;
                    if occupancy[sxu] < 2 {
                        occupancy[sxu] = occupancy[sxu] + 1;
                    }
                    out[sxu] = Some((
                        ((entry >> 13) & 3) as usize,
                        index_px,
                        entry & 0x8000 != 0,
                    ));
                }
            }
            px = px + 1;
        }
    }

    // Priority compositing, back to front: backdrop, plane B
    // low, plane A low, sprites low, plane B high, plane A
    // high, sprites high. With shadow/highlight enabled,
    // low-priority pixels are shadowed and sprite palette-3
    // indices 14/15 act as highlight/shadow operators on the
    // layers below them.
    fn composite(
        &self,
        plane_a: Option<(usize, usize, bool)>,
        plane_b: Option<(usize, usize, bool)>,
        sprite: Option<(usize, usize, bool)>,
        sh: bool,
    ) -> (u8, u8, u8) {
        // Resolve the plane stack first (B then A, priority
        // aware), tracking intensity.
        let mut winner: Option<(usize, usize)> = None;
        let mut intensity = if sh {
            INTENSITY_SHADOW
        } else {
            INTENSITY_NORMAL
        };
        // Low priority B, low priority A, high B, high A.
        let layers = [plane_b, plane_a, plane_b, plane_a];
        let mut i: usize = 0;
        while i < 4 {
            let want_high = i >= 2;
            if let Some((palette, index, priority)) = layers[i] {
                if priority == want_high {
                    winner = Some((palette, index));
                    intensity = if sh && !priority {
                        INTENSITY_SHADOW
                    } else {
                        INTENSITY_NORMAL
                    };
                }
            }
            i = i + 1;
        }
        if let Some((palette, index, priority)) = sprite {
            if sh && palette == 3 && index == 14 {
                // Highlight operator: brighten what is below,
                // unless a high-priority plane pixel is above
                // the sprite layer. Approximation pinned for
                // reference verification.
                if intensity == INTENSITY_SHADOW {
                    intensity = INTENSITY_NORMAL;
                } else {
                    intensity = INTENSITY_HIGHLIGHT;
                }
                return self.resolve(winner, intensity);
            }
            if sh && palette == 3 && index == 15 {
                intensity = INTENSITY_SHADOW;
                return self.resolve(winner, intensity);
            }
            // Sprite wins over planes of equal or lower
            // priority tier; high-priority planes beat a
            // low-priority sprite.
            let plane_high = match plane_a {
                Some((_, _, p)) => p,
                None => match plane_b {
                    Some((_, _, p)) => p,
                    None => false,
                },
            };
            if priority || !plane_high {
                winner = Some((palette, index));
                intensity = if sh && !priority {
                    INTENSITY_SHADOW
                } else {
                    INTENSITY_NORMAL
                };
            }
        }
        self.resolve(winner, intensity)
    }

    fn composite_table(
        &self,
        plane_a: Option<(usize, usize, bool)>,
        plane_b: Option<(usize, usize, bool)>,
        sprite: Option<(usize, usize, bool)>,
        sh: bool,
        pal_table: &[[[(u8, u8, u8); 16]; 4]; 3],
    ) -> (u8, u8, u8) {
        let mut winner: Option<(usize, usize)> = None;
        let mut intensity = if sh {
            INTENSITY_SHADOW
        } else {
            INTENSITY_NORMAL
        };
        let layers = [plane_b, plane_a, plane_b, plane_a];
        let mut i: usize = 0;
        while i < 4 {
            let want_high = i >= 2;
            if let Some((palette, index, priority)) = layers[i] {
                if priority == want_high {
                    winner = Some((palette, index));
                    intensity = if sh && !priority {
                        INTENSITY_SHADOW
                    } else {
                        INTENSITY_NORMAL
                    };
                }
            }
            i = i + 1;
        }
        if let Some((palette, index, priority)) = sprite {
            if sh && palette == 3 && index == 14 {
                if intensity == INTENSITY_SHADOW {
                    intensity = INTENSITY_NORMAL;
                } else {
                    intensity = INTENSITY_HIGHLIGHT;
                }
                return self.resolve_table(winner, intensity, pal_table);
            }
            if sh && palette == 3 && index == 15 {
                intensity = INTENSITY_SHADOW;
                return self.resolve_table(winner, intensity, pal_table);
            }
            let plane_high = match plane_a {
                Some((_, _, p)) => p,
                None => match plane_b {
                    Some((_, _, p)) => p,
                    None => false,
                },
            };
            if priority || !plane_high {
                winner = Some((palette, index));
                intensity = if sh && !priority {
                    INTENSITY_SHADOW
                } else {
                    INTENSITY_NORMAL
                };
            }
        }
        self.resolve_table(winner, intensity, pal_table)
    }

    fn resolve_table(
        &self,
        winner: Option<(usize, usize)>,
        intensity: u8,
        pal_table: &[[[(u8, u8, u8); 16]; 4]; 3],
    ) -> (u8, u8, u8) {
        match winner {
            Some((palette, index)) => {
                pal_table[intensity as usize][palette & 3][index & 15]
            }
            None => {
                let palette = ((self.regs[7] >> 4) & 3) as usize;
                let index = (self.regs[7] & 15) as usize;
                pal_table[intensity as usize][palette][index]
            }
        }
    }

    fn resolve(&self, winner: Option<(usize, usize)>, intensity: u8) -> (u8, u8, u8) {
        match winner {
            Some((palette, index)) => self.cram_rgb(palette, index, intensity),
            None => {
                let palette = ((self.regs[7] >> 4) & 3) as usize;
                let index = (self.regs[7] & 15) as usize;
                self.cram_rgb(palette, index, intensity)
            }
        }
    }
}

fn sign_extend_10(value: u16) -> i32 {
    let v = (value & 0x3FF) as i32;
    if v & 0x200 != 0 {
        v - 0x400
    } else {
        v
    }
}

// 68k bus word read for DMA sources: ROM at 0x000000-0x3FFFFF
// (mirrored by the supplied image length), work RAM at
// 0xFF0000-0xFFFFFF (64 KiB, mirrored).
pub fn read_bus_word(rom: &[u8], ram: &[u8], addr: u32) -> u16 {
    let hi = read_bus_byte(rom, ram, addr);
    let lo = read_bus_byte(rom, ram, addr.wrapping_add(1));
    ((hi as u16) << 8) | (lo as u16)
}

pub fn read_bus_byte(rom: &[u8], ram: &[u8], addr: u32) -> u8 {
    if addr < 0x400000 {
        if rom.is_empty() {
            0
        } else {
            rom[(addr as usize) % rom.len()]
        }
    } else if addr >= 0xFF0000 {
        if ram.is_empty() {
            0
        } else {
            ram[((addr & 0xFFFF) as usize) % ram.len()]
        }
    } else {
        0
    }
}

// Build the synthetic Phase 1 test scene: hand-made tiles,
// palettes, both planes with scroll, a window strip, and
// sprites across priority tiers. Deterministic; the dev
// harness renders it with --scene and pins the framehash.
// `frame` scrolls plane A so successive frames differ.
pub fn build_test_scene(vdp: &mut Vdp, frame: u64) {
    // Palettes: 0 = blues, 1 = greens, 2 = reds, 3 = greys
    // (with 14/15 present for shadow/highlight checks).
    let mut i: usize = 0;
    while i < 16 {
        let level = (i & 7) as u16;
        vdp.cram[i] = level << 9; // blue ramp
        vdp.cram[16 + i] = level << 5; // green ramp
        vdp.cram[32 + i] = level << 1; // red ramp
        vdp.cram[48 + i] = (level << 9) | (level << 5) | (level << 1);
        i = i + 1;
    }
    vdp.cram[1] = 0x0EEE; // white-ish
    vdp.cram[17] = 0x00E0;
    vdp.cram[33] = 0x000E;

    // Tile 1: solid index 1. Tile 2: checker 2/3. Tile 3:
    // diagonal. Tile 4: border. Tile 5: solid index 5.
    write_tile(vdp, 1, 0x11111111);
    let mut row: usize = 0;
    while row < 8 {
        let checker = if row % 2 == 0 { 0x23232323 } else { 0x32323232 };
        write_tile_row(vdp, 2, row, checker);
        let mut diag: u32 = 0;
        let mut col: usize = 0;
        while col < 8 {
            let nibble = if col == row { 4 } else { 0 };
            diag = diag | (nibble << (28 - col * 4));
            col = col + 1;
        }
        write_tile_row(vdp, 3, row, diag);
        let border = if row == 0 || row == 7 {
            0x66666666
        } else {
            0x60000006
        };
        write_tile_row(vdp, 4, row, border);
        write_tile_row(vdp, 5, row, 0x55555555);
        row = row + 1;
    }

    // Registers: plane A at 0xC000, B at 0xE000, window at
    // 0xB000, sprites at 0xF800, hscroll table at 0xF000.
    vdp.write_register(2, 0x30);
    vdp.write_register(4, 0x07);
    vdp.write_register(3, 0x2C);
    vdp.write_register(5, 0x7C);
    vdp.write_register(13, 0x3C);
    vdp.write_register(16, 0x01); // 64x32 cells
    vdp.write_register(7, 0x00); // backdrop palette 0 index 0
    vdp.write_register(11, 0x03); // per-line hscroll, full vscroll
    vdp.write_register(12, 0x81); // H40
    vdp.write_register(1, 0x54); // display + DMA + VInt
    // Window: top 2 rows (vpos 2 cells, top region).
    vdp.write_register(17, 0x00);
    vdp.write_register(18, 0x02);

    // Plane B: checker field, palette 1.
    fill_plane(vdp, 0xE000, 64, 32, 0x2002);
    // Plane A: border tiles on a diagonal pattern, palette 2,
    // some high priority.
    let mut cy: usize = 0;
    while cy < 32 {
        let mut cx: usize = 0;
        while cx < 64 {
            let entry = if (cx + cy) % 8 == 0 {
                0xA004 // high priority, palette 2, tile 4
            } else {
                0x4003 // palette 2, tile 3
            };
            write_name_entry(vdp, 0xC000, 64, cx, cy, entry);
            cx = cx + 1;
        }
        cy = cy + 1;
    }
    // Window strip: solid tile 5 palette 3.
    let mut wy: usize = 0;
    while wy < 2 {
        let mut wx: usize = 0;
        while wx < 64 {
            write_name_entry(vdp, 0xB000, 64, wx, wy, 0x6005);
            wx = wx + 1;
        }
        wy = wy + 1;
    }

    // Per-line hscroll: plane A scrolls with frame + line
    // wobble, plane B static offset.
    let mut line: usize = 0;
    while line < 224 {
        let a = ((frame as i32) + (line as i32) / 16) & 0x3FF;
        let addr = 0xF000 + line * 4;
        vdp.vram[addr] = (a >> 8) as u8;
        vdp.vram[addr + 1] = (a & 0xFF) as u8;
        vdp.vram[addr + 2] = 0;
        vdp.vram[addr + 3] = 24;
        line = line + 1;
    }
    vdp.vsram[0] = 0;
    vdp.vsram[1] = 8;

    // Sprites: 2x2 solid (palette 0), 1x1 checker flipped,
    // 4x1 border high priority.
    write_sprite(vdp, 0, 64, 96, 1, 1, 1, 0x0001);
    write_sprite(vdp, 1, 120, 160, 0, 0, 2, 0x2C02);
    write_sprite(vdp, 2, 32, 200, 3, 0, 0, 0xE004);
}

fn write_tile(vdp: &mut Vdp, tile: usize, row_word: u32) {
    let mut row: usize = 0;
    while row < 8 {
        write_tile_row(vdp, tile, row, row_word);
        row = row + 1;
    }
}

fn write_tile_row(vdp: &mut Vdp, tile: usize, row: usize, word: u32) {
    let base = tile * 32 + row * 4;
    vdp.vram[base] = (word >> 24) as u8;
    vdp.vram[base + 1] = (word >> 16) as u8;
    vdp.vram[base + 2] = (word >> 8) as u8;
    vdp.vram[base + 3] = (word & 0xFF) as u8;
}

fn write_name_entry(vdp: &mut Vdp, base: usize, cells_w: usize, cx: usize, cy: usize, entry: u16) {
    let addr = base + (cy * cells_w + cx) * 2;
    vdp.vram[addr & 0xFFFF] = (entry >> 8) as u8;
    vdp.vram[(addr + 1) & 0xFFFF] = (entry & 0xFF) as u8;
}

fn fill_plane(vdp: &mut Vdp, base: usize, cells_w: usize, cells_h: usize, entry: u16) {
    let mut cy: usize = 0;
    while cy < cells_h {
        let mut cx: usize = 0;
        while cx < cells_w {
            write_name_entry(vdp, base, cells_w, cx, cy, entry);
            cx = cx + 1;
        }
        cy = cy + 1;
    }
}

fn write_sprite(
    vdp: &mut Vdp,
    index: usize,
    x: i32,
    y: i32,
    w_cells_minus1: u8,
    h_cells_minus1: u8,
    link: u8,
    entry: u16,
) {
    let base = 0xF800 + index * 8;
    let sy = (y + 128) as u16;
    let sx = (x + 128) as u16;
    vdp.vram[base] = (sy >> 8) as u8;
    vdp.vram[base + 1] = (sy & 0xFF) as u8;
    vdp.vram[base + 2] = (w_cells_minus1 << 2) | h_cells_minus1;
    vdp.vram[base + 3] = link;
    vdp.vram[base + 4] = (entry >> 8) as u8;
    vdp.vram[base + 5] = (entry & 0xFF) as u8;
    vdp.vram[base + 6] = (sx >> 8) as u8;
    vdp.vram[base + 7] = (sx & 0xFF) as u8;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::FrameBuffer;

    fn pixel(fb: &FrameBuffer, x: usize, y: usize) -> (u8, u8, u8) {
        let i = (y * SCREEN_W + x) * 4;
        (fb.rgba[i], fb.rgba[i + 1], fb.rgba[i + 2])
    }

    fn basic_vdp() -> Vdp {
        let mut vdp = Vdp::new();
        vdp.write_register(2, 0x30); // plane A 0xC000
        vdp.write_register(4, 0x07); // plane B 0xE000
        vdp.write_register(3, 0x2C); // window 0xB000
        vdp.write_register(5, 0x7C); // sprites 0xF800
        vdp.write_register(13, 0x3C); // hscroll 0xF000
        vdp.write_register(16, 0x01); // 64x32
        vdp.write_register(11, 0x00);
        // Palette 0: index1 red, index2 green; palette 1
        // index1 blue.
        vdp.cram[1] = 0x000E;
        vdp.cram[2] = 0x00E0;
        vdp.cram[17] = 0x0E00;
        vdp.cram[0] = 0x0000;
        write_tile(&mut vdp, 1, 0x11111111);
        write_tile(&mut vdp, 2, 0x22222222);
        vdp
    }

    #[test]
    fn control_port_register_and_vram_write() {
        let mut vdp = Vdp::new();
        vdp.write_control(0x8F02); // reg 15 = 2
        assert_eq!(vdp.read_register(15), 2);
        // VRAM write at 0x0000: code 000001.
        vdp.write_control(0x4000);
        vdp.write_control(0x0000);
        vdp.write_data(0x1234);
        vdp.write_data(0x5678);
        assert_eq!(vdp.vram[0], 0x12);
        assert_eq!(vdp.vram[1], 0x34);
        assert_eq!(vdp.vram[2], 0x56);
        assert_eq!(vdp.vram[3], 0x78);
        // CRAM write at 0x0002 (entry 1): code 000011.
        vdp.write_control(0xC002);
        vdp.write_control(0x0000);
        vdp.write_data(0x0EEE);
        assert_eq!(vdp.cram[1], 0x0EEE);
        // VSRAM write at 0: code 000101.
        vdp.write_control(0x4000);
        vdp.write_control(0x0010);
        vdp.write_data(0x01FF);
        assert_eq!(vdp.vsram[0], 0x01FF);
    }

    #[test]
    fn backdrop_and_display_off() {
        let mut vdp = basic_vdp();
        vdp.write_register(7, 0x01); // backdrop palette 0 index 1 (red)
        let mut fb = FrameBuffer::new();
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 10, 10), (255, 0, 0));
        vdp.write_register(1, 0x04); // display off
        fill_plane(&mut vdp, 0xC000, 64, 32, 0x0002);
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 10, 10), (255, 0, 0));
    }

    #[test]
    fn plane_a_tile_and_scroll_wrap() {
        let mut vdp = basic_vdp();
        write_name_entry(&mut vdp, 0xC000, 64, 0, 0, 0x0001);
        let mut fb = FrameBuffer::new();
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 0, 0), (255, 0, 0));
        assert_eq!(pixel(&fb, 8, 0), (0, 0, 0));
        // Hscroll +8 moves the tile right by 8 (source x =
        // screen x - hscroll; the game writes -camera_x).
        vdp.vram[0xF000] = 0x00;
        vdp.vram[0xF001] = 0x08;
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 0, 0), (0, 0, 0));
        assert_eq!(pixel(&fb, 8, 0), (255, 0, 0));
        // Vscroll 8 moves it up out of the top row.
        vdp.vram[0xF000] = 0;
        vdp.vram[0xF001] = 0;
        vdp.vsram[0] = 8;
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 0, 0), (0, 0, 0));
    }

    #[test]
    fn priority_compositing() {
        let mut vdp = basic_vdp();
        // B low green, A low red: A wins.
        fill_plane(&mut vdp, 0xE000, 64, 32, 0x0002);
        fill_plane(&mut vdp, 0xC000, 64, 32, 0x0001);
        let mut fb = FrameBuffer::new();
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 4, 4), (255, 0, 0));
        // B high beats A low.
        fill_plane(&mut vdp, 0xE000, 64, 32, 0x8002);
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 4, 4), (0, 255, 0));
        // A high beats B high.
        fill_plane(&mut vdp, 0xC000, 64, 32, 0x8001);
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 4, 4), (255, 0, 0));
    }

    #[test]
    fn window_replaces_plane_a() {
        let mut vdp = basic_vdp();
        fill_plane(&mut vdp, 0xC000, 64, 32, 0x0001);
        fill_plane(&mut vdp, 0xB000, 64, 32, 0x0002);
        vdp.write_register(17, 0x00);
        vdp.write_register(18, 0x02); // top 16 rows are window
        let mut fb = FrameBuffer::new();
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 4, 4), (0, 255, 0));
        assert_eq!(pixel(&fb, 4, 20), (255, 0, 0));
    }

    #[test]
    fn sprite_render_flip_and_priority() {
        let mut vdp = basic_vdp();
        // Asymmetric tile 3: left half index1, right index2.
        write_tile(&mut vdp, 3, 0x11112222);
        write_sprite(&mut vdp, 0, 16, 16, 0, 0, 0, 0x0003);
        let mut fb = FrameBuffer::new();
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 16, 16), (255, 0, 0));
        assert_eq!(pixel(&fb, 23, 16), (0, 255, 0));
        // H-flip swaps the halves.
        write_sprite(&mut vdp, 0, 16, 16, 0, 0, 0, 0x0803);
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 16, 16), (0, 255, 0));
        assert_eq!(pixel(&fb, 23, 16), (255, 0, 0));
        // Low-priority sprite loses to high-priority plane A.
        fill_plane(&mut vdp, 0xC000, 64, 32, 0x8002);
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 16, 16), (0, 255, 0));
        // High-priority sprite wins.
        write_sprite(&mut vdp, 0, 16, 16, 0, 0, 0, 0x8803);
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 16, 16), (0, 255, 0));
        assert_eq!(pixel(&fb, 23, 16), (255, 0, 0));
    }

    #[test]
    fn per_line_hscroll_and_two_cell_vscroll() {
        let mut vdp = basic_vdp();
        write_name_entry(&mut vdp, 0xC000, 64, 0, 0, 0x0001);
        write_name_entry(&mut vdp, 0xC000, 64, 0, 1, 0x0001);
        vdp.write_register(11, 0x03); // per-line
        // Line 0 scroll 0, line 8 scroll +8.
        vdp.vram[0xF000 + 8 * 4] = 0x00;
        vdp.vram[0xF000 + 8 * 4 + 1] = 0x08;
        let mut fb = FrameBuffer::new();
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 0, 0), (255, 0, 0));
        assert_eq!(pixel(&fb, 0, 8), (0, 0, 0));
        assert_eq!(pixel(&fb, 8, 8), (255, 0, 0));
        // 2-cell vscroll: first column scrolled by 8, second
        // not.
        vdp.write_register(11, 0x04);
        write_name_entry(&mut vdp, 0xC000, 64, 0, 1, 0x0000);
        vdp.vsram[0] = 8;
        vdp.vsram[2] = 0;
        write_name_entry(&mut vdp, 0xC000, 64, 2, 0, 0x0001);
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 0, 0), (0, 0, 0));
        assert_eq!(pixel(&fb, 16, 0), (255, 0, 0));
    }

    #[test]
    fn shadow_highlight_modes() {
        let mut vdp = basic_vdp();
        vdp.write_register(12, 0x89); // H40 + shadow/highlight
        fill_plane(&mut vdp, 0xC000, 64, 32, 0x0001);
        let mut fb = FrameBuffer::new();
        vdp.render(&mut fb);
        // Low-priority plane pixel is shadowed.
        assert_eq!(pixel(&fb, 4, 4), (127, 0, 0));
        // High priority is normal intensity.
        fill_plane(&mut vdp, 0xC000, 64, 32, 0x8001);
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 4, 4), (255, 0, 0));
        // Highlight operator sprite brightens the low plane.
        fill_plane(&mut vdp, 0xC000, 64, 32, 0x0001);
        write_tile(&mut vdp, 6, 0xEEEEEEEE);
        write_sprite(&mut vdp, 0, 0, 0, 0, 0, 0, 0x6006);
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 4, 4), (255, 0, 0));
        // Shadow operator darkens a normal plane.
        fill_plane(&mut vdp, 0xC000, 64, 32, 0x8001);
        write_tile(&mut vdp, 6, 0xFFFFFFFF);
        vdp.render(&mut fb);
        assert_eq!(pixel(&fb, 4, 4), (127, 0, 0));
    }

    #[test]
    fn dma_queue_applies_at_vblank_only() {
        let mut vdp = basic_vdp();
        let rom: [u8; 8] = [0xAA, 0xBB, 0xCC, 0xDD, 0, 0, 0, 0];
        let ram: [u8; 4] = [0x11, 0x22, 0x33, 0x44];
        let mut queue = DmaQueue::new();
        queue.queue(DmaEntry {
            src_addr: 0x000000,
            dst_addr: 0x1000,
            len_words: 2,
            dst_kind: DMA_DST_VRAM,
        });
        queue.queue(DmaEntry {
            src_addr: 0xFF0000,
            dst_addr: 0x0000,
            len_words: 1,
            dst_kind: DMA_DST_CRAM,
        });
        // Nothing moves until applied.
        assert_eq!(vdp.vram[0x1000], 0);
        vdp.apply_dma_queue(&mut queue, &rom, &ram);
        assert_eq!(vdp.vram[0x1000], 0xAA);
        assert_eq!(vdp.vram[0x1001], 0xBB);
        assert_eq!(vdp.vram[0x1002], 0xCC);
        assert_eq!(vdp.vram[0x1003], 0xDD);
        assert_eq!(vdp.cram[0], 0x0022);
        assert_eq!(queue.count, 0);
    }

    #[test]
    fn dma_fill_and_copy() {
        let mut vdp = Vdp::new();
        vdp.write_register(1, 0x54); // display + DMA enable
        vdp.write_register(15, 1); // auto-increment 1 for fill
        vdp.write_register(19, 16);
        vdp.write_register(20, 0);
        vdp.write_register(23, 0x80); // fill mode
        // DMA VRAM write command at 0x2000: code 100001.
        vdp.write_control(0x6000);
        vdp.write_control(0x0080);
        vdp.write_data(0x5A00);
        let mut i: usize = 0;
        while i < 16 {
            assert_eq!(vdp.vram[0x2000 + i], 0x5A);
            i = i + 1;
        }
        // VRAM copy 0x2000 -> 0x3000, 8 bytes.
        vdp.write_register(19, 8);
        vdp.write_register(21, 0x00);
        vdp.write_register(22, 0x20);
        vdp.write_register(23, 0xC0); // copy mode
        vdp.write_control(0x7000);
        vdp.write_control(0x0080);
        assert_eq!(vdp.vram[0x3000], 0x5A);
        assert_eq!(vdp.vram[0x3007], 0x5A);
    }

    #[test]
    fn test_scene_is_deterministic() {
        let mut a = Vdp::new();
        build_test_scene(&mut a, 60);
        let mut fb_a = FrameBuffer::new();
        a.render(&mut fb_a);
        let mut b = Vdp::new();
        build_test_scene(&mut b, 60);
        let mut fb_b = FrameBuffer::new();
        b.render(&mut fb_b);
        assert_eq!(fb_a.framehash(60), fb_b.framehash(60));
        // A different frame scrolls plane A: hash moves.
        let mut c = Vdp::new();
        build_test_scene(&mut c, 61);
        let mut fb_c = FrameBuffer::new();
        c.render(&mut fb_c);
        assert_ne!(fb_a.framehash(60), fb_c.framehash(60));
    }
}

// --- dev-tools Clone impls (Task B planner) ---
// Manual impls (no derive in the guest), cfg-gated:
// the shipped guest build never enables dev-tools,
// so these do not exist in the package. They let the
// dev harness clone engine state for lookahead search.
#[cfg(feature = "dev-tools")]
impl Clone for DmaQueue {
    fn clone(&self) -> DmaQueue {
        DmaQueue {
            entries: self.entries.clone(),
            count: self.count.clone(),
            overflowed: self.overflowed.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for Vdp {
    fn clone(&self) -> Vdp {
        Vdp {
            vram: self.vram.clone(),
            cram: self.cram.clone(),
            vsram: self.vsram.clone(),
            regs: self.regs.clone(),
            ctrl_pending: self.ctrl_pending.clone(),
            code: self.code.clone(),
            addr: self.addr.clone(),
            dma_fill_armed: self.dma_fill_armed.clone(),
            sprite_overflow: self.sprite_overflow.clone(),
            sprite_collision: self.sprite_collision.clone(),
            waterline_row: self.waterline_row.clone(),
            cram_under: self.cram_under.clone(),
        }
    }
}
