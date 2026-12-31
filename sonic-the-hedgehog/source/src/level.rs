// Level engine for a Sonic the Hedgehog 1 (Genesis) native Rust port.
//
// Original reimplementation of the documented data formats and behaviour
// (Sonic Retro wiki / community disassembly documentation). No game data or
// assets are embedded here; the only level constructed in code is the
// synthetic demo at the bottom, built from invented blocks.
//
// Format summary (verified against Sonic Retro forum / wiki documentation
// and the Sonic Physics Guide summaries):
//
// * A level is a grid of 256x256 px "chunks". Each chunk is a 16x16 grid of
//   16x16 px "blocks". Each block is a 2x2 grid of 8x8 px VDP tile words.
// * A chunk entry is a big-endian u16:
//       bit 15    : unused in Sonic 1 (see chunk_entry_priority note)
//       bit 14    : left/right/bottom ("LRB") solidity
//       bit 13    : top solidity
//       bit 12    : vertical flip (Y)
//       bit 11    : horizontal flip (X)
//       bit 10    : unused
//       bits 9..0 : block index (0..=0x3FF)
//   Solidity states are therefore: 00 none, 01 top only, 10 LRB only,
//   11 all solid. Flips mirror both the rendered tiles and the collision
//   heightmap.
// * A block mapping is 4 big-endian u16 VDP tile words (8 bytes), in
//   top-left, top-right, bottom-left, bottom-right order.
//   UNVERIFIED: quadrant order is the standard VDP/block convention; it was
//   not re-confirmed against a ROM dump for this file.
// * Collision is NOT stored in the block mapping. Each zone has a separate
//   table mapping block index -> collision index. Binding correction
//   (2026-12-21, from the supplied REV00 ROM): index 0 is the empty
//   shape and index 0xFF is a full block, not "no collision"; solid
//   chunk entries overwhelmingly reference 0xFF or a nonzero shape.
//   parse_blocks therefore leaves collision_index = 0xFF; the caller fills
//   it from the zone table. A collision entry is 16 signed height bytes
//   (one per pixel column) plus one angle byte (256 = full circle,
//   0x00 flat floor, 0x40 right wall, 0x80 ceiling, 0xC0 left wall).
//   Positive height h: solid occupies the bottom h rows of the column.
//   Negative height -h: solid occupies the top h rows (ceiling shapes).
// * Sonic 1 has ONE collision path. Unlike Sonic 2/3K there are no
//   primary/secondary solidity bit pairs (those are bits 12/13 and 14/15
//   in the later games); loops in Sonic 1 work by swapping which chunk is
//   solid via a loop flag on the layout chunk id (high bit set) plus a
//   per-zone table of loop chunk ids. The `layer` parameters below are
//   accepted for API compatibility with a dual-path engine and currently
//   select the same (only) Sonic 1 solidity bits. Loop chunk swapping is
//   the caller's job: chunk_at returns the raw layout byte so the caller
//   can see the high-bit loop flag; entry_at masks it off.
// * Layout data: two header bytes (width-1, height-1, in chunks), then
//   width*height foreground chunk-id bytes row-major, then the same for
//   the background. Chunk id 0 = empty; id N (1..=0x7F) = chunks[N-1];
//   the high bit is the loop flag described above.
//   UNVERIFIED: the minus-one header and FG-then-BG packing are documented
//   for the Sonic 1 layout engine as inherited by the Sonic 2 prototype;
//   stock Sonic 1 stores foreground and background layouts as separate
//   uncompressed files, so a caller loading real data may need to splice
//   two files into this shape. parse_layout also accepts FG-only data
//   (background zero-filled) for that reason.
//
// Sensor model: floor_dist / ceil_dist / wall_dist_* mirror the original
// ground/ceiling/push sensors. They examine the block containing the point
// plus one block in the search direction (and one behind, so an embedded
// sensor reports a negative distance), i.e. a search window of roughly
// -32..=+32 px. 0x7FFF means "no surface in window". Floor sensors require
// the top-solid bit; ceiling and wall sensors require the LRB bit, which
// is what makes top-solid platforms one-way.

pub const CHUNK_PX: i32 = 256;
pub const BLOCK_PX: i32 = 16;
pub const NO_SURFACE: i32 = 0x7FFF;
pub const NO_COLLISION: u8 = 0xFF;

// ---------------------------------------------------------------- blocks

/// One 16x16 block: four 8x8 tile words (VDP tilemap entry format) plus
/// the collision index assigned from the zone collision table.
pub struct Block {
    pub tiles: [u16; 4],
    pub collision_index: u8,
}

impl Clone for Block {
    fn clone(&self) -> Block {
        Block { tiles: self.tiles, collision_index: self.collision_index }
    }
}

/// Parse block mappings: 8 bytes per block, four big-endian u16 tile words.
/// collision_index is left as NO_COLLISION (0xFF); fill it from the zone
/// collision table afterwards.
pub fn parse_blocks(data: &[u8]) -> Result<Vec<Block>, &'static str> {
    if data.len() % 8 != 0 {
        return Err("block data length is not a multiple of 8");
    }
    let mut blocks = Vec::with_capacity(data.len() / 8);
    let mut i = 0;
    while i < data.len() {
        let mut tiles = [0u16; 4];
        for t in 0..4 {
            tiles[t] = ((data[i + t * 2] as u16) << 8) | data[i + t * 2 + 1] as u16;
        }
        blocks.push(Block { tiles, collision_index: NO_COLLISION });
        i += 8;
    }
    Ok(blocks)
}

// ---------------------------------------------------------------- chunks

/// A 256x256 chunk: a 16x16 grid of block entries, row-major.
pub struct Chunk {
    pub entries: [u16; 256],
}

impl Clone for Chunk {
    fn clone(&self) -> Chunk {
        Chunk { entries: self.entries }
    }
}

/// Parse chunk mappings: 512 bytes per chunk, 256 big-endian u16 entries.
pub fn parse_chunks(data: &[u8]) -> Result<Vec<Chunk>, &'static str> {
    if data.len() % 512 != 0 {
        return Err("chunk data length is not a multiple of 512");
    }
    let mut chunks = Vec::with_capacity(data.len() / 512);
    let mut i = 0;
    while i < data.len() {
        let mut entries = [0u16; 256];
        for e in 0..256 {
            entries[e] = ((data[i + e * 2] as u16) << 8) | data[i + e * 2 + 1] as u16;
        }
        chunks.push(Chunk { entries });
        i += 512;
    }
    Ok(chunks)
}

pub fn chunk_entry_block(entry: u16) -> u16 {
    entry & 0x03FF
}

/// Top solidity (bit 13): floor sensors land on this block.
pub fn chunk_entry_solid_top(entry: u16) -> bool {
    entry & 0x2000 != 0
}

/// Left/right/bottom solidity (bit 14): wall and ceiling sensors hit it.
pub fn chunk_entry_solid_sides(entry: u16) -> bool {
    entry & 0x4000 != 0
}

pub fn chunk_entry_flip_x(entry: u16) -> bool {
    entry & 0x0800 != 0
}

pub fn chunk_entry_flip_y(entry: u16) -> bool {
    entry & 0x1000 != 0
}

/// Bit 15. In Sonic 1 chunk entries this bit is unused; sprite priority is
/// a per-tile property (bit 15 of each VDP tile word in the block). It is
/// exposed here, and tile_word_at ORs it into the tile priority bit, so a
/// caller that stores priority in the entry (Sonic 2 style) still renders
/// sensibly. UNVERIFIED for stock Sonic 1 data, where it should be zero.
pub fn chunk_entry_priority(entry: u16) -> bool {
    entry & 0x8000 != 0
}

/// Build a chunk entry from parts (helper for synthetic data / editors).
pub fn make_chunk_entry(block: u16, solid_top: bool, solid_sides: bool, flip_x: bool, flip_y: bool) -> u16 {
    let mut e = block & 0x03FF;
    if flip_x { e |= 0x0800; }
    if flip_y { e |= 0x1000; }
    if solid_top { e |= 0x2000; }
    if solid_sides { e |= 0x4000; }
    e
}

// ------------------------------------------------------------- collision

/// Collision heightmaps and angles, indexed by collision index.
pub struct Collision {
    pub heights: Vec<[i8; 16]>,
    pub angles: Vec<u8>,
}

impl Clone for Collision {
    fn clone(&self) -> Collision {
        Collision { heights: self.heights.clone(), angles: self.angles.clone() }
    }
}

/// Parse the collision arrays: heights_data is 16 signed bytes per entry,
/// angles_data is one angle byte per entry (extra angle bytes, as in the
/// original 256-entry angle table, are kept).
pub fn parse_collision(heights_data: &[u8], angles_data: &[u8]) -> Result<Collision, &'static str> {
    if heights_data.len() % 16 != 0 {
        return Err("collision heights length is not a multiple of 16");
    }
    let count = heights_data.len() / 16;
    if angles_data.len() < count {
        return Err("collision angles shorter than heights");
    }
    let mut heights = Vec::with_capacity(count);
    for i in 0..count {
        let mut h = [0i8; 16];
        for c in 0..16 {
            h[c] = heights_data[i * 16 + c] as i8;
        }
        heights.push(h);
    }
    Ok(Collision { heights, angles: angles_data.to_vec() })
}

// ---------------------------------------------------------------- layout

/// Byte grid of chunk ids (0 = empty), width/height in chunks.
pub struct Layout {
    pub width: usize,
    pub height: usize,
    pub fg: Vec<u8>,
    /// Background grid; real ROM layouts store FG and BG separately and
    /// their dimensions usually differ (e.g. GHZ1 FG 48x5, BG 32x1).
    /// chunk_at wraps BG coordinates within these dimensions, matching
    /// the original repeating background.
    pub bg_width: usize,
    pub bg_height: usize,
    pub bg: Vec<u8>,
}

impl Clone for Layout {
    fn clone(&self) -> Layout {
        Layout {
            width: self.width,
            height: self.height,
            fg: self.fg.clone(),
            bg_width: self.bg_width,
            bg_height: self.bg_height,
            bg: self.bg.clone(),
        }
    }
}

/// Parse a layout: [width-1, height-1, fg bytes..., bg bytes...].
/// FG-only data is accepted with a zero-filled background; a partial
/// background is an error.
pub fn parse_layout(data: &[u8]) -> Result<Layout, &'static str> {
    if data.len() < 2 {
        return Err("layout data shorter than 2-byte header");
    }
    let width = data[0] as usize + 1;
    let height = data[1] as usize + 1;
    let cells = width * height;
    if data.len() < 2 + cells {
        return Err("layout foreground truncated");
    }
    let fg = data[2..2 + cells].to_vec();
    let rest = data.len() - (2 + cells);
    let bg = if rest == 0 {
        vec![0u8; cells]
    } else if rest >= cells {
        data[2 + cells..2 + 2 * cells].to_vec()
    } else {
        return Err("layout background truncated");
    };
    Ok(Layout { width, height, fg, bg_width: width, bg_height: height, bg })
}

// ----------------------------------------------------------------- level

