// ROM data binding layer: table offsets, loaders, and object
// attribution for the supplied Sonic 1 USA/Europe REV00 ROM
// (512 KiB, MD5 1bc674be034e43c96b86487ac69d9293, header
// checksum $264A). The guest reads the ROM at runtime via the
// GamePKG ROM grant; no copyrighted data is embedded here,
// only offsets/formats (binding spec: OFFSETS.md archaeology,
// 2026-12-21, cross-checked against MAME reference captures).
//
// Zone order: the port's zones.rs uses play order
// GHZ0 MZ1 SYZ2 LZ3 SLZ4 SBZ5 FZ6; ROM tables use internal
// order GHZ0 LZ1 MZ2 SLZ3 SYZ4 SBZ5 FZ6 with 4 act slots per
// zone (act-4 slots reuse act-1 data except LZ act 4, which
// is Scrap Brain act 3). play_to_rom() maps between them.

use crate::decompress;
use crate::level::{Block, Chunk, Collision, Layout, Level};
use crate::objects::{parse_anim_scripts, parse_mappings, AnimScript, SpriteFrame, SpritePiece};
use crate::vdp::Vdp;

// ---------------------------------------------------------- table offsets
pub const OFF_PAL_POINTERS: usize = 0x2168; // 20 x 8 bytes
pub const OFF_DEMO_ATTRACT: usize = 0x4080; // 8 longs (4 demos x2)
pub const OFF_DEMO_CREDITS: usize = 0x40A0; // 8 longs
pub const OFF_COL_POINTERS: usize = 0x4100; // 6 longs
pub const OFF_LEVEL_SIZE: usize = 0x5F1C; // 28 x 12 bytes
pub const OFF_START_LOC: usize = 0x6112; // 28 x 4 bytes
pub const OFF_ANGLE_MAP: usize = 0x62900; // 256 bytes
pub const OFF_COLL_ARRAY1: usize = 0x62A00; // 256 x 16 heights
pub const OFF_COLL_ARRAY2: usize = 0x63A00; // rotated (unused here)
pub const OFF_LEVEL_INDEX: usize = 0x68BD6; // 28 x 3 words
pub const OFF_OBJ_POS_INDEX: usize = 0x6B000; // 28 x (word, $6360)
pub const OFF_MUSIC_INDEX: usize = 0x71A9C; // 19 longs, ids $81-$93
pub const OFF_PSG_ENVELOPES: usize = 0x719A8; // 8 longs
pub const OFF_SOUND_INDEX: usize = 0x78B44; // 49 longs, ids $A0-$D0
pub const OFF_ART_LOAD_CUES: usize = 0x1D612; // 32 PLC lists
pub const OFF_LEVEL_HEADERS: usize = 0x1D5A2; // 7 x 16 bytes
pub const OFF_SEGA_ART: usize = 0x1DC00; // Nemesis, 123 tiles
pub const OFF_SEGA_MAP: usize = 0x1E062; // Enigma, 1312 words
// Screen art/maps, capture-proven 2026-12-21 (see PLAN.md):
// the $20C7C Enigma map + $20D3A art are the Japanese credits
// text, not the title emblem (binding-era misidentification).
pub const OFF_CREDITS_MAP: usize = 0x20C7C; // Enigma, 1120 words
pub const OFF_CREDITS_ART: usize = 0x20D3A; // Nemesis, 166 tiles
pub const OFF_PRESENTS_ART: usize = 0x61F76; // Nemesis, 96 tiles -> tile $A6
pub const OFF_PRESENTS_MAP: usize = 0x172E2; // mappings, frame 10 = text
pub const OFF_EMBLEM_MAP: usize = 0x1E15A; // Enigma, 748 words = 34x22
pub const OFF_EMBLEM_ART: usize = 0x1E26E; // Nemesis, 254 tiles -> tile 512
pub const OFF_TITLE_SONIC_ART: usize = 0x1F27A; // Nemesis, 525 tiles -> tile 768
pub const OFF_TITLE_SONIC_MAP: usize = 0xA888; // mappings, 8 frames
pub const OFF_TITLE_TM_ART: usize = 0x20C48; // Nemesis, 2 tiles -> tile $510
pub const OFF_CARD_MAP: usize = 0xC9E6; // title-card mappings, 12 frames
pub const OFF_DAC_DRIVER: usize = 0x72E7C; // Kosinski Z80 DAC driver
// Animals object ($28) tables, read at runtime (closeout s.4):
pub const OFF_ANIMAL_ZONE_TYPES: usize = 0x8F5A; // 6 zones x 2 type bytes
pub const OFF_ANIMAL_TYPE_TABLE: usize = 0x8F66; // 7 x (xvel,yvel,map long)
pub const OFF_ANIMAL_SUB_VEL: usize = 0x8F9E; // subtypes 10-20: 11 x (xvel,yvel)
pub const OFF_ANIMAL_SUB_MAP: usize = 0x8FCA; // subtypes 10-20: 11 map longs
pub const OFF_ANIMAL_SUB_GFX: usize = 0x8FF6; // subtypes 10-20: 11 gfx words
pub const OFF_HUD_DIGIT_ART: usize = 0x1CADA; // uncompressed 8x16 glyphs:
// digits 0-9, colon (10), 'E' (11), then small lives digits
pub const OFF_SONIC_ANIM: usize = 0x13B48; // 31 scripts
pub const OFF_SONIC_MAP: usize = 0x211E2; // 88 frames
pub const OFF_SONIC_DPLC: usize = 0x217FE; // 88 entries
pub const OFF_SONIC_ART: usize = 0x21AFE; // uncompressed, after DPLC
pub const OFF_SS_LAYOUT_PTRS: usize = 0x1B64C; // 6 longs
pub const OFF_SS_STARTS: usize = 0x1B664; // 6 word pairs
pub const OFF_SS_BLOCK_TABLE: usize = 0x1B738; // 78 x 6 bytes, ids $01-$4E
pub const OFF_SS_BG_BIRDS_MAP: usize = 0x2CF1C; // Enigma, start tile $4051
pub const OFF_SS_BG_CLOUDS_MAP: usize = 0x2DCE0; // Enigma, start tile $4000
// SS BG/palette cycle tables ($4962-$4BE3), read from the
// ROM at runtime by SsBg: 32 steps x [timer, offset, reg4,
// palette_sel], (reg2, vscroll_A hi) offset pairs, and the
// two palette-window tables.
pub const OFF_SS_BG_STEPS: usize = 0x4A3C; // 32 x 4 bytes
pub const OFF_SS_BG_OFFSETS: usize = 0x4ABC; // 7 x (reg2, vscroll hi)
pub const OFF_SS_PAL_CYCLE_A: usize = 0x4ACA; // 36 words
pub const OFF_SS_PAL_CYCLE_B: usize = 0x4B12; // 5 rows x 21 words
pub const OFF_SS_WALL_FLASH: usize = 0x1B43A; // 4 groups x 16 words
pub const OFF_CALC_ANGLE_TABLE: usize = 0x2D0E; // 256 atan bytes
pub const OFF_HUD_MAP: usize = 0x1C5B4; // 4 frames
pub const SONIC_GFX: u16 = 0x0780;
pub const HUD_GFX: u16 = 0x06CA;
pub const PRESENTS_GFX: u16 = 0x00A6;
pub const TITLE_SONIC_GFX: u16 = 0x2300;
pub const CARD_GFX: u16 = 0x8580;

// Music ids (LevelHeaders for zones; others from QueueSound
// call-site evidence in the ROM + catalogue cross-check).
pub const MUSIC_INVINCIBLE: u8 = 0x87;
pub const MUSIC_EXTRA_LIFE: u8 = 0x88;
pub const MUSIC_SPECIAL_STAGE: u8 = 0x89;
pub const MUSIC_TITLE: u8 = 0x8A;
pub const MUSIC_ENDING: u8 = 0x8B;
pub const MUSIC_BOSS: u8 = 0x8C;
pub const MUSIC_FINAL_ZONE: u8 = 0x8D;
pub const MUSIC_ACT_CLEAR: u8 = 0x8E;
pub const MUSIC_GAME_OVER: u8 = 0x8F;
pub const MUSIC_CONTINUE: u8 = 0x90;
// v176 audit: ROM queues $91 at ending exit / credits
// gate (ending-init $52CA move.b #$91) and special stage
// queues $93 emerald jingle, so $92 is drowning.
pub const MUSIC_CREDITS: u8 = 0x91;
pub const MUSIC_DROWNING: u8 = 0x92;
pub const MUSIC_EMERALD: u8 = 0x93;

// SFX ids. Evidence: immediate loads before QueueSound calls
// (routines at $1396/$139C) mapped to the calling object code,
// plus the documented priority table (A0 jump, B5 ring,
// AA splash, AE fireball, B1 electric, B3 flamethrower,
// C0 basaran, BF get-continue). Ids without a call site in
// the scan (A2/A3/A9/AB/B8-BA/C4/CE) are not guessed here.
pub const SFX_JUMP: u8 = 0xA0;
pub const SFX_LAMPPOST: u8 = 0xA1;
pub const SFX_SKID: u8 = 0xA4; // Sonic code, two sites (skid/roll)
pub const SFX_CAPSULE: u8 = 0xA6; // prison capsule object
pub const SFX_POWERUP: u8 = 0xA8; // capsule/monitor-adjacent sites
pub const SFX_SPLASH: u8 = 0xAA;
pub const SFX_BOSS_HIT: u8 = 0xAC; // all boss objects
pub const SFX_FIREBALL: u8 = 0xAE;
pub const SFX_ELECTRIC: u8 = 0xB1;
pub const SFX_FLAMETHROWER: u8 = 0xB3;
pub const SFX_RING: u8 = 0xB5;
pub const SFX_HURT: u8 = 0xBE; // Sonic hurt code site
pub const SFX_GET_CONTINUE: u8 = 0xBF;
pub const SFX_BASARAN: u8 = 0xC0;
pub const SFX_EXPLOSION: u8 = 0xC1; // explosion object
pub const SFX_GIANT_RING: u8 = 0xC3; // giant ring object
pub const SFX_RING_LOSS: u8 = 0xC6; // scattered-ring object
pub const SFX_SPRING: u8 = 0xCC; // spring object, three sites
pub const SFX_SIGNPOST: u8 = 0xCF; // signpost object
pub const SFX_WATERFALL: u8 = 0xD0; // special SFX, waterfall object

fn u16be(rom: &[u8], off: usize) -> Option<u16> {
    let hi = *rom.get(off)?;
    let lo = *rom.get(off + 1)?;
    Some(((hi as u16) << 8) | lo as u16)
}

/// Enigma-decompress at a ROM offset into big-endian words.
fn enigma_words(rom: &[u8], off: usize) -> Option<Vec<u16>> {
    enigma_words_start(rom, off, 0)
}

fn enigma_words_start(rom: &[u8], off: usize, starting_tile: u16) -> Option<Vec<u16>> {
    let slice = rom.get(off..)?;
    let (bytes, _) = decompress::enigma_decompress(slice, starting_tile).ok()?;
    if bytes.len() % 2 != 0 {
        return None;
    }
    let mut words: Vec<u16> = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        words.push(((bytes[i] as u16) << 8) | bytes[i + 1] as u16);
        i += 2;
    }
    Some(words)
}

fn u32be(rom: &[u8], off: usize) -> Option<u32> {
    let a = u16be(rom, off)? as u32;
    let b = u16be(rom, off + 2)? as u32;
    Some((a << 16) | b)
}

