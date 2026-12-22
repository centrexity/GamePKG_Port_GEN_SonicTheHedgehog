// VDP graphics helpers: VRAM layout, font tiles, plane text,
// synthetic tile art, sprite table writes.
//
// VRAM layout: Sonic 1's own layout, verified against the
// PLC art destinations in the supplied REV00 ROM (binding
// 2026-12-21):
//   0x0000-0xAFFF  tile art loaded by PLC lists (level art
//                  from 0x0000, object art up to ~0xA660,
//                  signpost/capsule art 0xA820/0xAB80)
//   0xB000-0xBFFF  window plane (64x32); title/special-stage
//                  PLC art also lands here, so the window is
//                  only enabled where a screen wants it
//   0xC000-0xCFFF  plane A (64x32)
//   0xD000-0xDFFF  monitor art (0xD000), HUD label art
//                  (0xD940), HUD digit tile slots (0xDC40)
//   0xE000-0xEFFF  plane B (64x32)
//   0xF000-0xF2DF  Sonic DPLC tiles (tile 0x780)
//   0xF2E0-0xF7FF  PLC0 art: shield/stars, lives, rings
//   0xF800-0xFA7F  sprite table (80 sprites x 8 bytes)
//   0xFA80-0xFBFF  PLC0 art (lives icon/digits)
//   0xFC00-0xFFFF  hscroll table (224 lines x 4 bytes)
//
// The font is an original 8x8 glyph set drawn for this port
// (not extracted from the ROM). In synthetic (no-ROM) mode
// it lives at tile 0x400 as before. In real-ROM mode the
// HUD labels come from PLC art; only digit glyphs (and
// title-card letters) use this font, loaded into the real
// HUD digit tile slots at 0xDC40 (tile 0x6E2), because the
// original digit-tile source art has not been located.

use crate::vdp::Vdp;

pub const HSCROLL_BASE: usize = 0xFC00;
pub const SPRITE_BASE: usize = 0xF800;
pub const WINDOW_BASE: usize = 0xB000;
pub const PLANE_A_BASE: usize = 0xC000;
pub const PLANE_B_BASE: usize = 0xE000;
pub const FONT_TILE_BASE: u16 = 0x400;
/// Real-ROM HUD digit tile slots (VRAM 0xDC40, right after the
/// PLC0 HUD label art at 0xD940): synthetic digit/letter glyphs
/// are loaded here in real mode.
pub const HUD_DIGIT_TILE_BASE: u16 = 0x6E2;
/// Sonic's DPLC tile base (gfx word 0x0780).
pub const SONIC_TILE_BASE: u16 = 0x780;
pub const PLANE_CELLS_W: usize = 64;
pub const PLANE_CELLS_H: usize = 32;

// Program the VDP registers for the layout above: H40,
// display on, plane size 64x32, per-line hscroll, full
// vscroll, backdrop palette 0 index 0.
pub fn setup_vdp(vdp: &mut Vdp) {
    vdp.write_register(0, 0x04); // mode 1: HInt off (water split later)
    vdp.write_register(1, 0x44); // display on, VInt on
    vdp.write_register(2, 0x30); // plane A 0xC000
    vdp.write_register(3, 0x2C); // window 0xB000
    vdp.write_register(4, 0x07); // plane B 0xE000
    vdp.write_register(5, 0x7C); // sprites 0xF800
    vdp.write_register(7, 0x00); // backdrop pal 0 idx 0
    vdp.write_register(11, 0x03); // per-line hscroll, full vscroll
    vdp.write_register(12, 0x81); // H40
    vdp.write_register(13, 0x3F); // hscroll table 0xFC00
    vdp.write_register(15, 0x02); // auto-increment 2
    vdp.write_register(16, 0x01); // plane 64x32
    vdp.write_register(17, 0x00); // window H: none
    vdp.write_register(18, 0x00); // window V: none
}

pub fn tile_word(tile: u16, palette: u8, priority: bool, flip_x: bool, flip_y: bool) -> u16 {
    let mut w: u16 = tile & 0x07FF;
    if flip_x {
        w = w | 0x0800;
    }
    if flip_y {
        w = w | 0x1000;
    }
    w = w | (((palette & 3) as u16) << 13);
    if priority {
        w = w | 0x8000;
    }
    w
}