pub struct Level {
    pub blocks: Vec<Block>,
    pub chunks: Vec<Chunk>,
    pub collision: Collision,
    pub layout: Layout,
    /// Camera bounds in pixels. boundary_right/bottom are the maximum
    /// camera x/y (level size minus the 320x224 screen), matching how the
    /// original LevelSizeArray right/bottom values are used as camera
    /// limits. Dynamic boundary changes (boss locks, rising bottom) are
    /// the caller's job: overwrite these fields.
    pub boundary_left: i32,
    pub boundary_right: i32,
    pub boundary_top: i32,
    pub boundary_bottom: i32,
    pub water_level: i32,
    pub has_water: bool,
    /// Loop-chunk variant state per FG cell (true = swapped
    /// to chunk id+1 crossover variant). See loop_swap.
    pub loop_swapped: Vec<bool>,
}

impl Level {
    pub fn new(blocks: Vec<Block>, chunks: Vec<Chunk>, collision: Collision, layout: Layout) -> Level {
        let cells = layout.fg.len();
        let w = layout.width as i32 * CHUNK_PX;
        let h = layout.height as i32 * CHUNK_PX;
        Level {
            blocks,
            chunks,
            collision,
            layout,
            boundary_left: 0,
            boundary_right: if w > 320 { w - 320 } else { 0 },
            boundary_top: 0,
            boundary_bottom: if h > 224 { h - 224 } else { 0 },
            water_level: 0,
            has_water: false,
            loop_swapped: vec![false; cells],
        }
    }

    pub fn width_px(&self) -> i32 {
        self.layout.width as i32 * CHUNK_PX
    }

    pub fn height_px(&self) -> i32 {
        self.layout.height as i32 * CHUNK_PX
    }

    /// Raw layout chunk id at a pixel (0 = empty / out of bounds). The
    /// high bit is the Sonic 1 loop flag and is preserved here.
    pub fn chunk_at(&self, x_px: i32, y_px: i32, bg: bool) -> u8 {
        if bg {
            // BG layout wraps in both directions (title /
            // GHZ water band scrolls to negative world x
            // at the bottom-left; capture shows the
            // sparkle pattern continuing, not blank).
            if self.layout.bg_width == 0 || self.layout.bg_height == 0 {
                return 0;
            }
            let cx = (x_px.div_euclid(CHUNK_PX).max(0) as usize)
                % self.layout.bg_width;
            let cy = (y_px.div_euclid(CHUNK_PX).max(0) as usize)
                % self.layout.bg_height;
            match self.layout.bg.get(cy * self.layout.bg_width + cx) {
                Some(&id) => id,
                None => 0,
            }
        } else {
            if x_px < 0 || y_px < 0 {
                return 0;
            }
            let cx = (x_px / CHUNK_PX) as usize;
            let cy = (y_px / CHUNK_PX) as usize;
            if cx >= self.layout.width || cy >= self.layout.height {
                return 0;
            }
            match self.layout.fg.get(cy * self.layout.width + cx) {
                Some(&id) => id,
                None => 0,
            }
        }
    }

    /// Sonic 1 loop chunk swapping: FG layout cells with
    /// the high bit set are loop chunks (ROM layouts: GHZ
    /// id $35, SLZ $2A/$34); the alternate crossover
    /// variant is chunk id+1. While the player is on the
    /// bottom crossover the cell swaps to the variant
    /// for the traversal direction, so the player can
    /// run the full loop
    /// instead of falling through the crossover. The
    /// engine calls this each frame with the player
    /// position/angle; rendering and collision both read
    /// through entry_at_plane, matching the original's
    /// layout-byte swap.
    pub fn loop_swap(&mut self, px: i32, py: i32, angle: u8, gsp: i32) {
        if px < 0 || py < 0 {
            return;
        }
        let cx = (px / CHUNK_PX) as usize;
        let cy = (py / CHUNK_PX) as usize;
        if cx >= self.layout.width || cy >= self.layout.height {
            return;
        }
        let idx = cy * self.layout.width + cx;
        let cell = match self.layout.fg.get(idx) {
            Some(&c) => c,
            None => return,
        };
        if cell & 0x80 == 0 {
            return;
        }
        if self.loop_swapped.len() != self.layout.fg.len() {
            self.loop_swapped = vec![false; self.layout.fg.len()];
        }
        // Stateful crossover swap: only change variant at
        // the bottom crossover (near-flat angle, chunk
        // centre). Entering the GHZ loop chunk ($B5 at
        // x5376) from the left on flat ground is variant
        // A; variant B there is a wall at x5440 (capture
        // pf1649 Sonic runs onto the slope, port stopped
        // at x5431). Past the centre, rightward traversal
        // is variant B; leftward mirrors.
        if angle < 0x08 || angle > 0xF8 {
            let past_centre = (px & 0xFF) >= 128;
            self.loop_swapped[idx] = past_centre == (gsp > 0);
        }
        // On the loop wall/ceiling (angle $40-$90) the
        // traversal variant is B rightward (capture GHZ
        // pf1706-1710 left wall angle $60->$4C; variant A
        // ceiling-snaps Sonic at y563 angle $80).
        if (0x40..=0x90).contains(&angle) {
            self.loop_swapped[idx] = gsp > 0;
        }
    }

    fn entry_at_plane(&self, x_px: i32, y_px: i32, bg: bool) -> u16 {
        let mut id = self.chunk_at(x_px, y_px, bg) & 0x7F;
        if !bg && self.chunk_at(x_px, y_px, bg) & 0x80 != 0 {
            let cx = (x_px / CHUNK_PX) as usize;
            let cy = (y_px / CHUNK_PX) as usize;
            let idx = cy * self.layout.width + cx;
            if self.loop_swapped.get(idx).copied().unwrap_or(false) {
                id += 1;
            }
        }
        if id == 0 {
            return 0;
        }
        let chunk = match self.chunks.get((id - 1) as usize) {
            Some(c) => c,
            None => return 0,
        };
        let bx = ((x_px & 0xFF) / BLOCK_PX) as usize;
        let by = ((y_px & 0xFF) / BLOCK_PX) as usize;
        chunk.entries[by * 16 + bx]
    }

    /// FG chunk entry at a pixel (0 if empty / out of bounds).
    pub fn entry_at(&self, x_px: i32, y_px: i32) -> u16 {
        self.entry_at_plane(x_px, y_px, false)
    }

    /// VDP tile word for the 8x8 cell containing the pixel, with the chunk
    /// entry's flips applied (quadrant mirrored, tile flip bits toggled).
    pub fn tile_word_at(&self, x_px: i32, y_px: i32, bg: bool) -> u16 {
        let entry = self.entry_at_plane(x_px, y_px, bg);
        let block = match self.blocks.get(chunk_entry_block(entry) as usize) {
            Some(b) => b,
            None => return 0,
        };
        let mut qx = ((x_px & 15) / 8) as usize;
        let mut qy = ((y_px & 15) / 8) as usize;
        if chunk_entry_flip_x(entry) { qx ^= 1; }
        if chunk_entry_flip_y(entry) { qy ^= 1; }
        let mut word = block.tiles[qy * 2 + qx];
        if chunk_entry_flip_x(entry) { word ^= 0x0800; }
        if chunk_entry_flip_y(entry) { word ^= 0x1000; }
        if chunk_entry_priority(entry) { word |= 0x8000; }
        word
    }

    /// Effective signed height of the collision column at pixel x within
    /// the block containing (x, block_top), flips applied. None when the
    /// block has no collision shape. Positive = solid from the bottom,
    /// negative = solid from the top.
    fn column_height(&self, entry: u16, x: i32) -> Option<i32> {
        let block = self.blocks.get(chunk_entry_block(entry) as usize)?;
        let ci = block.collision_index;
        // Real ROM collision: index 0 is the empty shape and index 0xFF
        // is a full 16x16 block (CollArray1 entry 255 is all 16s), NOT
        // "no collision". The bounds lookup below decides: synthetic
        // collision tables shorter than 256 entries still yield None
        // for the NO_COLLISION default.
        let heights = self.collision.heights.get(ci as usize)?;
        let mut lx = (x & 15) as usize;
        if chunk_entry_flip_x(entry) {
            lx = 15 - lx;
        }
        let mut h = heights[lx] as i32;
        if h > 16 { h = 16; }
        if h < -16 { h = -16; }
        if chunk_entry_flip_y(entry) {
            h = -h;
        }
        if h == 0 {
            None
        } else {
            Some(h)
        }
    }

    /// Surface angle of the block in entry, transformed by flips.
    /// Mirror formulas (angle byte, 256 = full circle, clockwise):
    /// flip X negates the angle; flip Y maps a -> 0x80 - a; both flips
    /// map a -> 0x80 + a. Flat floor 0x00 becomes ceiling 0x80 under a
    /// Y flip, and a 45-degree up-slope 0xE0 becomes 0x20 under an X flip.
    fn entry_angle(&self, entry: u16) -> u8 {
        let block = match self.blocks.get(chunk_entry_block(entry) as usize) {
            Some(b) => b,
            None => return 0,
        };
        let ci = block.collision_index;
        let a = match self.collision.angles.get(ci as usize) {
            Some(&a) => a,
            None => return 0,
        };
        // AngleMap $FF is the flat sentinel (empty and
        // full-block shapes): capture angle is 0 on the
        // GHZ1 flat even though the chunk entry is
        // X-flipped (negating $FF would give 1). The
        // sentinel is not flip-transformed either: a
        // Y-flipped full block is a wall/ceiling whose
        // angle is the sensor quadrant centre (player
        // maps angle 0 to $40/$80/$C0 there; capture
        // GHZ demo pf1862 cliff face angle $40, port
        // gave $80 from 0x80-0).
        if a == 0xFF {
            return 0;
        }
        match (chunk_entry_flip_x(entry), chunk_entry_flip_y(entry)) {
            (false, false) => a,
            (true, false) => 0u8.wrapping_sub(a),
            (false, true) => 0x80u8.wrapping_sub(a),
            (true, true) => 0x80u8.wrapping_add(a),
        }
    }

    /// Point occupancy: is this pixel inside solid collision shape?
    /// This is direction-agnostic (a top-solid platform reports solid
    /// from below too); use floor/ceil/wall queries for directional
    /// solidity, which is where one-way behaviour lives.
    pub fn solid_at(&self, x: i32, y: i32, layer: u8) -> bool {
        let _ = layer; // Sonic 1: single collision path (see header).
        let entry = self.entry_at(x, y);
        if !chunk_entry_solid_top(entry) && !chunk_entry_solid_sides(entry) {
            return false;
        }
        match self.column_height(entry, x) {
            Some(h) => {
                let ly = y & 15;
                if h > 0 { ly >= 16 - h } else { ly < -h }
            }
            None => false,
        }
    }