/// Map play-order (zone, act) to ROM internal (zone, act).
/// Play: GHZ0 MZ1 SYZ2 LZ3 SLZ4 SBZ5 FZ6. ROM: GHZ0 LZ1 MZ2
/// SLZ3 SYZ4 SBZ5, ending6. SBZ act 3 is ROM LZ act 4
/// (index 3); Final Zone is ROM SBZ act 3 (index 2, slot
/// 22: bounds L8320 R9312 T/B1296, start 8512,1452 --
/// matching the $82/$83/$85 absolutes 8208..9952, v170
/// lane B s3 reconciliation; slot 24 is the ending).
pub fn play_to_rom(play_zone: u8, play_act: u8) -> (u8, u8) {
    match play_zone {
        0 => (0, play_act.min(2)),
        1 => (2, play_act.min(2)),
        2 => (4, play_act.min(2)),
        3 => (1, play_act.min(2)),
        4 => (3, play_act.min(2)),
        5 => {
            if play_act >= 2 {
                (1, 3) // SBZ3 = LZ4
            } else {
                (5, play_act)
            }
        }
        _ => (5, 2), // FZ = ROM SBZ3 slot 22
    }
}

/// Inverse of play_to_rom for the 19 playable levels; used by
/// demo playback (attract demos are GHZ/MZ/SYZ/special).
pub fn rom_slot(play_zone: u8, play_act: u8) -> usize {
    let (z, a) = play_to_rom(play_zone, play_act);
    z as usize * 4 + a as usize
}

// ---------------------------------------------------------- level header
pub struct LevelHeader {
    pub plc1: u8,
    pub art_ptr: usize,
    pub plc2: u8,
    pub blk16_ptr: usize,
    pub blk256_ptr: usize,
    pub music: u8,
    pub palette: u8,
}

pub fn level_header(rom: &[u8], rom_zone: u8) -> Option<LevelHeader> {
    let base = OFF_LEVEL_HEADERS + (rom_zone as usize & 7) * 16;
    let long0 = u32be(rom, base)?;
    let long1 = u32be(rom, base + 4)?;
    let long2 = u32be(rom, base + 8)?;
    Some(LevelHeader {
        plc1: (long0 >> 24) as u8,
        art_ptr: (long0 & 0x00FF_FFFF) as usize,
        plc2: (long1 >> 24) as u8,
        blk16_ptr: (long1 & 0x00FF_FFFF) as usize,
        blk256_ptr: (long2 & 0x00FF_FFFF) as usize,
        music: *rom.get(base + 13)?,
        palette: *rom.get(base + 14)?,
    })
}

// ---------------------------------------------------------- placements
pub struct Placement {
    pub x: u16,
    pub y: u16,
    pub flip_x: bool,
    pub flip_y: bool,
    pub remember: bool,
    pub id: u8,
    pub subtype: u8,
}

/// Parse one 6-byte object placement record: x u16 BE; y-word
/// u16 BE (low 12 bits y, bit 14 flip X, bit 15 flip Y —
/// placement high-nibble values are only 0/4/8/12 across all
/// 28 lists, and badnik facing uses the 4 form while ceiling
/// springs/spikes use the 8 form); id byte (bit 7 remember,
/// low 7 id); subtype byte.
pub fn parse_object_placement(data: &[u8]) -> Option<Placement> {
    if data.len() < 6 {
        return None;
    }
    let x = ((data[0] as u16) << 8) | data[1] as u16;
    let yw = ((data[2] as u16) << 8) | data[3] as u16;
    Some(Placement {
        x,
        y: yw & 0x0FFF,
        flip_x: yw & 0x4000 != 0,
        flip_y: yw & 0x8000 != 0,
        remember: data[4] & 0x80 != 0,
        id: data[4] & 0x7F,
        subtype: data[5],
    })
}

pub fn load_placements(rom: &[u8], slot: usize) -> Vec<Placement> {
    let mut out: Vec<Placement> = Vec::new();
    let rel = match u16be(rom, OFF_OBJ_POS_INDEX + slot * 4) {
        Some(v) => v as usize,
        None => return out,
    };
    let mut off = OFF_OBJ_POS_INDEX + rel;
    loop {
        let x = match u16be(rom, off) {
            Some(v) => v,
            None => break,
        };
        if x == 0xFFFF {
            break;
        }
        match rom.get(off..off + 6).and_then(parse_object_placement) {
            Some(p) => out.push(p),
            None => break,
        }
        off += 6;
        if out.len() > 1024 {
            break;
        }
    }
    out
}

// ---------------------------------------------------------- level loading
pub struct LoadedLevel {
    pub level: Level,
    pub placements: Vec<Placement>,
    pub start_x: i32,
    pub start_y: i32,
    pub header: LevelHeader,
    pub rom_zone: u8,
    pub rom_act: u8,
}

fn load_layout_grid(rom: &[u8], off: usize) -> Option<(usize, usize, Vec<u8>)> {
    let w = *rom.get(off)? as usize + 1;
    let h = *rom.get(off + 1)? as usize + 1;
    let cells = w.checked_mul(h)?;
    if cells > 4096 {
        return None;
    }
    let grid = rom.get(off + 2..off + 2 + cells)?.to_vec();
    Some((w, h, grid))
}

/// Load a full real level: Enigma blocks + collision index,
/// Kosinski chunks, FG/BG layouts, collision arrays, bounds,
/// start, placements. Returns None on any malformed data so
/// the caller can fall back to the synthetic level.
pub fn load_level(rom: &[u8], play_zone: u8, play_act: u8) -> Option<LoadedLevel> {
    let (rom_zone, rom_act) = play_to_rom(play_zone, play_act);
    load_level_rom(rom, rom_zone, rom_act)
}

/// Load by ROM internal (zone, act). Ending is zone 6:
/// act 0 = slot 24 (all emeralds), act 1 = slot 25
/// (v176 lane E capture: $FE10=$600/$601).
pub fn load_level_rom(rom: &[u8], rom_zone: u8, rom_act: u8) -> Option<LoadedLevel> {
    let slot = rom_zone as usize * 4 + rom_act as usize;
    // SBZ3 loads LZ art/blocks/chunks (header of ROM zone LZ);
    // palette/music are overridden by the caller.
    let header = level_header(rom, rom_zone)?;

    // Blocks: Enigma stream of tile words, 4 per block.
    let block_words = enigma_words(rom, header.blk16_ptr)?;
    if block_words.len() % 4 != 0 || block_words.is_empty() {
        return None;
    }
    let mut blocks: Vec<Block> = Vec::new();
    let mut i = 0;
    while i < block_words.len() {
        // Capture RAM Blk16 matches this Enigma decode word
        // for word (1756/1756 at GHZ1 frame 937); no blanking.
        // The earlier placeholder-tile hack was an artifact of
        // the Enigma mode 00/01 swap fixed 2026-12-21.
        let tiles = [
            block_words[i],
            block_words[i + 1],
            block_words[i + 2],
            block_words[i + 3],
        ];
        blocks.push(Block {
            tiles,
            collision_index: 0,
        });
        i += 4;
    }
    // Collision index per block (ColPointers; FZ shares GHZ).
    let ci_zone = if rom_zone > 5 { 0 } else { rom_zone as usize };
    if let Some(ci_ptr) = u32be(rom, OFF_COL_POINTERS + ci_zone * 4) {
        let ci_ptr = ci_ptr as usize;
        let mut b = 0;
        while b < blocks.len() {
            if let Some(&ci) = rom.get(ci_ptr + b) {
                blocks[b].collision_index = ci;
            }
            b += 1;
        }
    }

    // Chunks: Kosinski, 82 chunks of 512 bytes per zone.
    let (chunk_bytes, _) = decompress::kosinski_decompress(rom.get(header.blk256_ptr..)?).ok()?;
    if chunk_bytes.len() % 512 != 0 || chunk_bytes.is_empty() {
        return None;
    }
    let mut chunks: Vec<Chunk> = Vec::new();
    let mut c = 0;
    while c < chunk_bytes.len() {
        let mut entries = [0u16; 256];
        let mut e = 0;
        while e < 256 {
            entries[e] = ((chunk_bytes[c + e * 2] as u16) << 8) | chunk_bytes[c + e * 2 + 1] as u16;
            e += 1;
        }
        chunks.push(Chunk { entries });
        c += 512;
    }

    // Layouts: Level_Index triples of word offsets (FG, BG, ?).
    let idx_base = OFF_LEVEL_INDEX + slot * 6;
    let fg_rel = u16be(rom, idx_base)? as usize;
    let bg_rel = u16be(rom, idx_base + 2)? as usize;
    let (fg_w, fg_h, fg) = load_layout_grid(rom, OFF_LEVEL_INDEX + fg_rel)?;
    let (bg_w, bg_h, bg) = load_layout_grid(rom, OFF_LEVEL_INDEX + bg_rel)?;
    let layout = Layout {
        width: fg_w,
        height: fg_h,
        fg,
        bg_width: bg_w,
        bg_height: bg_h,
        bg,
    };

    // Collision arrays: 256 height shapes + 256 angles.
    let heights_data = rom.get(OFF_COLL_ARRAY1..OFF_COLL_ARRAY1 + 0x1000)?;
    let angles_data = rom.get(OFF_ANGLE_MAP..OFF_ANGLE_MAP + 256)?;
    let mut heights: Vec<[i8; 16]> = Vec::new();
    let mut h = 0;
    while h < 256 {
        let mut entry = [0i8; 16];
        let mut col = 0;
        while col < 16 {
            entry[col] = heights_data[h * 16 + col] as i8;
            col += 1;
        }
        heights.push(entry);
        h += 1;
    }
    let collision = Collision {
        heights,
        angles: angles_data.to_vec(),
    };

    let mut level = Level::new(blocks, chunks, collision, layout);
    // Bounds: LevelSizeArray words [?, left, right, top, bottom, ?].
    let size_base = OFF_LEVEL_SIZE + slot * 12;
    // Bounds are signed (some tops are -256).
    level.boundary_left = u16be(rom, size_base + 2)? as i16 as i32;
    level.boundary_right = u16be(rom, size_base + 4)? as i16 as i32;
    level.boundary_top = u16be(rom, size_base + 6)? as i16 as i32;
    level.boundary_bottom = u16be(rom, size_base + 8)? as i16 as i32;

    let start_base = OFF_START_LOC + slot * 4;
    let start_x = u16be(rom, start_base)? as i32;
    let start_y = u16be(rom, start_base + 2)? as i32;

    let placements = load_placements(rom, slot);
    Some(LoadedLevel {
        level,
        placements,
        start_x,
        start_y,
        header,
        rom_zone,
        rom_act,
    })
}