pub fn write_vram_word(vdp: &mut Vdp, addr: usize, word: u16) {
    let a = addr & 0xFFFE;
    vdp.vram[a] = (word >> 8) as u8;
    vdp.vram[a + 1] = (word & 0xFF) as u8;
}

pub fn clear_plane(vdp: &mut Vdp, base: usize) {
    let mut i: usize = 0;
    while i < PLANE_CELLS_W * PLANE_CELLS_H * 2 {
        vdp.vram[(base + i) & 0xFFFF] = 0;
        i = i + 1;
    }
}

pub fn set_palette(vdp: &mut Vdp, palette: usize, colors: &[u16; 16]) {
    let mut i: usize = 0;
    while i < 16 {
        vdp.cram[(palette & 3) * 16 + i] = colors[i] & 0x0EEE;
        i = i + 1;
    }
}

// 8x8 glyphs, one byte per row, MSB = leftmost pixel.
// Charset order for glyph_index(): space, A-Z, 0-9, and
// punctuation . , : ! ? ' - / ( ) + = %
const GLYPHS: [[u8; 8]; 48] = [
    [0, 0, 0, 0, 0, 0, 0, 0], // space
    [0x3C, 0x66, 0x66, 0x7E, 0x66, 0x66, 0x66, 0], // A
    [0x7C, 0x66, 0x66, 0x7C, 0x66, 0x66, 0x7C, 0], // B
    [0x3C, 0x66, 0x60, 0x60, 0x60, 0x66, 0x3C, 0], // C
    [0x78, 0x6C, 0x66, 0x66, 0x66, 0x6C, 0x78, 0], // D
    [0x7E, 0x60, 0x60, 0x7C, 0x60, 0x60, 0x7E, 0], // E
    [0x7E, 0x60, 0x60, 0x7C, 0x60, 0x60, 0x60, 0], // F
    [0x3C, 0x66, 0x60, 0x6E, 0x66, 0x66, 0x3E, 0], // G
    [0x66, 0x66, 0x66, 0x7E, 0x66, 0x66, 0x66, 0], // H
    [0x3C, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0], // I
    [0x1E, 0x0C, 0x0C, 0x0C, 0x0C, 0x6C, 0x38, 0], // J
    [0x66, 0x6C, 0x78, 0x70, 0x78, 0x6C, 0x66, 0], // K
    [0x60, 0x60, 0x60, 0x60, 0x60, 0x60, 0x7E, 0], // L
    [0x63, 0x77, 0x7F, 0x6B, 0x63, 0x63, 0x63, 0], // M
    [0x66, 0x76, 0x7E, 0x7E, 0x6E, 0x66, 0x66, 0], // N
    [0x3C, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0], // O
    [0x7C, 0x66, 0x66, 0x7C, 0x60, 0x60, 0x60, 0], // P
    [0x3C, 0x66, 0x66, 0x66, 0x6A, 0x6C, 0x36, 0], // Q
    [0x7C, 0x66, 0x66, 0x7C, 0x78, 0x6C, 0x66, 0], // R
    [0x3E, 0x60, 0x60, 0x3C, 0x06, 0x06, 0x7C, 0], // S
    [0x7E, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0], // T
    [0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0], // U
    [0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x18, 0], // V
    [0x63, 0x63, 0x63, 0x6B, 0x7F, 0x77, 0x63, 0], // W
    [0x66, 0x66, 0x3C, 0x18, 0x3C, 0x66, 0x66, 0], // X
    [0x66, 0x66, 0x66, 0x3C, 0x18, 0x18, 0x18, 0], // Y
    [0x7E, 0x06, 0x0C, 0x18, 0x30, 0x60, 0x7E, 0], // Z
    [0x3C, 0x66, 0x6E, 0x76, 0x66, 0x66, 0x3C, 0], // 0
    [0x18, 0x38, 0x18, 0x18, 0x18, 0x18, 0x7E, 0], // 1
    [0x3C, 0x66, 0x06, 0x1C, 0x30, 0x60, 0x7E, 0], // 2
    [0x3C, 0x66, 0x06, 0x1C, 0x06, 0x66, 0x3C, 0], // 3
    [0x0C, 0x1C, 0x3C, 0x6C, 0x7E, 0x0C, 0x0C, 0], // 4
    [0x7E, 0x60, 0x7C, 0x06, 0x06, 0x66, 0x3C, 0], // 5
    [0x3C, 0x60, 0x60, 0x7C, 0x66, 0x66, 0x3C, 0], // 6
    [0x7E, 0x06, 0x0C, 0x18, 0x18, 0x18, 0x18, 0], // 7
    [0x3C, 0x66, 0x66, 0x3C, 0x66, 0x66, 0x3C, 0], // 8
    [0x3C, 0x66, 0x66, 0x3E, 0x06, 0x06, 0x3C, 0], // 9
    [0, 0, 0, 0, 0, 0x18, 0x18, 0], // .
    [0, 0, 0, 0, 0x18, 0x18, 0x18, 0x30], // ,
    [0, 0x18, 0x18, 0, 0, 0x18, 0x18, 0], // :
    [0x18, 0x18, 0x18, 0x18, 0x18, 0, 0x18, 0], // !
    [0x3C, 0x66, 0x06, 0x1C, 0x18, 0, 0x18, 0], // ?
    [0x18, 0x18, 0x30, 0, 0, 0, 0, 0], // '
    [0, 0, 0, 0x7E, 0, 0, 0, 0], // -
    [0x06, 0x0C, 0x18, 0x30, 0x60, 0x60, 0, 0], // /
    [0x0C, 0x18, 0x30, 0x30, 0x30, 0x18, 0x0C, 0], // (
    [0x30, 0x18, 0x0C, 0x0C, 0x0C, 0x18, 0x30, 0], // )
    [0, 0x18, 0x18, 0x7E, 0x18, 0x18, 0, 0], // +
];