    /// Shared vertical sensor. down=true: floor sensor (top-solid bit,
    /// distance down to the surface top). down=false: ceiling sensor
    /// (LRB bit, distance up to the surface underside). Distance 0 means
    /// the point is exactly on the surface; negative means embedded.
    fn vertical_dist(&self, x: i32, y: i32, down: bool) -> (i32, u8) {
        // Original FindFloor/FindCeiling shape: only the
        // sensor's own block is examined first. An empty
        // column (height 0 or no solid bit) defers to the
        // next block in the sensor direction; a full
        // column (|h| = 16) defers to the block behind
        // the sensor when that shape reaches the shared
        // edge. Scanning all three rows and preferring
        // the highest contact falsely landed SYZ demo
        // pf637 on a surface in the block above the feet
        // while falling beside a wall (capture keeps
        // falling, vy517+; port snapped up 16px/frame).
        let top = y.div_euclid(BLOCK_PX) * BLOCK_PX;
        let solid_bit = |e: u16| {
            if down {
                chunk_entry_solid_top(e)
            } else {
                chunk_entry_solid_sides(e)
            }
        };
        let height_of = |e: u16| -> i32 {
            if solid_bit(e) {
                self.column_height(e, x).unwrap_or(0)
            } else {
                0
            }
        };
        // Surface edge of a block: floor top edge
        // (bottom-anchored shapes start at top+16-h,
        // top-anchored at the block top); ceiling
        // underside exclusive (top-anchored end at
        // top-h, bottom-anchored at the block bottom).
        let edge = |btop: i32, h: i32| -> i32 {
            if down {
                if h > 0 { btop + 16 - h } else { btop }
            } else if h < 0 {
                btop - h
            } else {
                btop + 16
            }
        };
        // Original FindFloor convention: feet rest 1px
        // above the surface (capture GHZ1 start y944,
        // height19, surface964, dist0).
        let dist_of = |e: i32| if down { e - y - 1 } else { y - e };
        let entry = self.entry_at(x, top + 8);
        let h = height_of(entry);
        if h == 0 {
            let atop = if down { top + 16 } else { top - 16 };
            let ae = self.entry_at(x, atop + 8);
            let ah = height_of(ae);
            if ah != 0 {
                return (dist_of(edge(atop, ah)), self.entry_angle(ae));
            }
            return (NO_SURFACE, 0);
        }
        if h.abs() == 16 {
            let atop = if down { top - 16 } else { top + 16 };
            let ae = self.entry_at(x, atop + 8);
            let ah = height_of(ae);
            // Behind-block shape must reach the shared
            // edge: bottom-anchored for floor (ah > 0),
            // top-anchored for ceiling (ah < 0).
            if (down && ah > 0) || (!down && ah < 0) {
                return (dist_of(edge(atop, ah)), self.entry_angle(ae));
            }
        }
        (dist_of(edge(top, h)), self.entry_angle(entry))
    }

    /// (distance down to floor, angle); 0x7FFF = none within search.
    pub fn floor_dist(&self, x: i32, y: i32, layer: u8) -> (i32, u8) {
        let _ = layer;
        self.vertical_dist(x, y, true)
    }

    /// (distance up to ceiling, angle); 0x7FFF = none within search.
    pub fn ceil_dist(&self, x: i32, y: i32, layer: u8) -> (i32, u8) {
        let _ = layer;
        self.vertical_dist(x, y, false)
    }

    /// One FindFloor block examination: (height, angle)
    /// of the block at sensor (x, y), or None when the
    /// block has no top-solid collision shape. Height
    /// sign follows ROM $149CE: negated when flip Y XOR
    /// `up` (the $1000 mask for the ceiling).
    fn floor_block(&self, x: i32, y: i32, up: bool) -> Option<(i32, u8)> {
        self.floor_block_bit(x, y, up, false)
    }
    fn floor_block_bit(&self, x: i32, y: i32, up: bool, sides: bool) -> Option<(i32, u8)> {
        let entry = self.entry_at(x, y);
        if sides {
            if !chunk_entry_solid_sides(entry) { return None; }
        } else if !chunk_entry_solid_top(entry) {
            return None;
        }
        let block = self.blocks.get(chunk_entry_block(entry) as usize)?;
        let ci = block.collision_index;
        if ci == 0 || self.collision.heights.get(ci as usize).is_none() {
            return None;
        }
        let heights = &self.collision.heights[ci as usize];
        let lx = if chunk_entry_flip_x(entry) {
            15 - (x & 15)
        } else {
            x & 15
        } as usize;
        let mut h = (heights[lx] as i32).clamp(-16, 16);
        if chunk_entry_flip_y(entry) != up {
            h = -h;
        }
        Some((h, self.entry_angle(entry)))
    }

    /// ROM FindFloor ($149CE) ground floor/ceiling
    /// sensor: only the sensor's own block plus one
    /// adjacent block are examined (empty/full height
    /// defers). `y` is the ROM sensor coordinate (low
    /// nibble mirrored for the ceiling). Distance 0 =
    /// on the surface, negative = embedded; angle 0 =
    /// sentinel (quadrant centre).
    /// Dev probe: raw FindFloor block height/angle.
    pub fn floor_block_debug(&self, x: i32, y: i32, up: bool) -> Option<(i32, u8)> {
        self.floor_block(x, y, up)
    }

    pub fn floor_sensor(&self, x: i32, y: i32, up: bool) -> (i32, u8) {
        self.floor_sensor_bit(x, y, up, false)
    }
    /// ROM ceiling pair $14F08: FindFloor with d5=14
    /// (LRB-solid bit14), unlike the floor pair $14D70
    /// d5=13 (top-solid). `y` low nibble mirrored.
    pub fn ceil_sensor(&self, x: i32, y: i32) -> (i32, u8) {
        self.floor_sensor_bit(x, y, true, true)
    }
    fn floor_sensor_bit(&self, x: i32, y: i32, up: bool, sides: bool) -> (i32, u8) {
        let step = if up { -16 } else { 16 };
        let ly = y & 15;
        let adjacent = |ay: i32, fallback_ang: u8| -> (i32, u8) {
            match self.floor_block_bit(x, ay, up, sides) {
                Some((h, ang)) if h == -16 => {
                    // Full adjacent block: surface is at
                    // the shared edge. Capture GHZ demo
                    // pf1687 ceiling sensors at (5542,563):
                    // right sensor block empty, adjacent
                    // h=-16 angle $94, distance 0 (angle
                    // $94, no snap); the generic formula
                    // gave 16, so the left sensor (10,
                    // angle $8C) won and snapped y-10.
                    (-16, ang)
                }
                Some((h, ang)) if h != 0 => {
                    if h > 0 {
                        (15 - (ly + h), ang)
                    } else if ly + h >= 0 {
                        (15 - ly, ang)
                    } else {
                        (-ly - h - 1, ang)
                    }
                }
                Some((_, ang)) => (15 - ly, ang),
                None => (15 - ly, fallback_ang),
            }
        };
        match self.floor_block_bit(x, y, up, sides) {
            Some((h, ang)) if h != 0 => {
                if h > 0 {
                    if h == 16 {
                        let (d, a) = adjacent(y - step, ang);
                        (d - 16, a)
                    } else {
                        (15 - (ly + h), ang)
                    }
                } else if ly + h >= 0 {
                    let (d, a) = adjacent(y + step, ang);
                    (d + 16, a)
                } else {
                    let (d, a) = adjacent(y - step, ang);
                    (d - 16, a)
                }
            }
            Some((_, ang)) => {
                let (d, a) = adjacent(y + step, ang);
                (d + 16, a)
            }
            None => {
                let (d, a) = adjacent(y + step, 0);
                (d + 16, a)
            }
        }
    }

    /// Horizontal push sensor. Scans the heightmap-derived occupancy at
    /// this row for LRB-solid pixels (the original uses a pre-rotated
    /// collision array for this; deriving it from the heightmap gives the
    /// same occupancy). Distance 0 = point is on the wall face pixel,
    /// negative = embedded that many pixels, 0x7FFF = none within 64 px.
    fn wall_dist(&self, x: i32, y: i32, dir: i32) -> i32 {
        let solid = |px: i32| -> bool {
            let entry = self.entry_at(px, y);
            if !chunk_entry_solid_sides(entry) {
                return false;
            }
            match self.column_height(entry, px) {
                Some(h) => {
                    let ly = y & 15;
                    if h > 0 { ly >= 16 - h } else { ly < -h }
                }
                None => false,
            }
        };
        if solid(x) {
            // Embedded: measure back to the face we entered from.
            let mut d = 0;
            while d < 32 && solid(x - dir * (d + 1)) {
                d += 1;
            }
            return -d;
        }
        let mut d = 1;
        while d <= 64 {
            if solid(x + dir * d) {
                return d;
            }
            d += 1;
        }
        NO_SURFACE
    }

    /// Surface angle of the block at (x, y) (wall sensors).
    pub fn wall_angle(&self, x: i32, y: i32) -> u8 {
        self.entry_angle(self.entry_at(x, y))
    }

    /// Rotated collision width of a shape at row `r`
    /// (ROM CollArray2 at $63A00, derived here from the
    /// heightmap): signed count of solid pixels in the
    /// row, positive when anchored to the right edge,
    /// negative when anchored to the left. Verified
    /// against the ROM table for all 256 shapes (only
    /// shape $55, angle $FF, differs in magnitude).
    fn shape_width(&self, ci: u8, r: usize) -> i32 {
        let heights = match self.collision.heights.get(ci as usize) {
            Some(h) => h,
            None => return 0,
        };
        let mut count = 0;
        let mut leftmost: i32 = 16;
        let mut rightmost: i32 = -1;
        for c in 0..16 {
            let h = (heights[c] as i32).clamp(-16, 16);
            let solid = (h > 0 && (r as i32) >= 16 - h) || (h < 0 && (r as i32) < -h);
            if solid {
                count += 1;
                if (c as i32) < leftmost { leftmost = c as i32; }
                if (c as i32) > rightmost { rightmost = c as i32; }
            }
        }
        if count == 0 {
            0
        } else if rightmost == 15 {
            count
        } else if leftmost == 0 {
            -count
        } else {
            count
        }
    }

    /// One FindWall block examination: (width, angle) of
    /// the block at sensor (x, y), or None when the block
    /// has no top-solid collision shape. Width sign/row
    /// follow ROM $14B0C: row mirrored by flip Y, width
    /// negated when flip X XOR `left` (the $800 mask).
    fn wall_block_bit(&self, x: i32, y: i32, left: bool, sides: bool) -> Option<(i32, u8)> {
        let entry = self.entry_at(x, y);
        if sides {
            if !chunk_entry_solid_sides(entry) { return None; }
        } else if !chunk_entry_solid_top(entry) {
            return None;
        }
        let block = self.blocks.get(chunk_entry_block(entry) as usize)?;
        let ci = block.collision_index;
        if ci == 0 || self.collision.heights.get(ci as usize).is_none() {
            return None;
        }
        let row = if chunk_entry_flip_y(entry) {
            (15 - (y & 15)) as usize
        } else {
            (y & 15) as usize
        };
        let mut wdt = self.shape_width(ci, row);
        if chunk_entry_flip_x(entry) != left {
            wdt = -wdt;
        }
        Some((wdt, self.entry_angle(entry)))
    }