// ---------------------------------------------------------- palettes
/// Apply a PalPointers entry to CRAM. RAM address $FB00 maps
/// to CRAM color 0, $FB20 to color 16. Zone palettes (24
/// colors at $FB20) are followed in ROM by 24 more colors
/// that fill CRAM 40-63; verified against the GHZ1 reference
/// capture palette RAM, which matches that continuation
/// exactly.
pub fn apply_palette(vdp: &mut Vdp, rom: &[u8], palette_id: u8) -> bool {
    let base = OFF_PAL_POINTERS + (palette_id as usize % 20) * 8;
    let addr = match u32be(rom, base) {
        Some(v) => v as usize,
        None => return false,
    };
    let ram_addr = match u16be(rom, base + 4) {
        Some(v) => v as usize,
        None => return false,
    };
    let count = match u16be(rom, base + 6) {
        Some(v) => v as usize + 1,
        None => return false,
    };
    if ram_addr < 0xFB00 {
        return false;
    }
    let cram_start = (ram_addr - 0xFB00) / 2;
    let mut i = 0;
    while i < count && cram_start + i < 64 {
        if let Some(color) = u16be(rom, addr + i * 2) {
            vdp.cram[cram_start + i] = color & 0x0EEE;
        }
        i += 1;
    }
    if count == 24 && cram_start == 16 {
        // Continuation colors for palette lines 2 (upper) and 3.
        let mut j = 0;
        while j < 24 && 40 + j < 64 {
            if let Some(color) = u16be(rom, addr + 48 + j * 2) {
                vdp.cram[40 + j] = color & 0x0EEE;
            }
            j += 1;
        }
    }
    true
}

/// ROM palette load $20FC semantics mapped to CRAM:
/// the PalPointers count field is (longs - 1), so the
/// color count is (field + 1) * 2, starting at
/// (ram_addr - $FB00) / 2. Palette 3 = 16 colors
/// (Sonic line), palette 19 = 64 colors (full GHZ,
/// ending header palette). apply_palette above keeps
/// its capture-verified zone-palette behaviour; this
/// is for the ending loads (v176 lane E).
pub fn apply_palette_full(vdp: &mut Vdp, rom: &[u8], palette_id: u8) -> bool {
    let base = OFF_PAL_POINTERS + (palette_id as usize % 20) * 8;
    let addr = match u32be(rom, base) {
        Some(v) => v as usize,
        None => return false,
    };
    let ram_addr = match u16be(rom, base + 4) {
        Some(v) => v as usize,
        None => return false,
    };
    let count = match u16be(rom, base + 6) {
        Some(v) => (v as usize + 1) * 2,
        None => return false,
    };
    if ram_addr < 0xFB00 {
        return false;
    }
    let cram_start = (ram_addr - 0xFB00) / 2;
    let mut i = 0;
    while i < count && cram_start + i < 64 {
        if let Some(color) = u16be(rom, addr + i * 2) {
            vdp.cram[cram_start + i] = color & 0x0EEE;
        }
        i += 1;
    }
    true
}

/// Copy only the 32 continuation colors that follow a zone
/// palette (CRAM 32-63), leaving lines 0-1 untouched. The
/// title screen pairs palette 1 with the GHZ continuation
/// (capture RAM palette lines 2-3 match GHZ exactly).
pub fn apply_palette_continuation(vdp: &mut Vdp, rom: &[u8], palette_id: u8) -> bool {
    let base = OFF_PAL_POINTERS + (palette_id as usize % 20) * 8;
    let addr = match u32be(rom, base) {
        Some(v) => v as usize,
        None => return false,
    };
    let mut i = 0;
    while i < 32 {
        if let Some(color) = u16be(rom, addr + 32 + i * 2) {
            vdp.cram[32 + i] = color & 0x0EEE;
        }
        i += 1;
    }
    true
}

// ---------------------------------------------------------- PLC art loading
/// Execute a PLC list: Nemesis art decompressed into VRAM at
/// each entry's address. Returns entries loaded.
pub fn execute_plc(vdp: &mut Vdp, rom: &[u8], plc_id: u8) -> usize {
    // ArtLoadCues is a table of word offsets to each list.
    let rel = match u16be(rom, OFF_ART_LOAD_CUES + (plc_id as usize % 32) * 2) {
        Some(v) => v as usize,
        None => return 0,
    };
    let mut off = OFF_ART_LOAD_CUES + rel;
    let count = match u16be(rom, off) {
        Some(v) => v as usize + 1,
        None => return 0,
    };
    off += 2;
    let mut loaded = 0;
    let mut e = 0;
    while e < count && e < 64 {
        let art = match u32be(rom, off) {
            Some(v) => (v & 0x00FF_FFFF) as usize,
            None => break,
        };
        let vram_addr = match u16be(rom, off + 4) {
            Some(v) => v as usize,
            None => break,
        };
        if let Ok((tiles, _)) = decompress::nemesis_decompress(rom.get(art..).unwrap_or(&[])) {
            let mut i = 0;
            while i < tiles.len() {
                vdp.vram[(vram_addr + i) & 0xFFFF] = tiles[i];
                i += 1;
            }
            loaded += 1;
        }
        off += 6;
        e += 1;
    }
    loaded
}

// ---------------------------------------------------------- music / SFX
/// ROM slice for a music id ($81-$93), bounded by the next
/// song or a sane cap. SMPS pointers are relative to the
/// song start, so the slice begins exactly at the song.
pub fn music_data<'a>(rom: &'a [u8], music_id: u8) -> Option<&'a [u8]> {
    if !(0x81..=0x93).contains(&music_id) {
        return None;
    }
    let idx = (music_id - 0x81) as usize;
    let start = u32be(rom, OFF_MUSIC_INDEX + idx * 4)? as usize;
    let mut end = start + 0x4000;
    if idx + 1 < 19 {
        if let Some(next) = u32be(rom, OFF_MUSIC_INDEX + (idx + 1) * 4) {
            let next = next as usize;
            if next > start && next < end {
                end = next;
            }
        }
    }
    if end > rom.len() {
        end = rom.len();
    }
    rom.get(start..end)
}

/// ROM slice for an SFX id ($A0-$D0).
pub fn sfx_data<'a>(rom: &'a [u8], sfx_id: u8) -> Option<&'a [u8]> {
    if !(0xA0..=0xD0).contains(&sfx_id) {
        return None;
    }
    let idx = (sfx_id - 0xA0) as usize;
    let start = u32be(rom, OFF_SOUND_INDEX + idx * 4)? as usize;
    let mut end = start + 0x1000;
    if idx + 1 < 49 {
        if let Some(next) = u32be(rom, OFF_SOUND_INDEX + (idx + 1) * 4) {
            let next = next as usize;
            if next > start && next < end {
                end = next;
            }
        }
    }
    if end > rom.len() {
        end = rom.len();
    }
    rom.get(start..end)
}

/// PSG volume envelope table (8 envelopes) as raw ROM slices
/// bounded by the next envelope pointer.
pub fn psg_envelopes(rom: &[u8]) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut i = 0;
    while i < 8 {
        let start = match u32be(rom, OFF_PSG_ENVELOPES + i * 4) {
            Some(v) => v as usize,
            None => break,
        };
        let mut end = start + 256;
        if i + 1 < 8 {
            if let Some(next) = u32be(rom, OFF_PSG_ENVELOPES + (i + 1) * 4) {
                let next = next as usize;
                if next > start && next < end {
                    end = next;
                }
            }
        }
        if end > rom.len() {
            end = rom.len();
        }
        match rom.get(start..end) {
            Some(slice) => out.push(slice.to_vec()),
            None => break,
        }
        i += 1;
    }
    out
}

// ---------------------------------------------------------- DAC samples
/// One decoded DAC drum sample: SMPS DAC note id, unsigned
/// 8-bit PCM, playback rate in Hz.
pub struct DacSample {
    pub id: u8,
    pub pcm: Vec<u8>,
    pub rate_hz: u32,
}

/// Extract the three DAC drum samples ($81-$83) from the
/// Kosinski-compressed Z80 driver at ROM $72E7C (ROM-proven,
/// closeout s.2: decompresses to 7110 bytes). The driver
/// holds a DPCM delta table at +$22 (16 signed bytes) and a
/// sample table at +$D6 (8-byte little-endian entries: data
/// pointer, byte length, rate byte, padding). Decoding is
/// high nibble first, accumulator starting at $80, each
/// nibble adding its delta (wrapping u8, as the Z80 does).
/// Ids $84-$86 have no real entries and are never used by
/// songs, so only $81-$83 are returned; the SMPS layer
/// stops DAC playback on an unknown id.
///
/// Rate: Z80 instruction timing gives (282 + 26*rate)/2
/// T-states per nibble at the 3.579545 MHz Z80 clock, i.e.
/// $81 = 8135 Hz, $82 = 23244 Hz, $83 = 7275 Hz (the same
/// cycle counting reproduces the SEGA chant rate).
pub fn dac_samples(rom: &[u8]) -> Vec<DacSample> {
    let slice = match rom.get(OFF_DAC_DRIVER..) {
        Some(v) => v,
        None => return Vec::new(),
    };
    match decompress::kosinski_decompress(slice) {
        Ok((driver, _)) => decode_dac_driver(&driver),
        Err(_) => Vec::new(),
    }
}

/// Decode DAC samples from a decompressed Z80 driver image.
/// Split out of dac_samples so tests can use synthetic data.
fn decode_dac_driver(driver: &[u8]) -> Vec<DacSample> {
    let mut out: Vec<DacSample> = Vec::new();
    // Delta table +$22 (16 bytes) and sample table +$D6
    // (3 entries x 8 bytes) must both be present.
    if driver.len() < 0xD6 + 3 * 8 {
        return out;
    }
    let mut i = 0;
    while i < 3 {
        let entry = 0xD6 + i * 8;
        let ptr = (driver[entry] as usize) | ((driver[entry + 1] as usize) << 8);
        let len = (driver[entry + 2] as usize) | ((driver[entry + 3] as usize) << 8);
        let rate_byte = driver[entry + 4] as u32;
        if len == 0 || ptr + len > driver.len() {
            return Vec::new();
        }
        let mut pcm: Vec<u8> = Vec::with_capacity(len * 2);
        let mut acc: u8 = 0x80;
        let mut b = 0;
        while b < len {
            let byte = driver[ptr + b];
            let mut n = 0;
            while n < 2 {
                let nibble = if n == 0 { byte >> 4 } else { byte & 0x0F } as usize;
                let delta = driver[0x22 + nibble] as i8;
                acc = acc.wrapping_add(delta as u8);
                pcm.push(acc);
                n += 1;
            }
            b += 1;
        }
        // (282 + 26*rate)/2 T-states per nibble at
        // 3579545 Hz, rounded to the nearest Hz.
        let denom = 282 + 26 * rate_byte;
        let rate_hz = (2 * 3_579_545 + denom / 2) / denom;
        out.push(DacSample {
            id: 0x81 + i as u8,
            pcm,
            rate_hz,
        });
        i += 1;
    }
    out
}

// ---------------------------------------------------------- animals
/// Spawn parameters for the animals object ($28), read from
/// the ROM tables at runtime (closeout s.4). Velocities are
/// 8.8 fixed point. `yvel` is the initial pop velocity;
/// `bounce_yvel` is the per-type hop velocity used when the
/// animal lands (subtype 0 pops at -$400, then hops at the
/// table yvel; subtypes 10-20 use the table yvel for both).
pub struct AnimalParams {
    pub animal_type: u8,
    pub xvel: i32,
    pub yvel: i32,
    pub bounce_yvel: i32,
    pub map_off: usize,
    pub gfx_word: u16,
}

fn i16be(rom: &[u8], off: usize) -> Option<i32> {
    Some(u16be(rom, off)? as i16 as i32)
}