pub fn glyph_index(ch: u8) -> usize {
    match ch {
        b'A'..=b'Z' => 1 + (ch - b'A') as usize,
        b'a'..=b'z' => 1 + (ch - b'a') as usize,
        b'0'..=b'9' => 27 + (ch - b'0') as usize,
        b'.' => 37,
        b',' => 38,
        b':' => 39,
        b'!' => 40,
        b'?' => 41,
        b'\'' => 42,
        b'-' => 43,
        b'/' => 44,
        b'(' => 45,
        b')' => 46,
        b'+' => 47,
        _ => 0,
    }
}

// Load font tiles: glyph pixels = palette index 1, plus a
// shadow copy at index 2 offset tiles (FONT_TILE_BASE+48)
// for drop-shadow text if wanted.
pub fn load_font(vdp: &mut Vdp) {
    let mut g: usize = 0;
    while g < GLYPHS.len() {
        let base = (FONT_TILE_BASE as usize + g) * 32;
        let mut row: usize = 0;
        while row < 8 {
            let bits = GLYPHS[g][row];
            let mut col: usize = 0;
            while col < 4 {
                let hi = if bits & (0x80 >> (col * 2)) != 0 { 1 } else { 0 };
                let lo = if bits & (0x80 >> (col * 2 + 1)) != 0 { 1 } else { 0 };
                vdp.vram[base + row * 4 + col] = (hi << 4) | lo;
                col = col + 1;
            }
            row = row + 1;
        }
        g = g + 1;
    }
}

/// Load one glyph of the synthetic font into an arbitrary tile
/// with the given palette index (real-mode HUD digits / cards).
pub fn load_glyph(vdp: &mut Vdp, tile: u16, ch: u8, index: u8) {
    let g = glyph_index(ch);
    let base = (tile as usize & 0x7FF) * 32;
    let mut row: usize = 0;
    while row < 8 {
        let bits = GLYPHS[g][row];
        let mut col: usize = 0;
        while col < 4 {
            let hi = if bits & (0x80 >> (col * 2)) != 0 { index & 15 } else { 0 };
            let lo = if bits & (0x80 >> (col * 2 + 1)) != 0 { index & 15 } else { 0 };
            vdp.vram[base + row * 4 + col] = (hi << 4) | lo;
            col = col + 1;
        }
        row = row + 1;
    }
}