    /// ROM FindWall ($14B0C) ground wall sensor: only the
    /// sensor's own block plus one adjacent block are
    /// examined (empty/full width defers), unlike the
    /// push-sensor occupancy scan. `x` is the ROM sensor
    /// coordinate (low nibble mirrored for the left
    /// wall). Distance 0 = on the surface, negative =
    /// embedded. Angle 0 = sentinel (quadrant centre).
    pub fn wall_sensor(&self, x: i32, y: i32, left: bool) -> (i32, u8) { self.wall_sensor_bit(x,y,left,false) }
    /// ROM air wall wrappers $15042/$14EB4: FindWall with
    /// d5=14 (LRB-solid bit14), sensor x-+10 (left mirrored).
    pub fn wall_sensor_sides(&self, x: i32, y: i32, left: bool) -> (i32, u8) { self.wall_sensor_bit(x,y,left,true) }
    fn wall_sensor_bit(&self, x: i32, y: i32, left: bool, sides: bool) -> (i32, u8) {
        let step = if left { -16 } else { 16 };
        let lx = x & 15;
        // Adjacent-block examination (FindWall2 $14BB4).
        let adjacent = |ax: i32, fallback_ang: u8| -> (i32, u8) {
            match self.wall_block_bit(ax, y, left, sides) {
                Some((wdt, ang)) if wdt != 0 => {
                    if wdt > 0 {
                        (15 - (lx + wdt), ang)
                    } else if lx + wdt >= 0 {
                        (15 - lx, ang)
                    } else {
                        (-lx - wdt - 1, ang)
                    }
                }
                Some((_, ang)) => (15 - lx, ang),
                None => (15 - lx, fallback_ang),
            }
        };
        match self.wall_block_bit(x, y, left, sides) {
            Some((wdt, ang)) if wdt != 0 => {
                if wdt > 0 {
                    if wdt == 16 {
                        let (d, a) = adjacent(x - step, ang);
                        (d - 16, a)
                    } else {
                        (15 - (lx + wdt), ang)
                    }
                } else if lx + wdt >= 0 {
                    let (d, a) = adjacent(x + step, ang);
                    (d + 16, a)
                } else {
                    let (d, a) = adjacent(x - step, ang);
                    (d - 16, a)
                }
            }
            Some((_, ang)) => {
                let (d, a) = adjacent(x + step, ang);
                (d + 16, a)
            }
            None => {
                let (d, a) = adjacent(x + step, 0);
                (d + 16, a)
            }
        }
    }

    pub fn wall_dist_left(&self, x: i32, y: i32, layer: u8) -> i32 {
        let _ = layer;
        self.wall_dist(x, y, -1)
    }

    pub fn wall_dist_right(&self, x: i32, y: i32, layer: u8) -> i32 {
        let _ = layer;
        self.wall_dist(x, y, 1)
    }
}

// ------------------------------------------------------- synthetic level

/// A synthetic demo level (flat ground, slope, loop-ish curve, platforms,
/// wall, pit, ceiling) built from constructed blocks/chunks/collision —
/// for harness gameplay and tests without ROM data.
///
/// Geometry (pixels, level is 512x256, two chunks side by side):
/// * flat ground top at y=208, except a pit at x=384..416
/// * 45-degree slope up x=128..160 to a plateau at y=176, slope back down
///   x=192..224
/// * one-way (top-solid) platform at y=128, x=64..128
/// * ceiling slab underside at y=80, x=64..128
/// * quarter-pipe curve x=256..304 rising to a platform at y=144
/// * all-solid wall x=448..464, y=160..208
pub fn synthetic_demo_level() -> Level {
    // Collision shapes.
    let mut heights: Vec<[i8; 16]> = Vec::new();
    let mut angles: Vec<u8> = Vec::new();
    // 0: empty
    heights.push([0; 16]); angles.push(0);
    // 1: full block, flat
    heights.push([16; 16]); angles.push(0x00);
    // 2: 45-degree slope rising to the right (surface 15..0), angle -45deg
    let mut h = [0i8; 16];
    for i in 0..16 { h[i] = (i + 1) as i8; }
    heights.push(h); angles.push(0xE0);
    // 3: 45-degree slope falling to the right, angle +45deg
    let mut h = [0i8; 16];
    for i in 0..16 { h[i] = (16 - i) as i8; }
    heights.push(h); angles.push(0x20);
    // 4: gentle slope, one pixel per two columns, angle about -27deg
    let mut h = [0i8; 16];
    for i in 0..16 { h[i] = (i / 2 + 1) as i8; }
    heights.push(h); angles.push(0xEC);
    // 5: ceiling slab (solid from the top), angle 180deg
    heights.push([-16; 16]); angles.push(0x80);
    // 6: quarter-pipe curve, steepening to the right
    heights.push([2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 16]);
    angles.push(0xD8);
    let collision = Collision { heights, angles };

    // Blocks: invented tile words, distinct per block so rendering code
    // can tell them apart. Block 0 is the empty block.
    let mk = |base: u16, ci: u8| -> Block {
        Block { tiles: [base, base + 1, base + 2, base + 3], collision_index: ci }
    };
    let blocks = vec![
        Block { tiles: [0; 4], collision_index: NO_COLLISION }, // 0 empty
        mk(0x0010, 1),            // 1 ground / full
        mk(0x0020, 2),            // 2 slope up
        mk(0x0030, 3),            // 3 slope down
        mk(0x0040, 4),            // 4 gentle slope
        mk(0x0050, 5),            // 5 ceiling
        mk(0x0060, 6),            // 6 curve
        mk(0x0070, 1),            // 7 platform (full shape, top-solid entry)
        mk(0x0080, 1),            // 8 wall
    ];

    let all = |b: u16| make_chunk_entry(b, true, true, false, false);
    let top = |b: u16| make_chunk_entry(b, true, false, false, false);

    // Chunk 0 covers block columns 0..16, chunk 1 covers 16..32.
    // place() takes global block coordinates.
    let mut chunks = vec![Chunk { entries: [0; 256] }, Chunk { entries: [0; 256] }];
    let place = |chunks: &mut Vec<Chunk>, bx: usize, by: usize, entry: u16| {
        let c = bx / 16;
        chunks[c].entries[by * 16 + (bx % 16)] = entry;
    };

    // Ground: rows 13..16, pit at block columns 24..26.
    for bx in 0..32 {
        if bx == 24 || bx == 25 {
            continue;
        }
        for by in 13..16 {
            place(&mut chunks, bx, by, all(1));
        }
    }
    // Slope up (bx 8 row 12, bx 9 row 11), plateau bx 10..12 top row 11,
    // slope down (bx 12 row 11, bx 13 row 12). Fill under plateau/slopes.
    place(&mut chunks, 8, 12, all(2));
    place(&mut chunks, 9, 11, all(2));
    for bx in 10..12 {
        place(&mut chunks, bx, 11, all(1));
    }
    place(&mut chunks, 12, 11, all(3));
    place(&mut chunks, 13, 12, all(3));
    for bx in 9..13 {
        place(&mut chunks, bx, 12, all(1));
    }
    // One-way platform row 8 (y=128), bx 4..8; ceiling row 4 (y=64..80).
    for bx in 4..8 {
        place(&mut chunks, bx, 8, top(7));
        place(&mut chunks, bx, 4, all(5));
    }
    // Quarter-pipe: curve bx 16 row 12, slope bx 17 row 11, wall of the
    // pipe bx 18 rows 9..12, platform bx 19..21 row 9 (top-solid).
    place(&mut chunks, 16, 12, all(6));
    place(&mut chunks, 17, 11, all(2));
    for by in 9..13 {
        place(&mut chunks, 18, by, all(8));
    }
    for bx in 19..22 {
        place(&mut chunks, bx, 9, top(7));
    }
    for bx in 17..19 {
        place(&mut chunks, bx, 12, all(1));
    }
    // Wall bx 28 (x=448..464), rows 10..13.
    for by in 10..13 {
        place(&mut chunks, 28, by, all(8));
    }

    let layout = Layout {
        width: 2,
        height: 1,
        fg: vec![1, 2],
        bg_width: 2,
        bg_height: 1,
        bg: vec![0, 0],
    };
    Level::new(blocks, chunks, collision, layout)
}

// ---------------------------------------------------------------- camera

/// Scroll camera for a 320x224 screen.
///
/// ROM $65B2/$6616 (v138/v141 decode): horizontal deadzone
/// screen_x 144..159 (no move, no bound clamp). Right
/// (screen_x>=160): step min(screen_x-160,16), right bound
/// $F72A only. Left (screen_x<144): target player_x-144
/// UNCAPPED, left bound $F728 only.
/// Vertical: lookshift $F73E default 96 (target player_y-96+
/// look_offset, look_offset=96-lookshift, up -104 / down +88 at
/// 2 px/frame no delay, ROM $12F78). Rolling: player_y-5.
/// Airborne: d0=screen_y+32-lookshift, deadband d0 in [0,64),
/// outside move clamp(d0,-16,16) (asymmetric). Grounded cap:
/// 2 if lookshift!=96, 16 if |gsp|>=$800, else 6; snap within.
/// $F75C zero-scroll (v139): bottom-bound easing sets it;
/// zero V step consumes it and still bound-clamps, else
/// zero V step skips V clamp (ROM $6642/$6650).
/// V-bound $800 wrap (v140, ROM $66AE-$6724): only the
/// sign-directed bound is checked (down/zero: bottom
/// $F72E, up: top $F72C). Down past bottom with new_y>=$800
/// wraps: sonic_y&=$7FF, cam=new_y-$800 (bg_y&=$3FF in ROM;
/// guest bg derives from cam_y). Up past top with
/// new_y<=-$100 wraps: sonic_y/cam&=$7FF. Otherwise clamp.
/// Returns player_y shift to apply (0 unless wrap).
pub struct Camera {
    pub x: i32,
    pub y: i32,
    pub look_offset: i32,
    pub zero_scroll: bool,
}

impl Camera {
    pub fn new(x: i32, y: i32) -> Camera {
        Camera { x, y, look_offset: 0, zero_scroll: false }
    }

    pub fn update(
        &mut self,
        player_x: i32,
        player_y: i32,
        player_gsp: i32,
        airborne: bool,
        rolling: bool,
        bound_left: i32,
        bound_right: i32,
        bound_top: i32,
        bound_bottom: i32,
    ) -> i32 {
        // ROM: no speed lookahead; gsp only tiers V cap.
        // Horizontal ROM $65B2 (v141): deadzone 144..159
        // returns with no bound clamp; right step capped
        // 16 with right bound only; left target uncapped
        // with left bound only.
        let screen_x = player_x - self.x;
        if screen_x < 144 {
            self.x = (player_x - 144).max(bound_left);
        } else if screen_x >= 160 {
            let dx = (screen_x - 160).min(16);
            self.x = (self.x + dx).min(bound_right);
        }

        // Vertical follow (ROM $6616).
        let py = if rolling { player_y - 5 } else { player_y };
        let target_y = py - 96 + self.look_offset;
        let dy = target_y - self.y;
        let step = if airborne {
            let d0 = dy + 32;
            if (0..64).contains(&d0) {
                0
            } else {
                d0.clamp(-16, 16)
            }
        } else {
            let cap = if self.look_offset != 0 {
                2
            } else if player_gsp.abs() >= 0x800 {
                16
            } else {
                6
            };
            dy.clamp(-cap, cap)
        };
        // Clamp to boundaries (camera-space limits). ROM
        // $66AE-$6724 (v140): sign-directed V bound only;
        // zero V step checks bottom only if $F75C was set
        // (consumed), else no V bound check. $800 wrap
        // shifts sonic_y by (py&$7FF)-py.
        let new_y = self.y + step;
        let mut shift = 0;
        if step > 0 || (step == 0 && self.zero_scroll) {
            if new_y >= bound_bottom {
                if new_y >= 0x800 {
                    self.y = new_y - 0x800;
                    shift = (player_y & 0x7FF) - player_y;
                } else {
                    self.y = bound_bottom;
                }
            } else {
                self.y = new_y;
            }
        } else if step < 0 {
            if new_y <= bound_top {
                if new_y <= -0x100 {
                    self.y = new_y & 0x7FF;
                    shift = (player_y & 0x7FF) - player_y;
                } else {
                    self.y = bound_top;
                }
            } else {
                self.y = new_y;
            }
        }
        if step == 0 {
            self.zero_scroll = false;
        }
        shift
    }
}