/// Animal spawn parameters. Subtype 0 (badnik/capsule): the
/// type comes from the zone table at $8F5A indexed by
/// internal zone*2 + (random&1) (internal order GHZ0 LZ1
/// MZ2 SLZ3 SYZ4 SBZ5), then the per-type table at $8F66
/// (xvel, yvel, mappings long); gfx is $580 for even types,
/// $592 for odd (the two PLC 21+zone art blocks at tiles
/// $580/$592). Subtypes 10-20 (ending/FZ placements) read
/// velocity/mappings/gfx from the $8F9E/$8FCA/$8FF6 tables.
/// Other subtypes return None.
pub fn animal_params(
    rom: &[u8],
    subtype: u8,
    rom_zone: u8,
    random_bit: bool,
) -> Option<AnimalParams> {
    if subtype == 0 {
        if rom_zone > 5 {
            return None;
        }
        let idx = rom_zone as usize * 2 + if random_bit { 1 } else { 0 };
        let animal_type = *rom.get(OFF_ANIMAL_ZONE_TYPES + idx)?;
        if animal_type > 6 {
            return None;
        }
        let base = OFF_ANIMAL_TYPE_TABLE + animal_type as usize * 8;
        Some(AnimalParams {
            animal_type,
            xvel: i16be(rom, base)?,
            yvel: -0x400,
            bounce_yvel: i16be(rom, base + 2)?,
            map_off: (u32be(rom, base + 4)? & 0x00FF_FFFF) as usize,
            gfx_word: if animal_type % 2 == 0 { 0x580 } else { 0x592 },
        })
    } else if (10..=20).contains(&subtype) {
        let idx = (subtype - 10) as usize;
        let yvel = i16be(rom, OFF_ANIMAL_SUB_VEL + idx * 4 + 2)?;
        Some(AnimalParams {
            animal_type: subtype,
            xvel: i16be(rom, OFF_ANIMAL_SUB_VEL + idx * 4)?,
            yvel,
            bounce_yvel: yvel,
            map_off: (u32be(rom, OFF_ANIMAL_SUB_MAP + idx * 4)? & 0x00FF_FFFF) as usize,
            gfx_word: u16be(rom, OFF_ANIMAL_SUB_GFX + idx * 2)?,
        })
    } else {
        None
    }
}

// ---------------------------------------------------------- demos
/// Load a demo stream as (buttons, duration) pairs in the
/// port's flow button bits. Real pad byte: directions match
/// (up1 down2 left4 right8), B=$10, C=$20, A=$40, Start=$80;
/// flow bits are A16 B32 C64 Start128. Real durations hold
/// duration+1 frames; the returned duration is already +1
/// (split by the caller if it exceeds a byte).
pub fn load_demo(rom: &[u8], attract: bool, index: usize) -> Vec<(u8, u16)> {
    let table = if attract { OFF_DEMO_ATTRACT } else { OFF_DEMO_CREDITS };
    let mut out: Vec<(u8, u16)> = Vec::new();
    let start = match u32be(rom, table + (index % 8) * 4) {
        Some(v) => v as usize,
        None => return out,
    };
    let mut off = start;
    loop {
        let buttons = match rom.get(off) {
            Some(&b) => b,
            None => break,
        };
        let duration = match rom.get(off + 1) {
            Some(&d) => d,
            None => break,
        };
        // NOTE: 00 00 is a 1-frame idle pair, NOT a
        // terminator (GHZ demo has one mid-stream at
        // cum 805f; capture shows input continuing past
        // it). Streams run ~2000f into zero padding;
        // playback ends by the 1796f demo timer. Load
        // enough pairs to cover the timer.
        if out.len() > 0 {
            let total: u32 = out.iter().map(|p| p.1 as u32).sum();
            if total >= 2200 {
                break;
            }
        }
        let mut flow: u8 = buttons & 0x0F;
        if buttons & 0x40 != 0 {
            flow |= 16; // A
        }
        if buttons & 0x10 != 0 {
            flow |= 32; // B
        }
        if buttons & 0x20 != 0 {
            flow |= 64; // C
        }
        if buttons & 0x80 != 0 {
            flow |= 128; // Start
        }
        out.push((flow, duration as u16 + 1));
        off += 2;
        if out.len() > 4096 {
            break;
        }
    }
    out
}

// ---------------------------------------------------------- special stage
/// Special-stage layout: Enigma stream of 2048 words = 4096
/// bytes, hi/lo block-id pairs, 64x64 row-major
/// (capture-proven against layout RAM $FF1020). Ids above
/// $4E ($FF filler in stages 5/6) stay in the grid; the
/// stage logic and renderer treat them as empty.
pub fn load_special_layout(rom: &[u8], stage: usize) -> Option<Vec<u8>> {
    let ptr = u32be(rom, OFF_SS_LAYOUT_PTRS + (stage % 6) * 4)? as usize;
    let words = enigma_words(rom, ptr)?;
    if words.len() < 2048 {
        return None;
    }
    let mut grid: Vec<u8> = Vec::with_capacity(4096);
    let mut i = 0;
    while i < 2048 {
        let hi = (words[i] >> 8) as u8;
        let lo = (words[i] & 0xFF) as u8;
        // Corrected Enigma decoder: words are pairs of
        // block ids directly (max word $413A in SS1);
        // no sanitization (the old >$4E blanking was an
        // artifact of the swapped Enigma modes).
        grid.push(hi);
        grid.push(lo);
        i += 1;
    }
    Some(grid)
}

pub fn special_start(rom: &[u8], stage: usize) -> (i32, i32) {
    let base = OFF_SS_STARTS + (stage % 6) * 4;
    let x = u16be(rom, base).unwrap_or(0) as i32;
    let y = u16be(rom, base + 2).unwrap_or(0) as i32;
    (x, y)
}

/// One special-stage block-table entry (ROM $1B738, 78
/// entries for ids $01-$4E): initial animation frame,
/// sprite mappings offset, and gfx word (tile + palette).
pub struct SsBlock {
    pub frame: u8,
    pub map: usize,
    pub gfx: u16,
}

pub fn special_block_table(rom: &[u8]) -> Vec<SsBlock> {
    let mut out: Vec<SsBlock> = Vec::new();
    let mut i = 0;
    while i < 78 {
        let base = OFF_SS_BLOCK_TABLE + i * 6;
        let frame = rom.get(base).copied().unwrap_or(0);
        let map = ((rom.get(base + 1).copied().unwrap_or(0) as usize) << 16)
            | ((rom.get(base + 2).copied().unwrap_or(0) as usize) << 8)
            | (rom.get(base + 3).copied().unwrap_or(0) as usize);
        let gfx = u16be(rom, base + 4).unwrap_or(0);
        out.push(SsBlock { frame, map, gfx });
        i += 1;
    }
    out
}

/// Sprite mappings for a block-table map offset. Frame
/// counts are known per table (the generic offset-table
/// heuristic misreads the emerald tables, whose first
/// offset is not 2*count); pieces are 5 bytes each:
/// y, size, tile word, x.
pub fn special_mappings(rom: &[u8], map_off: usize) -> Option<Vec<SpriteFrame>> {
    let count = match map_off {
        0x2C564 => 16, // walls, pre-rotated frames
        0x00EB00 => 3, // bumper
        0x009F92 => 8, // ring + sparkle
        0x1B90C => 3,  // W / GOAL / extra / R / ghost (f2 empty)
        0x1B920 => 4,  // mint / glass / sparkle flips
        0x1B940 => 2,  // UP
        0x1B950 => 2,  // DOWN
        0x1B960 | 0x1B964 | 0x1B968 => 2, // emeralds
        _ => return mappings_at(rom, map_off),
    };
    let mut frames: Vec<SpriteFrame> = Vec::new();
    let mut f = 0;
    while f < count {
        let rel = u16be(rom, map_off + f * 2)? as usize;
        let mut pos = map_off + rel;
        let pieces_n = *rom.get(pos)? as usize;
        pos += 1;
        if pieces_n > 32 {
            return None;
        }
        let mut pieces: Vec<SpritePiece> = Vec::new();
        let mut q = 0;
        while q < pieces_n {
            let y = *rom.get(pos)? as i8;
            let size = *rom.get(pos + 1)?;
            let tile = u16be(rom, pos + 2)?;
            let x = *rom.get(pos + 4)? as i8;
            pieces.push(SpritePiece {
                y,
                width_tiles: ((size >> 2) & 3) + 1,
                height_tiles: (size & 3) + 1,
                tile,
                x,
            });
            pos += 5;
            q += 1;
        }
        frames.push(SpriteFrame { pieces });
        f += 1;
    }
    Some(frames)
}

/// CalcAngle atan table ($2D0E, 256 bytes), read from the
/// ROM at runtime for the special-stage bumper.
pub fn ss_atan_table(rom: &[u8]) -> Vec<u8> {
    match rom.get(OFF_CALC_ANGLE_TABLE..OFF_CALC_ANGLE_TABLE + 256) {
        Some(slice) => slice.to_vec(),
        None => Vec::new(),
    }
}

/// Wall palette-flash gfx word (table $1B43A): flashing ids
/// are all wall ids except the first of each colour group
/// (2-9, 11-18, 20-27, 29-36). Group g, id-in-group i,
/// phase p ($FEC1): word at $1B43A + g*$20 + ((i+p)&7)*2.
/// None for non-flashing ids.
pub fn ss_wall_flash_gfx(rom: &[u8], id: u8, phase: i32) -> Option<u16> {
    if id < 2 || id > 36 || (id - 1) % 9 == 0 {
        return None;
    }
    let group = ((id - 1) / 9) as usize;
    let in_group = (id - (group as u8 * 9 + 2)) as i32;
    let entry = ((in_group + phase) & 7) as usize;
    u16be(rom, OFF_SS_WALL_FLASH + group * 0x20 + entry * 2)
}

/// Load the special-stage background tilemaps exactly as
/// the original entry does ($489C-$4960): DMA-fill clear
/// VRAM $5000-$BFFF, write the seven birds bands, then the
/// clouds map. Must run before PLC20, whose sparse art
/// overwrites row 28 of each birds band (and $EE00 in the
/// clouds area); PLC0 must run before it, as the original
/// relies on PLC0 art already being in VRAM and the BG
/// load overwrites its $D940 HUD art.
///
/// Birds: Enigma map $2CF1C (start tile $4051), 512 words =
/// eight 8x8 chunks. Seven 64x32 bands at $5000-$B000, each
/// showing one source chunk in a checkerboard of drawn /
/// transparent (word 0) chunk positions; chunk 1 is never
/// used. The BG cycle ($4962) selects the visible band via
/// plane A base + vscroll.
///
/// Clouds: Enigma map $2DCE0 (start tile $4000), 64x64.
/// $C000-$CFFF = map rows 0-31, $D000-$DFFF = rows 0-31
/// again, $E000-$EFFF = rows 32-63. Plane B base cycles
/// between $C000 and $E000.
pub fn load_special_bg(vdp: &mut Vdp, rom: &[u8]) {
    let mut addr = 0x5000;
    while addr < 0xC000 {
        vdp.vram[addr] = 0;
        addr += 1;
    }
    if let Some(words) = enigma_words_start(rom, OFF_SS_BG_BIRDS_MAP, 0x4051) {
        if words.len() >= 512 {
            // (band VRAM base, source chunk, drawn parity:
            // chunk (col, row) drawn when (col+row)%2 == parity)
            let bands: [(usize, usize, usize); 7] = [
                (0x5000, 0, 0),
                (0x6000, 2, 0),
                (0x7000, 3, 0),
                (0x8000, 4, 0),
                (0x9000, 5, 1),
                (0xA000, 6, 1),
                (0xB000, 7, 1),
            ];
            let mut b = 0;
            while b < bands.len() {
                let (base, chunk, parity) = bands[b];
                let mut chunk_row = 0;
                while chunk_row < 4 {
                    let mut chunk_col = 0;
                    while chunk_col < 8 {
                        if (chunk_col + chunk_row) % 2 == parity {
                            let mut cy = 0;
                            while cy < 8 {
                                let mut cx = 0;
                                while cx < 8 {
                                    let word = words[chunk * 64 + cy * 8 + cx];
                                    let cell_x = chunk_col * 8 + cx;
                                    let cell_y = chunk_row * 8 + cy;
                                    let a = base + (cell_y * 64 + cell_x) * 2;
                                    vdp.vram[a] = (word >> 8) as u8;
                                    vdp.vram[a + 1] = (word & 0xFF) as u8;
                                    cx += 1;
                                }
                                cy += 1;
                            }
                        }
                        chunk_col += 1;
                    }
                    chunk_row += 1;
                }
                b += 1;
            }
        }
    }
    if let Some(words) = enigma_words_start(rom, OFF_SS_BG_CLOUDS_MAP, 0x4000) {
        if words.len() >= 4096 {
            // $C000: rows 0-31. $D000: rows 0-63.
            let writes: [(usize, usize); 2] = [(0xC000, 32), (0xD000, 64)];
            let mut w = 0;
            while w < writes.len() {
                let (base, rows) = writes[w];
                let mut row = 0;
                while row < rows {
                    let mut cx = 0;
                    while cx < 64 {
                        let word = words[row * 64 + cx];
                        let a = base + (row * 64 + cx) * 2;
                        vdp.vram[a] = (word >> 8) as u8;
                        vdp.vram[a + 1] = (word & 0xFF) as u8;
                        cx += 1;
                    }
                    row += 1;
                }
                w += 1;
            }
        }
    }
}