/// Load the full synthetic font at an arbitrary tile base.
pub fn load_font_at(vdp: &mut Vdp, base_tile: u16) {
    let mut g: usize = 0;
    while g < GLYPHS.len() {
        // glyph_index order is the GLYPHS order; recover a char
        // for each slot through the inverse mapping below.
        let ch = glyph_char(g);
        load_glyph(vdp, base_tile + g as u16, ch, 1);
        g = g + 1;
    }
}

fn glyph_char(g: usize) -> u8 {
    match g {
        1..=26 => b'A' + (g - 1) as u8,
        27..=36 => b'0' + (g - 27) as u8,
        37 => b'.',
        38 => b',',
        39 => b':',
        40 => b'!',
        41 => b'?',
        42 => b'\'',
        43 => b'-',
        44 => b'/',
        45 => b'(',
        46 => b')',
        47 => b'+',
        _ => b' ',
    }
}

pub fn write_text(
    vdp: &mut Vdp,
    plane_base: usize,
    x_cell: usize,
    y_cell: usize,
    text: &str,
    palette: u8,
    priority: bool,
) {
    let bytes = text.as_bytes();
    let mut i: usize = 0;
    while i < bytes.len() {
        let cx = x_cell + i;
        if cx < PLANE_CELLS_W && y_cell < PLANE_CELLS_H {
            let tile = FONT_TILE_BASE + glyph_index(bytes[i]) as u16;
            let addr = plane_base + (y_cell * PLANE_CELLS_W + cx) * 2;
            write_vram_word(vdp, addr, tile_word(tile, palette, priority, false, false));
        }
        i = i + 1;
    }
}

pub fn write_number(
    vdp: &mut Vdp,
    plane_base: usize,
    x_cell: usize,
    y_cell: usize,
    digits: &[u8],
    palette: u8,
    priority: bool,
) {
    let mut i: usize = 0;
    while i < digits.len() {
        let cx = x_cell + i;
        if cx < PLANE_CELLS_W && y_cell < PLANE_CELLS_H {
            let tile = FONT_TILE_BASE + 27 + (digits[i] % 10) as u16;
            let addr = plane_base + (y_cell * PLANE_CELLS_W + cx) * 2;
            write_vram_word(vdp, addr, tile_word(tile, palette, priority, false, false));
        }
        i = i + 1;
    }
}

// Synthetic tile art for the demo level / placeholder objects:
// deterministic patterns keyed by tile index so different
// block types read differently on screen. Index classes:
//   0      empty
//   1..15  solid fills with checker/border variants
//   16..31 slope-ish diagonals
//   32..   patterned fills (hash of index)
pub fn load_synthetic_tiles(vdp: &mut Vdp, base_tile: u16, count: u16) {
    let mut t: u16 = 0;
    while t < count {
        let idx = base_tile + t;
        let base = (idx as usize) * 32;
        if base + 32 > 0x8000 {
            break;
        }
        let mut y: usize = 0;
        while y < 8 {
            let mut x: usize = 0;
            while x < 4 {
                let px0 = synthetic_pixel(idx, x * 2, y);
                let px1 = synthetic_pixel(idx, x * 2 + 1, y);
                vdp.vram[base + y * 4 + x] = (px0 << 4) | px1;
                x = x + 1;
            }
            y = y + 1;
        }
        t = t + 1;
    }
}

fn synthetic_pixel(tile: u16, x: usize, y: usize) -> u8 {
    if tile == 0 {
        return 0;
    }
    let class = tile % 64;
    if class < 16 {
        // Solid block: border index 2, interior checker 3/4,
        // top row highlight 5 (grass-like).
        if y == 0 {
            return 5;
        }
        if x == 0 || x == 7 || y == 7 {
            return 2;
        }
        if (x + y) % 2 == 0 {
            3
        } else {
            4
        }
    } else if class < 32 {
        // Diagonal slope fill.
        if x + y >= 7 {
            if x + y == 7 {
                5
            } else {
                3
            }
        } else {
            0
        }
    } else {
        // Hashed pattern.
        let h = (tile as usize * 31 + x * 7 + y * 13) % 5;
        if h == 0 {
            0
        } else {
            (h + 1) as u8
        }
    }
}