/// ROM DynScrResize bottom easing $6D7C (v139): only
/// bottom eases; growing +2 (+8 airborne if cam_y+8 >=
/// current, overshoot allowed), shrinking -2 with snap
/// current=cam_y&~1 first if cam_y > target. Returns
/// (new_current, $F75C set).
pub fn ease_bottom(current: i32, target: i32, cam_y: i32, airborne: bool) -> (i32, bool) {
    if target == current {
        (current, false)
    } else if target < current {
        let cur = if cam_y > target { cam_y & !1 } else { current };
        (cur - 2, true)
    } else {
        let step = if airborne && cam_y + 8 >= current { 8 } else { 2 };
        (current + step, true)
    }
}

// ------------------------------------------------------------ deformation

/// Per-scanline horizontal scroll table: 224 (fg, bg) pairs.
///
/// fg is always cam_x. bg is the ROM deformation routine's
/// $F708 accumulator / hscroll table ($CC00), decoded v156:
/// dispatch $62DE by internal zone (GHZ0 LZ1 MZ2 SLZ3 SYZ4
/// SBZ5; SBZ3 runs LZ, FZ runs SBZ). GHZ $62EC is banded
/// (below); LZ $6396, MZ $63D6, SYZ $6506 and SBZ $6544
/// write one uniform bg value to all 224 lines, with the
/// accumulator advancing by that fraction of the camera
/// delta ($6768: MZ dx*3/4, SYZ dx/4, LZ dx/2, SBZ dx/4;
/// capture attract-dense MZ 1798f bg=floor(3*cam_x/4) and
/// SYZ 1797f bg=floor(cam_x/4), hscroll single-valued).
/// SLZ $642E writes 16-line bands from the $A800 table
/// generated at $64A8 (gradient, then cam_x/8, /4, /2
/// bands), starting at a word indexed by bg_y (below).
/// The accumulator is seeded with the load camera x
/// (FZ capture bg_x=cam_x=8352, SBZ3 bg_x=cam_x=2784 at
/// load); BgScroll models the seed + fractional carry,
/// deformation_table_bg takes its values. The stateless
/// deformation_table wrapper keeps the cam fractions.
///
/// Styles: 0 none (bg = cam_x/2), 1 Green Hill, 2 Marble,
/// 3 Spring Yard, 4 Labyrinth, 5 Star Light, 6 Scrap
/// Brain/Final. Unknown styles act as 0.
pub fn deformation_table(style: u8, cam_x: i32, cam_y: i32, frame: u64, out: &mut [(i32, i32); 224]) {
    deformation_table_bg(
        style,
        cam_x,
        cam_y,
        bg_anchor_x(style, cam_x),
        bg_scroll_y(style, cam_y),
        frame,
        out,
    )
}

/// deformation_table with the ROM $F708/$F70C accumulator
/// values (BgScroll) supplied: uniform styles write bg_x
/// to every line and SLZ band indexing uses bg_y, instead
/// of the stateless cam fractions (which miss the load
/// seed and fractional carry; see BgScroll).
pub fn deformation_table_bg(
    style: u8,
    cam_x: i32,
    cam_y: i32,
    bg_x: i32,
    bg_y: i32,
    frame: u64,
    out: &mut [(i32, i32); 224],
) {
    let _ = frame;
    // GHZ (style 1) ROM $62EC, capture-exact on all
    // 224 lines x 1149 dense frames (attract GHZ +
    // demo-dense; guest fixed bands/water step was
    // wrong on 83080+6780 lines): bg1 = 3/8 cam_x for
    // 112-d4 lines, bg2 = 1/2 cam_x for 40 lines, then
    // a 16.16 accumulator from bg2 stepping
    // (((cam_x-512-bg2)<<8) divs 104)<<8 per line,
    // where d4 = bg_scroll_y = 38-((cam_y&$7FF)>>5)
    // ($6308). First water entry equals bg2.
    if style == 1 {
        let d4 = bg_scroll_y(style, cam_y);
        let bg1 = cam_x * 3 / 8;
        let bg2 = cam_x / 2;
        let d2 = cam_x - 512 - bg2;
        let step = (((d2 << 8) / 104) << 8) as i32;
        let mut acc = bg2 << 16;
        for line in 0..224 {
            let bg = if (line as i32) < 112 - d4 {
                bg1
            } else if (line as i32) < 152 - d4 {
                bg2
            } else {
                let v = acc >> 16;
                acc += step;
                v
            };
            out[line] = (cam_x, bg);
        }
        return;
    }
    if style == 5 {
        // SLZ $64A8 table generation (hscroll words, bg =
        // -word): 28 gradient entries from -cam_x stepping
        // ((7*cam_x/8)<<4 divs 28)<<12 in 16.16, then
        // 5x -cam_x/8, 5x -cam_x/4, 30x -cam_x/2 (asr).
        // Capture SLZ cam341: table and bands exact.
        let d2 = -cam_x;
        let step = ((((d2 >> 3) - d2) << 4) / 28) << 12;
        let mut table = [0i32; 68];
        let mut acc = d2 << 16;
        for i in 0..28 {
            table[i] = -(acc >> 16);
            acc += step;
        }
        for i in 28..33 {
            table[i] = -(d2 >> 3);
        }
        for i in 33..38 {
            table[i] = -(d2 >> 2);
        }
        for i in 38..68 {
            table[i] = -(d2 >> 1);
        }
        // $6448: start word ((bg_y-192)&$3F0)>>4, first
        // band 16-(bg_y&15) lines, then 16-line bands.
        let mut idx = (((bg_y - 192) & 0x3F0) >> 4) as usize;
        let mut line = 0usize;
        let mut run = 16 - (bg_y & 15) as usize;
        while line < 224 {
            let bg = table[idx.min(67)];
            let mut n = 0;
            while n < run && line < 224 {
                out[line] = (cam_x, bg);
                line += 1;
                n += 1;
            }
            idx += 1;
            run = 16;
        }
        return;
    }
    for line in 0..224 {
        out[line] = (cam_x, bg_x);
    }
}

/// BG plane scroll anchor x ($F708): the value the BG
/// tilemap window is drawn around. GHZ bg1 3/8, MZ 3/4,
/// SYZ 1/4, LZ 1/2, SLZ 1/2, SBZ/FZ 1/4 of cam_x (ROM
/// $6768 accumulator fractions; see deformation_table
/// for the SBZ load-seed residual).
/// GHZ deformation with ROM $F708/$F710 accumulator
/// values (ending load cam_x is east, so bg1/bg2 are
/// history-dependent: capture emerald final cam0
/// bg1=800 bg2=640; non-emerald cam2 bg1=2200
/// bg2=1761). Bands/water step as $62EC.
pub fn deformation_table_ghz_accum(
    cam_x: i32,
    cam_y: i32,
    bg1: i32,
    bg2: i32,
    out: &mut [(i32, i32); 224],
) {
    let d4 = bg_scroll_y(1, cam_y);
    let d2 = cam_x - 512 - bg2;
    let step = (((d2 << 8) / 104) << 8) as i32;
    let mut acc = bg2 << 16;
    for line in 0..224 {
        let bg = if (line as i32) < 112 - d4 {
            bg1
        } else if (line as i32) < 152 - d4 {
            bg2
        } else {
            let v = acc >> 16;
            acc += step;
            v
        };
        out[line] = (cam_x, bg);
    }
}

pub fn bg_anchor_x(style: u8, cam_x: i32) -> i32 {
    match style {
        1 => cam_x * 3 / 8,
        2 => cam_x * 3 / 4,
        3 => cam_x / 4,
        5 => cam_x / 2,
        6 => cam_x / 4,
        _ => cam_x / 2,
    }
}

/// BG plane scroll y ($F70C), ROM init dispatch $6216 +
/// deformation routines: GHZ $6314 38-((cam_y&$7FF)>>5)
/// (capture 14 at cam_y768, 29 at 314, 7 at 1022);
/// MZ $63EA 512 + max(0, cam_y-456)*3/4 (capture exact
/// MZ demo); SYZ $623E cam_y*3/16 init (then BgScroll
/// accumulator; stateless err -1 on 755/1797 capture
/// frames); LZ $6228 cam_y/2; SLZ $6232
/// cam_y/2+192; SBZ/FZ $6252 cam_y/8 (FZ capture
/// 1296/8=162).
pub fn bg_scroll_y(style: u8, cam_y: i32) -> i32 {
    match style {
        1 => 38 - ((cam_y & 0x7FF) >> 5),
        2 => {
            if cam_y < 456 {
                512
            } else {
                512 + ((cam_y - 456) * 3 >> 2)
            }
        }
        3 => cam_y * 3 / 16,
        5 => cam_y / 2 + 192,
        6 => cam_y / 8,
        _ => cam_y / 2,
    }
}


/// ROM BG scroll accumulator ($F708/$F70C 16.16 longs,
/// $6768): seeded at level load ($61EC: bg_x = load
/// cam_x; bg_y = bg_scroll_y init dispatch $6216), then
/// each frame advances by a fraction of the camera delta
/// ($F73A/$F73C are dx/dy << 8): MZ dx*3/4 ($63D6, bg_y
/// set directly $63EA), SYZ dx/4 + dy*3/16 ($6506),
/// LZ dx/2 + dy/2 ($6396; SBZ3 runs LZ), SLZ dx/2 +
/// dy/2 ($642E via $67D2), SBZ/FZ dx/4 + dy/8 ($6544).
/// GHZ writes bg scroll directly ($62EC), no accumulator.
/// Capture proof: SYZ attract-dense 1797f, F70C long =
/// (161<<16) + 3*(cam_y-861)<<12 exact every frame
/// (stateless 3*cam_y/16 is -1 on 755 frames); FZ load
/// cam 8352,1296 -> bg 8352,162 and SBZ3 load cam
/// 2784,0 -> bg 2784,0 (stateless would give 2088/1392).
pub struct BgScroll {
    pub style: u8,
    pub x16: i32,
    pub y16: i32,
    prev_x: i32,
    prev_y: i32,
}

impl BgScroll {
    pub fn new(style: u8, cam_x: i32, cam_y: i32) -> BgScroll {
        BgScroll {
            style,
            x16: cam_x << 16,
            y16: bg_scroll_y(style, cam_y) << 16,
            prev_x: cam_x,
            prev_y: cam_y,
        }
    }

    /// Level-load seed (ROM $61EC, v170 lane C): word
    /// writes replace the high words only; the fraction
    /// words are never written at seed, so prior RAM
    /// fractions are retained across loads.
    pub fn seed(&mut self, style: u8, cam_x: i32, cam_y: i32) {
        self.style = style;
        self.x16 = (cam_x << 16) | (self.x16 & 0xFFFF);
        self.y16 = (bg_scroll_y(style, cam_y) << 16) | (self.y16 & 0xFFFF);
        self.prev_x = cam_x;
        self.prev_y = cam_y;
    }