/// Special-stage BG/palette cycle state ($4962-$4BE3 step
/// machine, $4BE4-$4CDF deformation). Tables are read from
/// the ROM at construction; the base palette is the 64
/// colours at palette 10's address ($26C8, lines 0-1 plus
/// the ROM continuation for lines 2-3). Construction runs
/// the one entry advance (step 0); each frame the caller
/// runs vint() before the object update and deform() after
/// the draw, matching the original VInt/main-loop order:
/// palette DMA precedes the $4962 step in VInt, so palette
/// window writes display one frame after the plane-base /
/// vscroll writes of the same step, and the hscroll table
/// written by deform() is DMA'd for the next frame.
pub struct SsBg {
    steps: [[u8; 4]; 32],
    offsets: [u8; 14],
    pal_cycle_a: [u16; 36],
    pal_cycle_b: [u16; 105], // 5 rows x 21 words
    index: u32,              // $F79A next step
    timer: i32,              // $F79C
    offset: u8,              // $F7A0 current offset
    reg2: u8,
    reg4: u8,
    vscroll_a: u16,
    palette: [u16; 64],      // buffer $FB00
    palette_disp: [u16; 64], // as DMA'd to CRAM this VInt
    f718: i32,               // birds hscroll accumulator
    f70c: i32,               // clouds vscroll / pattern phase
    f618: i32,               // vscroll B output
    aa_angle: [i32; 10],     // sine deformation angles
    aa_value: [i32; 10],
    ab: [i32; 7], // stepped deformation longs
}

impl SsBg {
    pub fn new(rom: &[u8]) -> Option<SsBg> {
        let pal_addr = u32be(rom, OFF_PAL_POINTERS + 10 * 8)? as usize;
        let mut bg = SsBg {
            steps: [[0; 4]; 32],
            offsets: [0; 14],
            pal_cycle_a: [0; 36],
            pal_cycle_b: [0; 105],
            index: 0,
            timer: 0,
            offset: 0,
            reg2: 0,
            reg4: 7,
            vscroll_a: 0,
            palette: [0; 64],
            palette_disp: [0; 64],
            f718: 0,
            f70c: 0,
            f618: 0,
            aa_angle: [0; 10],
            aa_value: [0; 10],
            ab: [0; 7],
        };
        let mut i = 0;
        while i < 32 {
            let mut j = 0;
            while j < 4 {
                bg.steps[i][j] = *rom.get(OFF_SS_BG_STEPS + i * 4 + j)?;
                j += 1;
            }
            i += 1;
        }
        let mut i = 0;
        while i < 14 {
            bg.offsets[i] = *rom.get(OFF_SS_BG_OFFSETS + i)?;
            i += 1;
        }
        let mut i = 0;
        while i < 36 {
            bg.pal_cycle_a[i] = u16be(rom, OFF_SS_PAL_CYCLE_A + i * 2)? & 0x0EEE;
            i += 1;
        }
        let mut i = 0;
        while i < 105 {
            bg.pal_cycle_b[i] = u16be(rom, OFF_SS_PAL_CYCLE_B + i * 2)? & 0x0EEE;
            i += 1;
        }
        let mut i = 0;
        while i < 64 {
            bg.palette[i] = u16be(rom, pal_addr + i * 2)? & 0x0EEE;
            i += 1;
        }
        bg.palette_disp = bg.palette;
        // One $4962 call at entry: timer 0 underflows and
        // step 0 applies immediately.
        bg.timer -= 1;
        if bg.timer < 0 {
            bg.advance();
        }
        Some(bg)
    }

    pub fn reg2(&self) -> u8 {
        self.reg2
    }

    pub fn reg4(&self) -> u8 {
        self.reg4
    }

    pub fn vscroll_a(&self) -> u16 {
        self.vscroll_a
    }

    pub fn vscroll_b(&self) -> u16 {
        (self.f618 & 0x3FF) as u16
    }

    pub fn palette_disp(&self) -> &[u16; 64] {
        &self.palette_disp
    }

    pub fn offset(&self) -> u8 {
        self.offset
    }

    /// VInt step ($4962): palette DMA first (displayed
    /// palette = buffer as of the previous advance), then
    /// the timer; on underflow advance to the next of the
    /// 32 steps. A step lasts timer+1 VInts (timer $FF is
    /// $1FF, 512 frames; full cycle 2192 frames).
    pub fn vint(&mut self) {
        self.palette_disp = self.palette;
        self.timer -= 1;
        if self.timer < 0 {
            self.advance();
        }
    }

    fn advance(&mut self) {
        let step = self.steps[(self.index & 31) as usize];
        self.index += 1;
        self.timer = if step[0] == 0xFF {
            0x1FF
        } else {
            step[0] as i32
        };
        self.offset = step[1];
        let off = (step[1] & 0x0E) as usize;
        self.reg2 = self.offsets[off];
        self.vscroll_a = (self.offsets[off + 1] as u16) << 8;
        self.reg4 = step[2];
        self.apply_palette_sel(step[3]);
    }

    fn apply_palette_sel(&mut self, sel: u8) {
        if sel < 0x80 {
            // Copy 6 words from $4ACA+sel to pal2 idx7-12.
            let src = (sel / 2) as usize;
            let mut i = 0;
            while i < 6 && src + i < self.pal_cycle_a.len() {
                self.palette[32 + 7 + i] = self.pal_cycle_a[src + i];
                i += 1;
            }
            return;
        }
        // Row 0 or 1 of the 42-byte rows at $4B12 ($F79E is
        // cleared at entry and never written).
        let row = if sel >= 0x8A { 1 } else { 0 };
        let row_base = row * 21;
        if sel & 1 != 0 {
            // Copy row words 0-5 to pal3 idx7-12.
            let mut i = 0;
            while i < 6 {
                self.palette[48 + 7 + i] = self.pal_cycle_b[row_base + i];
                i += 1;
            }
        }
        let s = (sel & 0x7E) as usize;
        if s < 10 {
            // 3 words from row+12+s*3 bytes to pal2 idx13-15.
            let src = row_base + (12 + s * 3) / 2;
            let mut i = 0;
            while i < 3 {
                self.palette[32 + 13 + i] = self.pal_cycle_b[src + i];
                i += 1;
            }
        } else {
            // 3 words from row+12+(s-10)*3 bytes to pal3
            // idx13-15.
            let src = row_base + (12 + (s - 10) * 3) / 2;
            let mut i = 0;
            while i < 3 {
                self.palette[48 + 13 + i] = self.pal_cycle_b[src + i];
                i += 1;
            }
        }
    }

    /// BG deformation ($4BE4-$4CDF), run after the draw:
    /// writes the 256-line hscroll table (displayed next
    /// frame). Plane A hscroll is -F718 on every line;
    /// plane B is sine deformation while offset < 8 and
    /// stepped deformation otherwise, in line groups
    /// rotated by -F70C so the pattern tracks the clouds
    /// vscroll.
    pub fn deform(&mut self, vdp: &mut Vdp) {
        if self.offset == 0 {
            self.f70c = 0;
            self.f618 = 0;
        }
        // (group line count, plane B value) per group.
        let mut groups: [(i32, i32); 10] = [(0, 0); 10];
        let group_count;
        if self.offset < 8 {
            if self.offset == 6 {
                self.f718 += 1;
                self.f70c += 1;
                self.f618 = self.f70c;
            }
            // (amplitude, angle delta) pairs, table $4CCC.
            let pairs: [(i32, i32); 10] = [
                (8, 2), (4, -1), (2, 3), (8, -1), (4, 2),
                (2, 3), (8, -3), (4, 2), (2, 3), (2, -1),
            ];
            let counts: [i32; 10] = [40, 24, 16, 40, 24, 16, 48, 24, 8, 16];
            let mut i = 0;
            while i < 10 {
                let (amp, delta) = pairs[i];
                self.aa_value[i] =
                    (crate::special::ss_sin((self.aa_angle[i] & 0xFF) as u8) * amp) >> 8;
                self.aa_angle[i] = (self.aa_angle[i] + delta) & 0xFFFF;
                groups[i] = (counts[i], self.aa_value[i]);
                i += 1;
            }
            group_count = 10;
        } else {
            if self.offset == 12 {
                self.f718 -= 1;
                let mut sub: i32 = 0x18000;
                let mut i = 0;
                while i < 7 {
                    self.ab[i] -= sub;
                    sub -= 0x2000;
                    i += 1;
                }
            }
            let counts: [i32; 7] = [48, 48, 48, 40, 24, 24, 24];
            let mut i = 0;
            while i < 7 {
                groups[i] = (counts[i], self.ab[i] >> 16);
                i += 1;
            }
            group_count = 7;
        }
        let mut line = (-self.f70c) & 0xFF;
        let mut g = 0;
        while g < group_count {
            let (count, value_b) = groups[g];
            let mut n = 0;
            while n < count {
                crate::gfx::write_hscroll_line(
                    vdp,
                    line as usize,
                    -self.f718,
                    value_b,
                );
                line = (line + 1) & 0xFF;
                n += 1;
            }
            g += 1;
        }
    }
}

// ---------------------------------------------------------- mappings / anim / DPLC
/// Parse sprite mappings at a ROM offset (bounded slice).
pub fn mappings_at(rom: &[u8], off: usize) -> Option<Vec<SpriteFrame>> {
    if off == 0 || off >= rom.len() {
        return None;
    }
    let end = if off + 0x2000 < rom.len() { off + 0x2000 } else { rom.len() };
    parse_mappings(&rom[off..end]).ok()
}