// Write one sprite-table entry. Coordinates are screen
// pixels; hardware stores +128 bias. size: w/h in cells 1-4.
pub fn write_sprite(
    vdp: &mut Vdp,
    index: usize,
    x: i32,
    y: i32,
    w_cells: u8,
    h_cells: u8,
    word: u16,
    link: u8,
) {
    if index >= 80 {
        return;
    }
    let base = SPRITE_BASE + index * 8;
    let sy = ((y + 128) & 0x3FF) as u16;
    let sx = ((x + 128) & 0x1FF) as u16;
    let size = (((w_cells.clamp(1, 4) - 1) << 2) | (h_cells.clamp(1, 4) - 1)) as u16;
    write_vram_word(vdp, base, sy);
    write_vram_word(vdp, base + 2, (size << 8) | (link as u16 & 0x7F));
    write_vram_word(vdp, base + 4, word);
    write_vram_word(vdp, base + 6, sx);
}

pub fn clear_sprites(vdp: &mut Vdp) {
    // Sprite 0 parked off-screen with link 0 ends the chain.
    write_sprite(vdp, 0, -64, -64, 1, 1, 0, 0);
}

// Per-line hscroll table: entries are (plane A, plane B)
// signed offsets as hardware expects (screen x - offset =
// plane x).
pub fn write_hscroll_line(vdp: &mut Vdp, line: usize, a: i32, b: i32) {
    if line >= 224 {
        return;
    }
    let addr = HSCROLL_BASE + line * 4;
    write_vram_word(vdp, addr, (a & 0x3FF) as u16);
    write_vram_word(vdp, addr + 2, (b & 0x3FF) as u16);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_mapping() {
        assert_eq!(glyph_index(b' '), 0);
        assert_eq!(glyph_index(b'A'), 1);
        assert_eq!(glyph_index(b'Z'), 26);
        assert_eq!(glyph_index(b'0'), 27);
        assert_eq!(glyph_index(b'9'), 36);
        assert_eq!(glyph_index(b'a'), 1);
    }

    #[test]
    fn text_writes_tile_words() {
        let mut vdp = Vdp::new();
        setup_vdp(&mut vdp);
        load_font(&mut vdp);
        write_text(&mut vdp, PLANE_A_BASE, 2, 3, "SONIC", 1, true);
        let addr = PLANE_A_BASE + (3 * 64 + 2) * 2;
        let word = ((vdp.vram[addr] as u16) << 8) | vdp.vram[addr + 1] as u16;
        assert_eq!(word, tile_word(FONT_TILE_BASE + glyph_index(b'S') as u16, 1, true, false, false));
        // Font tile for 'S' has nonzero pixels.
        let font_base = (FONT_TILE_BASE as usize + glyph_index(b'S')) * 32;
        let mut any = false;
        let mut i = 0;
        while i < 32 {
            if vdp.vram[font_base + i] != 0 {
                any = true;
            }
            i = i + 1;
        }
        assert!(any);
    }

    #[test]
    fn sprite_entry_layout() {
        let mut vdp = Vdp::new();
        setup_vdp(&mut vdp);
        write_sprite(&mut vdp, 1, 100, 50, 2, 3, 0x0123, 2);
        let base = SPRITE_BASE + 8;
        let sy = ((vdp.vram[base] as u16) << 8) | vdp.vram[base + 1] as u16;
        assert_eq!(sy, 50 + 128);
        let size_link = ((vdp.vram[base + 2] as u16) << 8) | vdp.vram[base + 3] as u16;
        assert_eq!(size_link >> 8, ((2 - 1) << 2) | (3 - 1));
        assert_eq!(size_link & 0x7F, 2);
        let sx = ((vdp.vram[base + 6] as u16) << 8) | vdp.vram[base + 7] as u16;
        assert_eq!(sx, 100 + 128);
    }

    #[test]
    fn synthetic_tiles_deterministic() {
        let mut a = Vdp::new();
        let mut b = Vdp::new();
        load_synthetic_tiles(&mut a, 0, 64);
        load_synthetic_tiles(&mut b, 0, 64);
        assert_eq!(&a.vram[0..2048], &b.vram[0..2048]);
        // Tile 0 empty, tile 1 solid.
        assert!(a.vram[0..32].iter().all(|&v| v == 0));
        assert!(a.vram[32..64].iter().any(|&v| v != 0));
    }
}