    pub fn update(&mut self, cam_x: i32, cam_y: i32) {
        let dx = cam_x - self.prev_x;
        let mut dy = cam_y - self.prev_y;
        self.prev_x = cam_x;
        self.prev_y = cam_y;
        // Camera V-wrap (ROM $66CC/$6700, v169 lane C):
        // cam_y wraps by $800 in either direction and
        // the bg_y high word is masked &$3FF (fraction
        // preserved). Without this the accumulator sees
        // dy ~ -+2048 and bg_y jumps ~512-1024px.
        let wrapped = if dy < -1024 {
            dy += 2048;
            true
        } else if dy > 1024 {
            dy -= 2048;
            true
        } else {
            false
        };
        // ROM masks bg_y high word &$3FF BEFORE adding the
        // fraction-of-dy ($6724, v170 lane C): a carry
        // across the $400 boundary on a wrap frame is
        // kept, not masked away.
        if wrapped {
            self.y16 =
                (((self.y16 >> 16) & 0x3FF) << 16) | (self.y16 & 0xFFFF);
        }
        self.x16 += match self.style {
            2 => 3 * dx << 14,
            3 | 6 => dx << 14,
            4 | 5 => dx << 15,
            _ => 0,
        };
        self.y16 += match self.style {
            3 => 3 * dy << 12,
            4 | 5 => dy << 15,
            6 => dy << 13,
            _ => 0,
        };
    }

    /// Checkpoint respawn (ROM $1704C, v170 lane C):
    /// high words restore from the lamppost-time snapshot
    /// ($FE40-$FE4E), fractions are the pre-death ones,
    /// seed is skipped ($FE30 != 0), and the y dispatch
    /// still overwrites bg_y from respawn cam_y except
    /// MZ (rts, snapshot kept) and GHZ (direct).
    pub fn restore_checkpoint(
        &mut self,
        style: u8,
        cam_x: i32,
        cam_y: i32,
        snap_x: i32,
        snap_y: i32,
    ) {
        self.style = style;
        self.x16 = (snap_x << 16) | (self.x16 & 0xFFFF);
        let y_high = if style == 1 || style == 2 {
            snap_y
        } else {
            bg_scroll_y(style, cam_y)
        };
        self.y16 = (y_high << 16) | (self.y16 & 0xFFFF);
        self.prev_x = cam_x;
        self.prev_y = cam_y;
    }

    pub fn x(&self) -> i32 {
        self.x16 >> 16
    }

    pub fn y(&self) -> i32 {
        self.y16 >> 16
    }
}

// ---------------------------------------------------------- palette cycle

/// Palette cycling: rotate a range of palette entries every N frames
/// (waterfalls, conveyor lights, etc. in the original cycle a few entries
/// of one palette line on a frame timer).
pub struct PaletteCycle {
    start: usize,
    len: usize,
    period_frames: u16,
    last_step: Option<u64>,
}

impl PaletteCycle {
    pub fn new(start: usize, len: usize, period_frames: u16) -> PaletteCycle {
        PaletteCycle { start, len, period_frames, last_step: None }
    }

    /// Call once per frame with the frame counter. Rotates the range left
    /// by one entry each time frame/period advances. The first call only
    /// establishes the baseline, so starting mid-count does not jump.
    pub fn update(&mut self, palette: &mut [u16; 64], frame: u64) {
        if self.period_frames == 0 || self.len < 2 || self.start >= 64 {
            return;
        }
        let len = if self.start + self.len > 64 { 64 - self.start } else { self.len };
        if len < 2 {
            return;
        }
        let step = frame / self.period_frames as u64;
        let last = match self.last_step {
            None => {
                self.last_step = Some(step);
                return;
            }
            Some(l) => l,
        };
        if step <= last {
            return;
        }
        self.last_step = Some(step);
        let rotations = ((step - last) % len as u64) as usize;
        for _ in 0..rotations {
            let first = palette[self.start];
            for i in 0..len - 1 {
                palette[self.start + i] = palette[self.start + i + 1];
            }
            palette[self.start + len - 1] = first;
        }
    }
}

// ------------------------------------------------------------------- HUD

/// Score as 6 digits, capped at 999999.
pub fn format_score(score: u32) -> [u8; 6] {
    let mut v = if score > 999_999 { 999_999 } else { score };
    let mut digits = [0u8; 6];
    for i in (0..6).rev() {
        digits[i] = (v % 10) as u8;
        v /= 10;
    }
    digits
}

/// Time as (minutes digit, [seconds tens, seconds ones]) at 60 fps,
/// capped at 9:59.
pub fn format_time(frames: u64) -> (u8, [u8; 2]) {
    let total_seconds = frames / 60;
    let capped = if total_seconds > 599 { 599 } else { total_seconds };
    let minutes = (capped / 60) as u8;
    let seconds = capped % 60;
    (minutes, [(seconds / 10) as u8, (seconds % 10) as u8])
}

/// Ring count as 3 digits, capped at 999.
pub fn format_rings(rings: u16) -> [u8; 3] {
    let mut v = if rings > 999 { 999 } else { rings };
    let mut digits = [0u8; 3];
    for i in (0..3).rev() {
        digits[i] = (v % 10) as u8;
        v /= 10;
    }
    digits
}