/// Parse animation scripts at a ROM offset. Scripts are
/// truncated at their first terminator command so the last
/// script does not run into following data.
pub fn anim_at(rom: &[u8], off: usize) -> Option<Vec<AnimScript>> {
    if off == 0 || off >= rom.len() {
        return None;
    }
    let end = if off + 0x800 < rom.len() { off + 0x800 } else { rom.len() };
    let mut scripts = parse_anim_scripts(&rom[off..end]).ok()?;
    let mut s = 0;
    while s < scripts.len() {
        let frames = &mut scripts[s].frames;
        let mut i = 0;
        while i < frames.len() {
            let b = frames[i];
            if b >= 0xFA {
                // Keep command (+parameter for FE/FD), drop rest.
                let keep = if b == 0xFE || b == 0xFD { i + 2 } else { i + 1 };
                if keep < frames.len() {
                    frames.truncate(keep);
                }
                break;
            }
            i += 1;
        }
        s += 1;
    }
    Some(scripts)
}

/// One DPLC entry list for a frame: (tile count, source tile).
pub fn dplc_frame(rom: &[u8], frame: usize) -> Vec<(u8, u16)> {
    let mut out: Vec<(u8, u16)> = Vec::new();
    let rel = match u16be(rom, OFF_SONIC_DPLC + (frame % 88) * 2) {
        Some(v) => v as usize,
        None => return out,
    };
    let mut off = OFF_SONIC_DPLC + rel;
    let count = match rom.get(off) {
        Some(&c) => c as usize,
        None => return out,
    };
    off += 1;
    let mut i = 0;
    while i < count && i < 32 {
        match u16be(rom, off) {
            Some(word) => {
                out.push((((word >> 12) as u8) + 1, word & 0x0FFF));
            }
            None => break,
        }
        off += 2;
        i += 1;
    }
    out
}

/// Copy a Sonic DPLC frame's tiles from the uncompressed art
/// into VRAM at tile $780.
pub fn load_sonic_dplc(vdp: &mut Vdp, rom: &[u8], frame: usize) {
    let entries = dplc_frame(rom, frame);
    let mut dest = (crate::gfx::SONIC_TILE_BASE as usize) * 32;
    let mut e = 0;
    while e < entries.len() {
        let (count, src_tile) = entries[e];
        let src = OFF_SONIC_ART + src_tile as usize * 32;
        let bytes = count as usize * 32;
        let mut i = 0;
        while i < bytes {
            if let Some(&b) = rom.get(src + i) {
                vdp.vram[(dest + i) & 0xFFFF] = b;
            }
            i += 1;
        }
        dest += bytes;
        e += 1;
    }
}

// ---------------------------------------------------------- screens
/// Decompress Nemesis art at `off` into VRAM at `vram_addr`.
/// Returns tile count loaded.
pub fn load_nemesis_to_vram(vdp: &mut Vdp, rom: &[u8], off: usize, vram_addr: usize) -> usize {
    match decompress::nemesis_decompress(rom.get(off..).unwrap_or(&[])) {
        Ok((tiles, _)) => {
            let mut i = 0;
            while i < tiles.len() {
                vdp.vram[(vram_addr + i) & 0xFFFF] = tiles[i];
                i += 1;
            }
            tiles.len() / 32
        }
        Err(_) => 0,
    }
}

/// Decompress an Enigma tilemap and write it into a plane.
/// `width_cells` is the map's row width; rows are written
/// starting at plane cell (0, y0). Returns words written.
pub fn load_enigma_map(
    vdp: &mut Vdp,
    rom: &[u8],
    off: usize,
    plane_base: usize,
    width_cells: usize,
    y0: usize,
) -> usize {
    let words = match enigma_words(rom, off) {
        Some(w) => w,
        None => return 0,
    };
    let mut i = 0;
    while i < words.len() {
        let cx = i % width_cells;
        let cy = y0 + i / width_cells;
        if cx < 64 && cy < 32 {
            let addr = plane_base + (cy * 64 + cx) * 2;
            vdp.vram[addr & 0xFFFF] = (words[i] >> 8) as u8;
            vdp.vram[(addr + 1) & 0xFFFF] = (words[i] & 0xFF) as u8;
        }
        i += 1;
    }
    words.len()
}

/// Write a slice of an Enigma tilemap into a plane at cell
/// (x0, y0) with the given row width. The Sega screen uses
/// this twice: words 0-191 are the 24x8 colour-bar map on
/// plane B at (8,10), words 192-1311 the 40x28 logo map on
/// plane A (code at $2E7C-$2EA2).
pub fn load_enigma_map_range(
    vdp: &mut Vdp,
    rom: &[u8],
    off: usize,
    plane_base: usize,
    x0: usize,
    y0: usize,
    width_cells: usize,
    start: usize,
    count: usize,
) -> usize {
    let words = match enigma_words(rom, off) {
        Some(w) => w,
        None => return 0,
    };
    let mut i = 0;
    while i < count && start + i < words.len() {
        let cx = x0 + i % width_cells;
        let cy = y0 + i / width_cells;
        if cx < 64 && cy < 32 {
            let addr = plane_base + (cy * 64 + cx) * 2;
            let word = words[start + i];
            vdp.vram[addr & 0xFFFF] = (word >> 8) as u8;
            vdp.vram[(addr + 1) & 0xFFFF] = (word & 0xFF) as u8;
        }
        i += 1;
    }
    i
}

/// Copy one 8x16 HUD glyph (digit 0-9, 10 colon, 11 'E',
/// 12 blank) from the uncompressed digit art into a VRAM
/// tile slot pair (top tile, bottom tile), as the original
/// HUD update does for its digit sprite pieces.
pub fn load_hud_glyph(vdp: &mut Vdp, rom: &[u8], glyph: u8, dest_tile: u16) {
    let dest = dest_tile as usize * 32;
    let mut i = 0;
    while i < 64 {
        vdp.vram[(dest + i) & 0xFFFF] = 0;
        i += 1;
    }
    if glyph > 11 {
        return;
    }
    let src = OFF_HUD_DIGIT_ART + glyph as usize * 64;
    let mut i = 0;
    while i < 64 {
        if let Some(&b) = rom.get(src + i) {
            vdp.vram[(dest + i) & 0xFFFF] = b;
        }
        i += 1;
    }
}

/// Small lives digit (8x8, one tile) following the HUD glyph
/// block: glyphs 0-9 at +12*64, two tiles per digit pair
/// (even digit top, odd digit bottom in the source layout;
/// capture-proven for '3' in PLAN.md is still pending, so
/// this copies the matching half).
pub fn load_lives_glyph(vdp: &mut Vdp, rom: &[u8], digit: u8, dest_tile: u16) {
    let dest = dest_tile as usize * 32;
    if digit > 9 {
        // Blank slot (12): clear, do not clamp to '9'.
        let mut i = 0;
        while i < 32 {
            vdp.vram[(dest + i) & 0xFFFF] = 0;
            i += 1;
        }
        return;
    }
    let pair = (digit.min(9) / 2) as usize;
    let half = (digit.min(9) % 2) as usize;
    let src = OFF_HUD_DIGIT_ART + 12 * 64 + pair * 64 + half * 32;
    let mut i = 0;
    while i < 32 {
        vdp.vram[(dest + i) & 0xFFFF] = match rom.get(src + i) {
            Some(&b) => b,
            None => 0,
        };
        i += 1;
    }
}

// ---------------------------------------------------------- object attribution
/// Per-object-id (id, mappings offset, gfx word, anim offset).
/// The gfx word is added to mapping piece tile words, as the
/// original does (palette/priority/flip bits included).
///
/// Evidence, in decreasing confidence:
/// * "ram": object slots read from MAME reference-capture RAM
///   dumps (GHZ1/title) — proven for those ids.
/// * "code200": first `move.l #Map,4(a0)` / `move.w #gfx,2(a0)`
///   init pattern within 0x200 bytes of the ObjPtr code entry,
///   with the mappings/anim tables validated by parsing.
/// * "code600": same scan widened to 0x600 bytes (lower
///   confidence; may belong to a sub-object).
/// Anim offsets are the first validated lea target in the
/// same window; several objects share scripts or set frames
/// directly. The column was re-proven against lea ->
/// AnimateSprite ($A718) sites (closeout s.6), which added
/// $82/$85 -> $19A02 and $86 -> $1AA40; objects are not yet
/// driven from these scripts (frame counters in objects.rs).
/// Ids with zero mappings have no validated table (dummy
/// objects 2-7, invisible triggers, boss parts); the renderer
/// falls back to a placeholder sprite for those in real mode.
pub const OBJECT_ATTRIBUTION: &[(u8, usize, u16, usize)] = &[
    (0x01, 0x211e2, 0x0780, 0x13b48), // ram frames=88 anims=31
    (0x02, 0x00000, 0x0000, 0x00000), // dummy object code
    (0x03, 0x00000, 0x0000, 0x00000), // dummy object code
    (0x04, 0x00000, 0x0000, 0x00000), // dummy object code
    (0x05, 0x00000, 0x0000, 0x00000), // dummy object code
    (0x06, 0x00000, 0x0000, 0x00000), // dummy object code
    (0x07, 0x00000, 0x0000, 0x00000), // dummy object code
    (0x08, 0x145cc, 0x4259, 0x145c4), // code200 frames=3 anims=1
    (0x09, 0x211e2, 0x0780, 0x00000), // code200 frames=88 anims=None
    (0x0a, 0x129cc, 0x8348, 0x140b8), // code200 frames=23 anims=15
    (0x0b, 0x11322, 0x43de, 0x00000), // grab pole: no AnimateSprite; $113E2 is $0C anim (v169)
    (0x0c, 0x113f2, 0x4328, 0x113e2), // code200 frames=3 anims=2
    (0x0d, 0x0ed38, 0x0680, 0x0ed1c), // code200 frames=5 anims=4
    (0x0e, 0x0a888, 0x2300, 0x0a704), // code200 ram frames=8 anims=1
    (0x0f, 0x0a7c4, 0x0200, 0x0a712), // code200 frames=4 anims=1
    (0x10, 0x1c5b4, 0x06ca, 0x00000), // code600 frames=4 anims=None
    (0x11, 0x07934, 0x438e, 0x00000), // code200 ram frames=3 anims=None
    (0x12, 0x0e982, 0x0000, 0x0eaf0), // code200 frames=6 anims=2
    (0x13, 0x0b36e, 0x0345, 0x0e4c4), // code200 frames=6 anims=4
    (0x14, 0x0b36e, 0x0345, 0x0e4c4), // code200 frames=6 anims=4
    (0x15, 0x07c48, 0x4380, 0x00000), // code200 frames=3 anims=None
    (0x16, 0x11f9a, 0x03cc, 0x11f82), // code200 frames=6 anims=4
    (0x17, 0x07df8, 0x4398, 0x00000), // code200 frames=8 anims=None
    (0x18, 0x0813c, 0x4000, 0x00000), // code200 ram frames=2 anims=None
    (0x19, 0x085a0, 0x4000, 0x00000), // code200 frames=4 anims=None
    (0x1a, 0x085a0, 0x4000, 0x00000), // code200 ram frames=4 anims=None
    (0x1b, 0x1116c, 0xc300, 0x00000), // code200 frames=6 anims=None
    (0x1c, 0x07934, 0x438e, 0x089d0), // code200 RAMDIFF scan=(0x891c,0x4000) ram frames=3 anims=2
    (0x1d, 0x0891c, 0x4000, 0x089d0), // code200 frames=1 anims=2
    (0x1e, 0x08e62, 0x2302, 0x08e48), // code200 frames=6 anims=1
    (0x1f, 0x09750, 0x0400, 0x0971a), // code200 ram frames=7 anims=8
    (0x20, 0x08e62, 0x2302, 0x00000), // code200 frames=6 anims=None
    (0x21, 0x1c5b4, 0x06ca, 0x00000), // code200 ram frames=4 anims=None
    (0x22, 0x09a36, 0x0444, 0x09a18), // code200 ram frames=6 anims=3
    (0x23, 0x09b06, 0x2444, 0x09a2a), // code200 ram frames=4 anims=2
    (0x24, 0x08ea6, 0x041c, 0x00000), // code200 frames=4 anims=None
    (0x25, 0x09f92, 0x27b2, 0x09f8a), // code600 RAMDIFF scan=(0x9fd2,0x2400) ram frames=8 anims=1
    (0x26, 0x0a58a, 0x0680, 0x0a508), // code200 ram frames=12 anims=10
    (0x27, 0x08ec6, 0x05a0, 0x00000), // code200 ram frames=5 anims=None
    (0x28, 0x0947e, 0x0592, 0x00000), // code600 RAMDIFF scan=(0x94ae,0x580) ram frames=3 anims=None
    (0x29, 0x094ae, 0x2797, 0x0971a), // code200 ram frames=7 anims=8
    (0x2a, 0x089ec, 0x42e8, 0x089d0), // code200 frames=9 anims=2
    (0x2b, 0x0abca, 0x047b, 0x0abb8), // code200 ram frames=2 anims=3
    (0x2c, 0x0ac70, 0x2486, 0x0ac68), // code200 frames=4 anims=1
    (0x2d, 0x0ae5c, 0x04a6, 0x0ae44), // code200 frames=7 anims=4
    (0x2e, 0x0a888, 0x0680, 0x0a704), // code600 frames=8 anims=1
    (0x2f, 0x0b2d4, 0xc000, 0x00000), // code200 frames=3 anims=None
    (0x30, 0x00000, 0x0000, 0x00000), // code600 frames=None anims=None
    (0x31, 0x00000, 0x0000, 0x00000), // code600 frames=None anims=None
    (0x32, 0x0bea4, 0x4513, 0x00000), // code200 frames=4 anims=None
    (0x33, 0x0c2e6, 0x42b8, 0x00000), // code200 frames=2 anims=None
    (0x34, 0x0c9e6, 0x8580, 0x00000), // code200 RAMDIFF scan=(0xcba4,0x855e) ram frames=12 anims=None
    (0x35, 0x0b36e, 0x0345, 0x0b2cc), // code200 frames=6 anims=1
    (0x36, 0x0cfe8, 0x051b, 0x00000), // code200 ram frames=6 anims=None
    (0x37, 0x09f92, 0x27b2, 0x09f8a), // ring art shared with 0x25 (scan found giant ring)
    (0x38, 0x143b2, 0x0541, 0x1434c), // code200 frames=8 anims=5
    (0x39, 0x0cba4, 0x855e, 0x00000), // code200 frames=4 anims=None
    (0x3a, 0x00000, 0x0000, 0x00000), // code600 frames=None anims=None
    (0x3b, 0x0d10e, 0x63d0, 0x00000), // code200 ram frames=1 anims=None
    (0x3c, 0x0d2b6, 0x450f, 0x00000), // code200 frames=3 anims=None
    (0x3d, 0x17dd4, 0x046c, 0x17cbc), // code600 frames=8 anims=12
    (0x3e, 0x1ad74, 0x049d, 0x1ad6c), // code200 frames=7 anims=2
    (0x3f, 0x00000, 0x05a0, 0x00000), // code600 frames=None anims=None
    (0x40, 0x0f7a0, 0x04f0, 0x0f782), // code200 ram frames=7 anims=3
    (0x41, 0x0dd1a, 0x2523, 0x0dcfe), // code200 RAMDIFF scan=(0xdd1a,0x523) ram frames=6 anims=2
    (0x42, 0x0df42, 0x049b, 0x0df1a), // code200 ram frames=11 anims=5
    (0x43, 0x0e1a2, 0x04b8, 0x0e18a), // code200 frames=5 anims=3
    (0x44, 0x0e250, 0x434c, 0x0e4c4), // code200 ram frames=3 anims=4
    (0x45, 0x0bea4, 0x4513, 0x00000), // code600 frames=4 anims=None
    (0x46, 0x0e904, 0x4000, 0x00000), // code200 frames=1 anims=None
    (0x47, 0x0eb00, 0x0380, 0x0eaf0), // code200 frames=3 anims=2
    (0x48, 0x17dd4, 0x046c, 0x00000), // code200 frames=8 anims=None
    (0x49, 0x0d2b6, 0x450f, 0x00000), // code200 frames=3 anims=None
    (0x4a, 0x1446c, 0x0541, 0x14456), // code200 frames=8 anims=1
    (0x4b, 0x09fd2, 0x2400, 0x00000), // code200 frames=4 anims=None
    (0x4c, 0x0f24a, 0xe3a8, 0x0f214), // code200 frames=20 anims=6
    (0x4d, 0x0f24a, 0x63a8, 0x0f214), // ROM $EEC0 geyser column init
    (0x4e, 0x0f52e, 0x63a8, 0x0f242), // ROM $F076 lava wall map/gfx (was $4F's $F210/$04F0); anim $F242 frames 0-3 dur9, child frame4
    (0x4f, 0x0f92e, 0x247b, 0x0f91c), // code200 frames=6 anims=2
    (0x50, 0x0f92e, 0x247b, 0x0f91c), // code200 frames=6 anims=2
    (0x51, 0x0fdd4, 0x42b8, 0x00000), // code200 frames=2 anims=None
    (0x52, 0x1004a, 0x42b8, 0x00000), // code200 frames=5 anims=None
    (0x53, 0x08746, 0x42b8, 0x00000), // code200 frames=4 anims=None
    (0x54, 0x0f210, 0x04f0, 0x0f782), // code200 frames=1 anims=3
    (0x55, 0x1023e, 0x84b8, 0x1022a), // code200 frames=4 anims=3
    (0x56, 0x10700, 0x4000, 0x00000), // code200 frames=8 anims=None
    (0x57, 0x10956, 0x03ba, 0x00000), // code200 frames=1 anims=None
    (0x58, 0x10aa0, 0x0396, 0x00000), // code200 frames=3 anims=None
    (0x59, 0x10d48, 0x4000, 0x00000), // code200 frames=1 anims=None
    (0x5a, 0x10e82, 0x4000, 0x00000), // code200 frames=1 anims=None
    (0x5b, 0x11096, 0x83cc, 0x00000), // code200 frames=1 anims=None
    (0x5c, 0x11096, 0x83cc, 0x00000), // code200 frames=1 anims=None
    (0x5d, 0x11610, 0x43a0, 0x00000), // code200 frames=5 anims=None
    (0x5e, 0x119a4, 0x0374, 0x00000), // code200 frames=4 anims=None
    (0x5f, 0x11c28, 0x0400, 0x11c08), // code200 frames=12 anims=5
    (0x60, 0x11ee4, 0x0429, 0x11ed6), // code200 frames=4 anims=2
    (0x61, 0x121c2, 0x43e6, 0x00000), // code200 frames=4 anims=None
    (0x62, 0x12318, 0x42e9, 0x00000), // code200 frames=4 anims=None
    (0x63, 0x1267c, 0x43f6, 0x00000), // code200 frames=5 anims=None
    (0x64, 0x129cc, 0x8348, 0x1299c), // code200 frames=23 anims=7
    (0x65, 0x12b54, 0x4259, 0x12b4c), // code200 frames=12 anims=1
    (0x66, 0x15292, 0x4348, 0x00000), // ROM $150E4 wheel init frames=17
    (0x67, 0x15686, 0xc344, 0x00000), // code200 frames=1 anims=None
    (0x68, 0x00000, 0x0000, 0x00000), // ROM $1568E invisible conveyor zone, no art
    (0x69, 0x158e0, 0x4492, 0x158a4), // code200 frames=3 anims=4
    (0x6a, 0x15b98, 0x43b5, 0x00000), // code200 frames=4 anims=None
    (0x6b, 0x15f68, 0x22c0, 0x00000), // code200 frames=5 anims=None
    (0x6c, 0x1612a, 0x44c3, 0x16116), // code200 frames=4 anims=2
    (0x6d, 0x0e5f4, 0x83d9, 0x0e5bc), // code200 frames=22 anims=4
    (0x6e, 0x161e0, 0x047e, 0x161c8), // code200 frames=6 anims=2
    (0x6f, 0x1593a, 0x04df, 0x1648a), // code200 frames=5 anims=2
    (0x70, 0x16628, 0x42f0, 0x00000), // code200 frames=1 anims=None
    (0x71, 0x114b6, 0x8680, 0x00000), // code200 frames=3 anims=None
    (0x72, 0x16d6e, 0x22b0, 0x00000), // code600 frames=24 anims=None
    (0x73, 0x17dd4, 0x246c, 0x17cbc), // code600 frames=8 anims=12
    (0x74, 0x0b36e, 0x0345, 0x0e4c4), // code200 frames=6 anims=4
    (0x75, 0x17dd4, 0x246c, 0x17cbc), // code600 frames=8 anims=12
    (0x76, 0x19a34, 0x0400, 0x00000), // code200 frames=11 anims=None
    (0x77, 0x00000, 0x0000, 0x17cbc), // code600 frames=None anims=12
    (0x78, 0x16d6e, 0x22b0, 0x00000), // code200 frames=24 anims=None
    (0x79, 0x170f8, 0x07a0, 0x00000), // code200 ram frames=4 anims=None
    (0x7a, 0x17dd4, 0x246c, 0x17cbc), // code600 frames=8 anims=12
    (0x7b, 0x119e6, 0x0518, 0x00000), // code200 frames=2 anims=None
    (0x7c, 0x0a074, 0x2462, 0x00000), // code200 frames=8 anims=None
    (0x7d, 0x17248, 0x84b6, 0x00000), // code200 frames=4 anims=None
    (0x7e, 0x00000, 0x0000, 0x00000), // code600 frames=None anims=None
    (0x7f, 0x0cfe8, 0x051b, 0x00000), // code600 frames=6 anims=None
    (0x80, 0x05056, 0x8500, 0x05048), // code200 frames=8 anims=1
    (0x81, 0x211e2, 0x0780, 0x05048), // code200 frames=88 anims=1
    (0x82, 0x19a34, 0x0400, 0x19a02), // code200 frames=11 anims=lea $198FE -> AnimateSprite (closeout s.6)
    (0x83, 0x00000, 0x0000, 0x00000), // code600 frames=None anims=None
    (0x84, 0x1a676, 0x0300, 0x00000), // code200 frames=12 anims=None
    (0x85, 0x17d0c, 0x0400, 0x19a02), // code600 frames=13 anims=lea -> AnimateSprite (closeout s.6)
    (0x86, 0x1aa56, 0x0300, 0x1aa40), // code200 frames=4 anims=lea -> AnimateSprite (closeout s.6)
    (0x87, 0x05680, 0x03e1, 0x05516), // code200 frames=8 anims=3
    (0x88, 0x0577a, 0x03c5, 0x00000), // code200 frames=1 anims=None
    (0x89, 0x057b2, 0x05c5, 0x00000), // code200 frames=1 anims=None
    (0x8a, 0x172e2, 0x00a6, 0x00000), // code200 RAMDIFF scan=(0x172e2,0x5a0) ram frames=11 anims=None
    (0x8b, 0x05bbc, 0x03e1, 0x05aa2), // code200 frames=8 anims=3
    (0x8c, 0x00000, 0x0000, 0x00000), // code600 frames=None anims=None
];