// ----------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_blocks_round_trip_and_truncated() {
        let data: [u8; 16] = [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x80, 0x10, 0x08, 0x11, 0x10, 0x12, 0x18, 0x13,
        ];
        let blocks = parse_blocks(&data).unwrap();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[1].tiles, [0x8010, 0x0811, 0x1012, 0x1813]);
        assert_eq!(blocks[1].collision_index, NO_COLLISION);
        assert!(parse_blocks(&data[..7]).is_err());
        assert!(parse_blocks(&[]).unwrap().is_empty());
    }

    #[test]
    fn parse_chunks_round_trip_and_truncated() {
        let mut data = vec![0u8; 512];
        data[0] = 0x60;
        data[1] = 0x05;
        data[510] = 0x28;
        data[511] = 0x02;
        let chunks = parse_chunks(&data).unwrap();
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].entries[0], 0x6005);
        assert_eq!(chunks[0].entries[255], 0x2802);
        assert!(parse_chunks(&data[..511]).is_err());
    }

    #[test]
    fn chunk_entry_bits() {
        let e = make_chunk_entry(0x123, true, true, true, true);
        assert_eq!(chunk_entry_block(e), 0x123);
        assert!(chunk_entry_solid_top(e));
        assert!(chunk_entry_solid_sides(e));
        assert!(chunk_entry_flip_x(e));
        assert!(chunk_entry_flip_y(e));
        assert!(!chunk_entry_priority(e));
        assert!(chunk_entry_priority(e | 0x8000));
        let top_only = make_chunk_entry(5, true, false, false, false);
        assert!(chunk_entry_solid_top(top_only));
        assert!(!chunk_entry_solid_sides(top_only));
    }

    #[test]
    fn parse_collision_round_trip_and_truncated() {
        let mut heights = vec![0u8; 32];
        heights[16] = 0x10;
        heights[17] = 0xF0; // -16
        let col = parse_collision(&heights, &[0x00, 0x80, 0x40]).unwrap();
        assert_eq!(col.heights.len(), 2);
        assert_eq!(col.heights[1][0], 16);
        assert_eq!(col.heights[1][1], -16);
        assert_eq!(col.angles.len(), 3);
        assert!(parse_collision(&heights[..15], &[0]).is_err());
        assert!(parse_collision(&heights, &[0]).is_err());
    }

    #[test]
    fn parse_layout_round_trip_and_truncated() {
        // 3x2 chunks, FG then BG.
        let data: [u8; 14] = [2, 1, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        let layout = parse_layout(&data).unwrap();
        assert_eq!(layout.width, 3);
        assert_eq!(layout.height, 2);
        assert_eq!(layout.fg, vec![1, 2, 3, 4, 5, 6]);
        assert_eq!(layout.bg, vec![7, 8, 9, 10, 11, 12]);
        // FG-only accepted, BG zero-filled.
        let fg_only = parse_layout(&data[..8]).unwrap();
        assert_eq!(fg_only.bg, vec![0; 6]);
        assert!(parse_layout(&data[..7]).is_err());
        assert!(parse_layout(&data[..10]).is_err()); // partial BG
        assert!(parse_layout(&[2]).is_err());
    }

    #[test]
    fn tile_word_at_flips() {
        let mut level = synthetic_demo_level();
        // Ground block 1 tiles are 0x10,0x11,0x12,0x13.
        assert_eq!(level.tile_word_at(0, 208, false), 0x0010);
        assert_eq!(level.tile_word_at(8, 208, false), 0x0011);
        assert_eq!(level.tile_word_at(0, 216, false), 0x0012);
        // Flip the entry at block (0,13) both ways: quadrants mirror and
        // flip bits toggle.
        level.chunks[0].entries[13 * 16] =
            make_chunk_entry(1, true, true, true, true);
        assert_eq!(level.tile_word_at(0, 208, false), 0x0013 ^ 0x1800);
        assert_eq!(level.tile_word_at(8, 216, false), 0x0010 ^ 0x1800);
        // Empty / out of bounds.
        assert_eq!(level.tile_word_at(32, 32, false), 0);
        assert_eq!(level.tile_word_at(-8, 0, false), 0);
        assert_eq!(level.chunk_at(300, 10, false), 2);
        assert_eq!(level.width_px(), 512);
        assert_eq!(level.height_px(), 256);
    }

    #[test]
    fn solid_at_synthetic() {
        let level = synthetic_demo_level();
        assert!(level.solid_at(32, 212, 0)); // ground
        assert!(!level.solid_at(32, 100, 0)); // air
        assert!(level.solid_at(80, 132, 0)); // one-way platform body
        assert!(!level.solid_at(400, 212, 0)); // pit
        assert!(level.solid_at(456, 180, 0)); // wall
        // One-way: from below, ceiling/wall sensors ignore the platform.
        assert_eq!(level.ceil_dist(80, 140, 0).0, NO_SURFACE);
        assert_eq!(level.wall_dist_right(48, 136, 0), NO_SURFACE);
        // But its top is a floor.
        assert_eq!(level.floor_dist(80, 120, 0), (7, 0));
    }

    #[test]
    fn floor_dist_flat_slope_pit() {
        let level = synthetic_demo_level();
        // Distance convention: surface - y - 1 (feet rest
        // one pixel above the surface row, capture-proven).
        assert_eq!(level.floor_dist(32, 200, 0), (7, 0));
        assert_eq!(level.floor_dist(32, 208, 0), (-1, 0));
        assert_eq!(level.floor_dist(32, 210, 0), (-3, 0)); // embedded
        // Slope up at x=128..144: column 4 has height 5, surface y=203.
        let (d1, a1) = level.floor_dist(132, 190, 0);
        assert_eq!((d1, a1), (12, 0xE0));
        // Further right the surface is higher, distance smaller.
        let (d2, _) = level.floor_dist(140, 190, 0);
        assert!(d2 < d1);
        // Pit: no floor within the sensor window.
        assert_eq!(level.floor_dist(400, 200, 0).0, NO_SURFACE);
    }

    #[test]
    fn ceil_and_wall_dists() {
        let level = synthetic_demo_level();
        // Ceiling slab y=64..80 at x=64..128: underside 80.
        assert_eq!(level.ceil_dist(80, 92, 0), (12, 0x80));
        assert_eq!(level.ceil_dist(80, 80, 0).0, 0);
        // Wall x=448..464.
        assert_eq!(level.wall_dist_right(440, 180, 0), 8);
        assert_eq!(level.wall_dist_left(472, 180, 0), 9);
        assert_eq!(level.wall_dist_right(448, 180, 0), 0); // on face pixel
        assert_eq!(level.wall_dist_right(456, 180, 0), -8); // embedded
        assert_eq!(level.wall_dist_right(32, 100, 0), NO_SURFACE);
    }

    #[test]
    fn flip_x_mirrors_heightmap_and_angle() {
        let mut level = synthetic_demo_level();
        // Put a flipped slope-up block at block (2,12), x=32..48, y=192..208.
        level.chunks[0].entries[12 * 16 + 2] =
            make_chunk_entry(2, true, true, true, false);
        // Unflipped column 0 height 1 (surface 207); flipped column 0
        // reads height 16 (surface 192), angle 0xE0 negated to 0x20.
        assert_eq!(level.floor_dist(32, 190, 0), (1, 0x20));
        // Flipped column 15 reads height 1.
        assert_eq!(level.floor_dist(47, 190, 0), (16, 0x20));
        // Flip Y: slope becomes a ceiling shape, angle 0x80-0xE0 = 0xA0.
        // Placed isolated at block (2,8) so no ground block interferes.
        level.chunks[0].entries[8 * 16 + 2] =
            make_chunk_entry(2, true, true, false, true);
        let (dist, angle) = level.ceil_dist(47, 150, 0);
        assert_eq!((dist, angle), (6, 0xA0));
    }

    #[test]
    fn camera_deadzone_and_clamp() {
        let mut cam = Camera::new(0, 0);
        // Player inside deadzone (144..160), at target height: no scroll.
        cam.update(152, 96, 0, false, false, 0, 1000, 0, 1000);
        assert_eq!((cam.x, cam.y), (0, 0));
        // Small move still inside band.
        cam.update(158, 96, 0, false, false, 0, 1000, 0, 1000);
        assert_eq!(cam.x, 0);
        // Big move: follows but capped at 16 px/frame.
        cam.update(400, 96, 0, false, false, 0, 1000, 0, 1000);
        assert_eq!(cam.x, 16);
        // Repeated updates converge to player at right border 160.
        for _ in 0..40 {
            cam.update(400, 96, 0, false, false, 0, 1000, 0, 1000);
        }
        assert_eq!(cam.x, 240);
        // Clamps at boundaries.
        let mut cam2 = Camera::new(0, 0);
        for _ in 0..40 {
            cam2.update(5000, 5000, 0, false, false, 0, 300, 0, 200);
        }
        assert_eq!((cam2.x, cam2.y), (300, 200));
        let mut cam3 = Camera::new(100, 100);
        for _ in 0..40 {
            cam3.update(-500, -500, 0, false, false, 0, 300, 0, 200);
        }
        assert_eq!((cam3.x, cam3.y), (0, 0));
    }

    #[test]
    fn camera_airborne_deadband_and_look_offset() {
        let mut cam = Camera::new(0, 0);
        // Airborne, player 20 px below target: inside deadband, no move.
        cam.update(152, 116, 0, true, false, 0, 1000, 0, 1000);
        assert_eq!(cam.y, 0);
        // Grounded same position: ROM $6616 cap6 at gsp0.
        cam.update(152, 116, 0, false, false, 0, 1000, 0, 1000);
        assert_eq!(cam.y, 6);
        // Look up: lookshift!=96 cap2 (ROM $6684).
        let mut cam2 = Camera::new(0, 100);
        cam2.look_offset = -64;
        cam2.update(152, 196, 0, false, false, 0, 1000, 0, 1000);
        assert_eq!(cam2.y, 98);
    }

    #[test]
    fn camera_look_v138() {
        // ROM $6616: fast gsp ground cap16, slow cap6.
        let mut cam = Camera::new(0, 0);
        cam.update(152, 196, 0x800, false, false, 0, 1000, 0, 1000);
        assert_eq!(cam.y, 16);
        // Air asymmetric: dy=40 -> d0=72 -> +16; dy=-40 -> -8.
        let mut air = Camera::new(0, 0);
        air.update(152, 136, 0, true, false, 0, 1000, 0, 1000);
        assert_eq!(air.y, 16);
        let mut air2 = Camera::new(0, 100);
        air2.update(152, 156, 0, true, false, 0, 1000, 0, 1000);
        assert_eq!(air2.y, 92);
        // Rolling player_y-5: target 91, dy=-9, cap6.
        let mut roll = Camera::new(0, 100);
        roll.update(152, 192, 0, false, true, 0, 1000, 0, 1000);
        assert_eq!(roll.y, 94);
    }

    #[test]
    fn dynbound_f75c_v139() {
        // Zero V step, no $F75C: no V clamp (cam stays
        // beyond shrunk bottom bound).
        let mut cam = Camera::new(0, 500);
        cam.update(152, 596, 0, false, false, 0, 1000, 0, 400);
        assert_eq!(cam.y, 500);
        // $F75C set: zero step consumes it and clamps.
        cam.zero_scroll = true;
        cam.update(152, 596, 0, false, false, 0, 1000, 0, 400);
        assert_eq!(cam.y, 400);
        assert!(!cam.zero_scroll);
        // Bottom easing ROM $6D7C via helper below.
        assert_eq!(ease_bottom(400, 500, 300, false), (402, true));
        assert_eq!(ease_bottom(400, 500, 395, true), (408, true));
        assert_eq!(ease_bottom(400, 500, 300, true), (402, true));
        assert_eq!(ease_bottom(500, 400, 300, false), (498, true));
        assert_eq!(ease_bottom(500, 400, 450, false), (448, true));
        assert_eq!(ease_bottom(500, 500, 450, false), (500, false));
    }

    #[test]
    fn vbound_800_wrap_v140() {
        // Down past bottom=$800: wrap, not clamp (ROM
        // $6700/$670C). Cam 2040, player 2144 grounded
        // cap6 -> new_y 2046 <2048 no wrap yet; next
        // step crosses.
        let mut cam = Camera::new(0, 2044);
        let shift = cam.update(152, 2144, 0, false, false, 0, 1000, -256, 2048);
        assert_eq!((cam.y, shift), (0, (2144 & 0x7FF) - 2144));
        // Down past bottom<$800: clamp, no shift.
        let mut cam2 = Camera::new(0, 398);
        let shift2 = cam2.update(152, 500, 0, false, false, 0, 1000, 0, 400);
        assert_eq!((cam2.y, shift2), (400, 0));
        // Zero step + $F75C at bottom=$800 wraps too;
        // top bound unchecked on zero/down step.
        let mut cam3 = Camera::new(0, 2048);
        cam3.zero_scroll = true;
        let shift3 = cam3.update(152, 2144, 0, false, false, 0, 1000, 3000, 2048);
        assert_eq!((cam3.y, shift3), (0, (2144 & 0x7FF) - 2144));
        assert!(!cam3.zero_scroll);
        // Up past top, new_y>-256: clamp top.
        let mut cam4 = Camera::new(0, 2);
        let shift4 = cam4.update(152, 0, 0, false, false, 0, 1000, 0, 1000);
        assert_eq!((cam4.y, shift4), (0, 0));
        // Up past top=-256, new_y<=-256: mask wrap.
        let mut cam5 = Camera::new(0, -254);
        let shift5 = cam5.update(152, -160, 0, false, false, 0, 1000, -256, 2048);
        assert_eq!((cam5.y, shift5), ((-256) & 0x7FF, (-160 & 0x7FF) + 160));
        // Moving down while above top: no top snap.
        let mut cam6 = Camera::new(0, -100);
        cam6.update(152, 96, 0, false, false, 0, 1000, 0, 1000);
        assert_eq!(cam6.y, -94);
    }

    #[test]
    fn hbound_65b2_v141() {
        // Left move uncapped (ROM $65F6): screen_x=44 ->
        // target player_x-144 in one frame, not -16.
        let mut cam = Camera::new(500, 0);
        cam.update(544, 96, 0, false, false, 0, 1000, 0, 1000);
        assert_eq!(cam.x, 400);
        // Left bound only: cam beyond right bound moving
        // left stays beyond it (no right snap).
        let mut cam2 = Camera::new(1200, 0);
        cam2.update(1244, 96, 0, false, false, 0, 1000, 0, 1000);
        assert_eq!(cam2.x, 1100);
        // Deadzone 144..159: no move, no bound clamp
        // even beyond right bound.
        let mut cam3 = Camera::new(1200, 0);
        cam3.update(1352, 96, 0, false, false, 0, 1000, 0, 1000);
        assert_eq!(cam3.x, 1200);
        // screen_x=160: step0 but right bound clamps.
        let mut cam4 = Camera::new(1200, 0);
        cam4.update(1360, 96, 0, false, false, 0, 1000, 0, 1000);
        assert_eq!(cam4.x, 1000);
        // Right move capped 16, left bound unchecked:
        // cam below left bound moving right stays below.
        let mut cam5 = Camera::new(-100, 0);
        cam5.update(400, 96, 0, false, false, 0, 1000, 0, 1000);
        assert_eq!(cam5.x, -84);
        // Left target clamps at left bound.
        let mut cam6 = Camera::new(100, 0);
        cam6.update(50, 96, 0, false, false, 0, 1000, 0, 1000);
        assert_eq!(cam6.x, 0);
    }

    #[test]
    fn deformation_table_deterministic() {
        let mut a = [(0, 0); 224];
        let mut b = [(0, 0); 224];
        deformation_table(1, 640, 100, 12345, &mut a);
        deformation_table(1, 640, 100, 12345, &mut b);
        assert_eq!(a, b);
        for line in 0..224 {
            assert_eq!(a[line].0, 640); // fg = cam_x
        }
        assert_eq!(a[0].1, 240); // GHZ bg1 = 3/8 cam_x (capture RAM)
        assert!(a[100].1 > a[0].1); // nearer bands scroll faster
        let mut none = [(0, 0); 224];
        deformation_table(0, 640, 0, 0, &mut none);
        assert_eq!(none[0], (640, 320));
        assert_eq!(none[223], (640, 320));
        // All styles fill every line with fg = cam_x.
        for style in 0..=7u8 {
            let mut t = [(0, 0); 224];
            deformation_table(style, 333, 50, 999, &mut t);
            assert!(t.iter().all(|&(fg, _)| fg == 333));
        }
    }

    #[test]
    fn deformation_rom_capture_values() {
        // GHZ capture demo-dense cam603 cam_y768: bg1 226
        // lines0-97, bg2 301 lines98-138 (first water
        // entry = bg2), water 298,296,294,292 at 139-142.
        let mut t = [(0, 0); 224];
        deformation_table(1, 603, 768, 0, &mut t);
        assert_eq!(t[0].1, 226);
        assert_eq!(t[97].1, 226);
        assert_eq!(t[98].1, 301);
        assert_eq!(t[138].1, 301);
        assert_eq!(t[139].1, 298);
        assert_eq!(t[142].1, 292);
        // Band boundary moves with cam_y: cam_y314 ->
        // bg_y29, bg1 for 83 lines.
        deformation_table(1, 603, 314, 0, &mut t);
        assert_eq!(t[82].1, 226);
        assert_eq!(t[83].1, 301);
        // MZ/SYZ/LZ/SBZ uniform (attract captures).
        deformation_table(2, 753, 464, 0, &mut t);
        assert!(t.iter().all(|&(_, bg)| bg == 564));
        deformation_table(3, 1749, 339, 0, &mut t);
        assert!(t.iter().all(|&(_, bg)| bg == 437));
        deformation_table(4, 405, 108, 0, &mut t);
        assert!(t.iter().all(|&(_, bg)| bg == 202));
        deformation_table(6, 800, 1296, 0, &mut t);
        assert!(t.iter().all(|&(_, bg)| bg == 200));
        // SLZ capture cam341 cam_y620: bands 140x10,
        // 129,118,108,97,86,76,65,55 x16, 43x80, 86x6.
        deformation_table(5, 341, 620, 0, &mut t);
        assert_eq!(t[0].1, 140);
        assert_eq!(t[9].1, 140);
        assert_eq!(t[10].1, 129);
        assert_eq!(t[25].1, 129);
        assert_eq!(t[26].1, 118);
        assert_eq!(t[137].1, 55);
        assert_eq!(t[138].1, 43);
        assert_eq!(t[217].1, 43);
        assert_eq!(t[218].1, 86);
        assert_eq!(t[223].1, 86);
        // BG scroll y ($F70C) capture values.
        assert_eq!(bg_scroll_y(1, 768), 14);
        assert_eq!(bg_scroll_y(1, 314), 29);
        assert_eq!(bg_scroll_y(1, 1022), 7);
        assert_eq!(bg_scroll_y(2, 464), 518);
        assert_eq!(bg_scroll_y(2, 312), 512);
        assert_eq!(bg_scroll_y(2, 832), 794);
        assert_eq!(bg_scroll_y(3, 861), 161);
        assert_eq!(bg_scroll_y(4, 652), 326);
        assert_eq!(bg_scroll_y(5, 620), 502);
        assert_eq!(bg_scroll_y(6, 1296), 162);
        assert_eq!(bg_anchor_x(2, 753), 564);
        assert_eq!(bg_anchor_x(3, 1749), 437);
        assert_eq!(bg_anchor_x(5, 341), 170);
        // BgScroll accumulator (v168): SYZ seed cam
        // 0,861 -> bg_y 161; cam_y 139 -> 25 (stateless
        // 3*139/16 = 26, capture 25), F70C long exact.
        let mut bg = BgScroll::new(3, 0, 861);
        assert_eq!((bg.x(), bg.y()), (0, 161));
        bg.update(2680, 761);
        assert_eq!((bg.x(), bg.y()), (670, 142));
        let mut bg = BgScroll::new(3, 0, 861);
        bg.update(1813, 139);
        assert_eq!(bg.y(), 25);
        assert_eq!(bg.y16, (161 << 16) + 3 * (139 - 861) * 4096);
        // FZ/SBZ3 load seeds: bg_x = load cam_x.
        let mut bg = BgScroll::new(6, 8352, 1296);
        assert_eq!((bg.x(), bg.y()), (8352, 162));
        bg.update(8352 + 400, 1296 + 80);
        assert_eq!((bg.x(), bg.y()), (8452, 172));
        let bg = BgScroll::new(4, 2784, 0);
        assert_eq!((bg.x(), bg.y()), (2784, 0));
        // V-wrap (v169, mask order v170): cam_y 2000 ->
        // 100 is a +148 step through the $800 wrap, not
        // dy=-1900; bg_y high word masks &$3FF BEFORE the
        // fraction-of-dy is added, so 1000+74 stays 1074.
        let mut bg = BgScroll::new(4, 0, 2000);
        assert_eq!(bg.y(), 1000);
        bg.update(0, 100);
        assert_eq!(bg.y(), 1074);
        // Upward wrap: cam_y 100 -> 2000 is dy=-148,
        // masked 50 then -74 = -24 (not masked after).
        let mut bg = BgScroll::new(4, 0, 100);
        bg.update(0, 2000);
        assert_eq!(bg.y(), -24);
        // Wrap-frame carry across $400 is kept: y high
        // 1023 fraction $F000, dy +2 through the wrap
        // adds 1.0 -> y 1024 fraction $F000.
        let mut bg = BgScroll::new(4, 0, 2046);
        bg.y16 = (1023 << 16) | 0xF000;
        bg.update(0, 0);
        assert_eq!(bg.y(), 1024);
        assert_eq!(bg.y16 & 0xFFFF, 0xF000);
        // Seed retains fraction words across loads.
        let mut bg = BgScroll::new(4, 100, 200);
        bg.x16 |= 0x1234;
        bg.y16 |= 0x5678;
        bg.seed(3, 500, 861);
        assert_eq!(bg.x(), 500);
        assert_eq!(bg.y(), 161);
        assert_eq!(bg.x16 & 0xFFFF, 0x1234);
        assert_eq!(bg.y16 & 0xFFFF, 0x5678);
        // Checkpoint respawn restores lamppost snapshot
        // high words (not pre-death), pre-death fractions,
        // y dispatch reseeds (LZ style 4).
        let mut bg = BgScroll::new(4, 2784, 0);
        bg.update(3000, 100); // pre-death travel past lamppost
        let frac_x = bg.x16 & 0xFFFF;
        let frac_y = bg.y16 & 0xFFFF;
        assert_ne!(bg.x(), 1500);
        bg.restore_checkpoint(4, 500, 652, 1500, 700);
        assert_eq!(bg.x(), 1500);
        assert_eq!(bg.x16 & 0xFFFF, frac_x);
        assert_eq!(bg.y(), 326); // dispatch cam_y/2, not snapshot 700
        assert_eq!(bg.y16 & 0xFFFF, frac_y);
        // MZ dispatch is rts: snapshot bg_y kept.
        let mut bg = BgScroll::new(2, 100, 100);
        bg.restore_checkpoint(2, 500, 652, 1500, 700);
        assert_eq!((bg.x(), bg.y()), (1500, 700));
        // Uniform deformation lines use accumulator bg_x.
        let mut t2 = [(0, 0); 224];
        deformation_table_bg(6, 8752, 1376, 8452, 172, 0, &mut t2);
        assert!(t2.iter().all(|&(_, b)| b == 8452));
    }

    #[test]
    fn palette_cycle_rotates_after_period() {
        let mut palette = [0u16; 64];
        for i in 0..64 {
            palette[i] = i as u16;
        }
        let mut cycle = PaletteCycle::new(4, 4, 10);
        cycle.update(&mut palette, 0);
        cycle.update(&mut palette, 9);
        assert_eq!(&palette[4..8], &[4, 5, 6, 7]);
        cycle.update(&mut palette, 10);
        assert_eq!(&palette[4..8], &[5, 6, 7, 4]);
        cycle.update(&mut palette, 35); // two more steps
        assert_eq!(&palette[4..8], &[7, 4, 5, 6]);
        // Degenerate cycles do nothing.
        let mut bad = PaletteCycle::new(0, 1, 0);
        bad.update(&mut palette, 1000);
        assert_eq!(palette[0], 0);
    }

    #[test]
    fn hud_formatting_and_caps() {
        assert_eq!(format_score(0), [0, 0, 0, 0, 0, 0]);
        assert_eq!(format_score(123450), [1, 2, 3, 4, 5, 0]);
        assert_eq!(format_score(9_999_999), [9, 9, 9, 9, 9, 9]);
        assert_eq!(format_time(0), (0, [0, 0]));
        assert_eq!(format_time(60 * 83), (1, [2, 3])); // 1:23
        assert_eq!(format_time(60 * 60 * 30), (9, [5, 9])); // cap 9:59
        assert_eq!(format_rings(7), [0, 0, 7]);
        assert_eq!(format_rings(250), [2, 5, 0]);
        assert_eq!(format_rings(5000), [9, 9, 9]);
    }
}