pub fn attribution(id: u8) -> Option<(usize, u16, usize)> {
    if id == 0 || id as usize > OBJECT_ATTRIBUTION.len() {
        return None;
    }
    let entry = OBJECT_ATTRIBUTION[(id - 1) as usize];
    if entry.0 != id {
        return None;
    }
    Some((entry.1, entry.2, entry.3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_parse_flips_and_remember() {
        // x=0x0123, y-word 0x4080 (flip X, y=0x80), id 0xA5
        // (remember + 0x25), subtype 0x10.
        let data: [u8; 6] = [0x01, 0x23, 0x40, 0x80, 0xA5, 0x10];
        let p = parse_object_placement(&data).unwrap();
        assert_eq!(p.x, 0x0123);
        assert_eq!(p.y, 0x80);
        assert!(p.flip_x);
        assert!(!p.flip_y);
        assert!(p.remember);
        assert_eq!(p.id, 0x25);
        assert_eq!(p.subtype, 0x10);
        // Flip Y is bit 15 (ceiling springs/spikes).
        let data2: [u8; 6] = [0x00, 0x10, 0x81, 0x00, 0x41, 0x00];
        let p2 = parse_object_placement(&data2).unwrap();
        assert!(p2.flip_y);
        assert!(!p2.flip_x);
        assert_eq!(p2.y, 0x100);
        assert!(parse_object_placement(&[0u8; 5]).is_none());
    }

    #[test]
    fn play_to_rom_mapping() {
        assert_eq!(play_to_rom(0, 0), (0, 0)); // GHZ1
        assert_eq!(play_to_rom(1, 0), (2, 0)); // MZ1
        assert_eq!(play_to_rom(2, 0), (4, 0)); // SYZ1
        assert_eq!(play_to_rom(3, 0), (1, 0)); // LZ1
        assert_eq!(play_to_rom(4, 0), (3, 0)); // SLZ1
        assert_eq!(play_to_rom(5, 0), (5, 0)); // SBZ1
        assert_eq!(play_to_rom(5, 2), (1, 3)); // SBZ3 = LZ4
        assert_eq!(play_to_rom(6, 0), (5, 2)); // FZ = SBZ3
        assert_eq!(rom_slot(5, 2), 7);
        assert_eq!(rom_slot(6, 0), 22);
    }

    #[test]
    fn attribution_table_shape() {
        assert_eq!(OBJECT_ATTRIBUTION.len(), 140);
        let mut i = 0;
        while i < OBJECT_ATTRIBUTION.len() {
            assert_eq!(OBJECT_ATTRIBUTION[i].0 as usize, i + 1);
            i += 1;
        }
        let ring = attribution(0x25).unwrap();
        assert_eq!(ring.0, 0x9F92);
        assert_eq!(ring.1, 0x27B2);
        assert!(attribution(0).is_none());
        assert!(attribution(200).is_none());
        // Closeout s.6 additions (lea -> AnimateSprite).
        assert_eq!(attribution(0x82).unwrap().2, 0x19A02);
        assert_eq!(attribution(0x85).unwrap().2, 0x19A02);
        assert_eq!(attribution(0x86).unwrap().2, 0x1AA40);
    }

    #[test]
    fn dac_driver_decode_synthetic() {
        // Synthetic driver image (invented bytes): delta
        // table at +$22, sample table at +$D6, data at $EE.
        let mut driver = vec![0u8; 0x120];
        let deltas: [i8; 16] = [0, 1, 2, 4, 8, 16, 32, 64, -128, -1, -2, -4, -8, -16, -32, -64];
        let mut i = 0;
        while i < 16 {
            driver[0x22 + i] = deltas[i] as u8;
            i += 1;
        }
        // Three entries: ptr $EE len 2 rate 23; ptr $F0 len 1
        // rate 1; ptr $F1 len 1 rate 27 (little-endian).
        let entries: [(u16, u16, u8); 3] = [(0xEE, 2, 23), (0xF0, 1, 1), (0xF1, 1, 27)];
        let mut e = 0;
        while e < 3 {
            let base = 0xD6 + e * 8;
            driver[base] = (entries[e].0 & 0xFF) as u8;
            driver[base + 1] = (entries[e].0 >> 8) as u8;
            driver[base + 2] = (entries[e].1 & 0xFF) as u8;
            driver[base + 3] = (entries[e].1 >> 8) as u8;
            driver[base + 4] = entries[e].2;
            e += 1;
        }
        driver[0xEE] = 0x79; // +64, -1
        driver[0xEF] = 0x80; // -128, 0
        driver[0xF0] = 0x11; // +1, +1
        driver[0xF1] = 0x99; // -1, -1
        let samples = decode_dac_driver(&driver);
        assert_eq!(samples.len(), 3);
        assert_eq!(samples[0].id, 0x81);
        // Accumulator starts $80: 128+64, -1, -128 (wrap), 0.
        assert_eq!(samples[0].pcm, vec![192, 191, 63, 63]);
        assert_eq!(samples[0].rate_hz, 8135);
        assert_eq!(samples[1].id, 0x82);
        assert_eq!(samples[1].pcm, vec![129, 130]);
        assert_eq!(samples[1].rate_hz, 23244);
        assert_eq!(samples[2].id, 0x83);
        assert_eq!(samples[2].pcm, vec![127, 126]);
        assert_eq!(samples[2].rate_hz, 7275);
        // Truncated / empty drivers yield no samples.
        assert!(decode_dac_driver(&[]).is_empty());
        assert!(dac_samples(&[]).is_empty());
    }

    #[test]
    fn animal_params_synthetic_tables() {
        // Synthetic ROM image with invented table values at
        // the real offsets.
        let mut rom = vec![0u8; 0x9100];
        // Zone types: GHZ [0,5], LZ [2,3], rest zero.
        rom[OFF_ANIMAL_ZONE_TYPES] = 0;
        rom[OFF_ANIMAL_ZONE_TYPES + 1] = 5;
        rom[OFF_ANIMAL_ZONE_TYPES + 2] = 2;
        rom[OFF_ANIMAL_ZONE_TYPES + 3] = 3;
        // Type 5 entry: xvel -$300, yvel -$400, map $947E.
        let base = OFF_ANIMAL_TYPE_TABLE + 5 * 8;
        rom[base] = 0xFD;
        rom[base + 1] = 0x00;
        rom[base + 2] = 0xFC;
        rom[base + 3] = 0x00;
        rom[base + 6] = 0x94;
        rom[base + 7] = 0x7E;
        let p = animal_params(&rom, 0, 0, true).unwrap();
        assert_eq!(p.animal_type, 5);
        assert_eq!(p.xvel, -0x300);
        assert_eq!(p.yvel, -0x400); // initial pop
        assert_eq!(p.bounce_yvel, -0x400);
        assert_eq!(p.map_off, 0x947E);
        assert_eq!(p.gfx_word, 0x592); // odd type
        // Even type gfx $580 (type 0 entry left zeroed).
        let p0 = animal_params(&rom, 0, 0, false).unwrap();
        assert_eq!(p0.animal_type, 0);
        assert_eq!(p0.gfx_word, 0x580);
        // Subtype 18 (index 8): vel (-$280,-$380), map $9496,
        // gfx $593, invented here at the table offsets.
        let vbase = OFF_ANIMAL_SUB_VEL + 8 * 4;
        rom[vbase] = 0xFD;
        rom[vbase + 1] = 0x80;
        rom[vbase + 2] = 0xFC;
        rom[vbase + 3] = 0x80;
        rom[OFF_ANIMAL_SUB_MAP + 8 * 4 + 2] = 0x94;
        rom[OFF_ANIMAL_SUB_MAP + 8 * 4 + 3] = 0x96;
        rom[OFF_ANIMAL_SUB_GFX + 8 * 2] = 0x05;
        rom[OFF_ANIMAL_SUB_GFX + 8 * 2 + 1] = 0x93;
        let p18 = animal_params(&rom, 18, 0, false).unwrap();
        assert_eq!(p18.xvel, -0x280);
        assert_eq!(p18.yvel, -0x380);
        assert_eq!(p18.map_off, 0x9496);
        assert_eq!(p18.gfx_word, 0x593);
        // Out-of-range subtype/zone.
        assert!(animal_params(&rom, 1, 0, false).is_none());
        assert!(animal_params(&rom, 0, 6, false).is_none());
    }
}

// --- dev-tools Clone impls (Task B planner) ---
// Manual impls (no derive in the guest), cfg-gated:
// the shipped guest build never enables dev-tools,
// so these do not exist in the package. They let the
// dev harness clone engine state for lookahead search.
#[cfg(feature = "dev-tools")]
impl Clone for LevelHeader {
    fn clone(&self) -> LevelHeader {
        LevelHeader {
            plc1: self.plc1.clone(),
            art_ptr: self.art_ptr.clone(),
            plc2: self.plc2.clone(),
            blk16_ptr: self.blk16_ptr.clone(),
            blk256_ptr: self.blk256_ptr.clone(),
            music: self.music.clone(),
            palette: self.palette.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for Placement {
    fn clone(&self) -> Placement {
        Placement {
            x: self.x.clone(),
            y: self.y.clone(),
            flip_x: self.flip_x.clone(),
            flip_y: self.flip_y.clone(),
            remember: self.remember.clone(),
            id: self.id.clone(),
            subtype: self.subtype.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for LoadedLevel {
    fn clone(&self) -> LoadedLevel {
        LoadedLevel {
            level: self.level.clone(),
            placements: self.placements.clone(),
            start_x: self.start_x.clone(),
            start_y: self.start_y.clone(),
            header: self.header.clone(),
            rom_zone: self.rom_zone.clone(),
            rom_act: self.rom_act.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for DacSample {
    fn clone(&self) -> DacSample {
        DacSample {
            id: self.id.clone(),
            pcm: self.pcm.clone(),
            rate_hz: self.rate_hz.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for AnimalParams {
    fn clone(&self) -> AnimalParams {
        AnimalParams {
            animal_type: self.animal_type.clone(),
            xvel: self.xvel.clone(),
            yvel: self.yvel.clone(),
            bounce_yvel: self.bounce_yvel.clone(),
            map_off: self.map_off.clone(),
            gfx_word: self.gfx_word.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for SsBlock {
    fn clone(&self) -> SsBlock {
        SsBlock {
            frame: self.frame.clone(),
            map: self.map.clone(),
            gfx: self.gfx.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for SsBg {
    fn clone(&self) -> SsBg {
        SsBg {
            steps: self.steps.clone(),
            offsets: self.offsets.clone(),
            pal_cycle_a: self.pal_cycle_a.clone(),
            pal_cycle_b: self.pal_cycle_b.clone(),
            index: self.index.clone(),
            timer: self.timer.clone(),
            offset: self.offset.clone(),
            reg2: self.reg2.clone(),
            reg4: self.reg4.clone(),
            vscroll_a: self.vscroll_a.clone(),
            palette: self.palette.clone(),
            palette_disp: self.palette_disp.clone(),
            f718: self.f718.clone(),
            f70c: self.f70c.clone(),
            f618: self.f618.clone(),
            aa_angle: self.aa_angle.clone(),
            aa_value: self.aa_value.clone(),
            ab: self.ab.clone(),
        }
    }
}