// --- dev-tools Clone impls (Task B planner) ---
// Manual impls (no derive in the guest), cfg-gated:
// the shipped guest build never enables dev-tools,
// so these do not exist in the package. They let the
// dev harness clone engine state for lookahead search.
#[cfg(feature = "dev-tools")]
impl Clone for Level {
    fn clone(&self) -> Level {
        Level {
            blocks: self.blocks.clone(),
            chunks: self.chunks.clone(),
            collision: self.collision.clone(),
            layout: self.layout.clone(),
            boundary_left: self.boundary_left.clone(),
            boundary_right: self.boundary_right.clone(),
            boundary_top: self.boundary_top.clone(),
            boundary_bottom: self.boundary_bottom.clone(),
            water_level: self.water_level.clone(),
            has_water: self.has_water.clone(),
            loop_swapped: self.loop_swapped.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for Camera {
    fn clone(&self) -> Camera {
        Camera {
            x: self.x.clone(),
            y: self.y.clone(),
            look_offset: self.look_offset.clone(),
            zero_scroll: self.zero_scroll.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for BgScroll {
    fn clone(&self) -> BgScroll {
        BgScroll {
            style: self.style.clone(),
            x16: self.x16.clone(),
            y16: self.y16.clone(),
            prev_x: self.prev_x.clone(),
            prev_y: self.prev_y.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for PaletteCycle {
    fn clone(&self) -> PaletteCycle {
        PaletteCycle {
            start: self.start.clone(),
            len: self.len.clone(),
            period_frames: self.period_frames.clone(),
            last_step: self.last_step.clone(),
        }
    }
}

#[cfg(test)]
mod audit_v157 {
    #[test]
    fn air_wall_sides_f4828_v157() {
        let rom = std::fs::read("/home/hatch/workspace/sonic-verification/rom/sonic1.md").unwrap();
        let loaded = crate::romdata::load_level(&rom, 3, 0).unwrap();
        let l = &loaded.level;
        for y in [500, 505, 510, 511, 513, 515, 520, 528] {
            println!("y={} wall_dist_left(4302)={} wall_dist_right(4324)={} wall_sensor_left(4303^15)={:?} wall_sensor_right(4323)={:?}",
                y, l.wall_dist_left(4302, y, 0), l.wall_dist_right(4324, y, 0),
                l.wall_sensor_sides(4303 ^ 15, y, true), l.wall_sensor_sides(4323, y, false));
        }
        assert_eq!(l.wall_sensor_sides(4303 ^ 15, 510, true).0, -1);
        assert_eq!(l.wall_sensor_sides(4323, 510, false).0, -20);
        assert_eq!(l.wall_dist_left(4302, 510, 0), -32);
        for x in (4288..=4360).step_by(8) {
            println!("x={} solid_at(510)={} entry={:04x}", x, l.solid_at(x, 510, 0), l.entry_at(x, 510));
        }
    }

    #[test]
    fn air_pairing_v158() {
        // ROM Sonic_Floor pairing at the LZ1 f4828
        // position (4313,510): left wall -1, right
        // wall -20 (net -19, no +32 ejection), ceiling
        // pair $14F08 and floor pair $14D70 both clear.
        let rom = std::fs::read("/home/hatch/workspace/sonic-verification/rom/sonic1.md").unwrap();
        let loaded = crate::romdata::load_level(&rom, 3, 0).unwrap();
        let l = &loaded.level;
        assert_eq!(l.ceil_sensor(4313 + 9, (510 - 19) ^ 15).0, 27);
        assert_eq!(l.ceil_sensor(4313 - 9, (510 - 19) ^ 15).0, 27);
        assert_eq!(l.floor_sensor(4313 + 9, 510 + 19, false).0, 30);
        assert_eq!(l.floor_sensor(4313 - 9, 510 + 19, false).0, 30);
        // GHZ3 screen-record divergence f514 (503,796):
        // floor pair min -32 (right), max +16 (left);
        // ROM guard $1360E lands (max >= -((vy>>8)+8))
        // and snaps by the min, where the guest cand
        // gate ignored the deep sensor and kept falling.
        let loaded = crate::romdata::load_level(&rom, 0, 2).unwrap();
        let l = &loaded.level;
        assert_eq!(l.floor_sensor(503 + 9, 796 + 19, false).0, -32);
        assert_eq!(l.floor_sensor(503 - 9, 796 + 19, false).0, 16);
    }

}
