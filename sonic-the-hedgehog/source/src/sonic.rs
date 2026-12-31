// Sonic the Hedgehog engine: game flow, level play, object
// interaction, rendering into the VDP model, and audio
// sequencing. Original Rust reimplementation of documented
// behavior; no 68000/Z80 emulation, no translated assembly,
// no bundled game data.
//
// Data binding status (see PLAN.md binding record): with a
// ROM supplied, levels/art/palettes/music/SFX/demos/special
// stages/Sega+title screens load from the ROM at runtime via
// romdata.rs (REV00 semantics, including the spike bug).
// Without a ROM, gameplay runs on the synthetic demo level +
// synthetic SMPS music built in code, clearly labeled; the
// synthetic baselines (no-ROM/scene framehashes) are pinned
// by tests. Known gaps are documented in PLAN.md (SEGA
// chant, loop-chunk swapping, water levels, boss art, HUD
// digit glyph source). DAC drum samples are decoded from
// the ROM Z80 driver at runtime (romdata::dac_samples).

use crate::config::Config;
use crate::decompress;
use crate::flow::{self, DemoPlayer, Flow, ScoreTracker, Tally};
use crate::gfx;
use crate::input::PadState;
use crate::level::{self, Camera, Level, PaletteCycle};
use crate::objects::{self, AnimScript, ObjCtx, ObjEvent, ObjectManager, RespawnTable, SpriteFrame};
use crate::romdata;
use crate::player::{PadInput, Player};
use crate::psg::Psg;
use crate::smps::Smps;
use crate::special::{self, SpecialStage};
use crate::vdp::{DmaQueue, Vdp};
use crate::video::{FrameBuffer, SCREEN_H, SCREEN_W};
use crate::ym2612::Ym2612;
use crate::zones::{self, Boss, LevelEvent};

pub const ROM_MIN_BYTES: usize = 256 * 1024;
pub const ROM_MAX_BYTES: usize = 4 * 1024 * 1024;

pub struct RomHeader {
    pub console: [u8; 16],
    pub domestic_title: [u8; 48],
    pub serial: [u8; 14],
    pub checksum_stored: u16,
    pub checksum_computed: u16,
}

impl RomHeader {
    pub fn checksum_ok(&self) -> bool {
        self.checksum_stored == self.checksum_computed
    }

    pub fn revision(&self) -> Option<u8> {
        let hi = self.serial[12];
        let lo = self.serial[13];
        if hi >= b'0' && hi <= b'9' && lo >= b'0' && lo <= b'9' {
            Some((hi - b'0') * 10 + (lo - b'0'))
        } else {
            None
        }
    }
}

fn read_u16_be(rom: &[u8], offset: usize) -> u16 {
    ((rom[offset] as u16) << 8) | (rom[offset + 1] as u16)
}

pub fn parse_header(rom: &[u8]) -> Result<RomHeader, &'static str> {
    if rom.len() < ROM_MIN_BYTES {
        return Err("ROM too small");
    }
    if rom.len() > ROM_MAX_BYTES {
        return Err("ROM too large");
    }
    if rom.len() % 2 != 0 {
        return Err("ROM length is odd");
    }
    let mut console = [0u8; 16];
    console.copy_from_slice(&rom[0x100..0x110]);
    let is_genesis = &console[0..4] == b"SEGA"
        && (&console[5..10] == b"GENES" || &console[5..9] == b"MEGA");
    if !is_genesis {
        return Err("not a Genesis/Mega Drive ROM (no SEGA header)");
    }
    let mut domestic_title = [0u8; 48];
    domestic_title.copy_from_slice(&rom[0x120..0x150]);
    let mut serial = [0u8; 14];
    serial.copy_from_slice(&rom[0x180..0x18e]);
    let checksum_stored = read_u16_be(rom, 0x18e);
    let mut sum: u32 = 0;
    let mut offset: usize = 0x200;
    while offset + 1 < rom.len() {
        sum = sum.wrapping_add(read_u16_be(rom, offset) as u32);
        offset = offset + 2;
    }
    Ok(RomHeader {
        console: console,
        domestic_title: domestic_title,
        serial: serial,
        checksum_stored: checksum_stored,
        checksum_computed: (sum & 0xffff) as u16,
    })
}

// Adapter: Level as the player's collision source.
struct LevelGround<'a> {
    level: &'a Level,
}

impl<'a> crate::player::Ground for LevelGround<'a> {
    fn floor_dist(&self, x: i32, y: i32, layer: u8) -> (i32, u8) {
        self.level.floor_dist(x, y, layer)
    }
    fn ceil_dist(&self, x: i32, y: i32, layer: u8) -> (i32, u8) {
        self.level.ceil_dist(x, y, layer)
    }
    fn wall_dist_left(&self, x: i32, y: i32, layer: u8) -> i32 {
        self.level.wall_dist_left(x, y, layer)
    }
    fn wall_dist_right(&self, x: i32, y: i32, layer: u8) -> i32 {
        self.level.wall_dist_right(x, y, layer)
    }
    fn wall_angle(&self, x: i32, y: i32, _layer: u8) -> u8 {
        self.level.wall_angle(x, y)
    }
    fn wall_sensor(&self, x: i32, y: i32, left: bool, _layer: u8) -> (i32, u8) {
        self.level.wall_sensor(x, y, left)
    }
    fn air_wall_sensor(&self, x: i32, y: i32, left: bool, _layer: u8) -> (i32, u8) {
        self.level.wall_sensor_sides(x, y, left)
    }
    fn floor_sensor(&self, x: i32, y: i32, up: bool, _layer: u8) -> (i32, u8) {
        self.level.floor_sensor(x, y, up)
    }
    fn ceil_sensor(&self, x: i32, y: i32, _layer: u8) -> (i32, u8) {
        self.level.ceil_sensor(x, y)
    }
    fn solid_at(&self, x: i32, y: i32, layer: u8) -> bool {
        self.level.solid_at(x, y, layer)
    }
}

pub struct Placement {
    pub id: u8,
    pub x: i32,
    pub y: i32,
    pub subtype: u8,
    pub remember: bool,
    pub flip_x: bool,
    pub flip_y: bool,
    pub slot: i32,
    pub done: bool,
    /// Object-x window delete ($F6AC) while the
    /// placement column is still in window: do not
    /// reload until the placement leaves the window
    /// (ObjPosLoad loads on column entry only).
    pub suppress: bool,
}

/// Ending scene state (ROM mode $18, v176 lane E
/// capture-pinned): script stage $F7D7, $87 controller
/// sub $25 / timer $30 / anim fields $1A-$1E, $88
/// emerald orbit children, $89 text slide, palette
/// fade-to-white phase ($FE02) and redraw stall.
pub struct EndingState {
    pub stage: u8,
    pub sub: u8,
    pub timer: i32,
    pub frame: u8,
    pub anim: u8,
    pub anim_prev: u8,
    pub anim_idx: u8,
    pub anim_timer: i8,
    pub emeralds: bool,
    pub pose: bool,
    // $88 children: angle word $26, radius word $3C,
    // step word $3E, centre $38/$3A, pos $8/$C.
    pub orbit: [(i32, i32, i32, i32, i32, i32, i32); 6],
    pub orbit_active: bool,
    pub orbit_spawned: bool,
    // $89 text slide.
    pub text_active: bool,
    pub text_x: i32,
    pub text_sub: u8,
    pub text_timer: i32,
    // 0 = none, 1 = fade to white, 2 = redraw stall.
    pub fade_phase: u8,
    pub fade_counter: i32,
    pub stall: i32,
    // v177 lane E: ROM $FE04 main/fade-loop counter
    // (frozen in redraw stall), PalCycle call count
    // (main loop only), and GHZ BG accumulators
    // $F708/$F710 seeded at load camera x ($61EC).
    pub tick: i32,
    pub pal_tick: i32,
    pub bg1_16: i32,
    pub bg2_16: i32,
    pub prev_camx: i32,
}

impl Clone for EndingState {
    fn clone(&self) -> EndingState {
        EndingState {
            stage: self.stage,
            sub: self.sub,
            timer: self.timer,
            frame: self.frame,
            anim: self.anim,
            anim_prev: self.anim_prev,
            anim_idx: self.anim_idx,
            anim_timer: self.anim_timer,
            emeralds: self.emeralds,
            pose: self.pose,
            orbit: self.orbit,
            orbit_active: self.orbit_active,
            orbit_spawned: self.orbit_spawned,
            text_active: self.text_active,
            text_x: self.text_x,
            text_sub: self.text_sub,
            text_timer: self.text_timer,
            fade_phase: self.fade_phase,
            fade_counter: self.fade_counter,
            stall: self.stall,
            tick: self.tick,
            pal_tick: self.pal_tick,
            bg1_16: self.bg1_16,
            bg2_16: self.bg2_16,
            prev_camx: self.prev_camx,
        }
    }
}

impl EndingState {
    fn new(emeralds: bool) -> EndingState {
        EndingState {
            stage: 0,
            sub: 0,
            timer: 0,
            frame: 3,
            anim: 5,
            anim_prev: 5,
            anim_idx: 0,
            anim_timer: 0,
            emeralds: emeralds,
            pose: false,
            orbit: [(0, 0, 0, 0, 0, 0, 0); 6],
            orbit_active: false,
            orbit_spawned: false,
            text_active: false,
            text_x: -32,
            text_sub: 0,
            text_timer: 0,
            fade_phase: 0,
            fade_counter: 0,
            stall: 0,
            tick: 0,
            pal_tick: 0,
            bg1_16: 0,
            bg2_16: 0,
            prev_camx: 0,
        }
    }
}

pub struct Sonic {
    pub rom: Vec<u8>,
    pub header: RomHeader,
    pub pad: PadState,
    pub fb: FrameBuffer,
    pub frame: u64,
    pub vdp: Vdp,
    pub dma_queue: DmaQueue,
    pub ram: Vec<u8>,
    pub flow: Flow,
    pub player: Player,
    pub objects: ObjectManager,
    pub placements: Vec<Placement>,
    pub respawn: RespawnTable,
    pub level: Option<Level>,
    pub camera: Camera,
    pub bg_scroll: level::BgScroll,
    pub score: ScoreTracker,
    pub tally: Option<Tally>,
    pub special: Option<SpecialStage>,
    pub ss_bg: Option<romdata::SsBg>,
    pub boss: Option<Boss>,
    pub ym: Ym2612,
    pub psg: Psg,
    pub smps: Smps,
    pub audio_out: Vec<i16>,
    pub config: Config,
    pub demo: Option<DemoPlayer>,
    pub demo_timer: u16,
    pub ss_demo_delay: u16,
    pub water_target: i32,
    pub water_current: i32,
    pub water_stage: u8,
    pub chant_pos: i32,
    fade_base: [u16; 64],
    pub act_frames: u64,
    pub checkpoint: Option<(i32, i32)>,
    /// DynScrResize stage + boundary targets saved at
    /// lamppost, restored on respawn (MZ1 bottom
    /// lamppost y1356 is below the initial death line).
    pub checkpoint_dyn: Option<(u8, [i32; 4])>,
    /// BG accumulator high words ($F708/$F70C) saved at
    /// lamppost touch ($FE40-$FE4E), restored on respawn
    /// (ROM $1704C, v170 lane C).
    pub checkpoint_bg: Option<(i32, i32)>,
    /// Transient: level entry is an attract demo, so the
    /// $37AE level-entry fade is skipped (demo flag
    /// $FFF0 negative).
    level_entry_demo: bool,
    /// SBZ2 $72 tube transport in progress (ROM $16668).
    pub teleport: Option<TeleportState>,
    pub palette_cycle: PaletteCycle,
    /// PalCycle $193E state (v130): LZ conveyor
    /// counter $F650 (0..2, direction by $F7C0),
    /// SBZ conveyor counter $F632 + timer $F634,
    /// SBZ table-entry timers/steps $F650 pairs.
    pal_lz_counter: u8,
    pal_sbz_counter: u8,
    pal_sbz_timer: i16,
    pal_sbz_timers: [i16; 9],
    pal_sbz_steps: [u8; 9],
    pub level_events: Vec<LevelEvent>,
    /// Dynamic level boundaries: target [left, right,
    /// top, bottom]; the level's boundary_* fields are
    /// the current values, easing toward the targets
    /// 2 px/frame (capture RAM $F720-$F72E: target
    /// bottom jumps, current follows +2/frame).
    pub boundary_targets: [i32; 4],
    pub dyn_event_stage: u8,
    pub death_timer: u16,
    pub act_clear_timer: u16,
    pub music_mode: u8,
    /// Frames until delayed zone-song load (ROM load
    /// gap 29f, v171 lane C measured); 0 = none.
    level_music_delay: u16,
    pub debug_placement: bool,
    pub debug_object_id: u8,
    pub rng: u32,
    prev_bits: u8,
    tilemap_cam_cell: (i32, i32),
    hud_cache: (u32, u64, u16, i16, bool),
    events: Vec<ObjEvent>,
    audio_buf: Vec<i32>,
    return_zone: u8,
    return_act: u8,
    /// Special stage currently being played (emerald bit).
    ss_stage: u8,
    /// Signpost passed with giant-ring eligibility:
    /// frames remaining to enter the ring before the
    /// act-clear tally takes over (-1 = not pending).
    exit_pending: i32,
    /// Video-domain oscillators ($FFFE60): value/speed/
    /// half-period timer per oscillator.
    osc_val: [i32; 8],
    osc_speed: [i32; 8],
    osc_timer: [i32; 8],
    osc_age: i32,
    /// Square-orbit oscillators entries 10-13
    /// ($FE88/$FE8C/$FE90/$FE94, ROM init $4118
    /// table $412C, update $4176 accel/threshold
    /// table $41C6): value word, speed word,
    /// direction bit (init $FE5E=$007C sets
    /// entries 9-13). v125.
    osc_sq_val: [i32; 4],
    osc_sq_speed: [i32; 4],
    osc_sq_dir: [bool; 4],
    /// Circling-platform oscillators entries 8/9
    /// ($FE80/$FE84, ROM init $412C value $0080
    /// speed0, update $4176 accel2/threshold80,
    /// dir $FE5E=$007C: entry8 clear, entry9 set).
    /// $5A mover $10DEC (v132).
    osc_circ_val: [i32; 2],
    osc_circ_speed: [i32; 2],
    osc_circ_dir: [bool; 2],
    /// Player y raw at start of tick_level player update,
    /// for vertical-spring push fraction (SYZ pf797).
    pre_player_y: i32,
    exit_signpost_x: i32,
    // Real-ROM binding state.
    pub real_level: bool,
    level_music_id: u8,
    current_music_id: u8,
    music_restore_timer: u16,
    screen_loaded: u8,
    sonic_mappings: Option<Vec<SpriteFrame>>,
    sonic_anim: Option<Vec<AnimScript>>,
    hud_mappings: Option<Vec<SpriteFrame>>,
    presents_mappings: Option<Vec<SpriteFrame>>,
    title_sonic_mappings: Option<Vec<SpriteFrame>>,
    card_mappings: Option<Vec<SpriteFrame>>,
    obj_mappings: Vec<Option<Vec<SpriteFrame>>>,
    obj_anim: Vec<Option<Vec<AnimScript>>>,
    // Animal mappings cache keyed by mappings offset: the
    // animal type selects one of three tables, so the
    // per-id cache above cannot hold them (closeout s.4).
    animal_mappings: Vec<(usize, Vec<SpriteFrame>)>,
    sonic_dplc_frame: i32,
    // Animal art (PLC 2 + PLC 21+zone) is queued by the
    // title-card object when the card finishes/off-screen,
    // overwriting the card art at tile $580; loaded once
    // per level when the card is gone (timer 318).
    animal_art_loaded: bool,
    // Frames since level start (real mode): card phase
    // frozen until card_frames() (zone-dependent,
    // 213-231), card slides out and is gone by
    // card_frames()+120. Capture-derived, PLAN.md.
    title_card_timer: u16,
    // Animated level art sets (AnimateLevelGfx): per set
    // (src, vram_dest, tiles, frame_bytes, mask, reload,
    // counter, timer, seq_kind). seq_kind 0 = counter&mask,
    // 1 = pingpong [0,1,2,1] with long hold (GHZ flowers).
    anim_sets: Vec<(usize, usize, usize, usize, u8, i16, u8, i16, u8, i16)>,
    // Giant-ring art stream $F7BE (ROM $1C510, v133):
    // bytes remaining, $C40 down to 0 in $1C0 chunks.
    giant_stream: i32,
    // FZ animated art RAM buffer $9400..$A400 (ROM
    // $51BC Kosinski $6175E -> $9400, $1000 bytes,
    // v135): frames for VRAM $7200/$7000/$6800 sets.
    fz_ram_art: Vec<u8>,
    /// Dev-planner fast tick (Task B): when true, tick()
    /// skips audio synthesis and VDP rendering (visual/
    /// audible only; gameplay state evolution identical).
    /// Default false; only the dev harness sets it, on
    /// cloned states. Final records are always replay-
    /// verified with it false.
    pub dev_fast: bool,
    /// Dev-planner (playthrough v7): when true, Clone
    /// strips `level` (the planner owns one shared level
    /// and moves it in/out per macro, saving the mutable
    /// level fields per search node). Default false; the
    /// guest never sets it.
    pub dev_strip_level: bool,
    pub ending: Option<EndingState>,
}

const MUSIC_NONE: u8 = 0;
const MUSIC_TITLE: u8 = 1;
const MUSIC_LEVEL: u8 = 2;
const MUSIC_SPECIAL: u8 = 3;
const MUSIC_INVINCIBLE: u8 = 4;
const MUSIC_BOSS: u8 = 5;
const MUSIC_ENDING: u8 = 6;


/// SBZ2 teleporter ($72, ROM code $16668) waypoint
/// paths, table at ROM $168AC indexed by subtype.
/// On trigger Sonic snaps to the teleporter, spins
/// in place 64 frames (angle += 2/frame, y bob
/// -(sin>>5)), then travels the waypoint list at
/// 16 px/frame on the dominant axis (ROM $1675E /
/// $16798 / velocity calc $1681C), control locked
/// ($FFF7C8 = $81) throughout. At the final waypoint
/// y &= $7FF (the subtype 0/6 paths wrap through the
/// level edge), xvel = 0, yvel = $200, control back.
/// Subtype 7 additionally requires >= 50 rings
/// (ROM $166FE: cmpi.w #$32, rings). These are tube
/// transports between level layers, NOT links to the
/// next-numbered teleporter.
pub fn teleport_path(subtype: u8) -> &'static [(i32, i32)] {
    match subtype & 0x07 {
        0 => &[(1940, 2444)],
        1 => &[(148, 908)],
        2 => &[
            (1940, 744), (1956, 704), (2000, 684),
            (2136, 684), (2180, 664), (2196, 624),
            (2196, 400),
        ],
        3 => &[(2196, 1680)],
        4 => &[
            (4500, 1136), (4484, 1176), (4440, 1196),
            (4048, 1196), (4004, 1216), (3988, 1256),
            (3988, 1424),
        ],
        5 => &[(4756, 1168)],
        6 => &[
            (5524, -24), (5508, -64), (5472, -84),
            (5328, -84), (5284, -104), (5268, -144),
            (5268, -624),
        ],
        _ => &[(2196, 144)],
    }
}

/// Final resting point of a teleporter path (y masked
/// to $7FF as at ROM $16800).
pub fn teleport_destination(subtype: u8) -> (i32, i32) {
    let path = teleport_path(subtype);
    let (x, y) = path[path.len() - 1];
    (x, y & 0x7FF)
}

/// Velocity/timer for one tube leg (ROM $1681C):
/// dominant axis +-16 px/frame (8.8 fixed point
/// $1000), minor axis scaled, timer = dominant
/// distance * 16 decremented by 256/frame (the ROM
/// decrements the timer high byte, $1679E).
pub fn teleport_leg(from: (i32, i32), to: (i32, i32)) -> (i32, i32, i32) {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    if dx.abs() > dy.abs() {
        let vx = if dx >= 0 { 0x1000 } else { -0x1000 };
        let vy = if dx == 0 { 0 } else { dy * 0x1000 / dx.abs() };
        (vx, vy, dx.abs() * 16)
    } else {
        let vy = if dy >= 0 { 0x1000 } else { -0x1000 };
        let vx = if dy == 0 { 0 } else { dx * 0x1000 / dy.abs() };
        (vx, vy, dy.abs() * 16)
    }
}

pub struct TeleportState {
    pub subtype: u8,
    pub src_x: i32,
    pub src_y: i32,
    /// Spin angle byte, += 2/frame until $80.
    pub angle: u8,
    pub travelling: bool,
    pub wp_idx: usize,
    pub timer: i32,
    pub vx: i32,
    pub vy: i32,
}

#[cfg(feature = "dev-tools")]
impl Clone for TeleportState {
    fn clone(&self) -> TeleportState {
        TeleportState {
            subtype: self.subtype,
            src_x: self.src_x,
            src_y: self.src_y,
            angle: self.angle,
            travelling: self.travelling,
            wp_idx: self.wp_idx,
            timer: self.timer,
            vx: self.vx,
            vy: self.vy,
        }
    }
}


/// ROM DynScrResize MZ1 entry machine ($6FA2, v45
/// byte decode; see tick_level comment). Targets are
/// [left, right, top, bottom]; returns new stage.
pub fn mz1_dyn(
    stage: u8,
    camx: i32,
    camy: i32,
    targets: &mut [i32; 4],
) -> u8 {
    match stage {
        0 => {
            targets[3] = 464;
            if camx >= 1792 {
                targets[3] = 544;
                if camx >= 3328 {
                    targets[3] = 832;
                    if camy >= 832 {
                        return 1;
                    }
                }
            }
            0
        }
        1 => {
            // ROM $6FEA: camy<832 -> entry0; top
            // current 0, camx>=3584 stays entry1
            // (bottom unchanged); else top/bottom
            // 832/832, camx>=2704 stays entry1;
            // west-bottom bottom 1280, camy>=880
            // -> entry2. (v46 re-decode: east
            // branches go to rts, not entry2 code.)
            if camy < 832 {
                return 0;
            }
            targets[2] = 0;
            if camx >= 3584 {
                return 1;
            }
            targets[2] = 832;
            targets[3] = 832;
            if camx >= 2704 {
                return 1;
            }
            targets[3] = 1280;
            if camy >= 880 {
                return 2;
            }
            1
        }
        2 => {
            // ROM $702E: camy<880 -> entry1;
            // camy>=1280 top 1280 -> entry3;
            // else stays entry2 (bottom 1280).
            if camy < 880 {
                return 1;
            }
            if camy >= 1280 {
                targets[2] = 1280;
                return 3;
            }
            2
        }
        _ => {
            if camx >= 3696 {
                targets[2] = 0;
                targets[3] = if camx >= 5168 { 528 } else { 1280 };
            }
            3
        }
    }
}

/// ROM DynScrResize MZ3 handler $708A (v78 byte
/// decode): stage0 bottom target $720=1824,
/// camx>=$1560=5472 bottom $210=528, camx>=$17F0=
/// 6128 spawns boss $73 at 6640,556 (generic guest
/// boss) and advances; stage1 $70EA right target
/// $F728 = camx (arena lock).
pub fn mz3_dyn(
    stage: u8,
    camx: i32,
    targets: &mut [i32; 4],
) -> u8 {
    match stage {
        0 => {
            targets[3] = 1824;
            if camx >= 5472 {
                targets[3] = 528;
                if camx >= 6128 {
                    return 1;
                }
            }
            0
        }
        _ => {
            targets[1] = camx;
            1
        }
    }
}

/// ROM water machine $3C32 (v116 byte decode):
/// handler by internal act ($3C64 LZ1, $3CF6 LZ2,
/// $3D18 LZ3, $3E1C SBZ3) sets target $F64A (and
/// stage $F64D / instant current $F648 in LZ3),
/// then current moves 1px/frame toward target
/// ($F64C=1, $3C42). Inputs camx $F700, Sonic y
/// $D00C. Returns (current, target, stage).
/// Side effects not modelled: LZ1 $F7E5=$80 at
/// camx>=4224, LZ3 giant-ring/music/$F7E8 spawns.
pub fn water_machine(
    act: u8,
    camx: i32,
    playery: i32,
    mut current: i32,
    mut target: i32,
    mut stage: u8,
) -> (i32, i32, u8) {
    match act {
        0 => match stage {
            0 => {
                if camx < 1536 {
                    target = 184;
                } else if playery < 512 {
                    target = if camx < 3200 {
                        264
                    } else if camx < 5376 {
                        232
                    } else {
                        264
                    };
                } else if camx < 3072 {
                    target = 264;
                } else if camx < 4224 {
                    target = 792;
                } else if camx < 4992 {
                    target = 1480;
                } else {
                    target = 936;
                    if current == 936 {
                        stage = 1;
                    }
                }
            }
            1 => {
                if playery >= 736 {
                    if camx < 4864 {
                        target = 936;
                    } else {
                        target = 264;
                        stage = 2;
                    }
                }
            }
            _ => {}
        },
        1 => {
            target = if camx < 1280 {
                808
            } else if camx < 2816 {
                968
            } else {
                1064
            };
        }
        2 => match stage {
            0 => {
                target = 2304;
                if camx >= 1536
                    && playery >= 960
                    && playery < 1536
                {
                    target = 1224;
                    stage = 1;
                }
                current = target;
            }
            1 => {
                target = 1224;
                if camx >= 1904 {
                    target = 776;
                    if camx >= 5120 {
                        if target == 1288
                            || playery >= 1536
                            || playery < 640
                        {
                            target = 1288;
                            current = 1288;
                        }
                        if camx >= 6000 {
                            stage = 2;
                        }
                    }
                }
            }
            2 => {
                target = 1288;
                if camx >= 6240 {
                    target = 392;
                    if camx >= 6896 || current == 392 {
                        stage = 3;
                    }
                }
            }
            3 => {
                if camx < 6896 {
                    target = 392;
                    current = target;
                } else if camx < 7104 {
                    target = 2304;
                    current = target;
                } else {
                    stage = 4;
                    target = 1544;
                    current = 1984;
                }
            }
            _ => {
                if camx >= 7680 {
                    target = 296;
                }
            }
        },
        _ => {
            target = if camx < 3840 { 552 } else { 1224 };
        }
    }
    if current < target {
        current += 1;
    } else if current > target {
        current -= 1;
    }
    (current, target, stage)
}

impl Sonic {
    pub fn new(rom: Vec<u8>) -> Result<Sonic, &'static str> {
        let header = parse_header(&rom)?;
        if !header.checksum_ok() {
            return Err("ROM checksum mismatch (corrupt or wrong ROM)");
        }
        Ok(Sonic::build(rom, header))
    }

    // Harness/test constructor without a ROM: synthetic
    // header, engine fully live on synthetic content.
    pub fn new_synthetic() -> Sonic {
        let header = RomHeader {
            console: *b"SEGA GENESIS    ",
            domestic_title: [0u8; 48],
            serial: *b"GM 00001009-01",
            checksum_stored: 0,
            checksum_computed: 0,
        };
        Sonic::build(Vec::new(), header)
    }

    fn build(rom: Vec<u8>, header: RomHeader) -> Sonic {
        let mut sonic = Sonic {
            rom: rom,
            header: header,
            pad: PadState::new(),
            fb: FrameBuffer::new(),
            frame: 0,
            vdp: Vdp::new(),
            dma_queue: DmaQueue::new(),
            ram: vec![0u8; 64 * 1024],
            flow: Flow::new(),
            player: Player::new(64, 180),
            objects: ObjectManager::new(),
            placements: Vec::new(),
            respawn: RespawnTable::new(),
            level: None,
            camera: Camera::new(0, 0),
            bg_scroll: level::BgScroll::new(0, 0, 0),
            score: ScoreTracker::new(),
            tally: None,
            special: None,
            ss_bg: None,
            boss: None,
            ym: Ym2612::new(),
            psg: Psg::new(),
            smps: Smps::new(),
            audio_out: Vec::new(),
            config: Config::new(),
            demo: None,
            demo_timer: 0,
            ss_demo_delay: 0,
            water_target: 0,
            water_current: 0,
            water_stage: 0,
            chant_pos: -1,
            fade_base: [0; 64],
            act_frames: 0,
            checkpoint: None,
            checkpoint_dyn: None,
            checkpoint_bg: None,
            level_entry_demo: false,
            teleport: None,
            palette_cycle: PaletteCycle::new(40, 4, 8), // GHZ cycle dest pal2 idx8-11 (provisional phase)
            pal_lz_counter: 0,
            pal_sbz_counter: 0,
            pal_sbz_timer: 0,
            pal_sbz_timers: [0; 9],
            pal_sbz_steps: [0; 9],
            level_events: Vec::new(),
            boundary_targets: [0; 4],
            dyn_event_stage: 0,
            death_timer: 0,
            act_clear_timer: 0,
            music_mode: MUSIC_NONE,
            level_music_delay: 0,
            debug_placement: false,
            debug_object_id: objects::ID_RING,
            rng: 0x12345678,
            prev_bits: 0,
            tilemap_cam_cell: (i32::MIN, i32::MIN),
            hud_cache: (u32::MAX, u64::MAX, u16::MAX, i16::MIN, false),
            events: Vec::new(),
            audio_buf: vec![0i32; 800 * 2],
            return_zone: 0,
            return_act: 0,
            ss_stage: 0,
            exit_pending: -1,
            osc_val: [128; 8],
            osc_speed: [0; 8],
            osc_timer: [126, 156, 180, 220, 126, 44, 128, 180],
            osc_age: 0,
            osc_sq_val: [0x2080, 0x3080, 0x5080, 0x7080],
            osc_sq_speed: [180, 270, 450, 630],
            osc_sq_dir: [true; 4],
            osc_circ_val: [0x80, 0x80],
            osc_circ_speed: [0, 0],
            osc_circ_dir: [false, true],
            pre_player_y: 0,
            exit_signpost_x: 0,
            real_level: false,
            level_music_id: 0x81,
            current_music_id: 0,
            music_restore_timer: 0,
            screen_loaded: 0xFF,
            sonic_mappings: None,
            sonic_anim: None,
            hud_mappings: None,
            presents_mappings: None,
            title_sonic_mappings: None,
            card_mappings: None,
            obj_mappings: Vec::new(),
            obj_anim: Vec::new(),
            animal_mappings: Vec::new(),
            sonic_dplc_frame: -1,
            animal_art_loaded: false,
            title_card_timer: 0,
            anim_sets: Vec::new(),
            giant_stream: 0,
            fz_ram_art: Vec::new(),
            dev_fast: false,
            dev_strip_level: false,
            ending: None,
        };
        // DAC drum samples: with a ROM, decode the real
        // $81/$82/$83 DPCM samples from the Z80 driver
        // (8135/23244/7275 Hz, closeout s.2). The synthetic
        // decaying-noise drum remains only for the no-ROM
        // path (or if extraction unexpectedly fails).
        let dac = if sonic.rom.is_empty() {
            Vec::new()
        } else {
            romdata::dac_samples(&sonic.rom)
        };
        if dac.is_empty() {
            let mut drum: Vec<u8> = Vec::new();
            let mut rng: u32 = 0x2545F491;
            let mut i: usize = 0;
            while i < 2048 {
                rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
                let decay = 255 - (i * 255 / 2048);
                let v = 128 + (((rng >> 24) as i32 - 128) * decay as i32 / 255);
                drum.push(v.clamp(0, 255) as u8);
                i = i + 1;
            }
            sonic.smps.set_dac_sample(0x81, drum);
            sonic.smps.set_dac_rate(0x81, 11025);
        } else {
            let mut i = 0;
            while i < dac.len() {
                sonic.smps.set_dac_sample(dac[i].id, dac[i].pcm.clone());
                sonic.smps.set_dac_rate(dac[i].id, dac[i].rate_hz);
                i += 1;
            }
        }
        gfx::setup_vdp(&mut sonic.vdp);
        gfx::load_font(&mut sonic.vdp);
        gfx::load_synthetic_tiles(&mut sonic.vdp, 0, 0x400);
        sonic.set_screen_palette();
        if !sonic.rom.is_empty() {
            // Real-ROM assets parsed once: Sonic/HUD mappings,
            // Sonic animation scripts, PSG envelopes.
            sonic.sonic_mappings = romdata::mappings_at(&sonic.rom, romdata::OFF_SONIC_MAP);
            sonic.sonic_anim = romdata::anim_at(&sonic.rom, romdata::OFF_SONIC_ANIM);
            sonic.hud_mappings = romdata::mappings_at(&sonic.rom, romdata::OFF_HUD_MAP);
            sonic.presents_mappings =
                romdata::mappings_at(&sonic.rom, romdata::OFF_PRESENTS_MAP);
            sonic.title_sonic_mappings =
                romdata::mappings_at(&sonic.rom, romdata::OFF_TITLE_SONIC_MAP);
            sonic.card_mappings = romdata::mappings_at(&sonic.rom, romdata::OFF_CARD_MAP);
            let envelopes = romdata::psg_envelopes(&sonic.rom);
            let mut i = 0;
            while i < envelopes.len() {
                sonic.smps.set_psg_envelope((i + 1) as u8, envelopes[i].clone());
                i += 1;
            }
            let mut cache: Vec<Option<Vec<SpriteFrame>>> = Vec::new();
            let mut anim_cache: Vec<Option<Vec<AnimScript>>> = Vec::new();
            let mut id = 0;
            while id < 141 {
                cache.push(None);
                anim_cache.push(None);
                id += 1;
            }
            sonic.obj_mappings = cache;
            sonic.obj_anim = anim_cache;
        }
        sonic
    }

    fn next_rng(&mut self) -> u32 {
        // Deterministic LCG for scatter angles etc.
        self.rng = self.rng.wrapping_mul(1664525).wrapping_add(1013904223);
        self.rng >> 16
    }

    fn pad_bits(&self) -> u8 {
        flow::pad_bits(
            self.pad.up,
            self.pad.down,
            self.pad.left,
            self.pad.right,
            self.pad.a,
            self.pad.b,
            self.pad.c,
            self.pad.start,
        )
    }

    fn pad_input(&self) -> PadInput {
        let mut p = PadInput::new();
        p.up = self.pad.up;
        p.down = self.pad.down;
        p.left = self.pad.left;
        p.right = self.pad.right;
        p.a = self.pad.a;
        p.b = self.pad.b;
        p.c = self.pad.c;
        p.start = self.pad.start;
        p
    }

    fn prev_pad_input(&self) -> PadInput {
        let b = self.prev_bits;
        let mut p = PadInput::new();
        p.up = b & flow::BTN_UP != 0;
        p.down = b & flow::BTN_DOWN != 0;
        p.left = b & flow::BTN_LEFT != 0;
        p.right = b & flow::BTN_RIGHT != 0;
        p.a = b & flow::BTN_A != 0;
        p.b = b & flow::BTN_B != 0;
        p.c = b & flow::BTN_C != 0;
        p.start = b & flow::BTN_START != 0;
        p
    }

    // ---- level setup ---------------------------------------

    pub fn start_level(&mut self, zone: u8, act: u8) {
        self.flow.zone = zone;
        self.flow.act = act;
        self.flow.mode = flow::MODE_LEVEL;
        self.flow.paused = false;
        self.act_frames = 0;
        self.pal_lz_counter = 0;
        self.pal_sbz_counter = 0;
        self.pal_sbz_timer = 0;
        self.pal_sbz_timers = [0; 9];
        self.pal_sbz_steps = [0; 9];
        self.death_timer = 0;
        self.act_clear_timer = 0;
        self.tally = None;
        self.exit_pending = -1;
        self.osc_val = [128; 8];
        self.osc_speed = [0; 8];
        self.osc_timer = [126, 156, 180, 220, 126, 44, 128, 180];
        self.osc_age = 0;
        self.osc_sq_val = [0x2080, 0x3080, 0x5080, 0x7080];
        self.osc_sq_speed = [180, 270, 450, 630];
        self.osc_sq_dir = [true; 4];
        self.osc_circ_val = [0x80, 0x80];
        self.osc_circ_speed = [0, 0];
        self.osc_circ_dir = [false, true];
        self.boss = None;
        self.debug_placement = false;
        self.screen_loaded = 0xFF;
        self.title_card_timer = 0;
        self.animal_art_loaded = false;
        self.objects.clear();
        self.placements.clear();
        self.respawn.clear();
        self.level_events.clear();
        self.dyn_event_stage = 0;

        // Real ROM level when available; synthetic fallback
        // otherwise (or if binding fails on unexpected data).
        let loaded = if self.rom.is_empty() {
            None
        } else {
            romdata::load_level(&self.rom, zone, act)
        };
        let (sx, sy) = match loaded {
            Some(loaded) => {
                self.real_level = true;
                let header = loaded.header;
                let mut level = loaded.level;
                let info = zones::zone_info(zone);
                // Water: ROM $3C32 machine (v116 byte
                // decode, water_machine below).
                level.has_water = info.has_water || (zone == zones::ZONE_SBZ && act == 2);
                if level.has_water {
                    // Init table $3C2A: LZ1 184, LZ2 808,
                    // LZ3 2304, SBZ3 552; current=target,
                    // stage 0, speed 1 ($3888). Surface
                    // oscillates current+0..15 (256f
                    // sine, LZ1 dense capture).
                    self.water_target = match (zone, act) {
                        (zones::ZONE_LZ, 0) => 184,
                        (zones::ZONE_LZ, 1) => 808,
                        (zones::ZONE_LZ, 2) => 2304,
                        (zones::ZONE_SBZ, 2) => 552,
                        _ => level.boundary_bottom + 224,
                    };
                    self.water_current = self.water_target;
                    self.water_stage = 0;
                    level.water_level = self.water_target;
                }
                self.level = Some(level);
                // Placements from ROM (Final Zone slot 22
                // has only two $71 invisible blocks at
                // 9424/9552,1296; the boss subsystem is
                // event-spawned).
                let mut capsule_x: Option<i32> = None;
                let mut capsule_y: i32 = 0;
                {
                    let mut i = 0;
                    while i < loaded.placements.len() {
                        let pl = &loaded.placements[i];
                        if pl.id == objects::ID_PRISON_CAPSULE {
                            capsule_x = Some(pl.x as i32);
                            capsule_y = pl.y as i32;
                        }
                        // Ring formations: subtype $ON, O =
                        // orientation (spacing table), N =
                        // count-1 capped at 6 (7 rings max).
                        // Capture-proven: $12 = 3 rings dx24,
                        // $45 = 6 rings dy24, $01 = 2 dx16,
                        // $26 = 7 dx32.
                        let ring_dirs: [(i32, i32); 16] = [
                            (16, 0), (24, 0), (32, 0), (0, 16),
                            (0, 24), (0, 32), (16, 16), (24, 24),
                            (32, 32), (-16, 16), (-24, 24), (-32, 32),
                            (16, 8), (24, 16), (-16, 8), (-24, 16),
                        ];
                        let (count, dx, dy) = if pl.id == objects::ID_RING {
                            let n = ((pl.subtype & 7).min(6) + 1) as i32;
                            let (dx, dy) = ring_dirs[(pl.subtype >> 4) as usize];
                            (n, dx, dy)
                        } else {
                            (1, 0, 0)
                        };
                        let mut k = 0;
                        while k < count {
                            self.placements.push(Placement {
                                id: pl.id,
                                x: pl.x as i32 + dx * k,
                                y: pl.y as i32 + dy * k,
                                subtype: pl.subtype,
                                remember: pl.remember,
                                flip_x: pl.flip_x,
                                flip_y: pl.flip_y,
                                slot: -1,
                                done: false,
                                suppress: false,
                            });
                            k += 1;
                        }
                        i += 1;
                    }
                }
                // Boss: event-spawned in the original (not a
                // placement). Arena anchored at the capsule
                // for act 3; Final Zone arena from slot-22
                // bounds. Patterns are ROM sub-state
                // machines (zones.rs, v170 lane B).
                if act == 2 && zone != zones::ZONE_FZ {
                    if let Some(cx) = capsule_x {
                        self.boss = Some(Boss::new(zone, cx - 512, cx + 64, capsule_y + 32));
                        let mut ev = LevelEvent::new(cx - 384);
                        ev.new_left = (cx - 512).max(0);
                        ev.new_right = (cx - 192).max(0);
                        self.level_events.push(ev);
                    }
                } else if zone == zones::ZONE_FZ {
                    let (bl, br, bb) = match self.level.as_ref() {
                        Some(l) => (l.boundary_left, l.boundary_right, l.boundary_bottom),
                        None => (0, 0, 0),
                    };
                    self.boss = Some(Boss::new(zone, bl, br, bb + 175));
                }
                // VRAM: clear planes/window, execute PLC art:
                // common lists 0-3 (HUD/rings, monitor/signpost,
                // explosion, capsule/animals) then the zone pair
                // from LevelHeaders. Order matters where lists
                // overlap (PLC3 over PLC1 at $AB80).
                gfx::setup_vdp(&mut self.vdp);
                gfx::clear_plane(&mut self.vdp, gfx::PLANE_A_BASE);
                gfx::clear_plane(&mut self.vdp, gfx::PLANE_B_BASE);
                gfx::clear_plane(&mut self.vdp, gfx::WINDOW_BASE);
                gfx::clear_sprites(&mut self.vdp);
                let rom = std::mem::take(&mut self.rom);
                romdata::execute_plc(&mut self.vdp, &rom, 0);
                romdata::execute_plc(&mut self.vdp, &rom, 1);
                romdata::execute_plc(&mut self.vdp, &rom, 2);
                romdata::execute_plc(&mut self.vdp, &rom, 3);
                romdata::execute_plc(&mut self.vdp, &rom, header.plc1);
                romdata::execute_plc(&mut self.vdp, &rom, header.plc2);
                // Title-card art at tile $580 (PLC16, 128
                // tiles; capture card sprites $590-$5FD).
                // Animal art overwrites it after the card
                // finishes (PLC 2 + 21+zone, tick_level).
                romdata::execute_plc(&mut self.vdp, &rom, 16);
                // Palettes: Sonic full line (id 18) + zone.
                // SBZ3 uses palette 13 over LZ data; FZ is
                // ROM SBZ3, so the SBZ header palette (9).
                // Palette 19/GHZ art belong to the ending
                // slot 24, not Final Zone.
                romdata::apply_palette(&mut self.vdp, &rom, 18);
                if zone == zones::ZONE_SBZ && act == 2 {
                    romdata::apply_palette(&mut self.vdp, &rom, 13);
                    romdata::apply_palette(&mut self.vdp, &rom, 9);
                    // Restore SBZ3 first lines over SBZ colors.
                    romdata::apply_palette(&mut self.vdp, &rom, 13);
                } else {
                    romdata::apply_palette(&mut self.vdp, &rom, header.palette);
                }
                // Underwater palette (id 11) for the
                // waterline split: start from the dry
                // palette, overlay id 11.
                self.vdp.cram_under = self.vdp.cram;
                if zone == zones::ZONE_LZ || (zone == zones::ZONE_SBZ && act == 2) {
                    let saved = self.vdp.cram;
                    self.vdp.cram = self.vdp.cram_under;
                    romdata::apply_palette(&mut self.vdp, &rom, 11);
                    self.vdp.cram_under = self.vdp.cram;
                    self.vdp.cram = saved;
                }
                self.rom = rom;
                // Backdrop: palette 2 index 0 (capture-proven
                // at GHZ1 937: lake base #0090ff = pal2 idx0;
                // sky is pal3 idx1 tiles, not backdrop).
                self.vdp.write_register(7, 0x20);
                self.vdp.write_register(18, 0);
                // HUD digit slots are filled per frame from
                // the real glyph art by render_hud_sprites.
                self.sonic_dplc_frame = -1;
                self.init_animated_art(
                    if zone == zones::ZONE_FZ {
                        zones::ZONE_SBZ
                    } else {
                        zone
                    },
                );
                self.level_music_id = if zone == zones::ZONE_SBZ && act == 2 {
                    0x86
                } else if zone == zones::ZONE_FZ {
                    romdata::MUSIC_FINAL_ZONE
                } else {
                    header.music
                };
                match self.checkpoint {
                    Some((cx, cy)) => (cx, cy),
                    None => (loaded.start_x, loaded.start_y),
                }
            }
            None => {
                self.real_level = false;
                let mut level = level::synthetic_demo_level();
                let info = zones::zone_info(zone);
                level.has_water = info.has_water;
                if info.has_water {
                    level.water_level = 176;
                }
                self.level = Some(level);
                gfx::setup_vdp(&mut self.vdp);
                gfx::load_font(&mut self.vdp);
                gfx::load_synthetic_tiles(&mut self.vdp, 0, 0x400);
                self.anim_sets.clear();
                self.giant_stream = 0;
                self.spawn_synthetic_objects(zone, act);
                self.set_zone_palette(zone);
                match self.checkpoint {
                    Some((cx, cy)) => (cx, cy),
                    None => (64, 180),
                }
            }
        };
        self.teleport = None;
        let rings = self.player.rings;
        let lives = self.flow.lives;
        self.player = Player::new(sx, sy);
        self.player.rings = if self.checkpoint.is_some() { 0 } else { rings };
        self.player.lives = lives;
        // Preset ground angle from the floor sensors: the
        // original's Sonic angle byte already holds the
        // start slope ($FC at GHZ1) before the first
        // gameplay frame, so the first move frame uses
        // the slope projection (capture xvel 11 at gsp 12).
        if let Some(level) = self.level.as_ref() {
            let feet = sy + self.player.height as i32;
            let w = self.player.width as i32;
            let (dl, al) = level.floor_dist(sx - w, feet, 0);
            let (dr, ar) = level.floor_dist(sx + w, feet, 0);
            let (dist, ang) = if dl <= dr { (dl, al) } else { (dr, ar) };
            if dist.abs() <= 14 {
                self.player.angle = ang;
            }
        }
        // Camera load seed (ROM $60A2, v169 lane C):
        // cam_x = clamp(start_x-$A0, 0, right_bound),
        // cam_y = clamp(start_y-$60, 0, bottom_bound);
        // the floor is 0, not the left/top bound
        // (differs at LZ3/SBZ2 top -256, SBZ3 left
        // $2080).
        let (bl, br, bt, bb) = match self.level.as_ref() {
            Some(l) => (
                l.boundary_left,
                l.boundary_right,
                l.boundary_top,
                l.boundary_bottom,
            ),
            None => (0, 0, 0, 0),
        };
        self.camera = Camera::new(
            (sx - 160).clamp(0, br.max(0)),
            (sy - 96).clamp(0, bb.max(0)),
        );
        self.boundary_targets = [bl, br, bt, bb];
        if self.checkpoint.is_some() {
            if let Some((stage, targets)) = self.checkpoint_dyn {
                self.dyn_event_stage = stage;
                self.boundary_targets = targets;
                if let Some(level) = self.level.as_mut() {
                    level.boundary_left = targets[0];
                    level.boundary_right = targets[1];
                    level.boundary_top = targets[2];
                    level.boundary_bottom = targets[3];
                }
                self.camera = Camera::new(
                    (sx - 160).clamp(0, targets[1].max(0)),
                    (sy - 96).clamp(0, targets[3].max(0)),
                );
            }
        }
        // BG scroll accumulator seed (ROM $61EC: bg_x =
        // load cam_x, bg_y init by engine zone, fraction
        // words retained). On checkpoint respawn the
        // seed is skipped and lamppost-time high words
        // restore (ROM $1704C); y dispatch still reseeds
        // except MZ/GHZ. v170 lane C.
        let bg_style = zones::zone_info(zones::engine_zone(zone, act))
            .deformation_style;
        if self.checkpoint.is_some() {
            let (snap_x, snap_y) = self
                .checkpoint_bg
                .unwrap_or((self.bg_scroll.x(), self.bg_scroll.y()));
            self.bg_scroll.restore_checkpoint(
                bg_style,
                self.camera.x,
                self.camera.y,
                snap_x,
                snap_y,
            );
        } else {
            self.checkpoint_bg = None;
            self.bg_scroll.seed(bg_style, self.camera.x, self.camera.y);
        }
        self.stream_objects();
        self.tilemap_cam_cell = (i32::MIN, i32::MIN);
        self.hud_cache = (u32::MAX, u64::MAX, u16::MAX, i16::MIN, false);
        // Level-mode entry fade (ROM $37AE, one of 4 $E0
        // sites), skipped in demo. Death respawn / act
        // transition / continue inherit it here; there is
        // NO fade at death or act-clear themselves.
        // Load gap measured v171 lane C: exactly 29f
        // zone-independent (7 dense-capture instances,
        // GHZ/MZ/SYZ/SLZ; LZ/SBZ/FZ same $37A2 code path
        // inference): 5 fade steps at +4..+20, driver
        // stall 7f (+21..+27, interrupts off in the
        // RAM/VRAM clear), song load at +29 cancels the
        // fade. Audio-only delay: flow/card timing is
        // unchanged (card-phase lengthening to ROM
        // absolute timing is a separate open decision).
        if !self.level_entry_demo && self.flow.mode != flow::MODE_DEMO {
            self.smps.fade_out_music();
        }
        self.music_mode = MUSIC_NONE;
        self.current_music_id = 0;
        self.level_music_delay = 29;
    }

    fn place(&mut self, id: u8, x: i32, y: i32, subtype: u8, remember: bool) {
        self.placements.push(Placement {
            id: id,
            x: x,
            y: y,
            subtype: subtype,
            remember: remember,
            flip_x: false,
            flip_y: false,
            slot: -1,
            done: false,
            suppress: false,
        });
    }

    fn spawn_synthetic_objects(&mut self, zone: u8, act: u8) {
        // Synthetic placement standing in for ROM object
        // layout data (see module header). The synthetic
        // level is 512x256: ground y=208, slope x=128..224,
        // quarter-pipe wall x=288, pit x=384..416, wall
        // x=448..464. Objects stream in as the camera
        // approaches, like the original placement system.
        let ring = objects::ID_RING;
        let mut i: i32 = 0;
        while i < 5 {
            self.place(ring, 100 + i * 24, 176, 0, true);
            i = i + 1;
        }
        self.place(objects::ID_MONITOR, 210, 160, 6, true); // +10 rings
        self.place(objects::ID_MONITOR, 235, 192, 4, true); // shield
        self.place(objects::ID_SPRING, 255, 200, 0, false);
        self.place(objects::ID_MOTOBUG, 330, 196, 0, false);
        self.place(objects::ID_PLATFORM, 400, 150, 0, false);
        self.place(objects::ID_LAMPPOST, 430, 184, 0, true);
        self.place(objects::ID_BUZZ_BOMBER, 380, 100, 0, false);
        self.place(objects::ID_MONITOR, 475, 192, 5, true); // invincibility
        self.place(objects::ID_GIANT_RING, 420, 130, 0, false);
        if act == 2 || zone == zones::ZONE_FZ {
            self.place(objects::ID_PRISON_CAPSULE, 495, 176, 0, false);
            self.boss = Some(Boss::new(zone, 320, 512, 208));
            let mut ev = LevelEvent::new(340);
            ev.new_left = 192;
            ev.new_right = 192;
            self.level_events.push(ev);
        } else {
            self.place(objects::ID_SIGNPOST, 500, 176, 0, false);
        }
    }

    /// Bind newly spawned animals ($28) to the ROM animal
    /// tables (closeout s.4): subtype 0 picks the type from
    /// the internal-zone pair plus a random bit, subtypes
    /// 10-20 read their placement tables. Sets velocity
    /// (initial pop -$400 for subtype 0), bounce velocity
    /// in extra[4], type in extra[6], and the per-object
    /// mappings/gfx override used by the renderer. Animals
    /// spawned by object updates (badnik death, capsule)
    /// and by placement streaming both pass through here;
    /// map_off != 0 marks an animal as bound. No-op without
    /// a ROM (synthetic placeholder velocity/art remain).
    fn init_new_animals(&mut self) {
        if self.rom.is_empty() {
            return;
        }
        let (rom_zone, _) = romdata::play_to_rom(self.flow.zone, self.flow.act);
        let mut idx: usize = 0;
        while idx < objects::MAX_OBJECTS {
            let pending = match self.objects.get(idx) {
                Some(o) => o.alive && o.id == objects::ID_ANIMALS && o.map_off == 0,
                None => false,
            };
            if pending {
                let subtype = match self.objects.get(idx) {
                    Some(o) => o.subtype,
                    None => 0,
                };
                let random_bit = self.next_rng() & 1 != 0;
                let params = romdata::animal_params(&self.rom, subtype, rom_zone, random_bit);
                if let Some(o) = self.objects.get_mut(idx) {
                    match params {
                        Some(p) => {
                            o.xvel = p.xvel;
                            o.yvel = p.yvel;
                            o.extra[4] = p.bounce_yvel as i16;
                            o.extra[5] = p.xvel as i16;
                            o.extra[6] = p.animal_type as i16;
                            if subtype >= 10 {
                                // ROM $900C subtype init:
                                // routine=subtype*2,
                                // priority6, anim timer7.
                                // extra[0]=activated,
                                // extra[1]=$29 bounce
                                // toggle, extra[7]=frame
                                // timer ($1E).
                                o.routine = subtype * 2;
                                o.priority = 6;
                                o.extra[0] = 0;
                                o.extra[1] = 0;
                                o.extra[7] = 7;
                                o.frame = 0;
                                o.render_flip_x = true;
                            }
                            o.map_off = p.map_off;
                            o.gfx_word = p.gfx_word;
                            // Base art faces the table xvel
                            // direction (left); flip if the
                            // velocity ever points right.
                            o.render_flip_x = p.xvel > 0;
                        }
                        None => {
                            // Unknown subtype/zone: mark bound
                            // so this does not retry every frame.
                            o.map_off = usize::MAX;
                            o.extra[6] = -1;
                        }
                    }
                }
            }
            idx += 1;
        }
    }

    // Object placement streaming: spawn placements inside
    // the camera window, retire far ones, remember
    // collected/destroyed remember-flagged objects in the
    // respawn table so they do not return.
    fn stream_objects(&mut self) {
        let cam_x = self.camera.x;
        let mut i: usize = 0;
        while i < self.placements.len() {
            let (id, x, y, subtype, remember, slot, done, flip_x, flip_y, suppress) = {
                let p = &self.placements[i];
                (
                    p.id, p.x, p.y, p.subtype, p.remember, p.slot, p.done, p.flip_x, p.flip_y, p.suppress,
                )
            };
            // Capture: Motobug x832 spawns at cam_x ~256
            // (boundary cam+576); original ObjPosLoad uses
            // coarse blocks around the screen.
            // Original ObjPosLoad works in 128px columns:
            // placements spawn when their column is within
            // [cam_col-1, cam_col+4]. Capture: SYZ Buzz
            // x768 spawns at cam256 (not cam193), MZ Buzz
            // x1024 at cam512, GHZ Motobug x832 at cam256,
            // SYZ Buzz x704 at cam129.
            // No y window: ObjPosLoad is x-column only.
            // Capture attract-dense ram-005321: objects at
            // y1512 active with cam_y 532 (980px below the
            // camera). The former cam_y-128..cam_y+384
            // window kept the LZ2 $63 conveyor spawners
            // (3432,1152 / 3488,896) from ever spawning
            // when approached from below, so no conveyor
            // platforms existed on the lower route.
            let cam_col = cam_x.div_euclid(128);
            let in_window = x >= (cam_col - 1) * 128
                && x < (cam_col + 5) * 128;
            if !in_window && suppress {
                self.placements[i].suppress = false;
            }
            if slot >= 0 {
                // Slot identity: a far-deleted placement
                // object can have its slot reused by a
                // child spawn in the same update; without
                // the respawn_idx check the placement
                // then never respawns (v79: MZ3 $33@
                // 752,1680 and $52@1296,1464 vanished
                // for the rest of the act).
                // Scoped to $32/$33/$52: ROM $33 resets to
                // its origin instead of vanishing
                // ($BFE6) and $52 deletes on x-distance
                // only ($FEC4), so both must respawn in
                // the x-window. Identity code -(i+2)
                // (far-delete still applies). All other
                // ids keep the prior behaviour: guest
                // far-y delete + origin respawn resets
                // movers ROM would keep executing, and
                // unscoped identity respawn regressed
                // the act screen 19/20 -> 8/20 (v79).
                // $63 spawner placements (v173): slot
                // identity like $32/$33/$52 -- the
                // spawner deletes itself after spawning
                // its group (ROM $12460 transforms into
                // the first child); without identity
                // the placement tracked a reused child
                // slot and suppress then blocked the
                // spawner for as long as its column
                // stayed in window.
                let scoped = matches!(id, 0x32 | 0x33 | 0x52)
                    || (id == 0x63 && subtype >= 0x80);
                let code = -(i as i16) - 2;
                let exists = match self.objects.get(slot as usize) {
                    Some(o) => {
                        o.alive
                            && (!scoped
                                || o.respawn_idx == code
                                || (remember
                                    && o.respawn_idx == i as i16))
                    }
                    None => false,
                };
                if !exists {
                    // Collected/destroyed while spawned.
                    self.placements[i].slot = -1;
                    if self.ending.is_some()
                        && id == objects::ID_ANIMALS
                        && subtype >= 10
                        && in_window
                    {
                        // ObjPosLoad entry-only: an
                        // ending animal that deleted
                        // itself ($9224) does not
                        // respawn while its placement
                        // column stays in window.
                        self.placements[i].suppress = true;
                    }
                    if id == 0x63 && subtype >= 0x80 && in_window {
                        // ObjPosLoad is entry-only: the
                        // spawner does not respawn until
                        // its column leaves the window
                        // (ROM group latch $F7C1 also
                        // guards duplicates, objects.rs).
                        self.placements[i].suppress = true;
                    }
                    if remember {
                        self.placements[i].done = true;
                        self.respawn.remember(i as i16);
                    }
                } else if !(self.ending.is_some()
                    && id == objects::ID_ANIMALS
                    && subtype >= 10)
                    && ((scoped
                    && !in_window
                    && match self.objects.get(slot as usize) {
                        // ROM $BFC6/$FEC4: delete/reset
                        // is by object x vs camera, not
                        // placement x. A $33 block
                        // sliding east on lava (MZ3
                        // 752 -> 1376, v149) must not
                        // retire when its placement
                        // column leaves the window while
                        // the block itself is on screen.
                        Some(o) => {
                            let ox = o.x_px();
                            ox < (cam_col - 1) * 128
                                || ox >= (cam_col + 5) * 128
                        }
                        None => true,
                    })
                    || (!scoped
                        && match self.objects.get(slot as usize) {
                            // ROM $F6AC: delete by object
                            // x column vs (cam-128) column,
                            // diff > $280 unsigned; not by
                            // placement column. Movers far
                            // from placement (SYZ Buzz
                            // placement1568 at x2028,
                            // cam1793) stay alive; Buzz
                            // placement1504 flying right
                            // deletes crossing x1536 at
                            // cam_col7 (capture pf837).
                            Some(o) => {
                                let ox = o.x_px();
                                ox < (cam_col - 1) * 128
                                    || ox >= (cam_col + 5) * 128
                            }
                            None => true,
                        }))
                {
                    // Retire far object; placement can
                    // respawn when camera returns (unless
                    // remembered-done, handled above).
                    // If the placement column is still
                    // in window, suppress reload until
                    // it leaves (ObjPosLoad entry-only).
                    self.objects.delete(slot as usize);
                    self.placements[i].slot = -1;
                    if in_window {
                        self.placements[i].suppress = true;
                    }
                }
            } else if !done && !suppress && in_window && !self.respawn.is_remembered(i as i16) {
                if let Some(new_slot) = self.objects.spawn(id, x, y, subtype) {
                    if let Some(obj) = self.objects.get_mut(new_slot) {
                        obj.render_flip_x = flip_x;
                        obj.render_flip_y = flip_y;
                        obj.respawn_idx = if remember {
                            i as i16
                        } else if matches!(id, 0x32 | 0x33 | 0x52)
                            || (id == 0x63 && subtype >= 0x80)
                        {
                            -(i as i16) - 2
                        } else {
                            -1
                        };
                    }
                    if remember && id == 0x56 && subtype >= 0x80 {
                        // ROM $1035A $FC00 bit0: slid
                        // $56 respawns kind6/13 offset0.
                        self.objects
                            .restore_slid_block(new_slot, i as i16);
                    }
                    self.placements[i].slot = new_slot as i32;
                }
            }
            i = i + 1;
        }
    }

    pub fn start_special_stage(&mut self) {
        if self.exit_pending < 0 {
            // Level-select / demo entry: return to the
            // same act. Giant-ring entry sets the return
            // to the next act before calling (the act is
            // already cleared at the signpost).
            self.return_zone = self.flow.zone;
            self.return_act = self.flow.act;
        }
        self.exit_pending = -1;
        self.osc_val = [128; 8];
        self.osc_speed = [0; 8];
        self.osc_timer = [126, 156, 180, 220, 126, 44, 128, 180];
        self.osc_age = 0;
        self.osc_sq_val = [0x2080, 0x3080, 0x5080, 0x7080];
        self.osc_sq_speed = [180, 270, 450, 630];
        self.osc_sq_dir = [true; 4];
        self.osc_circ_val = [0x80, 0x80];
        self.osc_circ_speed = [0, 0];
        self.osc_circ_dir = [false, true];
        let stage_sel = self.flow.next_special_stage().unwrap_or(0);
        self.ss_stage = stage_sel;
        self.flow.note_special_stage_entered(stage_sel);
        self.screen_loaded = 0xFF;
        if !self.rom.is_empty() {
            // Real layout/start/palette/PLC for the stage
            // matching the next emerald.
            let stage = stage_sel as usize;
            if let Some(grid) = romdata::load_special_layout(&self.rom, stage) {
                if let Ok(mut ss) = SpecialStage::new(grid) {
                    let (sx, sy) = romdata::special_start(&self.rom, stage);
                    ss.set_start(sx, sy);
                    ss.set_atan_table(romdata::ss_atan_table(&self.rom));
                    self.special = Some(ss);
                    gfx::setup_vdp(&mut self.vdp);
                    gfx::clear_sprites(&mut self.vdp);
                    // Original SS entry ($4600): plane size
                    // 64x64, DMA fill clears VRAM $5000-$BFFF,
                    // BG load ($489C birds bands + clouds),
                    // PLC20 art (sparse entries overwrite
                    // band row 28), palette 10 base with the
                    // $4962 BG/palette cycle, one entry
                    // advance, angle 0 / speed $40 (in
                    // SpecialStage::new). PLC0 ring art is
                    // relied on already being in VRAM; the
                    // guest executes it first, before the BG
                    // load overwrites its $D940 HUD art.
                    // Backdrop pal0 idx0, per-line hscroll,
                    // no HUD.
                    let rom = std::mem::take(&mut self.rom);
                    romdata::execute_plc(&mut self.vdp, &rom, 0);
                    romdata::load_special_bg(&mut self.vdp, &rom);
                    romdata::execute_plc(&mut self.vdp, &rom, 20);
                    self.ss_bg = romdata::SsBg::new(&rom);
                    self.rom = rom;
                    let mut line = 0;
                    while line < 224 {
                        gfx::write_hscroll_line(&mut self.vdp, line, 0, 0);
                        line += 1;
                    }
                    self.sonic_dplc_frame = -1;
                    self.vdp.write_register(7, 0x00);
                    self.vdp.write_register(11, 0x03);
                    self.vdp.write_register(16, 0x11);
                    self.vdp.write_register(17, 0x00);
                    self.vdp.write_register(18, 0x00);
                    self.flow.mode = flow::MODE_SPECIAL;
                    self.flow.paused = false;
                    self.music_mode = MUSIC_NONE;
                    self.current_music_id = 0;
                    self.play_music_mode(MUSIC_SPECIAL);
                    return;
                }
            }
        }
        self.special = Some(special::synthetic_special_stage());
        self.ss_bg = None;
        self.flow.mode = flow::MODE_SPECIAL;
        self.flow.paused = false;
        self.play_music_mode(MUSIC_SPECIAL);
    }

    // Heaviest synthetic scene for frame-time measurement:
    // full object table, boss, 6-channel FM + PSG + DAC
    // music. Used by sonic-dev --frametimes --heavy.
    pub fn setup_heavy_bench(&mut self) {
        self.start_level(zones::ZONE_GHZ, 2);
        let ids: [u8; 12] = [
            objects::ID_RING,
            objects::ID_MOTOBUG,
            objects::ID_CRABMEAT,
            objects::ID_BUZZ_BOMBER,
            objects::ID_PLATFORM,
            objects::ID_MONITOR,
            objects::ID_SPRING,
            objects::ID_SPIKES,
            objects::ID_CHOPPER,
            objects::ID_ORBINAUT,
            objects::ID_CATERKILLER,
            objects::ID_BUMPER,
        ];
        let mut n: usize = 0;
        while self.objects.active_count() < 127 && n < 400 {
            let id = ids[n % ids.len()];
            let x = 80 + ((n * 37) % 800) as i32;
            let y = 60 + ((n * 53) % 140) as i32;
            self.objects.spawn(id, x, y, (n % 8) as u8);
            n = n + 1;
        }
        let song = synthetic_song(6, 3, true);
        let _ = self.smps.play_music(&song);
        self.music_mode = MUSIC_LEVEL;
    }

    // ---- palettes ------------------------------------------

    fn set_screen_palette(&mut self) {
        // Palette 0: text/UI. 1: Sonic-ish blues. 2: warm.
        // 3: greens. Synthetic stand-ins for ROM palettes.
        let p0: [u16; 16] = [
            0x0000, 0x0EEE, 0x0888, 0x0E00, 0x00E0, 0x000E, 0x0EE0, 0x0E0E,
            0x00EE, 0x0444, 0x0AAA, 0x0666, 0x0CC0, 0x0C0C, 0x00CC, 0x0CCC,
        ];
        let p1: [u16; 16] = [
            0x0000, 0x0EEA, 0x0E80, 0x0C40, 0x0A20, 0x0800, 0x0EC8, 0x0E64,
            0x0E20, 0x0600, 0x0EEE, 0x0888, 0x0444, 0x0AA2, 0x0660, 0x0220,
        ];
        let p2: [u16; 16] = [
            0x0000, 0x00EE, 0x008C, 0x006A, 0x0048, 0x0026, 0x0EE0, 0x0C80,
            0x0A60, 0x0840, 0x0EEE, 0x0AAA, 0x0666, 0x0444, 0x0222, 0x0CC8,
        ];
        let p3: [u16; 16] = [
            0x0000, 0x00E0, 0x00C0, 0x00A0, 0x0080, 0x0060, 0x0EE0, 0x0CC0,
            0x0AA0, 0x0880, 0x0EEE, 0x0AAA, 0x0666, 0x0444, 0x0222, 0x0E88,
        ];
        gfx::set_palette(&mut self.vdp, 0, &p0);
        gfx::set_palette(&mut self.vdp, 1, &p1);
        gfx::set_palette(&mut self.vdp, 2, &p2);
        gfx::set_palette(&mut self.vdp, 3, &p3);
        self.vdp.write_register(7, 0x00);
    }

    fn set_zone_palette(&mut self, zone: u8) {
        self.set_screen_palette();
        // Zone tint on palette 3 + backdrop.
        let backdrop: u16 = match zone {
            zones::ZONE_GHZ => 0x0E80, // sky blue-ish (BGR)
            zones::ZONE_MZ => 0x0204,
            zones::ZONE_SYZ => 0x0608,
            zones::ZONE_LZ => 0x0402,
            zones::ZONE_SLZ => 0x0200,
            _ => 0x0000,
        };
        self.vdp.cram[0] = backdrop;
    }

    // ---- music / sfx (synthetic SMPS data) ------------------
    //
    // Original short loops built in code in documented SMPS
    // format, standing in for ROM song data. Zone changes
    // transpose the loop. SFX are one-shot SMPS streams.

    fn play_music_mode(&mut self, mode: u8) {
        // An explicit song load supersedes a pending
        // delayed zone-song load (the delayed loader
        // zeroes the delay before calling this).
        self.level_music_delay = 0;
        if self.music_mode == mode && self.smps.music_playing() {
            return;
        }
        self.music_mode = mode;
        if !self.rom.is_empty() {
            // Real SMPS data from ROM.
            let music_id = match mode {
                MUSIC_NONE => 0,
                MUSIC_TITLE => romdata::MUSIC_TITLE,
                MUSIC_SPECIAL => romdata::MUSIC_SPECIAL_STAGE,
                MUSIC_INVINCIBLE => romdata::MUSIC_INVINCIBLE,
                MUSIC_BOSS => romdata::MUSIC_BOSS,
                MUSIC_ENDING => romdata::MUSIC_ENDING,
                _ => self.level_music_id,
            };
            self.play_music_id(music_id);
            return;
        }
        match mode {
            MUSIC_NONE => {
                self.smps.stop_music();
            }
            MUSIC_TITLE => {
                let song = synthetic_song(2, 1, false);
                let _ = self.smps.play_music(&song);
            }
            MUSIC_SPECIAL => {
                let song = synthetic_song(3, 2, false);
                let _ = self.smps.play_music(&song);
            }
            MUSIC_INVINCIBLE => {
                let song = synthetic_song(4, 2, true);
                let _ = self.smps.play_music(&song);
                self.smps.set_tempo(255);
            }
            MUSIC_BOSS => {
                let song = synthetic_song(5, 2, true);
                let _ = self.smps.play_music(&song);
            }
            _ => {
                let song = synthetic_song(4, 2, true);
                let _ = self.smps.play_music(&song);
            }
        }
    }

    /// Title init (ROM $2F18): stop-all $E4, then title
    /// music. v170 lane C.
    fn enter_title(&mut self) {
        self.flow.mode = flow::MODE_TITLE;
        self.flow.timer = 0;
        self.demo = None;
        self.smps.stop_all();
        self.music_mode = MUSIC_NONE;
        self.current_music_id = 0;
        self.play_music_mode(MUSIC_TITLE);
    }

    /// Sega screen init (ROM $2E10): stop-all $E4. The
    /// SEGA chant is queued by the tick timer as before.
    fn enter_sega(&mut self) {
        self.flow.mode = flow::MODE_SEGA;
        self.flow.timer = 0;
        self.demo = None;
        self.smps.stop_all();
        self.music_mode = MUSIC_NONE;
        self.current_music_id = 0;
    }

    /// Ending init (ROM $50E6): stop-all $E4 first, then
    /// ending music $8B, level slot (6,0)/(6,1) by
    /// emerald count, PLC $1C, palette 19 (header) +
    /// palette 3 line 0, Sonic auto-run script $5370.
    /// Capture-pinned v176 lane E (both branches).
    pub fn enter_ending(&mut self) {
        self.flow.enter_ending();
        self.smps.stop_all();
        self.music_mode = MUSIC_NONE;
        self.current_music_id = 0;
        self.play_music_mode(MUSIC_ENDING);
        self.ending = None;
        if self.rom.is_empty() {
            return;
        }
        let emeralds = self.flow.emerald_count() >= 6;
        let rom_act = if emeralds { 0 } else { 1 };
        let loaded = romdata::load_level_rom(&self.rom, 6, rom_act);
        let loaded = match loaded {
            Some(v) => v,
            None => return,
        };
        // GHZ presentation systems (palette cycle, BG
        // deformation, animated art) key off play zone.
        self.flow.zone = zones::ZONE_GHZ;
        self.flow.act = 0;
        self.real_level = true;
        self.boss = None;
        self.tally = None;
        self.exit_pending = -1;
        self.title_card_timer = 400;
        self.animal_art_loaded = true;
        self.act_frames = 0;
        self.death_timer = 0;
        self.debug_placement = false;
        self.objects.clear();
        self.placements.clear();
        self.respawn.clear();
        self.level_events.clear();
        self.dyn_event_stage = 0;
        let (bl, br, bt, bb) = (
            loaded.level.boundary_left,
            loaded.level.boundary_right,
            loaded.level.boundary_top,
            loaded.level.boundary_bottom,
        );
        self.level = Some(loaded.level);
        let mut i = 0;
        while i < loaded.placements.len() {
            let pl = &loaded.placements[i];
            self.placements.push(Placement {
                id: pl.id,
                x: pl.x as i32,
                y: pl.y as i32,
                subtype: pl.subtype,
                remember: pl.remember,
                flip_x: pl.flip_x,
                flip_y: pl.flip_y,
                slot: -1,
                done: false,
                suppress: false,
            });
            i += 1;
        }
        gfx::setup_vdp(&mut self.vdp);
        gfx::clear_plane(&mut self.vdp, gfx::PLANE_A_BASE);
        gfx::clear_plane(&mut self.vdp, gfx::PLANE_B_BASE);
        gfx::clear_plane(&mut self.vdp, gfx::WINDOW_BASE);
        gfx::clear_sprites(&mut self.vdp);
        let rom = std::mem::take(&mut self.rom);
        // PLC 0-3 replicate the HUD/animal/signpost art
        // residual the ROM carries from Final Zone;
        // PLC $1C is the ending list proper.
        romdata::execute_plc(&mut self.vdp, &rom, 0);
        romdata::execute_plc(&mut self.vdp, &rom, 1);
        romdata::execute_plc(&mut self.vdp, &rom, 2);
        romdata::execute_plc(&mut self.vdp, &rom, 3);
        romdata::execute_plc(&mut self.vdp, &rom, 0x1C);
        romdata::apply_palette_full(&mut self.vdp, &rom, 19);
        romdata::apply_palette_full(&mut self.vdp, &rom, 3);
        self.rom = rom;
        self.vdp.cram_under = self.vdp.cram;
        self.vdp.write_register(7, 0x20);
        self.vdp.write_register(18, 0);
        self.sonic_dplc_frame = -1;
        // ROM zone6 AnimateLevelGfx dispatch
        // $1C046[6]=$1C2A2 (FZ sets), not GHZ.
        self.init_animated_art(zones::ZONE_FZ);
        let lives = self.flow.lives;
        self.player = Player::new(loaded.start_x, loaded.start_y);
        // ROM $521C/$5222: rings and time cleared;
        // score ($FE26) and lives carry over.
        self.player.rings = 0;
        self.player.lives = lives;
        self.player.facing_left = true;
        // ROM $51FE: Sonic gsp $D014 = $F800; first
        // ground Left step clamps to -$600 (capture
        // gsp-1536, xvel-1536). Guest formerly
        // accelerated from 0 (~34f slow).
        self.player.gsp = -0x800;
        self.player.xvel = 0;
        self.player.yvel = 0;
        self.camera = Camera::new(
            (loaded.start_x - 160).clamp(0, br.max(0)),
            (loaded.start_y - 96).clamp(0, bb.max(0)),
        );
        self.boundary_targets = [bl, br, bt, bb];
        let bg_style =
            zones::zone_info(zones::ZONE_GHZ).deformation_style;
        self.bg_scroll.seed(bg_style, self.camera.x, self.camera.y);
        self.stream_objects();
        self.init_new_animals();
        self.tilemap_cam_cell = (i32::MIN, i32::MIN);
        self.hud_cache = (u32::MAX, u64::MAX, u16::MAX, i16::MIN, false);
        let mut ending = EndingState::new(emeralds);
        // ROM $61EC/$61FA: $F708=$F710=load cam_x
        // (high words; fractions cleared with RAM).
        ending.bg1_16 = self.camera.x << 16;
        ending.bg2_16 = self.camera.x << 16;
        ending.prev_camx = self.camera.x;
        self.ending = Some(ending);
    }

    /// AnimateSprite $A718 for the $87 anim scripts at
    /// $5516, read from ROM. Period = speed + 1; $FA
    /// advances sub $25, $FE n jumps back n entries.
    fn ending_animate(&mut self) {
        let (anim, prev) = match self.ending.as_ref() {
            Some(e) => (e.anim, e.anim_prev),
            None => return,
        };
        if anim != prev {
            if let Some(e) = self.ending.as_mut() {
                e.anim_prev = anim;
                e.anim_idx = 0;
                e.anim_timer = 0;
            }
        }
        if let Some(e) = self.ending.as_mut() {
            e.anim_timer -= 1;
            if e.anim_timer >= 0 {
                return;
            }
        }
        let off = self.rom_word(0x5516 + anim as usize * 2) as usize;
        let script = 0x5516 + off;
        let speed = self.rom.get(script).copied().unwrap_or(0);
        let idx = match self.ending.as_ref() {
            Some(e) => e.anim_idx as usize,
            None => return,
        };
        let byte = self.rom.get(script + 1 + idx).copied().unwrap_or(0xFF);
        if let Some(e) = self.ending.as_mut() {
            e.anim_timer = speed as i8;
            if byte < 0xF0 {
                e.frame = byte & 0x1F;
                e.anim_idx += 1;
            } else if byte == 0xFF {
                e.anim_idx = 0;
                e.frame = self.rom.get(script + 1).copied().unwrap_or(0) & 0x1F;
                e.anim_idx = 1;
            } else if byte == 0xFE {
                let n = self.rom.get(script + 2 + idx).copied().unwrap_or(0);
                e.anim_idx = e.anim_idx.wrapping_sub(n);
                let back = e.anim_idx as usize;
                e.frame =
                    self.rom.get(script + 1 + back).copied().unwrap_or(0) & 0x1F;
                e.anim_idx += 1;
            } else if byte == 0xFD {
                e.anim = self.rom.get(script + 2 + idx).copied().unwrap_or(0);
            } else if byte == 0xFB {
                e.anim_idx = 0;
                e.sub = 0;
            } else if byte == 0xFA {
                e.sub += 2;
            }
        }
    }

    fn ending_spawn_text(&mut self) {
        if let Some(e) = self.ending.as_mut() {
            e.text_active = true;
            e.text_x = -32;
            e.text_sub = 2;
            e.text_timer = 0;
        }
    }

    /// Ending scene tick (ROM main loop $5284): script
    /// $5370, $87/$88/$89 objects, then the level
    /// machinery (camera, player physics, animals,
    /// scroll, HUD, render) with forced pad.
    fn tick_ending(&mut self) {
        if self.ending.is_none() {
            // Synthetic fallback (no ROM): ROM durations
            // from $87 init, emerald 731f / other 350f
            // offsets capture-pinned v176 lane E.
            let frames = if self.flow.emerald_count() >= 6 {
                731
            } else {
                350
            };
            if self.flow.timer >= frames {
                self.flow.mode = flow::MODE_CREDITS;
                self.flow.timer = 0;
                self.play_music_id(romdata::MUSIC_CREDITS);
            }
            self.render_screen();
            return;
        }
        // Redraw stall after the fade (capture: 24f
        // between $87 sub8 clear and anim1 first frame).
        let stall = self.ending.as_ref().map(|e| e.stall).unwrap_or(0);
        if stall > 0 {
            if let Some(e) = self.ending.as_mut() {
                e.stall -= 1;
            }
            self.render_level();
            return;
        }
        if let Some(e) = self.ending.as_mut() {
            e.tick += 1;
            if e.fade_phase != 1 {
                e.pal_tick += 1;
            }
        }
        // Script $5370.
        let stage = self.ending.as_ref().map(|e| e.stage).unwrap_or(0);
        if stage == 0 && self.player.x_px() < 144 {
            if let Some(e) = self.ending.as_mut() {
                e.stage = 2;
            }
        } else if stage == 2 && self.player.x_px() >= 160 {
            if let Some(e) = self.ending.as_mut() {
                e.stage = 4;
                e.frame = 3;
            }
            self.player.gsp = 0;
            self.player.xvel = 0;
            self.player.yvel = 0;
        } else if stage == 4 {
            if let Some(e) = self.ending.as_mut() {
                e.stage = 6;
                e.sub = 0;
            }
            self.player.x = 160 << 8;
            self.player.gsp = 0;
            self.player.xvel = 0;
        }
        // $87 controller $53E2 (subs are ROM $25 values).
        let stage = self.ending.as_ref().map(|e| e.stage).unwrap_or(0);
        if stage == 6 {
            let sub = self.ending.as_ref().map(|e| e.sub).unwrap_or(0);
            match sub {
                0 => {
                    let emeralds =
                        self.ending.as_ref().map(|e| e.emeralds).unwrap_or(false);
                    if emeralds {
                        if let Some(e) = self.ending.as_mut() {
                            e.sub = 2;
                            e.pose = true;
                            e.frame = 0;
                            e.timer = 80;
                        }
                        self.ending_sub2();
                    } else if let Some(e) = self.ending.as_mut() {
                        e.sub = 16;
                        e.timer = 216;
                        e.frame = 3;
                    }
                }
                2 => self.ending_sub2(),
                4 | 10 | 14 | 18 => self.ending_animate(),
                6 => {
                    let radius = self
                        .ending
                        .as_ref()
                        .map(|e| e.orbit[0].1)
                        .unwrap_or(0);
                    if radius >= 0x2000 {
                        if let Some(e) = self.ending.as_mut() {
                            e.fade_phase = 1;
                            e.fade_counter = 0;
                            e.timer = 90;
                            e.sub = 8;
                        }
                    }
                }
                8 => {
                    let done = match self.ending.as_mut() {
                        Some(e) => {
                            e.timer -= 1;
                            e.timer == 0
                        }
                        None => false,
                    };
                    if done {
                        if let Some(e) = self.ending.as_mut() {
                            e.orbit_active = false;
                            e.orbit_spawned = false;
                            e.fade_phase = 2;
                            e.stall = 24;
                            e.sub = 10;
                            e.anim = 1;
                            e.timer = 60;
                        }
                        let rom = std::mem::take(&mut self.rom);
                        romdata::apply_palette_full(&mut self.vdp, &rom, 19);
                        self.rom = rom;
                    }
                }
                12 => {
                    let done = match self.ending.as_mut() {
                        Some(e) => {
                            e.timer -= 1;
                            e.timer == 0
                        }
                        None => false,
                    };
                    if done {
                        if let Some(e) = self.ending.as_mut() {
                            e.sub = 14;
                            e.timer = 180;
                            e.anim = 2;
                        }
                        self.ending_spawn_text();
                    }
                }
                16 => {
                    let done = match self.ending.as_mut() {
                        Some(e) => {
                            e.timer -= 1;
                            e.timer == 0
                        }
                        None => false,
                    };
                    if done {
                        if let Some(e) = self.ending.as_mut() {
                            e.sub = 18;
                            e.pose = true;
                            e.frame = 5;
                            e.anim = 2;
                        }
                        self.ending_spawn_text();
                        self.ending_animate();
                    }
                }
                _ => {}
            }
            self.ending_orbit_update();
            if self.ending_text_update() {
                return;
            }
        }
        // Palette fade to white ($1F9C every 3f).
        let fade = self.ending.as_ref().map(|e| e.fade_phase).unwrap_or(0);
        if fade == 1 {
            let step = match self.ending.as_mut() {
                Some(e) => {
                    e.fade_counter += 1;
                    e.fade_counter % 3 == 0
                }
                None => false,
            };
            if step {
                let mut i = 0;
                while i < 64 {
                    let c = self.vdp.cram[i];
                    self.vdp.cram[i] = if c & 0x00E != 0x00E {
                        c + 0x002
                    } else if c & 0x0E0 != 0x0E0 {
                        c + 0x020
                    } else if c & 0xE00 != 0xE00 {
                        c + 0x200
                    } else {
                        c
                    };
                    i += 1;
                }
            }
        }
        // Forced pad: stage0 run left (speed $400),
        // stage2 turn and run right (speed $800),
        // then stand. Pad input is ignored (ROM has
        // no pad read in ending mode).
        let stage = self.ending.as_ref().map(|e| e.stage).unwrap_or(0);
        let saved = crate::input::PadState {
            up: self.pad.up,
            down: self.pad.down,
            left: self.pad.left,
            right: self.pad.right,
            a: self.pad.a,
            b: self.pad.b,
            c: self.pad.c,
            start: self.pad.start,
        };
        self.pad.up = false;
        self.pad.down = false;
        self.pad.left = stage == 0;
        self.pad.right = stage == 2;
        self.pad.a = false;
        self.pad.b = false;
        self.pad.c = false;
        self.pad.start = false;
        self.tick_level(0, 0);
        self.pad = saved;
    }

    fn ending_sub2(&mut self) {
        let done = match self.ending.as_mut() {
            Some(e) => {
                e.timer -= 1;
                e.timer == 0
            }
            None => false,
        };
        if done {
            if let Some(e) = self.ending.as_mut() {
                e.sub = 4;
                e.anim = 0;
                e.anim_prev = 1;
                e.orbit_spawned = true;
                e.orbit_active = false;
            }
        }
    }

    /// $88 emerald orbit $553C: spawn when $87 frame
    /// reaches 2, then orbit-move $55BC per child.
    fn ending_orbit_update(&mut self) {
        let (spawned, active, frame) = match self.ending.as_ref() {
            Some(e) => (e.orbit_spawned, e.orbit_active, e.frame),
            None => return,
        };
        if !spawned {
            return;
        }
        if !active {
            if frame != 2 {
                return;
            }
            let cx = self.player.x_px();
            let cy = self.player.y_px();
            if let Some(e) = self.ending.as_mut() {
                let mut i = 0;
                while i < 6 {
                    e.orbit[i] = (i as i32 * 0x2A00, 0, 0, cx, cy, cx, cy);
                    i += 1;
                }
                e.orbit_active = true;
            }
        }
        let mut i = 0;
        while i < 6 {
            let (angle, radius, step, cx, cy) = match self.ending.as_ref() {
                Some(e) => {
                    let o = e.orbit[i];
                    (o.0, o.1, o.2, o.3, o.4)
                }
                None => return,
            };
            let angle = angle + step;
            let a = ((angle >> 8) & 0xFF) as usize;
            let sin = self.rom_word(0x29F2 + a * 2) as i16 as i32;
            let cos =
                self.rom_word(0x29F2 + ((a + 64) & 0xFF) * 2) as i16 as i32;
            let r = radius >> 8;
            let x = cx + ((cos * r) >> 8);
            let y = cy + ((sin * r) >> 8);
            let radius = if radius == 0x2000 {
                radius
            } else {
                radius + 0x20
            };
            let step = if step == 0x2000 { step } else { step + 0x20 };
            let cy = if cy == 320 { cy } else { cy - 1 };
            if let Some(e) = self.ending.as_mut() {
                e.orbit[i] = (angle, radius, step, cx, cy, x, y);
            }
            i += 1;
        }
    }

    /// $89 text slide $5616. Returns true on the
    /// credits transition (mode $1C, music $91).
    fn ending_text_update(&mut self) -> bool {
        let (active, sub, x) = match self.ending.as_ref() {
            Some(e) => (e.text_active, e.text_sub, e.text_x),
            None => return false,
        };
        if !active {
            return false;
        }
        if sub == 2 {
            if x == 192 {
                if let Some(e) = self.ending.as_mut() {
                    e.text_sub = 4;
                    e.text_timer = 120;
                }
                return self.ending_text_timer();
            }
            if let Some(e) = self.ending.as_mut() {
                e.text_x += 16;
            }
            return false;
        }
        self.ending_text_timer()
    }

    fn ending_text_timer(&mut self) -> bool {
        let done = match self.ending.as_mut() {
            Some(e) => {
                e.text_timer -= 1;
                e.text_timer < 0
            }
            None => false,
        };
        if done {
            self.ending = None;
            self.flow.mode = flow::MODE_CREDITS;
            self.flow.timer = 0;
            self.music_mode = MUSIC_NONE;
            self.current_music_id = 0;
            self.play_music_id(romdata::MUSIC_CREDITS);
            self.render_screen();
            return true;
        }
        false
    }

    /// Sound-test play (ROM $32B0, v170 lane C): $94-$9F
    /// refused unless credits flag (JP only, unreachable
    /// overseas); credits+$9F ending, credits+$9E credits
    /// mode queueing $91; otherwise music $81-$93 / SFX
    /// $A0-$CF queued. $80 dispatches to nothing.
    fn play_sound_test(&mut self) {
        if self.flow.sound_test_refused() {
            return;
        }
        let id = self.flow.sound_test_rom_id();
        if self.flow.code.credits_unlocked && id == 0x9F {
            self.flow.zone = zones::ZONE_FZ; // ROM zone/act $0600
            self.flow.act = 0;
            self.enter_ending();
            return;
        }
        if self.flow.code.credits_unlocked && id == 0x9E {
            self.flow.mode = flow::MODE_CREDITS;
            self.flow.timer = 0;
            self.music_mode = MUSIC_NONE;
            self.current_music_id = 0;
            if self.rom.is_empty() {
                let song = synthetic_song(4, 2, true);
                let _ = self.smps.play_music_with_id(&song, 0x91);
                self.current_music_id = 0x91;
            } else {
                self.play_music_id(romdata::MUSIC_CREDITS);
            }
            return;
        }
        match id {
            0x81..=0x93 => {
                self.music_mode = MUSIC_NONE;
                self.current_music_id = 0;
                if self.rom.is_empty() {
                    let song = synthetic_song(4, 2, true);
                    let _ = self.smps.play_music_with_id(&song, id);
                    self.current_music_id = id;
                } else {
                    self.play_music_id(id);
                }
            }
            0xA0..=0xCF => {
                if self.rom.is_empty() {
                    self.play_sfx(SFX_RING);
                } else if let Some(data) = romdata::sfx_data(&self.rom, id) {
                    let data = data.to_vec();
                    let _ = self.smps.play_sfx_with_id(&data, 0x70, id);
                }
            }
            _ => {}
        }
    }

    /// Play a real ROM music id ($81-$93); 0 stops. No-op when
    /// already playing that id.
    fn play_music_id(&mut self, music_id: u8) {
        if music_id == 0 {
            self.smps.stop_music();
            self.current_music_id = 0;
            return;
        }
        if self.current_music_id == music_id && self.smps.music_playing() {
            return;
        }
        if let Some(data) = romdata::music_data(&self.rom, music_id) {
            let data = data.to_vec();
            if self.smps.play_music_with_id(&data, music_id).is_ok() {
                self.current_music_id = music_id;
            }
        }
    }

    fn play_sfx(&mut self, kind: u8) {
        if !self.rom.is_empty() {
            // Map engine events to real SFX ids (evidence in
            // romdata.rs). Extra-life/act-clear/emerald are
            // music jingles in the original.
            match kind {
                SFX_EXTRA_LIFE => {
                    // E4 in the jingle restores the saved song
                    // with fade-in; no timed restart (ROM $72B14).
                    self.play_music_id(romdata::MUSIC_EXTRA_LIFE);
                    return;
                }
                SFX_ACT_CLEAR => {
                    self.play_music_id(romdata::MUSIC_ACT_CLEAR);
                    return;
                }
                SFX_EMERALD => {
                    self.play_music_id(romdata::MUSIC_EMERALD);
                    self.music_restore_timer = 240;
                    return;
                }
                _ => {}
            }
            let sfx_id = match kind {
                SFX_RING => romdata::SFX_RING,
                SFX_JUMP => romdata::SFX_JUMP,
                SFX_SPRING => romdata::SFX_SPRING,
                SFX_HURT => romdata::SFX_HURT,
                SFX_EXPLOSION => romdata::SFX_EXPLOSION,
                SFX_MONITOR => romdata::SFX_POWERUP,
                SFX_CHECKPOINT => romdata::SFX_LAMPPOST,
                SFX_BOSS_HIT => romdata::SFX_BOSS_HIT,
                SFX_SPLASH => romdata::SFX_SPLASH,
                SFX_GIANT_RING => romdata::SFX_GIANT_RING,
                SFX_SIGNPOST => romdata::SFX_SIGNPOST,
                // No call-site evidence for these yet; nearest
                // documented ids, marked UNVERIFIED in PLAN.md.
                // Pause is silent in Sonic 1 (driver flag
                // only, ROM-proven); no SFX queued.
                SFX_PAUSE => 0,
                SFX_SEGA => {
                    // PCM chant at ROM $79688, 27000 bytes,
                    // 16270 Hz (capture correlation 0.917).
                    self.chant_pos = 0;
                    0
                }
                SFX_BUBBLE => 0xAD,
                SFX_BUTTON => 0xCD,
                SFX_TELEPORT => 0xBC,
                SFX_TELEPORT_IN => 0xBE,
                _ => romdata::SFX_RING,
            };
            if sfx_id != 0 {
                if let Some(data) = romdata::sfx_data(&self.rom, sfx_id) {
                    let data = data.to_vec();
                    let _ = self.smps.play_sfx_with_id(&data, 0x70, sfx_id);
                }
            }
            return;
        }
        let data = synthetic_sfx(kind);
        let _ = self.smps.play_sfx(&data, 0x70);
    }

    // ---- main tick ------------------------------------------

    pub fn tick(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        let bits = self.pad_bits();
        let pressed = bits & !self.prev_bits;

        match self.flow.mode {
            flow::MODE_LEVEL => self.tick_level(bits, pressed),
            flow::MODE_SPECIAL => self.tick_special(bits, pressed),
            flow::MODE_ACT_CLEAR => self.tick_act_clear(bits),
            flow::MODE_DEMO => self.tick_demo(pressed),
            flow::MODE_ENDING => self.tick_ending(),
            _ => {
                let event = self.flow.update(bits, pressed);
                if self.flow.mode == flow::MODE_SEGA && self.flow.timer == 74 {
                    self.play_sfx(SFX_SEGA);
                }
                self.handle_flow_event(event);
                self.render_screen();
            }
        }

        // Extra-life/emerald jingle ends -> restore level music.
        if self.music_restore_timer > 0 {
            self.music_restore_timer -= 1;
            if self.music_restore_timer == 0
                && (self.flow.mode == flow::MODE_LEVEL
                    || self.flow.mode == flow::MODE_DEMO)
            {
                self.current_music_id = 0;
                self.music_mode = MUSIC_NONE;
                self.play_music_mode(MUSIC_LEVEL);
            }
        }

        // Load-gap delayed zone song (v171 lane C):
        // start_level tick is T (counter-set frame);
        // decrement on T+1..T+29, load before the
        // sequencer frame of T+29. Driver stall: skip
        // the sequencer update on T+21..T+27 (delay
        // 8..=2 after decrement); synthesis below does
        // not stall (chip envelopes continue in ROM).
        let mut driver_stall = false;
        if self.level_music_delay > 0 {
            self.level_music_delay -= 1;
            if self.level_music_delay == 0 {
                self.play_music_mode(MUSIC_LEVEL);
            } else if self.level_music_delay <= 8
                && self.level_music_delay >= 2
            {
                driver_stall = true;
            }
        }
        // Audio: sequencer frame + 800 stereo frames at
        // 48 kHz (one 60 Hz frame), volume-scaled, queued
        // for the host submit in lib.rs / harness capture.
        if !driver_stall {
            self.smps.update_frame(&mut self.ym, &mut self.psg);
        }
        // E4 extra-life restore resumes the saved song inside
        // the driver; keep the game-side id in sync with it.
        if self.smps.song_id() != 0 {
            self.current_music_id = self.smps.song_id();
        }
        if self.dev_fast {
            // Planner clones: sequencer state above still
            // advances; synthesis/render are output-only.
            self.audio_out.clear();
            self.dma_queue = crate::vdp::DmaQueue::new();
            self.prev_bits = bits;
            return;
        }
        let mut i: usize = 0;
        while i < self.audio_buf.len() {
            self.audio_buf[i] = 0;
            i = i + 1;
        }
        // Split borrows: smps renders through ym/psg into buf.
        let mut buf = std::mem::take(&mut self.audio_buf);
        self.smps.render(&mut self.ym, &mut self.psg, &mut buf, 48000);
        let vol = self.config.music_volume.min(100) as i32;
        if self.chant_pos >= 0 && self.rom.len() >= 0x79688 + 27000 {
            let mut n: usize = 0;
            while n < buf.len() / 2 {
                let idx = (self.chant_pos as usize * 16270) / 48000;
                if idx >= 27000 {
                    self.chant_pos = -1;
                    break;
                }
                // SIMD mix (GamePKG simd_u32x4_add, bitcast
                // i32 lanes): identical wrapping-add result.
                let sample = (self.rom[0x79688 + idx] as i32 - 128) * 160;
                let lanes = crate::gamepkg::simd_u32x4_add(
                    [buf[n * 2] as u32, buf[n * 2 + 1] as u32, 0, 0],
                    [sample as u32, sample as u32, 0, 0],
                );
                buf[n * 2] = lanes[0] as i32;
                buf[n * 2 + 1] = lanes[1] as i32;
                self.chant_pos += 1;
                n += 1;
            }
        }
        let mut j: usize = 0;
        while j < buf.len() {
            let v = (buf[j] * vol) / 100;
            self.audio_out.push(v.clamp(-32768, 32767) as i16);
            j = j + 1;
        }
        self.audio_buf = buf;
        if self.audio_out.len() > 48000 * 2 * 10 {
            // Host not draining (dev): keep bounded.
            let drop = self.audio_out.len() - 48000 * 2 * 5;
            self.audio_out.drain(0..drop);
        }

        self.vdp
            .apply_dma_queue(&mut self.dma_queue, &self.rom, &self.ram);
        if self.flow.mode != flow::MODE_SPECIAL {
            self.vdp.render(&mut self.fb);
        }
        self.prev_bits = bits;
    }

    fn handle_flow_event(&mut self, event: u8) {
        match event {
            flow::EVENT_START_GAME => {
                if self.flow.mode == flow::MODE_SPECIAL {
                    // Level-select SS pick (ROM $331A):
                    // no fade.
                    self.start_special_stage();
                } else {
                    // StartGame common exit fade (ROM
                    // $3370): title / level-select level
                    // pick. Level entry fades again in
                    // start_level; zone song loads 29f
                    // later (load gap measured v171).
                    self.smps.fade_out_music();
                    self.checkpoint = None;
                    self.score = ScoreTracker::new();
                    let (z, a) = (self.flow.zone, self.flow.act);
                    self.start_level(z, a);
                }
            }
            flow::EVENT_START_DEMO => {
                // Title idle timeout fade (ROM $33F6);
                // level-mode entry fade is skipped in
                // demo ($37AE demo exception).
                self.smps.fade_out_music();
                self.level_entry_demo = true;
                // Demo length: 1796 gameplay frames
                // (capture RAM $FFF614).
                self.demo_timer = 1796;
                if !self.rom.is_empty() {
                    // Real attract demos: 4 streams (GHZ, MZ,
                    // SYZ, Special Stage; order probable from
                    // archaeology, GHZ first proven by capture).
                    let idx = self.flow.demo_index as usize % 4;
                    let pairs = romdata::load_demo(&self.rom, true, idx * 2);
                    let mut data: Vec<u8> = Vec::new();
                    let mut i = 0;
                    while i < pairs.len() {
                        let (buttons, mut duration) = pairs[i];
                        while duration > 255 {
                            data.push(buttons);
                            data.push(255);
                            duration -= 255;
                        }
                        data.push(buttons);
                        data.push(duration as u8);
                        i += 1;
                    }
                    data.push(0xFF);
                    data.push(0);
                    self.demo = Some(DemoPlayer::new(data));
                    self.checkpoint = None;
                    match idx {
                        1 => self.start_level(zones::ZONE_MZ, 0),
                        2 => self.start_level(zones::ZONE_SYZ, 0),
                        3 => self.start_special_stage(),
                        _ => self.start_level(zones::ZONE_GHZ, 0),
                    }
                    self.flow.mode = flow::MODE_DEMO;
                } else {
                    let idx = self.flow.demo_index as usize % flow::DEMO_ROTATION.len();
                    let (z, a) = flow::DEMO_ROTATION[idx];
                    // Synthetic demo input: run right, jump
                    // periodically.
                    let mut data: Vec<u8> = Vec::new();
                    let mut n = 0;
                    while n < 20 {
                        data.push(flow::BTN_RIGHT);
                        data.push(50);
                        data.push(flow::BTN_RIGHT | flow::BTN_B);
                        data.push(12);
                        n = n + 1;
                    }
                    data.push(0xFF);
                    data.push(0);
                    self.demo = Some(DemoPlayer::new(data));
                    if z == 7 {
                        self.start_special_stage();
                        self.flow.mode = flow::MODE_DEMO;
                    } else {
                        self.checkpoint = None;
                        self.start_level(z, a);
                        self.flow.mode = flow::MODE_DEMO;
                    }
                }
                self.level_entry_demo = false;
            }
            flow::EVENT_RING_SOUND => {
                self.play_sfx(SFX_RING);
            }
            flow::EVENT_TO_TITLE => {
                self.enter_title();
            }
            flow::EVENT_GAME_OVER_DONE | flow::EVENT_ENDING_DONE => {
                self.enter_sega();
            }
            flow::EVENT_SOUND_TEST_PLAY => {
                self.play_sound_test();
            }
            flow::EVENT_CONTINUE_USED => {
                self.checkpoint = None;
                let (z, a) = (self.flow.zone, self.flow.act);
                self.start_level(z, a);
            }
            _ => (),
        }
    }

    /// Start attract demo `idx` (0 GHZ, 1 MZ, 2 SYZ, 3 SS)
    /// immediately; used by the dev harness and flow event.
    pub fn start_demo(&mut self, idx: usize) {
        self.flow.demo_index = (idx % 4) as u8;
        self.handle_flow_event(flow::EVENT_START_DEMO);
        // Capture RAM $FFF614: demo length 1796 gameplay
        // frames (set before gameplay, decrements only
        // once gameplay runs; demo ends when it hits 0).
        // SS demo: timer 1800, player frozen ~23 frames
        // before demo input begins (capture cap9838-9861).
        if idx % 4 == 3 {
            self.demo_timer = 1800;
            self.ss_demo_delay = 23;
            // Capture held-button transitions land one
            // frame before the demo pair boundaries: the
            // first demo frame is consumed during entry,
            // before the player unfreezes.
            if let Some(d) = self.demo.as_mut() {
                d.next_frame();
            }
        } else {
            self.demo_timer = 1796;
            self.ss_demo_delay = 0;
        }
    }

    /// ROM fade-set -> gameplay (mode bit7 clear), dense
    /// capture v177 lane F: GHZ231 LZ213 MZ225 SYZ225
    /// SLZ216 SBZ/FZ217 SBZ3(LZ4)214. Guest card was
    /// uniformly 198; lengthen by N=total-198 as extra
    /// card hold (slide-in unchanged, slide-out/animal
    /// shift by N). Play-zone keyed.
    fn card_frames(&self) -> u16 {
        match (self.flow.zone, self.flow.act) {
            (0, _) => 231,
            (3, _) => 213,
            (1, _) | (2, _) => 225,
            (4, _) => 216,
            (5, 2) => 214,
            _ => 217,
        }
    }

    /// Act-relative phase frame for object/water phase
    /// gates. ROM trapdoor $1582E phases on $FE04, the
    /// act frame counter (0 at mode-clear, +1/frame in
    /// gameplay, frozen in card; dense capture v177
    /// lane F), not a global counter. Guest previously
    /// used self.frame, which coincides only because
    /// --start-level gameplay began at frame 199
    /// (act_frames 1 + 198). Card lengthening shifts
    /// self.frame by N; act-relative phase does not.
    fn phase_frame(&self) -> u64 {
        self.act_frames as u64 + 198
    }

    fn tick_demo(&mut self, pressed: u8) {
        if pressed != 0 {
            self.enter_title();
            self.render_screen();
            return;
        }
        // Demo input starts at gameplay, not during the
        // title-card phase (capture: GHZ demo idle pair
        // 75f runs from gameplay frame 1153, Sonic moves
        // at ~1228). Consuming it during the card would
        // desync the whole demo.
        let in_card = (self.real_level && self.title_card_timer < self.card_frames())
            || self.ss_demo_delay > 0;
        let bits = if in_card {
            0
        } else {
            match self.demo.as_mut() {
                Some(d) => d.next_frame(),
                None => 0,
            }
        };
        let finished = match self.demo.as_ref() {
            Some(d) => d.finished,
            None => true,
        };
        // Drive pad from demo bits, run level logic.
        let saved = PadState {
            up: self.pad.up,
            down: self.pad.down,
            left: self.pad.left,
            right: self.pad.right,
            a: self.pad.a,
            b: self.pad.b,
            c: self.pad.c,
            start: self.pad.start,
        };
        self.pad.up = bits & flow::BTN_UP != 0;
        self.pad.down = bits & flow::BTN_DOWN != 0;
        self.pad.left = bits & flow::BTN_LEFT != 0;
        self.pad.right = bits & flow::BTN_RIGHT != 0;
        self.pad.a = bits & flow::BTN_A != 0;
        self.pad.b = bits & flow::BTN_B != 0;
        self.pad.c = bits & flow::BTN_C != 0;
        self.pad.start = false;
        if self.special.is_some() {
            // SS attract demo: demo input drives the
            // special-stage player. In demo playback the
            // pressed byte equals the held byte, so a held
            // button jumps on the first grounded frame.
            // Frame order as the original loop: VInt BG
            // step, object update, draw, BG deformation
            // (hscroll displayed next frame). During the
            // entry delay everything is frozen (capture
            // BG phase at attract10200 proves the cycle
            // does not run through the delay).
            let jump = bits & (flow::BTN_A | flow::BTN_B | flow::BTN_C) != 0;
            let left = bits & flow::BTN_LEFT != 0;
            let right = bits & flow::BTN_RIGHT != 0;
            let mut finished = false;
            let in_delay = self.ss_demo_delay > 0;
            if !in_delay {
                if let Some(bg) = self.ss_bg.as_mut() {
                    bg.vint();
                }
            }
            if self.ss_demo_delay > 0 {
                self.ss_demo_delay -= 1;
            } else if let Some(ss) = self.special.as_mut() {
                ss.update(left, right, jump);
                // The demo ends when the exit spin reaches
                // speed $1800 and the mode byte switches to
                // results (capture state freezes there);
                // normal play spins on to $3000 + wait.
                finished = ss.is_finished() || ss.results_started();
            }
            self.drain_ss_sfx();
            self.render_special();
            if !in_delay {
                if let Some(bg) = self.ss_bg.as_mut() {
                    bg.deform(&mut self.vdp);
                }
            }
            if finished {
                self.special = None;
                self.flow.mode = flow::MODE_TITLE;
                self.flow.timer = 0;
                self.demo = None;
            }
            self.pad = saved;
            if !in_card && self.demo_timer > 0 {
                self.demo_timer -= 1;
            }
            if finished || (!in_card && self.demo_timer == 0) {
                self.special = None;
                self.flow.demo_index = (self.flow.demo_index + 1) % 4;
                self.enter_title();
            } else {
                self.flow.mode = flow::MODE_DEMO;
            }
            return;
        }
        self.tick_level(bits, 0);
        self.pad = saved;
        // tick_level may change mode (death/clear): ROM-
        // proven death-in-demo exits to Sega mode after
        // the death sequence, no respawn.
        if self.flow.mode != flow::MODE_LEVEL && self.flow.mode != flow::MODE_DEMO {
            self.enter_sega();
        } else {
            self.flow.mode = flow::MODE_DEMO;
        }
        if !in_card && self.demo_timer > 0 {
            self.demo_timer -= 1;
        }
        if (finished || (!in_card && self.demo_timer == 0))
            && self.flow.mode == flow::MODE_DEMO
        {
            let rotation = if self.rom.is_empty() {
                flow::DEMO_ROTATION.len() as u8
            } else {
                4
            };
            self.flow.demo_index = (self.flow.demo_index + 1) % rotation;
            self.enter_title();
        }
    }

    // ---- level gameplay -------------------------------------

    fn tick_level(&mut self, bits: u8, pressed: u8) {
        if self.flow.toggle_pause(pressed) {
            self.play_sfx(SFX_PAUSE);
        }
        if self.flow.paused {
            // Slow-motion tier ($FFE1, ROM $13D4): in
            // pause, B held / C pressed advances one
            // frame; A resets to the title screen.
            if self.flow.code.slowmo_unlocked
                && pressed & flow::BTN_A != 0
            {
                self.flow.paused = false;
                self.checkpoint = None;
                self.enter_title();
                self.render_screen();
                return;
            }
            let advance = self.flow.code.slowmo_unlocked
                && (bits & flow::BTN_B != 0
                    || pressed & flow::BTN_C != 0);
            if !advance {
                self.render_level();
                if !self.real_level {
                    gfx::write_text(&mut self.vdp, gfx::WINDOW_BASE, 17, 14, "PAUSED", 0, true);
                }
                return;
            }
        }
        // Title-card phase (real mode): gameplay frozen
        // for card_frames() after level start (ROM
        // fade-set -> mode-clear, zone PLC-dependent;
        // GHZ title fade 702, gameplay 933 = 231); act
        // timer does not run. Demo shares the card.
        if self.real_level && self.title_card_timer < self.card_frames() {
            self.title_card_timer += 1;
            self.render_card_phase();
            return;
        }
        if self.real_level && self.title_card_timer < 400 {
            self.title_card_timer += 1;
        }
        // Animal art load (closeout s.4): the title-card
        // object queues PLC 2 and PLC (21+internal zone)
        // when the card finishes/off-screen -- here, when
        // the card sprites are gone (timer 318), so the
        // slide-out is not corrupted. PLC 21-26 load the
        // zone animal pair to tiles $580 (18t) and $592
        // (14t) over the card art; PLC 2 restores tile
        // $5A0. Internal zone order GHZ0 LZ1 MZ2 SLZ3 SYZ4
        // SBZ5 (SBZ3 is internal LZ, so PLC 22). Final Zone
        // has no animal pair (ending uses PLC 28, separate).
        if self.real_level && !self.animal_art_loaded && self.title_card_timer >= self.card_frames() + 120 {
            self.animal_art_loaded = true;
            let (rom_zone, _) = romdata::play_to_rom(self.flow.zone, self.flow.act);
            if rom_zone <= 5 && self.flow.zone != zones::ZONE_FZ {
                let rom = std::mem::take(&mut self.rom);
                romdata::execute_plc(&mut self.vdp, &rom, 2);
                romdata::execute_plc(&mut self.vdp, &rom, 21 + rom_zone);
                self.rom = rom;
            }
        }
        self.act_frames = self.act_frames.wrapping_add(1);
        self.update_palette_cycle_state();
        self.update_animated_art();

        // Debug placement mode (debug cheat): B toggles,
        // A/C cycle object, arrows move Sonic freely.
        if self.flow.debug_mode && pressed & flow::BTN_B != 0 {
            self.debug_placement = !self.debug_placement;
        }
        if self.debug_placement {
            if pressed & flow::BTN_A != 0 {
                self.debug_object_id = self.debug_object_id.wrapping_sub(1);
            }
            if pressed & flow::BTN_C != 0 {
                self.debug_object_id = self.debug_object_id.wrapping_add(1);
            }
            let speed: i32 = 2 * 256;
            if bits & flow::BTN_LEFT != 0 {
                self.player.x = self.player.x - speed;
            }
            if bits & flow::BTN_RIGHT != 0 {
                self.player.x = self.player.x + speed;
            }
            if bits & flow::BTN_UP != 0 {
                self.player.y = self.player.y - speed;
            }
            if bits & flow::BTN_DOWN != 0 {
                self.player.y = self.player.y + speed;
            }
            self.update_camera();
            self.render_level();
            return;
        }

        // Camera scroll update runs before the player
        // moves in the original (capture: screen_x =
        // 160 + xvel while running, cam lags one frame).
        if self.real_level {
            self.update_camera();
        }
        // Player physics against level collision.
        let pad = self.pad_input();
        let prev = self.prev_pad_input();
        let was_airborne = self.player.airborne;
        let was_jumping = self.player.jumping;
        if let Some(level) = self.level.as_mut() {
            level.loop_swap(
                self.player.x_px(),
                self.player.y_px(),
                self.player.angle,
                self.player.gsp,
            );
        }
        // Standing-on-object flag only persists while a
        // platform is actually under Sonic's feet; running
        // off the edge must fall (capture SYZ demo pf431:
        // Sonic leaves the moving block and falls to the
        // ground, port ran on air at block height).
        if self.player.on_object && !self.player.airborne {
            let feet = self.player.y_px() + self.player.height as i32;
            let mut supported = false;
            let mut idx = 0;
            while idx < 128 {
                if let Some(o) = self.objects.get(idx) {
                    if o.alive
                        && o.id != objects::ID_GRAB_POLE
                        && objects::standing_dx_ok(
                            o,
                            self.player.x_px(),
                        )
                        && feet
                            >= objects::solid_top_y(o, self.player.x_px()) - 4
                        && feet
                            <= objects::solid_top_y(o, self.player.x_px()) + 10
                    {
                        supported = true;
                    }
                }
                idx += 1;
            }
            if !supported {
                self.player.on_object = false;
            }
        }
        // React uses pre-move yvel (capture SYZ pf407:
        // rising vy-128 kill sets vy240; post-gravity
        // vy40 would take the falling-below branch).
        // GHZ tunnel chunk $1F forces a roll at speed
        // (capture pf1837: Sonic x6148 held Right only,
        // height 19->14, status rolling, gsp 1536).
        if self.flow.zone == 0
            && !self.player.airborne
            && !self.player.rolling
            && self.player.gsp.abs() >= crate::player::ROLL_MIN_SPEED
        {
            if let Some(level) = self.level.as_ref() {
                if level.chunk_at(self.player.x_px(), self.player.y_px(), false) == 0x1F {
                    self.player.rolling = true;
                    self.player.height = crate::player::HEIGHT_ROLL;
                    self.player.width = crate::player::WIDTH_ROLL;
                    self.player.y += 5 << 8;
                }
            }
        }
        // Platform landing that the original's SolidObject
        // top window (0 <= d3 < 16, ROM $FBB0) already
        // caught at the end of the previous step: feet
        // within the standing window at step start land
        // before physics, so ground accel/friction (+-12)
        // applies this step instead of air accel (+24).
        // Capture MZ pf581 end: feet 613.21, swinging
        // platform top 618 by port slope (within top-5), pf582 vx938 =
        // 926+12 ground; port air step gave 950. Contrast
        // SYZ pf422: $56 block top 947, feet 942.97 is
        // the same integer top-5, but capture counts the
        // air step (vx1131+24=1155, lands end of step,
        // gsp1155); pre-landing there gave ground accel
        // 1143 and dgsp-12 for the rest of the demo.
        // So this pre-land is $2F-only, not $56, and
        // only with a direction held: MZ pf757 held00
        // feet488 top493 capture counts the air step
        // and lands pf758 gsp408 (friction at landing,
        // ground move pf759); pre-landing applied
        // friction+move a step early. MZ pf582 held
        // Right pre-lands with ground accel938.
        // Only the missed-by-one case (integer feet
        // == top-5, outside standing_on's top-4
        // window) pre-lands: MZ pf1132 start feet
        // 638.73, $2F top641 (d3=0 guest, -1 ROM
        // plat691) is a genuine airborne step --
        // MAME tap air accel vx1306+24=1330, lands
        // gsp1330 x2446.414 y623.727; pre-landing
        // gave ground accel1318 and dg-12 after.
        if self.player.airborne
            && self.player.yvel > 0
            && (pad.left ^ pad.right)
        {
            let feet = self.player.y_px() + self.player.height as i32;
            let mut land_top: Option<i32> = None;
            let mut idx = 0;
            while idx < 128 {
                if let Some(o) = self.objects.get(idx) {
                    if o.alive
                        && o.id == objects::ID_MZ_PLATFORM
                        && (o.x_px() - self.player.x_px()).abs()
                            <= o.width as i32
                    {
                        let top = objects::solid_top_y(o, self.player.x_px());
                        if feet == top - 5 {
                            land_top = Some(top);
                        }
                    }
                }
                idx += 1;
            }
            if let Some(top) = land_top {
                self.player.gsp = self.player.xvel;
                self.player.yvel = 0;
                self.player.jumping = false;
                self.player.rolling = false;
                if self.player.height == 14 {
                    self.player.height = 19;
                    self.player.width = crate::player::WIDTH;
                    self.player.y -= 5 * 256;
                }
                self.player.y = (top - self.player.height as i32) * 256
                    + (self.player.y & 0xFF);
                self.player.on_object = true;
                self.player.airborne = false;
            }
        }
        let pre_yvel = self.player.yvel;
        self.pre_player_y = self.player.y;
        if self.teleport.is_some() {
            // $72 tube: control locked, physics suspended
            // (ROM $FFF7C8 = $81, Sonic routine 2).
            self.tick_teleport();
        } else if self.level.is_some() {
            let level_ref = self.level.as_ref().unwrap();
            let ground = LevelGround { level: level_ref };
            self.player.update(&pad, &prev, &ground);
        }
        // ROM $12CE2 powerup expiry (v137): shoes $E3
        // slowdown; invincibility restores zone music
        // $81-$86 table $12CC8 unless boss $F7AA or
        // air $FE14 < $C (drown_timer < 720 frames).
        if self.player.speed_shoes_expired {
            self.player.speed_shoes_expired = false;
            self.smps.set_speedup(false);
        }
        if self.player.invincible_expired {
            self.player.invincible_expired = false;
            if self.music_mode == MUSIC_INVINCIBLE
                && self.player.drown_timer >= 720
            {
                self.current_music_id = 0;
                self.music_mode = MUSIC_NONE;
                self.play_music_mode(MUSIC_LEVEL);
            }
        }
        if !was_jumping && self.player.jumping {
            self.play_sfx(SFX_JUMP);
        }
        let _ = was_airborne;

        // ROM water machine $3C32 + oscillation:
        // surface = current + 0..15.
        if self.real_level {
            let has_water = match self.level.as_ref() {
                Some(level) => level.has_water,
                None => false,
            };
            if has_water {
                let act = if self.flow.zone == zones::ZONE_LZ {
                    self.flow.act
                } else {
                    3
                };
                let (cur, tgt, stg) = water_machine(
                    act,
                    self.camera.x,
                    self.player.y_px(),
                    self.water_current,
                    self.water_target,
                    self.water_stage,
                );
                self.water_current = cur;
                self.water_target = tgt;
                self.water_stage = stg;
                if let Some(level) = self.level.as_mut() {
                    let ph = ((self.act_frames + 198) & 255) as u8;
                    let off = ((crate::player::sin256(ph) + 256) * 15) >> 9;
                    level.water_level = self.water_current + off;
                }
            }
        }
        // Water state.
        if let Some(level) = self.level.as_ref() {
            if level.has_water {
                let in_water = self.player.y_px() > level.water_level;
                if in_water != self.player.underwater
                    && self.player.set_underwater(in_water)
                {
                    self.play_sfx(SFX_SPLASH);
                }
            }
        }
        if self.player.underwater && self.player.drown_timer == 0 && !self.player.dead {
            self.player.die();
        }

        // Objects.
        let mut ctx = ObjCtx::new();
        ctx.player_x = self.player.x_px();
        ctx.player_y = self.player.y_px();
        ctx.player_rolling = self.player.rolling;
        ctx.player_jumping = self.player.jumping;
        ctx.player_height = self.player.height as i32;
        ctx.player_yvel = pre_yvel;
        ctx.player_yvel_now = self.player.yvel;
        ctx.player_xvel = self.player.xvel;
        ctx.player_dead = self.player.dead;
        ctx.player_rings = self.player.rings;
        ctx.player_invincible = self.player.invincible_timer > 0;
        ctx.player_hurt_timer = self.player.hurt_timer;
        ctx.player_shield = self.player.shield;
        ctx.player_gsp = self.player.gsp;
        ctx.player_airborne = self.player.airborne;
        ctx.player_on_object = self.player.on_object;
        ctx.standing_fresh = self.objects.standing_fresh();
        ctx.stand_snap_lag = self.objects.stand_snap_lag();
        ctx.player_teleporting = self.teleport.is_some();
        ctx.pad_held = bits;
        ctx.pad_pressed = pressed;
        ctx.player_routine_ge4 =
            self.player.dead || self.player.hurt_state;
        let rom_za =
            romdata::play_to_rom(self.flow.zone, self.flow.act);
        ctx.zone = rom_za.0;
        ctx.act = rom_za.1;
        ctx.boss_defeated = match &self.boss {
            None => true,
            Some(b) => b.state >= zones::BOSS_DEFEATED,
        };
        // Advance video-domain oscillators once per logic
        // tick after the title card. Capture RAM $FFFE60:
        // init (128,0) at gameplay pf199 and pf200, first
        // advance pf201 (130,2); advancing from pf199 put
        // port platforms 2 advances ahead (MZ pf757
        // platform y544 vs capture 542, osc1 port4288 =
        // capture pf759). So hold init for 2 ticks.
        if !self.real_level || self.title_card_timer >= self.card_frames() {
            const ACCEL: [i32; 8] = [2, 2, 2, 2, 4, 8, 8, 4];
            const HALF: [i32; 8] = [126, 156, 180, 220, 126, 44, 128, 180];
            let mut i = 0;
            while i < 8 {
                ctx.osc_prev[i] = self.osc_val[i] >> 8;
                if self.osc_age >= 2 {
                    self.osc_timer[i] -= 1;
                    if self.osc_timer[i] <= 0 {
                        self.osc_timer[i] = HALF[i];
                    }
                    // Speed peaks at quarter period: accel
                    // sign + for first/last quarter, - for
                    // middle half (value returns to 128).
                    let ph = (self.osc_age - 2) % (HALF[i] * 2);
                    let sign = if ph < HALF[i] / 2
                        || ph >= HALF[i] + HALF[i] / 2
                    {
                        1
                    } else {
                        -1
                    };
                    self.osc_speed[i] += ACCEL[i] * sign;
                    self.osc_val[i] += self.osc_speed[i];
                }
                ctx.osc[i] = self.osc_val[i] >> 8;
                i += 1;
            }
            if self.osc_age >= 2 {
                // ROM $4176 entries 10-13: dir set:
                // speed -= accel, value += speed,
                // clear dir when value byte <
                // threshold; dir clear: speed +=
                // accel, set dir when byte >=
                // threshold. Accel/threshold $41C6.
                const SQ_ACCEL: [i32; 4] = [2, 3, 5, 7];
                const SQ_THRESH: [i32; 4] = [32, 48, 80, 112];
                let mut k = 0;
                while k < 4 {
                    if self.osc_sq_dir[k] {
                        self.osc_sq_speed[k] -= SQ_ACCEL[k];
                        self.osc_sq_val[k] += self.osc_sq_speed[k];
                        if (self.osc_sq_val[k] >> 8) < SQ_THRESH[k] {
                            self.osc_sq_dir[k] = false;
                        }
                    } else {
                        self.osc_sq_speed[k] += SQ_ACCEL[k];
                        self.osc_sq_val[k] += self.osc_sq_speed[k];
                        if (self.osc_sq_val[k] >> 8) >= SQ_THRESH[k] {
                            self.osc_sq_dir[k] = true;
                        }
                    }
                    ctx.osc_sq[k] = (
                        self.osc_sq_val[k] >> 8,
                        self.osc_sq_speed[k],
                    );
                    k += 1;
                }
                // Entries 8/9 ($FE80/$FE84): same
                // $4176 update, accel2/threshold80
                // ($41C6 pairs 8/9), $5A circling
                // platform mover $10DEC (v132).
                let mut k = 0;
                while k < 2 {
                    if self.osc_circ_dir[k] {
                        self.osc_circ_speed[k] -= 2;
                        self.osc_circ_val[k] +=
                            self.osc_circ_speed[k];
                        if (self.osc_circ_val[k] >> 8) < 80 {
                            self.osc_circ_dir[k] = false;
                        }
                    } else {
                        self.osc_circ_speed[k] += 2;
                        self.osc_circ_val[k] +=
                            self.osc_circ_speed[k];
                        if (self.osc_circ_val[k] >> 8) >= 80 {
                            self.osc_circ_dir[k] = true;
                        }
                    }
                    ctx.osc_circ[k] =
                        self.osc_circ_val[k] >> 8;
                    k += 1;
                }
            } else {
                let mut k = 0;
                while k < 4 {
                    ctx.osc_sq[k] = (
                        self.osc_sq_val[k] >> 8,
                        self.osc_sq_speed[k],
                    );
                    k += 1;
                }
                ctx.osc_circ = [
                    self.osc_circ_val[0] >> 8,
                    self.osc_circ_val[1] >> 8,
                ];
            }
            self.osc_age += 1;
        }
        ctx.water_level = match self.level.as_ref() {
            Some(l) if l.has_water => l.water_level,
            _ => i32::MAX / 2,
        };
        ctx.atan_table = romdata::ss_atan_table(&self.rom);
        ctx.frame = self.phase_frame();
        ctx.camera_x = self.camera.x;
        ctx.camera_y = self.camera.y;
        self.stream_objects();
        self.init_new_animals();
        // Edge/wall probe for ground patrollers: set
        // extra[5] when the floor ahead (16 px in the
        // facing direction, at feet level) drops away
        // or a wall blocks. Capture: Crabmeat stops at
        // platform edges, Motobug turns at edges/walls.
        if let Some(level) = self.level.as_ref() {
            let mut idx = 0;
            while idx < 128 {
                let mut snap = 0i32;
                let mut extra5_probe: Option<i16> = None;
                let mut push_probe: Option<(i16, i16, i16, i16)> =
                    None;
                let mut lz_probe: Option<(i16, i16, i16)> = None;
                let probe = match self.objects.get(idx) {
                    Some(o) if o.alive => {
                        if o.id == objects::ID_PUSH_BLOCK {
                            // ROM $33 probes: floor below the
                            // block bottom ($14E18) and walls
                            // beyond its sides, for pushing,
                            // gravity and sliding.
                            let bottom = o.y_px() + o.height as i32;
                            let (mut fd, _) = level.floor_dist(o.x_px(), bottom, 0);
                            // ROM $C07E: landing block id
                            // (entry & $3FF) >= $16A is lava:
                            // the block slides on it.
                            let mut floor_block = if fd >= 0
                                && fd <= 512
                            {
                                (level.entry_at(
                                    o.x_px(),
                                    bottom + fd,
                                ) & 0x03FF) as i16
                            } else if fd < 0 && fd >= -16 {
                                (level.entry_at(o.x_px(), bottom)
                                    & 0x03FF) as i16
                            } else {
                                0
                            };
                            // Solid-object tops also support
                            // $33 (MZ1 $33@2680,976 rests on
                            // sunk $31 top 992; terrain-only
                            // probe dropped it through the
                            // west gap into the shaft).
                            {
                                let mut j = 0;
                                while j < 128 {
                                    if j != idx {
                                        if let Some(q) = self.objects.get(j) {
                                            if q.alive
                                                && matches!(q.id, objects::ID_MZ_BLOCK | objects::ID_MZ_PLATFORM2 | objects::ID_MZ_PLATFORM | objects::ID_MZ_BLOCK46 | objects::ID_MZ_STATIC | objects::ID_INVISIBLE_BLOCK | objects::ID_BUTTON)
                                                && (o.x_px() - q.x_px()).abs() <= objects::standing_span(q)
                                            {
                                                let cand = objects::solid_top_y(q, o.x_px()) - bottom;
                                                if cand >= -16 && (fd > 512 || cand < fd) {
                                                    fd = cand;
                                                    floor_block = 0;
                                                }
                                            }
                                        }
                                    }
                                    j += 1;
                                }
                            }
                            let wr = level.wall_dist_right(
                                o.x_px() + o.width as i32 + 11,
                                o.y_px(),
                                0,
                            );
                            let wl = level.wall_dist_left(
                                o.x_px() - o.width as i32 - 11,
                                o.y_px(),
                                0,
                            );
                            push_probe = Some((
                                wr.clamp(-32, 512) as i16,
                                wl.clamp(-32, 512) as i16,
                                fd.clamp(-32, 512) as i16,
                                floor_block,
                            ));
                        }
                        if o.id == objects::ID_LZ_BLOCK {
                            // ROM $61 floor/ceiling checks
                            // ($14E18/$14F9E): extra[5]=floor
                            // dist below bottom, extra[6]=
                            // ceiling dist above top.
                            let (fd, _) = level.floor_dist(
                                o.x_px(),
                                o.y_px() + o.height as i32,
                                0,
                            );
                            let (cd, _) = level.ceil_dist(
                                o.x_px(),
                                o.y_px() - o.height as i32,
                                0,
                            );
                            lz_probe = Some((
                                fd.clamp(-32, 512) as i16,
                                cd.clamp(-32, 512) as i16,
                                0,
                            ));
                        }
                        if o.id == objects::ID_MZ_BLOCK46
                            && o.extra[1] == 3
                        {
                            // ROM $46 type3 FindFloor
                            // ($14E18 at x, y+15):
                            // extra[5]=floor dist.
                            let (fd, _) = level.floor_dist(
                                o.x_px(),
                                o.y_px() + 15,
                                0,
                            );
                            lz_probe = Some((
                                fd.clamp(-32, 512) as i16,
                                0,
                                0,
                            ));
                        }
                        if o.id == objects::ID_MOVING_BLOCK_52
                            && o.extra[1] == 6
                        {
                            // ROM $52 type6 FindFloor
                            // ($14E18 at x, y+height):
                            // extra[0]=floor dist.
                            let (fd, _) = level.floor_dist(
                                o.x_px(),
                                o.y_px() + o.height as i32,
                                0,
                            );
                            lz_probe = Some((
                                fd.clamp(-32, 512) as i16,
                                0,
                                0,
                            ));
                        }
                        if o.id == objects::ID_MOVING_BLOCK_52
                            && matches!(o.extra[1], 3 | 5)
                        {
                            // ROM $52 type3/5 wall check
                            // ($FF40/$FF60 via $14EDA):
                            // FindWall right at
                            // (x + width, y); extra[0]=dist.
                            let (wd, _) = level.wall_sensor(
                                o.x_px() + o.width as i32,
                                o.y_px(),
                                false,
                            );
                            lz_probe = Some((wd.clamp(-32, 512) as i16, 0, 0));
                        }
                        if o.id == objects::ID_LZ_HARPOON
                            && o.extra[6] == 1
                        {
                            // ROM $62 child wall check
                            // ($1506C/$14EDA, probe +-8):
                            // extra[7]=wall dist ahead.
                            let wd = if o.xvel > 0 {
                                level.wall_dist_right(
                                    o.x_px() + 8,
                                    o.y_px(),
                                    0,
                                )
                            } else {
                                level.wall_dist_left(
                                    o.x_px() - 8,
                                    o.y_px(),
                                    0,
                                )
                            };
                            lz_probe = Some((0, 0, wd.clamp(-32, 512) as i16));
                        }
                        if o.id == objects::ID_ROLLER {
                            // ROM $E106/$E13A floor probe
                            // at y+8 ($17).
                            let (fd, _) =
                                level.floor_dist(o.x_px(), o.y_px() + 8, 0);
                            extra5_probe =
                                Some(fd.clamp(-32, 512) as i16);
                        }
                        if o.id == objects::ID_BATBRAIN
                            && o.extra[1] == 3
                        {
                            // ROM $101D2 ceiling probe.
                            let (cd, _) =
                                level.ceil_dist(o.x_px(), o.y_px() - 8, 0);
                            extra5_probe =
                                Some(cd.clamp(-32, 512) as i16);
                        }
                        if o.id == objects::ID_CANNONBALL
                            && o.extra[1] == 1
                        {
                            // ROM $8C7E floor probe at y+8.
                            let (fd, _) =
                                level.floor_dist(o.x_px(), o.y_px() + 8, 0);
                            extra5_probe =
                                Some(fd.clamp(-32, 512) as i16);
                        }
                        let ground_enemy = o.id == objects::ID_CRABMEAT
                            || o.id == objects::ID_MOTOBUG
                            || o.id == objects::ID_CATERKILLER
                            || o.id == objects::ID_YADRIN;
                        // v74: Roller/BallHog snap to floor
                        // (init ObjectFall) but have no
                        // edge turn; Bomb has no floor
                        // probe at all (ROM $119F6).
                        let snap_enemy = ground_enemy
                            || o.id == objects::ID_ROLLER
                            || o.id == objects::ID_BALL_HOG;
                        if snap_enemy {
                            // Ground snap distance for the
                            // patroller's feet (capture GHZ
                            // Crabmeat placement y762 walks to
                            // y767 on the slope).
                            let feet = o.y_px() + o.height as i32;
                            let (d, _) = level.floor_dist(o.x_px(), feet, 0);
                            if d > -16 && d < 16 {
                                snap = d + 1;
                            }
                        }
                        if ground_enemy && o.xvel != 0 {
                            let dir = if o.xvel > 0 { 1 } else { -1 };
                            let ahead_x = o.x_px() + dir * 16;
                            let feet = o.y_px() + o.height as i32;
                            let (dist, _) = level.floor_dist(ahead_x, feet, 0);
                            let wall = if dir > 0 {
                                level.wall_dist_right(o.x_px(), o.y_px(), 0)
                            } else {
                                level.wall_dist_left(o.x_px(), o.y_px(), 0)
                            };
                            dist > 12 || (wall >= 0 && wall <= 16)
                        } else {
                            false
                        }
                    }
                    _ => false,
                };
                if probe || snap != 0 || push_probe.is_some()
                    || lz_probe.is_some() || extra5_probe.is_some()
                {
                    if let Some(o) = self.objects.get_mut(idx) {
                        if probe {
                            o.extra[5] = 1;
                        }
                        if let Some(fd) = extra5_probe {
                            o.extra[5] = fd;
                        }
                        if let Some((fd, cd, wd)) = lz_probe {
                            if o.id == objects::ID_LZ_BLOCK {
                                o.extra[5] = fd;
                                o.extra[6] = cd;
                            } else if o.id
                                == objects::ID_MZ_BLOCK46
                            {
                                o.extra[5] = fd;
                            } else if o.id
                                == objects::ID_MOVING_BLOCK_52
                            {
                                o.extra[0] = fd;
                            } else {
                                o.extra[7] = wd;
                            }
                        }
                        if let Some((wr, wl, fd, fb)) = push_probe {
                            o.extra[4] = wr;
                            o.extra[5] = wl;
                            o.extra[6] = fd;
                            o.extra[7] = fb;
                        }
                        // Only ground patrollers take
                        // the snap; writing snap=0 for
                        // every probed object clobbered
                        // the harpoon wall probe in
                        // extra[7] (v61 fix).
                        if snap != 0 {
                            o.extra[7] = snap as i16;
                        }
                    }
                }
                idx = idx + 1;
            }
        }
        // $37 bounce floor probes ($14E18): predicted
        // post-move position, gate (frame + slot) & 3
        // == 0 and falling after gravity $18.
        if let Some(level) = self.level.as_ref() {
            let mut idx = 0;
            while idx < 128 {
                if let Some(o) = self.objects.get(idx) {
                    if o.alive
                        && o.id == objects::ID_RING_LOSS
                        && o.routine != 4
                        && o.extra[0] == 0
                        && o.yvel + 0x18 >= 0
                        && (self.phase_frame() as usize + idx) & 3 == 0
                    {
                        let px = (o.x + o.xvel) >> 8;
                        let py = (o.y + o.yvel) >> 8;
                        ctx.ring_floor[idx] =
                            level.floor_sensor(px, py + 8, false).0;
                    }
                }
                idx += 1;
            }
        }
        // Ending animal FindFloor probes ($14E18 at
        // predicted post-move x, y+12 height byte).
        if self.ending.is_some() {
            if let Some(level) = self.level.as_ref() {
                let mut idx = 0;
                while idx < 128 {
                    if let Some(o) = self.objects.get(idx) {
                        if o.alive
                            && o.id == objects::ID_ANIMALS
                            && o.subtype >= 10
                        {
                            let px = (o.x + o.xvel) >> 8;
                            let py = (o.y + o.yvel) >> 8;
                            ctx.animal_floor[idx] =
                                level.floor_sensor(px, py + 12, false).0;
                        }
                    }
                    idx += 1;
                }
            }
        }
        self.events.clear();
        let mut events = std::mem::take(&mut self.events);
        objects::update_objects(&mut self.objects, &ctx, &mut events);
        self.ensure_shield_object();
        self.ensure_invincibility_stars();
        self.drive_object_anims();
        // Bind animals spawned by this update (badnik death
        // / capsule) before they first move or render.
        self.init_new_animals();
        let was_on_object = self.player.on_object && !self.player.airborne;
        self.process_events(&events);
        // Leaving a solid object's span: airborne flag is
        // set the same frame (capture SYZ pf429 x561
        // st02 vx1071, gravity from pf430; port applied
        // another ground-friction frame first).
        // $2F platform exception (ROM $75C0 clears only
        // standing bit3; AnglePos $145EE then runs one
        // more ground step before setting airborne):
        // capture MZ pf1012 dx44.7 st08 -> pf1013 st00
        // -> ground accel g770->782 -> air pf1014
        // vx806 vy56; pf1144 dx44.2 -> pf1145 st00 ->
        // friction g1258 -> air pf1146 vx1246 vy56.
        if was_on_object && !self.player.airborne {
            let mut stood = false;
            let mut ei = 0;
            while ei < events.len() {
                if let ObjEvent::PlatformStand { .. } = events[ei] {
                    stood = true;
                }
                ei += 1;
            }
            if !stood {
                self.player.on_object = false;
                let feet =
                    self.player.y_px() + self.player.height as i32;
                // Spring exception (ROM $DBEA SolidObject
                // standing-flag clear runs after Sonic's
                // move): capture SYZ pf428 x557 st08,
                // pf429 x561 st02 vy0 gsp1071 (one more
                // ground-friction step), gravity pf430.
                // Setting airborne pf428 gave vy56/gsp1083
                // at pf429 and dg+12 thereafter.
                let mut mz_leave = false;
                let mut mb_stepdown = false;
                let mut leave_snap_dy = 0;
                let mut idx = 0;
                while idx < 128 {
                    if let Some(o) = self.objects.get(idx) {
                        if o.alive
                            && (o.id == objects::ID_MZ_PLATFORM
                                // $56 SolidObject $F9FE
                                // likewise clears only
                                // standing bit3: capture
                                // SYZ pf1259 leaves $56
                                // platform1952 dx-44,
                                // pf1260 ground-friction
                                // step vx-288->-276 vy0
                                // st03, pf1261 lands $56
                                // block1888,351 y299.691.
                                // Immediate airborne gave
                                // vy56 pf1260, land pf1262
                                // fraction .348.
                                || o.id == objects::ID_MOVING_BLOCK
                                || (o.id == objects::ID_SPRING
                                    && o.subtype & 0x10 != 0))
                            && (o.x_px() - self.player.x_px()).abs()
                                <= objects::standing_span(o) + 16
                            && (feet
                                - objects::solid_top_y(
                                    o,
                                    self.player.x_px(),
                                ))
                            .abs()
                                <= 16
                        {
                            mz_leave = true;
                            // $2F leave snap (ROM lag
                            // phase $852A before $75C0
                            // clears standing): capture
                            // MZ pf1012 dx44.7 plat455
                            // Sonic y388.172 (continuation
                            // feet407.172) then st00
                            // pf1013, air arc dy0; guest
                            // span42 missed the snap and
                            // arc was dy+1 to pf1033.
                            if o.id
                                == objects::ID_MZ_PLATFORM
                                && (o.x_px()
                                    - self.player.x_px())
                                .abs()
                                    <= objects::standing_span(o)
                                        + 4
                            {
                                let dy = feet
                                    - (objects::solid_top_y(
                                        o,
                                        self.player.x_px(),
                                    ) + 1);
                                if dy >= 1 && dy <= 2 {
                                    leave_snap_dy = dy;
                                }
                            }
                            // $56 step-down: another $56
                            // top just below feet within
                            // span (SYZ pf1259 block
                            // 1888,352 top320, feet315,
                            // dx19): landing tick must
                            // still get ground friction
                            // (pf1261 vx-264), so defer
                            // the floor-check airborne
                            // one ground step. Walking
                            // off into a pit (no such
                            // top) keeps current timing
                            // (MZ pf1012/1144 $2F leave).
                            if o.id
                                == objects::ID_MOVING_BLOCK
                                && (o.x_px()
                                    - self.player.x_px())
                                .abs()
                                    <= objects::standing_span(o)
                            {
                                let top =
                                    objects::solid_top_y(
                                        o,
                                        self.player.x_px(),
                                    );
                                if top > feet
                                    && top - feet <= 8
                                {
                                    mb_stepdown = true;
                                }
                            }
                        }
                    }
                    idx += 1;
                }
                if leave_snap_dy != 0 {
                    self.player.y -= leave_snap_dy * 256;
                }
                if mz_leave && mb_stepdown {
                    self.player.leave_grace = 1;
                }
                if !mz_leave {
                    self.player.airborne = true;
                    self.player.jumping = false;
                }
            }
        }
        self.events = events;

        // Scattered rings from hurt.
        if self.player.pending_scatter > 0 {
            if !self.rom.is_empty() {
                if let Some(data) = romdata::sfx_data(&self.rom, romdata::SFX_RING_LOSS) {
                    let data = data.to_vec();
                    let _ = self.smps.play_sfx(&data, 0x70);
                }
            }
            let count = self.player.pending_scatter;
            self.player.pending_scatter = 0;
            self.scatter_rings(count);
        }

        // Boss.
        if let Some(mut boss) = self.boss.take() {
            // $74 flame floor probes (FindFloor at flame
            // x, y+8; negative = contact, lane B s3.2).
            let mut flame_floor: Vec<i32> = Vec::new();
            if boss.zone == zones::ZONE_MZ {
                if let Some(level) = self.level.as_ref() {
                    let mut fi = 0;
                    while fi < boss.flames.len() {
                        let f = &boss.flames[fi];
                        flame_floor.push(
                            level
                                .floor_sensor(
                                    f.x >> 8,
                                    (f.y >> 8) + 8,
                                    false,
                                )
                                .0,
                        );
                        fi += 1;
                    }
                }
            }
            // SLZ arena seesaws ($5E subtype $FF) feed
            // the $7A/$7B subsystem; player y feeds LZ
            // vy scaling. Objects already updated.
            boss.player_y_in = self.player.y;
            if boss.zone == zones::ZONE_SLZ {
                let mut found: Vec<zones::SeesawInfo> =
                    Vec::new();
                let mut oi = 0;
                while oi < objects::MAX_OBJECTS {
                    if let Some(o) = self.objects.get(oi) {
                        if o.alive
                            && o.id == objects::ID_SEESAW
                            && o.subtype == 0xFF
                        {
                            found.push(zones::SeesawInfo {
                                present: true,
                                x: o.x_px(),
                                y: o.y_px(),
                                tilt: o.extra[0],
                                target: o.extra[1],
                                standing: o.standing,
                                sonic_vy: o.extra[4] as i32,
                            });
                        }
                    }
                    oi += 1;
                }
                found.sort_by_key(|s| s.x);
                let mut si = 0;
                while si < 3 {
                    boss.seesaws[si] = if si < found.len() {
                        found[si]
                    } else {
                        zones::SeesawInfo::absent()
                    };
                    si += 1;
                }
            }
            // Shared ROM Random $F636 (v171 lane B):
            // bubble-maker draws (objects) and FZ boss
            // draws/stirs interleave on one state.
            boss.rng = self.objects.rng_state();
            boss.update_with_floor(
                self.player.x,
                self.camera.x,
                self.camera.y,
                &flame_floor,
            );
            // Boss subsystem outputs (v170 lane B):
            // raw SFX, $7B Sonic launch (vx unchanged),
            // seesaw target write, defeat score.
            if boss.pending_sfx != 0 {
                let id = boss.pending_sfx;
                boss.pending_sfx = 0;
                if let Some(data) =
                    romdata::sfx_data(&self.rom, id)
                {
                    let data = data.to_vec();
                    let _ = self
                        .smps
                        .play_sfx_with_id(&data, 0x70, id);
                }
            }
            if boss.pending_sfx2 != 0 {
                let id = boss.pending_sfx2;
                boss.pending_sfx2 = 0;
                if let Some(data) =
                    romdata::sfx_data(&self.rom, id)
                {
                    let data = data.to_vec();
                    let _ = self
                        .smps
                        .play_sfx_with_id(&data, 0x70, id);
                }
            }
            if let Some(vy) = boss.pending_launch_vy.take() {
                self.player.yvel = vy;
                self.player.airborne = true;
                self.player.jumping = false;
                self.player.on_object = false;
                self.player.leave_grace = 0;
            }
            if let Some((idx, target)) =
                boss.pending_seesaw_target.take()
            {
                let want_x = boss.seesaws[idx].x;
                let mut oi = 0;
                while oi < objects::MAX_OBJECTS {
                    let hit = match self.objects.get(oi) {
                        Some(o) => {
                            o.alive
                                && o.id == objects::ID_SEESAW
                                && o.subtype == 0xFF
                                && o.x_px() == want_x
                        }
                        None => false,
                    };
                    if hit {
                        if let Some(o) =
                            self.objects.get_mut(oi)
                        {
                            o.extra[1] = target;
                        }
                        break;
                    }
                    oi += 1;
                }
            }
            if boss.score_pending {
                boss.score_pending = false;
                self.add_score(1000);
            }
            if boss.zone == zones::ZONE_FZ
                && boss.machine_active
                && (boss.fz.phase == 2
                    || boss.fz.machine_sub >= 6)
            {
                // $85 sub8 dynamic right boundary $2700.
                self.boundary_targets[1] = 9984;
            }
            if boss.flame_spawned {
                boss.flame_spawned = false;
                // $74 subtype-1 spawn sfx $AE ($186C0).
                if let Some(data) =
                    romdata::sfx_data(&self.rom, 0xAE)
                {
                    let data = data.to_vec();
                    let _ = self
                        .smps
                        .play_sfx_with_id(&data, 0x70, 0xAE);
                }
            }
            // ROM $8C sites are the five DynScr boss
            // spawns only ($6ED0/$6F4A/$70D0/$7144/
            // $71EC); FZ keeps $8D level music, no
            // switch at $82/$85 spawn (v174 lane C).
            if boss.state == zones::BOSS_FIGHT
                && boss.zone != zones::ZONE_FZ
                && self.music_mode != MUSIC_BOSS
            {
                self.play_music_mode(MUSIC_BOSS);
            }
            // Touch (ROM ReactToItem $1ADE6, v169 lane
            // A): body box is the React overlap
            // (zones::Boss::touches). During post-hit
            // invulnerability ROM clears the boss
            // collision byte, so there is no body
            // touch at all -- a standing Sonic passes
            // through unhurt. A counted hit needs
            // invincibility or the curl animation
            // ($1C=2): guest rolling / jump-curl both
            // carry height HEIGHT_ROLL, while uncurled
            // launches (spring/seesaw/hurt, and bounce
            // while uncurled) keep HEIGHT_STAND and
            // must hurt instead. No spindash state
            // exists in Sonic 1 / this guest (its
            // $1C value is unproven, recorded).
            if boss.state == zones::BOSS_FIGHT
                && boss.invuln_timer == 0
                && boss.body_hazardous()
                && boss.touches(
                    self.player.x,
                    self.player.y,
                    self.player.height as i32,
                )
            {
                let curled = self.player.rolling
                    || self.player.height
                        == crate::player::HEIGHT_ROLL;
                if zones::boss_hit_counts(
                    self.player.invincible_timer > 0,
                    curled,
                ) {
                    if boss.hit() {
                        self.play_sfx(SFX_BOSS_HIT);
                        // ROM $1AF40: vx,vy = (-v)>>1
                        // on the pre-hit velocities
                        // (player physics already ran
                        // this frame, as in React after
                        // Sonic's move). gsp is left
                        // alone, as ROM leaves $14; the
                        // gsp/air-control interaction is
                        // not capture-proven (recorded).
                        let (bvx, bvy) = zones::boss_bounce(
                            self.player.xvel,
                            self.player.yvel,
                        );
                        self.player.xvel = bvx;
                        // Set vy/airborne directly: ROM
                        // React does not force a jumping
                        // state beyond the current anim.
                        self.player.yvel = bvy;
                        self.player.airborne = true;
                        self.player.on_object = false;
                        self.player.leave_grace = 0;
                        if boss.score_pending {
                            boss.score_pending = false;
                            self.add_score(1000);
                        }
                    }
                } else {
                    self.hurt_player(boss.x >> 8);
                }
            }
            // Attachment hazard: per-attachment React
            // box, inclusive |dx| <= halfw+8,
            // |dy| <= halfh+obHeight-3. Hurts
            // regardless of rolling (hurt_player
            // applies invincible/hurt-timer rules).
            if boss.state == zones::BOSS_FIGHT {
                if boss.zone == zones::ZONE_MZ {
                    // Every live $74 flame is a hazard
                    // (col $8B 8x8: |dx|<=16, |dy|<=
                    // 5+obHeight; 24 standing).
                    let mut fi = 0;
                    while fi < boss.flames.len() {
                        let f = &boss.flames[fi];
                        if f.hazardous()
                            && (self.player.x - f.x).abs()
                                <= 16 * 256
                            && (self.player.y - f.y).abs()
                                <= (5 + self.player.height as i32)
                                    * 256
                        {
                            self.hurt_player(f.x >> 8);
                            break;
                        }
                        fi += 1;
                    }
                } else if boss.zone == zones::ZONE_SLZ {
                    // Every live $7B spike (col $8B 8x8:
                    // |dx|<=16, |dy|<=5+obHeight); rest-
                    // expiry fragments state4 col $98
                    // 4x4: |dx|<=12, |dy|<=obHeight+1
                    // (v171 lane B ROM $1902A/React).
                    let mut si = 0;
                    while si < boss.spikes.len() {
                        let sp = &boss.spikes[si];
                        let (hw, hh) = if sp.state == 4 {
                            (12, self.player.height as i32 + 1)
                        } else {
                            (16, 5 + self.player.height as i32)
                        };
                        if (sp.state < 3 || sp.state == 4)
                            && (self.player.x - sp.x).abs()
                                <= hw * 256
                            && (self.player.y - sp.y).abs()
                                <= hh * 256
                        {
                            self.hurt_player(sp.x >> 8);
                            break;
                        }
                        si += 1;
                    }
                } else if boss.zone == zones::ZONE_FZ {
                    // $86 electric orbs (col $9A 12x12:
                    // |dx|<=20, |dy|<=9+obHeight).
                    let mut ei = 0;
                    while ei < boss.fz.elec.len() {
                        let o = &boss.fz.elec[ei];
                        if o.state == 1
                            && (self.player.x - o.x).abs()
                                <= 20 * 256
                            && (self.player.y - o.y).abs()
                                <= (9 + self.player.height
                                    as i32)
                                    * 256
                        {
                            self.hurt_player(o.x >> 8);
                            break;
                        }
                        ei += 1;
                    }
                } else if let Some((hx, hy, hw, hh)) =
                    boss.hazard()
                {
                    let hdx = (self.player.x - hx).abs();
                    let hdy = (self.player.y - hy).abs();
                    if hdx <= (hw + 8) * 256
                        && hdy
                            <= (hh + self.player.height as i32 - 3)
                                * 256
                    {
                        self.hurt_player(hx >> 8);
                    }
                }
            }
            // Boss solids (SYZ $76 blocks; FZ piston
            // platform / $84 pillars / $86 base /
            // machine crush top + defeat body): stand
            // pass first (crush hit on the machine
            // top), then side/bottom only if not
            // standing. NOT gated on BOSS_FIGHT: ROM
            // $76 idle blocks are independent solid
            // objects (routine2 $19704 checks only
            // $29==$28), so they stay solid through
            // boss defeat/retreat -- gating here made
            // the SYZ3 arena floor vanish on the
            // final hit (v170 batch4). FZ solids carry
            // their own ROM sub-state conditions in
            // zones::Boss::solids.
            if !self.player.dead {
                let solids = boss.solids();
                let height = self.player.height as i32;
                let mut stood = false;
                let mut si = 0;
                while si < solids.len() {
                    let (sx, top, d1, _bottom) = solids[si];
                    si += 1;
                    let px = self.player.x >> 8;
                    let feet = (self.player.y >> 8) + height;
                    if (px - sx).abs() < d1
                        && feet >= top - 4
                        && feet <= top + 10
                        && self.player.yvel >= 0
                    {
                        let is_crush = boss.zone
                            == zones::ZONE_FZ
                            && boss.machine_active
                            && boss.fz.machine_sub == 2
                            && sx == (boss.fz.main_x >> 8)
                            && top
                                == (boss.fz.main_y >> 8) - 20;
                        if is_crush {
                            let curled = self.player.rolling
                                || self.player.height
                                    == crate::player::HEIGHT_ROLL;
                            if let Some(vx) = boss
                                .fz_crush_hit(
                                    self.player.x,
                                    curled,
                                )
                            {
                                self.player.xvel = vx;
                            }
                            if boss.pending_sfx != 0 {
                                let id = boss.pending_sfx;
                                boss.pending_sfx = 0;
                                if let Some(data) =
                                    romdata::sfx_data(
                                        &self.rom,
                                        id,
                                    )
                                {
                                    let data = data.to_vec();
                                    let _ = self.smps
                                        .play_sfx_with_id(
                                            &data, 0x70, id,
                                        );
                                }
                            }
                        }
                        self.process_events(&[
                            ObjEvent::PlatformStand {
                                dx: 0,
                                dy: 0,
                                top_y: top * 256,
                                reset_angle: false,
                                continuation: false,
                            },
                        ]);
                        stood = true;
                        break;
                    }
                }
                if !stood {
                    let mut si = 0;
                    while si < solids.len() {
                        let (sx, top, d1, bottom) =
                            solids[si];
                        si += 1;
                        let px = self.player.x >> 8;
                        let feet =
                            (self.player.y >> 8) + height;
                        let head =
                            (self.player.y >> 8) - height;
                        if (px - sx).abs() < d1
                            && feet > top + 10
                            && head < bottom
                        {
                            if self.player.yvel < 0
                                && feet > bottom
                                && head >= bottom - 16
                            {
                                // Underside bonk.
                                self.player.y = ((bottom
                                    + height)
                                    << 8)
                                    + (self.player.y & 0xFF);
                                self.player.yvel = 0;
                            } else {
                                let push = if px < sx {
                                    sx - d1
                                } else {
                                    sx + d1
                                };
                                self.player.x = (push << 8)
                                    + (self.player.x & 0xFF);
                                if (px < sx
                                    && self.player.xvel > 0)
                                    || (px >= sx
                                        && self.player.xvel < 0)
                                {
                                    self.player.xvel = 0;
                                    self.player.gsp = 0;
                                }
                            }
                            break;
                        }
                    }
                }
            }
            self.objects.set_rng_state(boss.rng);
            if boss.state == zones::BOSS_DONE {
                if self.flow.zone == zones::ZONE_FZ {
                    // Final Zone: defeating Eggman ends
                    // the game (act-clear tally, then
                    // ending/credits via on_act_clear).
                    self.begin_act_clear();
                } else {
                    self.play_music_mode(MUSIC_LEVEL);
                }
            } else {
                self.boss = Some(boss);
            }
        }

        // Dynamic level events (boss arena lock etc.).
        loop {
            let idx = zones::poll_level_events(
                &mut self.level_events,
                self.player.x_px(),
            );
            if idx < 0 {
                break;
            }
            let ev = &self.level_events[idx as usize];
            let (nl, nr, nt, nb, nw) =
                (ev.new_left, ev.new_right, ev.new_top, ev.new_bottom, ev.new_water);
            if nl >= 0 {
                self.boundary_targets[0] = nl;
            }
            if nr >= 0 {
                self.boundary_targets[1] = nr;
            }
            if nt >= 0 {
                self.boundary_targets[2] = nt;
            }
            if nb >= 0 {
                self.boundary_targets[3] = nb;
            }
            if nw >= 0 {
                if let Some(level) = self.level.as_mut() {
                    level.water_level = nw;
                }
                self.water_target = nw;
            }
        }
        // Capture-evidenced dynamic bottom-boundary events
        // (RAM $F726 target / $F72E current): GHZ1 target
        // 768->1024 as camera x crosses 6016 (pf1843,
        // channel section; without it the pit-death check
        // kills Sonic at y1066 in the channel), MZ1
        // 464->544 at camx 1792 (pf997) and 544->832 at
        // camx 3328 (pf1427). Other zones/acts not yet
        // evidenced; SYZ1 shows no change in demo range.
        if self.real_level
            && self.flow.zone == zones::ZONE_MZ
            && self.flow.act == 2
        {
            let camx = self.camera.x;
            self.dyn_event_stage = mz3_dyn(
                self.dyn_event_stage,
                camx,
                &mut self.boundary_targets,
            );
        } else if self.real_level && self.flow.act == 0 {
            let camx = self.camera.x;
            if self.flow.zone == zones::ZONE_MZ
                && self.flow.act == 0
            {
                // ROM DynScrResize MZ1 handler $6FA2
                // (bytes decoded v45): counter $F742
                // steps by 2 through 4 entries; stage
                // here is the entry index. $F700/$F704
                // camera x/y, $F726 bottom target,
                // $F72C top current. Entry0: bottom
                // 464, camx>=1792 -> 544, camx>=3328
                // -> 832, camy>=832 -> entry1. Entry1:
                // camy<832 -> entry0; top 0 and
                // camx>=3584, or top/bottom 832 and
                // camx>=2704, run entry2 code
                // (camy>=880 -> stage-1); west-bottom
                // camx<2704: bottom 1280 (death line
                // 1568, lamppost 2688,1356 reachable),
                // camy>=880 -> entry2. Entry2: camy
                // >=880 -> entry1 (bottom stays 1280).
                // Entry3: camx>=3696 top 0, bottom
                // 1280 until camx>=5168 -> 528.
                let camy = self.camera.y;
                self.dyn_event_stage = mz1_dyn(
                    self.dyn_event_stage,
                    camx,
                    camy,
                    &mut self.boundary_targets,
                );
            } else {
                match (self.flow.zone, self.dyn_event_stage) {
                (zones::ZONE_GHZ, 0) if camx >= 6016 => {
                    self.boundary_targets[3] = 1024;
                    self.dyn_event_stage = 1;
                }
                _ => {}
                }
            }
        }
        // ROM DynScrResize $6D6C (v139): left/right/top
        // current written directly (instant); only bottom
        // eases $6D7C, setting $F75C zero-scroll.
        if let Some(level) = self.level.as_mut() {
            level.boundary_left = self.boundary_targets[0];
            level.boundary_right = self.boundary_targets[1];
            level.boundary_top = self.boundary_targets[2];
            let (nb, f75c) = level::ease_bottom(
                level.boundary_bottom,
                self.boundary_targets[3],
                self.camera.y,
                self.player.airborne,
            );
            level.boundary_bottom = nb;
            if f75c {
                self.camera.zero_scroll = true;
            }
        }

        // Level boundaries clamp the player horizontally.
        if let Some(level) = self.level.as_ref() {
            let max_x = (level.width_px() - 16) * 256;
            if self.player.x > max_x {
                self.player.x = max_x;
            }
            if self.player.x < 16 * 256 {
                self.player.x = 16 * 256;
            }
        }

        if !self.real_level {
            self.update_camera();
        }

        // Giant-ring window after the signpost: tally
        // takes over when it expires or Sonic runs well
        // past the ring.
        if self.exit_pending >= 0 && self.flow.mode == flow::MODE_LEVEL {
            self.exit_pending -= 1;
            if self.exit_pending < 0
                || self.player.x_px() > self.exit_signpost_x + 320
            {
                self.exit_pending = -1;
        self.osc_val = [128; 8];
        self.osc_speed = [0; 8];
        self.osc_timer = [126, 156, 180, 220, 126, 44, 128, 180];
        self.osc_age = 0;
        self.osc_sq_val = [0x2080, 0x3080, 0x5080, 0x7080];
        self.osc_sq_speed = [180, 270, 450, 630];
        self.osc_sq_dir = [true; 4];
        self.osc_circ_val = [0x80, 0x80];
        self.osc_circ_speed = [0, 0];
        self.osc_circ_dir = [false, true];
                self.begin_act_clear();
                self.render_level();
                return;
            }
        }
        // Scrap Brain Act 3 exit: ROM DynScr LZ act3
        // handler $6F66 (v173 lane C decode): camx >=
        // $D00 (3328) AND Sonic y < $18 (24) sets the
        // Final Zone level -- no boss, capsule,
        // signpost or tally. (Guest formerly used
        // player x3540-3920/y<64/vy<0.)
        if self.flow.zone == zones::ZONE_SBZ
            && self.flow.act == 2
            && self.real_level
            && self.camera.x >= 3328
            && self.player.y_px() < 24
        {
            self.checkpoint = None;
            self.start_level(zones::ZONE_FZ, 0);
            return;
        }

        // Death: pit, crush (dead flag), or 10:00 time
        // over. ROM $13826: kill when player y >
        // target bottom ($F72E) + $E0 (224), not the
        // easing current bottom + 288.
        let bottom = match self.level.as_ref() {
            Some(_) => self.boundary_targets[3] + 224,
            None => 4096,
        };
        if !self.player.dead
            && self.teleport.is_none()
            && (self.player.y_px() > bottom || self.act_frames >= 60 * 600)
        {
            self.player.die();
        }
        if self.player.dead {
            self.death_timer = self.death_timer.wrapping_add(1);
            if self.death_timer > 180 {
                self.death_timer = 0;
                let mode = self.flow.on_player_death();
                if mode == flow::MODE_LEVEL {
                    let (z, a) = (self.flow.zone, self.flow.act);
                    self.start_level(z, a);
                } else {
                    self.play_music_mode(MUSIC_NONE);
                }
                return;
            }
        }

        // Invincibility music ends -> back to level music.
        if self.music_mode == MUSIC_INVINCIBLE && self.player.invincible_timer == 0 {
            self.music_mode = MUSIC_NONE;
            self.play_music_mode(MUSIC_LEVEL);
        }

        self.render_level();
    }

    fn update_camera(&mut self) {
        let (bl, br, bt, bb) = match self.level.as_ref() {
            Some(l) => (
                l.boundary_left,
                l.boundary_right,
                l.boundary_top,
                l.boundary_bottom,
            ),
            None => (0, 0, 0, 0),
        };
        self.camera.look_offset = self.player.look_offset;
        // ROM $800 V wrap (v140): sonic_y&=$7FF shift.
        let shift = self.camera.update(
            self.player.x_px(),
            self.player.y_px(),
            self.player.gsp,
            self.player.airborne,
            self.player.rolling,
            bl,
            br,
            bt,
            bb,
        );
        if shift != 0 {
            self.player.y += shift * 256;
        }
        self.bg_scroll.update(self.camera.x, self.camera.y);
    }

    fn add_score(&mut self, points: u32) {
        let lives = self.score.add(points);
        if lives > 0 {
            self.flow.lives = self.flow.lives + lives as i16;
            self.play_sfx(SFX_EXTRA_LIFE);
        }
        self.player.score = self.score.score;
    }

    fn hurt_player(&mut self, source_x: i32) {
        self.hurt_player_spikes(source_x, false);
    }

    fn hurt_player_spikes(&mut self, source_x: i32, spikes: bool) {
        if self.player.dead {
            return;
        }
        // REV00: spike damage ignores hurt invincibility.
        let hurt = if spikes && self.real_level {
            self.player.hurt_spikes_rev00(source_x)
        } else {
            self.player.hurt(source_x)
        };
        if hurt {
            self.play_sfx(SFX_HURT);
        }
    }

    fn scatter_rings(&mut self, count: u16) {
        // ROM $9CCE (v72): count = min(rings, 32),
        // angle word d4 starts $288; mirrored pairs
        // (xvel negated, same yvel), low byte += $10
        // per pair, shift tier 2 -> 1 -> 0 every 8
        // pairs (addi.b carry, subi.w #$80, reset
        // $288 on borrow). Velocity sin/cos(angle)
        // << shift (CalcSine $29DA). Spawn at Sonic
        // integer x/y, $FFFEC6 = $FF per ring.
        let n = count.min(32);
        let mut d4: i32 = 0x288;
        let mut d2: i32 = 0;
        let mut d3: i32 = 0;
        let mut i: u16 = 0;
        while i < n {
            if d4 >= 0 {
                let angle = (d4 & 0xFF) as u8;
                let shift = d4 >> 8;
                d2 = crate::player::sin256(angle) << shift;
                d3 = crate::player::cos256(angle) << shift;
                let low = (d4 & 0xFF) + 0x10;
                let carry = low > 0xFF;
                d4 = (d4 & !0xFF) | (low & 0xFF);
                if carry {
                    d4 -= 0x80;
                    if d4 < 0 {
                        d4 = 0x288;
                    }
                }
            }
            let idx = self.objects.spawn(
                objects::ID_RING_LOSS,
                self.player.x_px(),
                self.player.y_px(),
                0,
            );
            if let Some(idx) = idx {
                if let Some(obj) = self.objects.get_mut(idx) {
                    obj.xvel = d2;
                    obj.yvel = d3;
                }
            }
            self.objects.reset_ring_loss();
            d2 = -d2;
            d4 = -d4;
            i = i + 1;
        }
    }

    /// Drive object frame/flips from ROM anim scripts
    /// (attribution anim offset, AnimateSprite mask/flips
    /// via objects::animate) for ids whose anim selection
    /// is capture-proven. Other ids keep behaviour frame
    /// counters (their scripts/anim selection are not yet
    /// proven; driving them blind would break state frames
    /// such as platform subtype frames).
    /// Spawn the $38 shield object when the shield powerup
    /// is active and no shield object exists (monitor break
    /// sets player.shield in process_events; the object
    /// follows Sonic and deletes itself on hurt when
    /// ctx.player_shield clears). Capture: MZ demo shield
    /// slot centred on Sonic, anim 0 frames 1,0,2,0,3,0.
    fn ensure_shield_object(&mut self) {
        if !self.player.shield {
            return;
        }
        let mut idx = 0;
        while idx < objects::MAX_OBJECTS {
            if let Some(o) = self.objects.get(idx) {
                if o.alive && o.id == objects::ID_SHIELD {
                    return;
                }
            }
            idx += 1;
        }
        self.objects.spawn(
            objects::ID_SHIELD,
            self.player.x_px(),
            self.player.y_px(),
            0,
        );
    }

    /// Spawn the four $38 invincibility-star objects
    /// (subtypes 1-4, routine 4 trail orbit) while
    /// invincible; they delete themselves when it ends.
    fn ensure_invincibility_stars(&mut self) {
        if self.player.invincible_timer == 0 {
            return;
        }
        let mut subtype = 1u8;
        while subtype <= 4 {
            let mut found = false;
            let mut idx = 0;
            while idx < objects::MAX_OBJECTS {
                if let Some(o) = self.objects.get(idx) {
                    if o.alive
                        && o.id == objects::ID_SHIELD
                        && o.subtype == subtype
                    {
                        found = true;
                        break;
                    }
                }
                idx += 1;
            }
            if !found {
                self.objects.spawn(
                    objects::ID_SHIELD,
                    self.player.x_px(),
                    self.player.y_px(),
                    subtype,
                );
            }
            subtype += 1;
        }
    }

    fn drive_object_anims(&mut self) {
        if self.rom.is_empty() {
            return;
        }
        let mut idx = 0;
        while idx < objects::MAX_OBJECTS {
            let (id, anim, active) = match self.objects.get(idx) {
                Some(o) if o.alive => {
                    // Capture anim selection (attract RAM):
                    // monitor anim=subtype (9 broken), spring
                    // anim0 vertical / anim1 horizontal,
                    // crab anim3 walk / anim0 stop, buzz
                    // anim0 fly / anim1 stop-fire / anim2
                    // post-fire, motobug anim2 exhaust cycle,
                    // chopper anim1 airborne / anim2 wait,
                    // newtron anim0 hidden frame10 / anim1
                    // visible, roller anim2 rolling / anim0
                    // still. $82/$85/$86 (closeout s.6
                    // attribution) drive their current anim.
                    // Task 3+4 additions (attract RAM
                    // distributions + script frame/timing
                    // match): missile anim0 hang frames0/1
                    // speed7 / anim1 fly frames2/3 speed1
                    // (transitions dur8/dur2), bumper anim0
                    // idle frame0 / anim1 hit frames1,2,1,2
                    // speed3 = the 16f hit cooldown, lava
                    // ball $14 and fireball $35 anim0
                    // frames0,0,1,1 (script bytes
                    // 0,32,1,33) speed5, transitions dur12.
                    let sel = match o.id {
                        objects::ID_MONITOR => Some(if o.routine == 4 {
                            9
                        } else {
                            o.subtype & 0x0F
                        }),
                        objects::ID_SPRING => {
                            if o.extra[0] > 0 {
                                Some(if o.subtype & 0x10 != 0 { 1 } else { 0 })
                            } else {
                                None
                            }
                        }
                        objects::ID_CRABMEAT => {
                            Some(if o.extra[1] == 1 { 3 } else { 0 })
                        }
                        objects::ID_BUZZ_BOMBER => Some(match o.extra[1] {
                            0 => 0,
                            1 => 1,
                            _ => 2,
                        }),
                        objects::ID_MOTOBUG => Some(2),
                        objects::ID_CHOPPER => {
                            Some(if o.extra[1] == 1 { 1 } else { 2 })
                        }
                        objects::ID_NEWTRON => {
                            Some(if o.extra[1] == 0 { 0 } else { 1 })
                        }
                        objects::ID_ROLLER => None,
                        objects::ID_MISSILE => {
                            // Rout0 hang (extra>16): no
                            // anim yet, frame0; rout2
                            // anim0 last 16f; fly anim1.
                            if o.extra[0] > 16 {
                                None
                            } else {
                                Some(if o.extra[0] > 0 {
                                    0
                                } else {
                                    1
                                })
                            }
                        }
                        objects::ID_BUMPER => {
                            Some(if o.extra[0] > 0 { 1 } else { 0 })
                        }
                        objects::ID_LAVA_BALL | 0x35 => Some(0),
                        // Shield $38 anim 0 (script $1434C
                        // speed 1 frames 1,0,2,0,3,0;
                        // capture MZ demo frame cycle dur 2).
                        objects::ID_SHIELD => {
                            if o.subtype == 0 {
                                Some(0)
                            } else {
                                None
                            }
                        }
                        0x82 | 0x85 | 0x86 => Some(o.anim),
                        _ => None,
                    };
                    (o.id, sel, true)
                }
                _ => (0, None, false),
            };
            if active {
                if id == objects::ID_SPRING && anim.is_none() {
                    // Idle spring base frame (capture:
                    // vertical frame0, horizontal frame3).
                    if let Some(o) = self.objects.get_mut(idx) {
                        o.frame = if o.subtype & 0x10 != 0 { 3 } else { 0 };
                        o.anim_frame = 0;
                        o.anim_time = 0;
                    }
                }
                if let Some(sel) = anim {
                    if (id as usize) < self.obj_anim.len()
                        && self.obj_anim[id as usize].is_none()
                    {
                        let parsed = match romdata::attribution(id) {
                            Some(a) if a.2 != 0 => {
                                romdata::anim_at(&self.rom, a.2)
                            }
                            _ => None,
                        };
                        self.obj_anim[id as usize] = parsed;
                    }
                    if (id as usize) < self.obj_anim.len() {
                        if let Some(scripts) =
                            self.obj_anim[id as usize].take()
                        {
                            if let Some(o) = self.objects.get_mut(idx) {
                                if o.anim != sel {
                                    o.anim = sel;
                                    o.anim_frame = 0;
                                    o.anim_time = 0;
                                }
                                // Status flip bits mirror the
                                // behaviour facing; script bits
                                // 5-6 xor them in animate().
                                o.status = (o.status & !0x03)
                                    | if o.render_flip_x { 1 } else { 0 }
                                    | if o.render_flip_y { 2 } else { 0 };
                                let routine = o.routine;
                                objects::animate(o, &scripts);
                                // $FC in spring/motobug/missile
                                // scripts is an anim-phase
                                // marker here; behaviour routine
                                // is owned by objects.rs state
                                // machines.
                                if o.id == objects::ID_SPRING
                                    || o.id == objects::ID_MOTOBUG
                                    || o.id == objects::ID_MISSILE
                                {
                                    o.routine = routine;
                                }
                            }
                            self.obj_anim[id as usize] = Some(scripts);
                        }
                    }
                }
            }
            idx += 1;
        }
    }

    fn process_events(&mut self, events: &[ObjEvent]) {
        let mut i: usize = 0;
        while i < events.len() {
            match events[i] {
                ObjEvent::RingCollected => {
                    let extra = self.player.add_rings(1);
                    self.play_sfx(SFX_RING);
                    if extra {
                        self.flow.lives = self.flow.lives + 1;
                        self.play_sfx(SFX_EXTRA_LIFE);
                    }
                }
                ObjEvent::RingsBonus(n) => {
                    let extra = self.player.add_rings(n);
                    if extra {
                        self.flow.lives = self.flow.lives + 1;
                    }
                }
                ObjEvent::MonitorBroken(subtype) => {
                    self.play_sfx(SFX_MONITOR);
                    match subtype {
                        2 => {
                            self.flow.lives = self.flow.lives + 1;
                            self.play_sfx(SFX_EXTRA_LIFE);
                        }
                        3 => {
                            self.player.give_speed_shoes();
                            self.smps.set_speedup(true);
                        }
                        4 => {
                            self.player.shield = true;
                        }
                        5 => {
                            self.player.give_invincibility();
                            // ROM $A428: no $87 during boss
                            // ($F7AA; FZ music stays $8D, so
                            // MUSIC_BOSS is no proxy there).
                            let fz_boss = match self.boss.as_ref() {
                                Some(b) => {
                                    b.zone == zones::ZONE_FZ
                                        && b.activated
                                }
                                None => false,
                            };
                            if self.music_mode != MUSIC_BOSS
                                && !fz_boss
                            {
                                self.play_music_mode(MUSIC_INVINCIBLE);
                            }
                        }
                        6 => {
                            let extra = self.player.add_rings(10);
                            if extra {
                                self.flow.lives = self.flow.lives + 1;
                            }
                        }
                        _ => (),
                    }
                }
                ObjEvent::Hurt { source_x, spikes } => {
                    if self.teleport.is_none() {
                        self.hurt_player_spikes(source_x, spikes);
                    }
                }
                ObjEvent::SpringBounce { vx, vy, push_x, push_y, bumper } => {
                    self.play_sfx(SFX_SPRING);
                    if bumper {
                        self.player.xvel = vx;
                        self.player.yvel = vy;
                        self.player.airborne = true;
                        self.player.jumping = false;
                        // ROM bumper $47 sets velocity and
                        // clears status bit4/bit5/$3C; it
                        // sets no air-control lock (capture
                        // SYZ pf873 first Right step accel).
                    } else if push_x != i32::MIN {
                        self.player.x = (push_x << 8) + (self.player.x & 0xFF);
                    }
                    if !bumper && vy != 0 {
                        // Height restore first: push_y is
                        // the h19 centre (spring_y-20,
                        // capture GHZ pf1289 y612.59);
                        // pushing first then restoring
                        // height gave y607.59.
                        self.player.spring_vertical(vy);
                    }
                    if push_y != i32::MIN {
                        // ROM spring $DB9A: SolidObject
                        // landing snap (word move, fraction
                        // kept) then Sonic y_word += 8.
                        // Capture SYZ spring (1040,584):
                        // Sonic integrated y555.590, landing
                        // snap 556.590, launch 564.590.
                        // The integrated fraction is kept;
                        // GHZ pf1289 y612.590 likewise.
                        let frac = self.player.y & 0xFF;
                        self.player.y = (push_y << 8) + frac;
                    }
                    if !bumper && vx != 0 {
                        self.player.spring_horizontal(vx);
                    }
                }
                ObjEvent::EnemyDestroyed { points, x: _, y: _ } => {
                    self.add_score(points);
                    self.play_sfx(SFX_EXPLOSION);
                }
                ObjEvent::ScoreBonus(points) => {
                    self.add_score(points);
                }
                ObjEvent::Checkpoint { x, y } => {
                    self.checkpoint = Some((x, y));
                    self.checkpoint_bg =
                        Some((self.bg_scroll.x(), self.bg_scroll.y()));
                    self.checkpoint_dyn = Some((
                        self.dyn_event_stage,
                        self.boundary_targets,
                    ));
                    self.play_sfx(SFX_CHECKPOINT);
                }
                ObjEvent::SignpostPassed => {
                    // Giant ring appears just past the
                    // signpost in Acts 1/2 of GHZ..SLZ when
                    // Sonic holds >= 50 rings and emeralds
                    // remain: keep control for a window so
                    // he can jump in (placement is ~72px
                    // right, ~82px up). Otherwise the
                    // tally starts at once.
                    let eligible = self.flow.act < 2
                        && self.flow.zone <= zones::ZONE_SLZ
                        && self.player.rings >= 50
                        && self.flow.next_special_stage().is_some();
                    if eligible && self.exit_pending < 0 {
                        self.exit_pending = 300;
                        self.exit_signpost_x = self.player.x_px();
                        self.play_sfx(SFX_SIGNPOST);
                    } else if self.exit_pending < 0 {
                        self.begin_act_clear();
                    }
                }
                ObjEvent::GiantRingEntered => {
                    if self.exit_pending >= 0 && self.player.rings >= 50 {
                        self.play_sfx(SFX_GIANT_RING);
                        // Act already cleared: after the
                        // special stage, advance to the
                        // next act (no tally, as original).
                        match zones::next_level(self.flow.zone, self.flow.act) {
                            Some((z, a)) => {
                                self.return_zone = z;
                                self.return_act = a;
                            }
                            None => {
                                self.return_zone = self.flow.zone;
                                self.return_act = self.flow.act;
                            }
                        }
                        self.start_special_stage();
                    }
                }
                ObjEvent::CapsuleOpened => {
                    self.begin_act_clear();
                }
                ObjEvent::PlayerBounce { vy } => {
                    self.player.bounce(vy);
                }
                ObjEvent::PlayerLaunch { vx, vy } => {
                    self.player.launch(vx, vy);
                }
                ObjEvent::Sfx(id) => {
                    if let Some(data) =
                        romdata::sfx_data(&self.rom, id)
                    {
                        let data = data.to_vec();
                        // With-id so the push-block $A7
                        // lock modelled in smps.rs (ED
                        // clears it) is set when $33
                        // queues it (ROM $C2A8).
                        let _ = self
                            .smps
                            .play_sfx_with_id(&data, 0x70, id);
                    }
                }
                ObjEvent::ExtraLife => {
                    self.flow.lives = self.flow.lives + 1;
                    self.play_sfx(SFX_EXTRA_LIFE);
                }
                ObjEvent::ShieldGained => {
                    self.player.shield = true;
                }
                ObjEvent::InvincibilityGained => {
                    self.player.give_invincibility();
                    let fz_boss = match self.boss.as_ref() {
                        Some(b) => {
                            b.zone == zones::ZONE_FZ
                                && b.activated
                        }
                        None => false,
                    };
                    if self.music_mode != MUSIC_BOSS && !fz_boss {
                        self.play_music_mode(MUSIC_INVINCIBLE);
                    }
                }
                ObjEvent::SpeedShoesGained => {
                    self.player.give_speed_shoes();
                    self.smps.set_speedup(true);
                }
                ObjEvent::PlatformStand {
                    dx,
                    dy,
                    top_y,
                    reset_angle,
                    continuation,
                } => {
                    self.player.x = self.player.x + dx;
                    self.player.y = self.player.y + dy;
                    if continuation && self.player.jumping {
                        // $2F jump-tick continuation: snap
                        // feet to continuation top only;
                        // preserve jump state/yvel/height.
                        self.player.y = ((top_y >> 8)
                            - self.player.height as i32)
                            * 256
                            + (self.player.y & 0xFF);
                        self.player.on_object = false;
                    } else if self.player.airborne
                        || (reset_angle && !self.player.on_object)
                    {
                        // Landing on an object: gsp takes
                        // xvel and height restores, as a
                        // floor landing (capture SYZ pf423
                        // gsp 672 -> 1155 = xvel, h14 -> h19
                        // on the moving block). $2F new
                        // stands also reset angle = 0 (ROM
                        // SolidObject landing $FC2C):
                        // capture MZ pf1132 runs onto the
                        // $21 platform from an angle08 slope
                        // -> angle00, friction -12 idle
                        // (port kept angle06, slope net -8).
                        // Scoped to $2F: resetting angle on
                        // every PlatformStand emitter
                        // invalidated act records in zones
                        // with no $2F evidence.
                        if reset_angle {
                            self.player.angle = 0;
                        }
                        self.player.gsp = self.player.xvel;
                        self.player.jumping = false;
                        self.player.rolling = false;
                        if self.player.height == 14 {
                            self.player.height = 19;
                            self.player.width = crate::player::WIDTH;
                            self.player.y -= 5 * 256;
                        }
                    }
                    if !(continuation && self.player.jumping) {
                        // Snap feet to the platform top
                        // both ways within the standing
                        // window (capture SYZ block top
                        // 948, Sonic y929; port floated
                        // 4px above). Integer part only:
                        // the original word-moves y,
                        // preserving subpixel fraction
                        // (capture MZ pf582-593 y
                        // fraction .21 throughout).
                        self.player.y = ((top_y >> 8)
                            - self.player.height as i32)
                            * 256
                            + (self.player.y & 0xFF);
                        self.player.on_object = true;
                        if self.player.yvel > 0 {
                            self.player.yvel = 0;
                        }
                        self.player.airborne = false;
                    }
                }
                ObjEvent::SideHit { push_x } => {
                    // Word-move semantics: fraction kept.
                    self.player.x = (push_x << 8) + (self.player.x & 0xFF);
                    self.player.xvel = 0;
                    self.player.gsp = 0;
                }
                ObjEvent::SidePush { push_x } => {
                    // Push-out only; velocity kept
                    // (GHZ demo pf1066 rock, see objects.rs).
                    self.player.x = (push_x << 8) + (self.player.x & 0xFF);
                }
                ObjEvent::BottomHit { push_y } => {
                    // Underside bonk (ROM $FBC8):
                    // word-move y, fraction kept, vy 0.
                    self.player.y = (push_y << 8) + (self.player.y & 0xFF);
                    self.player.yvel = 0;
                }
                ObjEvent::AirBubble => {
                    // ROM $1277E: sfx $AD, Sonic xvel/
                    // yvel/gsp cleared on catch.
                    self.player.reset_air();
                    self.player.xvel = 0;
                    self.player.yvel = 0;
                    self.player.gsp = 0;
                    self.play_sfx(SFX_BUBBLE);
                }
                ObjEvent::ButtonPressed(_) => {
                    self.play_sfx(SFX_BUTTON);
                }
                ObjEvent::ButtonHeld(_) => {}
                ObjEvent::Teleport { subtype, x, y } => {
                    if self.teleport.is_none() && !self.player.dead {
                        self.play_sfx(SFX_TELEPORT_IN);
                        self.player.x = x << 8;
                        self.player.y = y << 8;
                        self.player.xvel = 0;
                        self.player.yvel = 0;
                        self.player.gsp = 0x800;
                        self.player.airborne = true;
                        self.player.jumping = false;
                        self.player.on_object = false;
                        self.player.rolling = true;
                        self.player.height = crate::player::HEIGHT_ROLL;
                        self.player.width = crate::player::WIDTH_ROLL;
                        self.teleport = Some(TeleportState {
                            subtype,
                            src_x: x,
                            src_y: y,
                            angle: 0,
                            travelling: false,
                            wp_idx: 0,
                            timer: 0,
                            vx: 0,
                            vy: 0,
                        });
                    }
                }
                ObjEvent::Push { vx, vy } => {
                    self.player.x = self.player.x + vx;
                    self.player.y = self.player.y + vy;
                }
                ObjEvent::ConveyorReversed => {
                    // Manager-owned $F7C0 state
                    // (objects.rs, v126); no player
                    // effect.
                }
                ObjEvent::ConveyorSpawned(_) => {
                    // Manager-owned $F7C1 latch
                    // (objects.rs, v173); no player
                    // effect.
                }
                ObjEvent::BlockSlid { .. } => {
                    // Manager-owned $FC00 bit0 state
                    // (objects.rs, v128); no player
                    // effect.
                }
                ObjEvent::PoleGrab { x } => {
                    // $0B grab (ROM $112EC): snap x word
                    // (fraction kept), zero velocities,
                    // facing right, lock. Anim $11 via
                    // sonic_anim_frame pole branch.
                    self.player.x =
                        (x << 8) + (self.player.x & 0xFF);
                    self.player.xvel = 0;
                    self.player.yvel = 0;
                    self.player.gsp = 0;
                    self.player.facing_left = false;
                    self.player.on_object = false;
                    self.player.pole_grabbed = true;
                }
                ObjEvent::PoleSetY { y } => {
                    self.player.y =
                        (y << 8) + (self.player.y & 0xFF);
                }
                ObjEvent::PoleRelease => {
                    // No velocity imparted (ROM $112B2).
                    self.player.pole_grabbed = false;
                }
                ObjEvent::GroundSpeedClamp { min, max } => {
                    // $67 orbiting disc (ROM $155E2).
                    self.player.gsp =
                        self.player.gsp.clamp(min, max);
                    if !self.player.airborne {
                        self.player.xvel = self.player.gsp;
                    }
                }
            }
            i = i + 1;
        }
    }

    fn begin_act_clear(&mut self) {
        if self.flow.mode != flow::MODE_LEVEL {
            return;
        }
        self.flow.mode = flow::MODE_ACT_CLEAR;
        self.act_clear_timer = 0;
        self.tally = Some(Tally::new(self.act_frames, self.player.rings));
        // No fade/stop at act-clear (v170 lane C): $8E
        // jingle replaces the song directly; fade happens
        // at next act's level entry. Snapshot preserved.
        self.music_mode = MUSIC_NONE;
        self.play_sfx(SFX_ACT_CLEAR);
    }

    fn tick_teleport(&mut self) {
        let mut st = match self.teleport.take() {
            Some(st) => st,
            None => return,
        };
        if !st.travelling {
            // Spin phase (ROM $1675E): 64 frames.
            st.angle = st.angle.wrapping_add(2);
            self.player.x = st.src_x << 8;
            self.player.y =
                (st.src_y - (crate::player::sin256(st.angle) >> 5)) << 8;
            if st.angle == 0x80 {
                st.travelling = true;
                self.play_sfx(SFX_TELEPORT);
                let to = teleport_path(st.subtype)[0];
                let (vx, vy, timer) =
                    teleport_leg((st.src_x, st.src_y), to);
                st.vx = vx;
                st.vy = vy;
                st.timer = timer;
                self.player.xvel = vx;
                self.player.yvel = vy;
            }
            self.teleport = Some(st);
            return;
        }
        // Travel phase (ROM $16798).
        st.timer -= 256;
        if st.timer >= 0 {
            self.player.x += st.vx;
            self.player.y += st.vy;
            self.teleport = Some(st);
            return;
        }
        let path = teleport_path(st.subtype);
        let (wx, wy) = path[st.wp_idx];
        self.player.x = wx << 8;
        self.player.y = wy << 8;
        st.wp_idx += 1;
        if st.wp_idx < path.len() {
            let to = path[st.wp_idx];
            let (vx, vy, timer) = teleport_leg((wx, wy), to);
            st.vx = vx;
            st.vy = vy;
            st.timer = timer;
            self.player.xvel = vx;
            self.player.yvel = vy;
            self.teleport = Some(st);
            return;
        }
        // Arrival (ROM $16800): y &= $7FF, vel (0, $200).
        self.player.y = (wy & 0x7FF) << 8;
        self.player.xvel = 0;
        self.player.yvel = 0x200;
        self.player.gsp = 0;
        self.player.airborne = true;
        self.player.jumping = false;
        self.player.rolling = false;
        self.player.height = crate::player::HEIGHT_STAND;
        self.player.width = crate::player::WIDTH;
        self.teleport = None;
    }

    fn tick_act_clear(&mut self, bits: u8) {
        self.act_clear_timer = self.act_clear_timer.wrapping_add(1);
        // Sonic runs off / stands; tally counts after 2 s.
        if self.act_clear_timer > 120 {
            let fast = bits & (flow::BTN_A | flow::BTN_B | flow::BTN_C) != 0;
            let mut done = false;
            let mut added: u32 = 0;
            if let Some(tally) = self.tally.as_mut() {
                added = tally.update(fast);
                done = tally.done;
            }
            if added > 0 {
                self.add_score(added);
            }
            if done && self.act_clear_timer > 300 {
                self.tally = None;
                self.checkpoint = None;
                let finished = self.flow.on_act_clear();
                if finished {
                    self.config.games_completed =
                        self.config.games_completed.wrapping_add(1);
                    if self.score.score > self.config.best_score {
                        self.config.best_score = self.score.score;
                    }
                    self.enter_ending();
                } else {
                    let (z, a) = (self.flow.zone, self.flow.act);
                    self.start_level(z, a);
                }
                return;
            }
        }
        self.render_level();
        self.render_act_clear_card();
    }

    /// Play ROM sound ids queued by the special stage
    /// ($88/$93 jingles, $A0-$BF SFX).
    fn drain_ss_sfx(&mut self) {
        let ids = match self.special.as_mut() {
            Some(ss) => ss.take_sfx(),
            None => Vec::new(),
        };
        if self.rom.is_empty() {
            return;
        }
        let mut i = 0;
        while i < ids.len() {
            let id = ids[i];
            if id >= 0xA0 {
                if let Some(data) = romdata::sfx_data(&self.rom, id) {
                    let data = data.to_vec();
                    let _ = self.smps.play_sfx(&data, 0x70);
                }
            } else {
                self.play_music_id(id);
                if self.demo.is_none() && id != romdata::MUSIC_EXTRA_LIFE {
                    self.music_restore_timer = 240;
                }
            }
            i += 1;
        }
    }

    fn tick_special(&mut self, bits: u8, pressed: u8) {
        if self.flow.toggle_pause(pressed) {
            self.play_sfx(SFX_PAUSE);
        }
        // Slow-motion tier: B held / C pressed in pause
        // advances one frame (ROM $13D4).
        let advance = self.flow.paused
            && self.flow.code.slowmo_unlocked
            && (bits & flow::BTN_B != 0
                || pressed & flow::BTN_C != 0);
        if !self.flow.paused || advance {
            // Original loop order: VInt BG step (gated by
            // the pause flag), object update, draw, BG
            // deformation. The exit spin + wait run inside
            // the stage update; finished is only true once
            // they expire.
            if let Some(bg) = self.ss_bg.as_mut() {
                bg.vint();
            }
            let left = bits & flow::BTN_LEFT != 0;
            let right = bits & flow::BTN_RIGHT != 0;
            let jump = pressed & (flow::BTN_A | flow::BTN_B | flow::BTN_C) != 0;
            let mut finished = false;
            let mut result: u8 = 0;
            let mut lives_gained: u16 = 0;
            let mut continue_got = false;
            if let Some(ss) = self.special.as_mut() {
                ss.update(left, right, jump);
                finished = ss.is_finished();
                result = ss.result();
                lives_gained = ss.lives();
                continue_got = ss.continue_got();
            }
            self.drain_ss_sfx();
            if finished {
                if result == 1 {
                    let idx = self.ss_stage;
                    if idx < 6 {
                        self.flow.emeralds = self.flow.emeralds | (1 << idx);
                    }
                }
                // Lives gained inside the stage (extra life,
                // 50-ring continue) and the continue itself.
                self.flow.lives = self.flow.lives.wrapping_add(lives_gained as i16);
                if continue_got {
                    self.flow.continues = self.flow.continues.wrapping_add(1);
                }
                self.special = None;
                self.ss_bg = None;
                let (z, a) = (self.return_zone, self.return_act);
                self.checkpoint = None;
                self.start_level(z, a);
                return;
            }
            self.render_special();
            if let Some(bg) = self.ss_bg.as_mut() {
                bg.deform(&mut self.vdp);
            }
            return;
        }
        self.render_special();
    }

    // ---- rendering ------------------------------------------


    /// Animated level art binding (AnimateLevelGfx code at
    /// ROM $1C024, zone dispatch table $1C046 (v131
    /// decode): GHZ $1C054 capture-proven, LZ/SYZ/SLZ
    /// $1C3B6 rts (none), MZ $1C112, SBZ $1C1EC,
    /// FZ $1C2A2. Non-GHZ phase provisional; one-set-
    /// per-call priority modelled v134 (MZ set0 falls
    /// through); FZ RAM sets modelled v135 ($F7BE
    /// giant-ring stream in update_animated_art).
    fn init_animated_art(&mut self, zone: u8) {
        self.anim_sets.clear();
        self.giant_stream = 0;
        self.fz_ram_art.clear();
        if self.rom.is_empty() {
            return;
        }
        // (src, dest, tiles, frame_bytes, mask, reload,
        //  counter, timer, seq_kind)
        match zone {
            zones::ZONE_GHZ => {
                // Water sparkle / waterfall / flowers.
                // Init state = capture RAM at first gameplay
                // frame (timer pre-incremented by one so the
                // first update lands on capture values).
                self.anim_sets.push((0x66AD6, 0x6F00, 8, 0x100, 1, 5, 27, 4, 0, 0));
                self.anim_sets.push((0x66CD6, 0x6B80, 16, 0x200, 1, 15, 9, 13, 0, 0));
                self.anim_sets.push((0x670D6, 0x6D80, 12, 0x180, 3, 7, 1, 6, 1, 0));
            }
            zones::ZONE_MZ => {
                // $1C112: seq2 counter%3 frames; seq3 lava
                // byte-scroll; seq0 third set $1C1AE
                // (was wrongly assigned to SBZ).
                self.anim_sets.push((0x67556, 0x5C40, 8, 0x100, 3, 19, 0, 1, 2, 0));
                self.anim_sets.push((0x67856, 0x5A40, 16, 0x200, 0, 1, 0, 1, 3, 0));
                self.anim_sets.push((0x67E56, 0x5E40, 6, 0xC0, 3, 7, 1, 1, 0, 0));
            }
            zones::ZONE_SBZ => {
                // $1C1EC smoke x2: seq5, mask = hold
                // ($B4/$78 in hold field), counter&7,
                // dest $8900/$8A80, timer reload7.
                self.anim_sets.push((0x68156, 0x8900, 12, 0x180, 0xB4, 7, 0, 7, 5, 0xB4));
                self.anim_sets.push((0x68156, 0x8A80, 12, 0x180, 0x78, 7, 0, 7, 5, 0x78));
            }
            zones::ZONE_FZ => {
                // $1C2A2 (v135): seq8 waterfall ROM
                // $66CD6->$6B80 plus RAM $9400->$7200
                // (same frame&1, 16 tiles, reload7);
                // seq6 flowers table ->$6D80 reload7;
                // seq7 RAM $9800 (buf+$400) table
                // 00 01 02 01 ->$7000 reload$E and RAM
                // $9E00 (buf+$A00) ->$6800 reload$B,
                // 16 tiles. Buffer: ROM $51BC Kosinski
                // $6175E -> RAM $9400, $1000 bytes.
                // Counter/timer phase provisional.
                self.fz_ram_art = self
                    .rom
                    .get(0x6175E..)
                    .and_then(|r| decompress::kosinski_decompress(r).ok())
                    .map(|(out, _)| out)
                    .unwrap_or_default();
                self.anim_sets.push((0x66CD6, 0x6B80, 16, 0x200, 1, 7, 1, 1, 8, 0));
                self.anim_sets.push((0x670D6, 0x6D80, 12, 0x180, 7, 7, 0, 1, 6, 0));
                self.anim_sets.push((0x400, 0x7000, 16, 0x200, 3, 14, 0, 1, 7, 0));
                self.anim_sets.push((0xA00, 0x6800, 16, 0x200, 3, 11, 0, 1, 7, 0));
            }
            _ => {}
        }
        let mut i = 0;
        while i < self.anim_sets.len() {
            self.copy_anim_frame(i);
            i += 1;
        }
    }

    fn copy_anim_frame(&mut self, idx: usize) {
        let (src, dest, tiles, frame_bytes, mask, _reload, counter, _timer, seq, _hold) =
            self.anim_sets[idx];
        // Capture-proven phase (GHZ frame 937): the
        // displayed frame lags the counter by one, i.e.
        // frame = (counter-1) & mask. Flower set (seq 1):
        // counter 0/1 -> frame0, even -> frame1, odd
        // (>=3) -> frame2 with the long hold below.
        if seq == 3 {
            // MZ lava scroll $1C150: src + set1 counter
            // ($F7B0)%3*512, 4 chunks x 32 rows x 4B,
            // 16B source rows byte-rotated by
            // ($FE68 + chunk*4) & 15 (table $1C3CE).
            // $FE68 phase via act_frames (provisional).
            let base = src + (self.anim_sets[0].6 % 3) as usize * 512;
            let mut chunk = 0usize;
            while chunk < 4 {
                let shift = (self.act_frames as usize + chunk * 4) & 15;
                let mut row = 0usize;
                while row < 32 {
                    let mut b = 0usize;
                    while b < 4 {
                        let si = base + row * 16 + ((shift + b) & 15);
                        let di = dest + chunk * 128 + row * 4 + b;
                        if si < self.rom.len() && di < self.vdp.vram.len() {
                            self.vdp.vram[di] = self.rom[si];
                        }
                        b += 1;
                    }
                    row += 1;
                }
                chunk += 1;
            }
            return;
        }
        if seq == 5 {
            // SBZ smoke $1C1EC: counter&7 == 0 copies
            // the 6-tile frame twice; else frame
            // counter-1, 12 tiles.
            let c = counter & 7;
            let (start, bytes) = if c == 0 {
                (src, 192usize)
            } else {
                (src + (c as usize - 1) * frame_bytes, tiles * 32)
            };
            let mut i = 0;
            while i < bytes {
                if start + i < self.rom.len() && dest + i < self.vdp.vram.len() {
                    self.vdp.vram[dest + i] = self.rom[start + i];
                }
                if c == 0
                    && start + i < self.rom.len()
                    && dest + 192 + i < self.vdp.vram.len()
                {
                    self.vdp.vram[dest + 192 + i] = self.rom[start + i];
                }
                i += 1;
            }
            return;
        }
        if seq == 7 {
            // FZ RAM table set $1C33C/$1C37A: frame =
            // table[(counter-1)&3] (ROM reads counter
            // pre-increment), src = buffer offset.
            let frame = [0usize, 1, 2, 1]
                [(counter.wrapping_sub(1) & 3) as usize];
            let start = src + frame * frame_bytes;
            let bytes = tiles * 32;
            let mut i = 0;
            while i < bytes {
                if start + i < self.fz_ram_art.len()
                    && dest + i < self.vdp.vram.len()
                {
                    self.vdp.vram[dest + i] =
                        self.fz_ram_art[start + i];
                }
                i += 1;
            }
            return;
        }
        let frame = if seq == 2 {
            // MZ set1: counter = (counter+1)%3 in ROM,
            // frame = counter (1,2,0,...).
            (counter % 3) as usize
        } else if seq == 6 {
            // FZ table $1C334.
            [0usize, 0, 0, 1, 2, 2, 2, 1][(counter & 7) as usize]
        } else if seq == 1 {
            if counter <= 1 {
                0usize
            } else if counter & 1 == 0 {
                1
            } else {
                2
            }
        } else {
            (counter.wrapping_sub(1) & mask) as usize
        };
        let start = src + frame * frame_bytes;
        let bytes = tiles * 32;
        let mut i = 0;
        while i < bytes {
            if start + i < self.rom.len() && dest + i < self.vdp.vram.len() {
                self.vdp.vram[dest + i] = self.rom[start + i];
            }
            i += 1;
        }
        if seq == 8 {
            // FZ waterfall second copy $1C2E0: RAM
            // $9400+frame*$200 -> VRAM $7200, 16 tiles.
            let rstart = frame * frame_bytes;
            let mut j = 0;
            while j < bytes {
                if rstart + j < self.fz_ram_art.len()
                    && 0x7200 + j < self.vdp.vram.len()
                {
                    self.vdp.vram[0x7200 + j] =
                        self.fz_ram_art[rstart + j];
                }
                j += 1;
            }
        }
    }

    fn update_animated_art(&mut self) {
        // Giant-ring $F7BE stream (ROM $9E1C/$1C510,
        // v133): a spawned giant ring with rings >= 50
        // (ROM zone != 6) sets $F7BE = $C40 once
        // (extra[0] flag); AnimateLevelGfx then copies
        // $1C0 bytes/frame ROM $6A324+$F7BE -> VRAM
        // $8000+$F7BE, $F7BE -= $1C0 first, 7 chunks
        // to VRAM $8000..$8C40 (tile $400, gfx $2400).
        if !self.rom.is_empty() && self.player.rings >= 50 {
            let (rom_zone, _) =
                romdata::play_to_rom(self.flow.zone, self.flow.act);
            if rom_zone != 6 {
                let mut idx = 0usize;
                while idx < objects::MAX_OBJECTS {
                    let pending = match self.objects.get(idx) {
                        Some(o) => {
                            o.alive
                                && o.id == objects::ID_GIANT_RING
                                && o.extra[0] == 0
                        }
                        None => false,
                    };
                    if pending {
                        if let Some(o) = self.objects.get_mut(idx) {
                            o.extra[0] = 1;
                        }
                        self.giant_stream = 0xC40;
                    }
                    idx += 1;
                }
            }
        }
        if self.giant_stream != 0 && !self.rom.is_empty() {
            self.giant_stream -= 0x1C0;
            let off = self.giant_stream as usize;
            let mut i = 0usize;
            while i < 0x1C0 {
                if 0x6A324 + off + i < self.rom.len()
                    && 0x8000 + off + i < self.vdp.vram.len()
                {
                    self.vdp.vram[0x8000 + off + i] =
                        self.rom[0x6A324 + off + i];
                }
                i += 1;
            }
        }
        // One-set-per-call priority (ROM $1C054/$1C112/
        // $1C1EC/$1C2A2, v134): sets checked in order; an
        // expired set copies and returns (bra $1C3B8),
        // later timers untouched -- except MZ set0
        // (seq2, bsr) falls through to the lava set.
        // SBZ hold ($F7B4/$F7B5) decrements instead of
        // the timer, then the next set is checked.
        let mut i = 0;
        while i < self.anim_sets.len() {
            if self.anim_sets[i].8 == 5 && self.anim_sets[i].9 > 0 {
                self.anim_sets[i].9 -= 1;
                i += 1;
                continue;
            }
            self.anim_sets[i].7 -= 1;
            if self.anim_sets[i].7 < 0 {
                let counter = self.anim_sets[i].6.wrapping_add(1);
                self.anim_sets[i].6 = counter;
                // GHZ flower set holds frame 2 (odd
                // counter >= 3) with timer reload $7F
                // (capture RAM $F7B5); other steps reload
                // the set's normal period. SBZ counter
                // wrap sets hold $B4/$78 (mask), timer 7.
                self.anim_sets[i].7 = if self.anim_sets[i].8 == 1
                    && counter >= 3
                    && counter & 1 == 1
                {
                    127
                } else {
                    self.anim_sets[i].5
                };
                if self.anim_sets[i].8 == 5 && counter & 7 == 0 {
                    self.anim_sets[i].9 = self.anim_sets[i].4 as i16;
                }
                self.copy_anim_frame(i);
                if self.anim_sets[i].8 != 2 {
                    return;
                }
            }
            i += 1;
        }
    }

    fn rom_word(&self, off: usize) -> u16 {
        if off + 1 < self.rom.len() {
            ((self.rom[off] as u16) << 8) | self.rom[off + 1] as u16
        } else {
            0
        }
    }

    /// PalCycle state advance (ROM $193E, v130),
    /// once per gameplay frame. LZ conveyor
    /// ($19D8): gate table $1A3C = frame&7 in
    /// {0,3,6}, counter $F650 += +1, or -1 when
    /// $F7C0 conveyor-reversed, wrapping 0..2.
    /// SBZ ($1AC8): table entries (timer byte,
    /// count byte, src word, dest word) at
    /// $1CA6 act0 / $1CDE act!=0, timers $F650
    /// pairs reload on expiry, step wraps at
    /// count; conveyor counter $F632 timer
    /// $F634 (reload 1 act0, 0 else), direction
    /// -1 normally, +1 when $F7C0, wrap 0..2.
    fn update_palette_cycle_state(&mut self) {
        if self.rom.is_empty() || !self.real_level {
            return;
        }
        let reversed = self.objects.conveyor_reversed();
        if self.flow.zone == zones::ZONE_LZ
            || (self.flow.zone == zones::ZONE_SBZ
                && self.flow.act == 2)
        {
            if matches!(self.frame & 7, 0 | 3 | 6) {
                let d: i16 = if reversed { -1 } else { 1 };
                let mut c = self.pal_lz_counter as i16 + d;
                if c >= 3 {
                    c = 0;
                } else if c < 0 {
                    c = 2;
                }
                self.pal_lz_counter = c as u8;
            }
        }
        if self.flow.zone == zones::ZONE_SBZ
            && self.flow.act != 2
        {
            let table: usize = if self.flow.act == 0 {
                0x1CA6
            } else {
                0x1CDE
            };
            let count =
                (self.rom_word(table) as usize + 1).min(9);
            let mut i = 0;
            while i < count {
                let e = table + 2 + i * 6;
                self.pal_sbz_timers[i] -= 1;
                if self.pal_sbz_timers[i] < 0 {
                    if e + 1 < self.rom.len() {
                        self.pal_sbz_timers[i] =
                            self.rom[e] as i16;
                        let n = self.rom[e + 1];
                        let mut step =
                            self.pal_sbz_steps[i] + 1;
                        if step >= n {
                            step = 0;
                        }
                        self.pal_sbz_steps[i] = step;
                    }
                }
                i += 1;
            }
            self.pal_sbz_timer -= 1;
            if self.pal_sbz_timer < 0 {
                self.pal_sbz_timer =
                    if self.flow.act == 0 { 1 } else { 0 };
                let d: i16 = if reversed { 1 } else { -1 };
                let mut c =
                    (self.pal_sbz_counter & 3) as i16 + d;
                if c >= 3 {
                    c = 0;
                } else if c < 0 {
                    c = 2;
                }
                self.pal_sbz_counter = c as u8;
            }
        }
    }

    /// Palette cycling (PalCycle $193E dispatch
    /// by ROM zone GHZ/LZ/MZ/SYZ/SLZ/SBZ/FZ,
    /// v130 decode; guest zones differ, SBZ3 is
    /// ROM LZ act3). Rows/dests/periods exact;
    /// non-GHZ phase uses the GHZ act_frames
    /// convention (provisional). GHZ/FZ $1964:
    /// src $1B86 rows of 4 -> idx40, period6
    /// (capture-proven). LZ $1992: src $1BA6
    /// ($1BEA act3) rows4 -> idx43 + underwater
    /// idx43, period3; conveyor $19D8 src
    /// $1BC6/$1BD8 rows3 -> idx59 + underwater
    /// idx59, counter state above. MZ $1A44:
    /// rts, no cycle. SYZ $1A46: src $1C52
    /// rows3 -> idx43,45,46, period8, 6 steps.
    /// SLZ $1A82: src $1C76 rows4 -> idx55 and
    /// $1C96 pairs -> idx59,61, period6.
    /// SBZ $1AC8: table entries -> dest idx
    /// (dest-$FB00)/2, conveyor src $1D3A
    /// ($1DA0 act!=0) sliding 3 -> idx44.
    fn apply_palette_cycle(&mut self) {
        if self.rom.is_empty() || !self.real_level {
            return;
        }
        let af = self.act_frames + 1;
        match self.flow.zone {
            zones::ZONE_GHZ => {
                // ROM PalCycle $1964 is main-loop only:
                // frozen through fade loop $52F0 and
                // redraw stall; phase from call count
                // (timer0 -> step0 on first call).
                let step = if let Some(e) = self.ending.as_ref() {
                    if e.fade_phase == 1 || e.stall > 0 {
                        return;
                    }
                    (((e.pal_tick - 1).max(0) / 6) % 4) as usize
                } else {
                    ((af / 6) % 4) as usize
                };
                let mut i = 0;
                while i < 4 {
                    self.vdp.cram[40 + i] =
                        self.rom_word(0x1B86 + step * 8 + i * 2);
                    i += 1;
                }
            }
            zones::ZONE_LZ => {
                self.apply_lz_palette_cycle(af, false);
            }
            zones::ZONE_MZ => {}
            zones::ZONE_SYZ => {
                let step = ((af / 8) % 6) as usize;
                let src = 0x1C52 + step * 6;
                self.vdp.cram[43] = self.rom_word(src);
                self.vdp.cram[45] = self.rom_word(src + 2);
                self.vdp.cram[46] = self.rom_word(src + 4);
            }
            zones::ZONE_SLZ => {
                let step = ((af / 6) % 4) as usize;
                let mut i = 0;
                while i < 4 {
                    self.vdp.cram[55 + i] =
                        self.rom_word(0x1C76 + step * 8 + i * 2);
                    i += 1;
                }
                self.vdp.cram[59] =
                    self.rom_word(0x1C96 + step * 4);
                self.vdp.cram[61] =
                    self.rom_word(0x1C96 + step * 4 + 2);
            }
            zones::ZONE_SBZ if self.flow.act == 2 => {
                self.apply_lz_palette_cycle(af, true);
            }
            zones::ZONE_SBZ | zones::ZONE_FZ => {
                let table: usize = if self.flow.zone
                    == zones::ZONE_SBZ
                    && self.flow.act == 0
                {
                    0x1CA6
                } else {
                    0x1CDE
                };
                let count =
                    (self.rom_word(table) as usize + 1).min(9);
                let mut i = 0;
                while i < count {
                    let e = table + 2 + i * 6;
                    let src = self.rom_word(e + 2) as usize;
                    let dest = self.rom_word(e + 4) as usize;
                    if dest >= 0xFB00 && dest < 0xFB80 {
                        let idx = (dest - 0xFB00) / 2;
                        self.vdp.cram[idx] = self.rom_word(
                            src + self.pal_sbz_steps[i] as usize * 2,
                        );
                    }
                    i += 1;
                }
                let src: usize = if self.flow.zone
                    == zones::ZONE_SBZ
                    && self.flow.act == 0
                {
                    0x1D3A
                } else {
                    0x1DA0
                };
                let off = src + self.pal_sbz_counter as usize * 2;
                let mut i = 0;
                while i < 3 {
                    self.vdp.cram[44 + i] =
                        self.rom_word(off + i * 2);
                    i += 1;
                }
            }
            _ => {}
        }
    }

    fn apply_lz_palette_cycle(&mut self, af: u64, act3: bool) {
        let src: usize = if act3 { 0x1BEA } else { 0x1BA6 };
        let step = ((af / 3) % 4) as usize;
        let mut i = 0;
        while i < 4 {
            let w = self.rom_word(src + step * 8 + i * 2);
            self.vdp.cram[43 + i] = w;
            self.vdp.cram_under[43 + i] = w;
            i += 1;
        }
        let row = self.pal_lz_counter as usize;
        let mut i = 0;
        while i < 3 {
            let w = self.rom_word(0x1BC6 + row * 6 + i * 2);
            self.vdp.cram[59 + i] = w;
            let wu = self.rom_word(0x1BD8 + row * 6 + i * 2);
            self.vdp.cram_under[59 + i] = wu;
            i += 1;
        }
    }

    fn apply_title_palette_cycle(&mut self) {
        if self.rom.is_empty() {
            return;
        }
        let src = 0x1B66usize;
        let dest = 40usize;
        // Capture-proven phase: ((timer+4)/6)%4
        // (simulated 99.41% at the pinned title frame).
        let step = (((self.flow.timer.wrapping_add(4)) / 6) % 4) as usize;
        let mut i = 0;
        while i < 4 {
            let idx = (i + 4 - step) % 4;
            let off = src + idx * 2;
            if off + 1 < self.rom.len() {
                self.vdp.cram[dest + i] =
                    ((self.rom[off] as u16) << 8) | self.rom[off + 1] as u16;
            }
            i += 1;
        }
    }

    fn render_level(&mut self) {
        if self.dev_fast {
            return;
        }
        let cam_x = self.camera.x;
        let cam_y = self.camera.y;
        // Engine zone: SBZ3 deforms as LZ, FZ as SBZ
        // (ROM internal zone byte $FE10).
        let style = zones::zone_info(zones::engine_zone(
            self.flow.zone,
            self.flow.act,
        ))
        .deformation_style;
        let mut deform = [(0i32, 0i32); 224];
        // BG scroll anchors (ROM $F708/$F70C, level.rs
        // bg_anchor_x/bg_scroll_y): the BG tilemap is
        // written for a 512px window whose origin is
        // anchor-128; per-line hscroll = origin -
        // band_scroll, wrapping in the 64-cell plane
        // exactly as hardware does.
        // GHZ bg scroll is direct; MZ bg_y direct; other
        // axes are the $F708/$F70C accumulator (BgScroll).
        // Ending BG accumulators $F708/$F710 advance
        // by 3/8 and 1/2 of camera dx ($62EC/$6844).
        if let Some(e) = self.ending.as_mut() {
            let dx = cam_x - e.prev_camx;
            e.prev_camx = cam_x;
            e.bg1_16 += 3 * dx << 13;
            e.bg2_16 += dx << 15;
        }
        let ending_bg = self
            .ending
            .as_ref()
            .map(|e| (e.bg1_16 >> 16, e.bg2_16 >> 16));
        let bg1_x = if let Some((bg1, _)) = ending_bg {
            bg1
        } else if !self.real_level {
            cam_x / 2
        } else if style == 1 {
            level::bg_anchor_x(style, cam_x)
        } else {
            self.bg_scroll.x()
        };
        let bg_origin_x = (bg1_x.div_euclid(8) - 16) * 8;
        let bg_cam_y = if !self.real_level {
            cam_y / 2
        } else if style == 1 || style == 2 {
            level::bg_scroll_y(style, cam_y)
        } else {
            self.bg_scroll.y()
        };
        if let Some((bg1, bg2)) = ending_bg {
            level::deformation_table_ghz_accum(
                cam_x, cam_y, bg1, bg2, &mut deform,
            );
        } else {
            level::deformation_table_bg(
                style,
                cam_x,
                cam_y,
                bg1_x,
                bg_cam_y,
                self.frame,
                &mut deform,
            );
        }
        let cell_x0 = cam_x.div_euclid(8);
        let cell_y0 = cam_y.div_euclid(8);
        let bg_cell_x0 = bg_origin_x.div_euclid(8);
        let bg_cell_y0 = bg_cam_y.div_euclid(8);
        // Rewrite tilemaps only when a relevant cell changes;
        // pack FG/BG cells into the cache key.
        let key = (cell_x0 * 4096 + bg_cell_x0, cell_y0 * 4096 + bg_cell_y0);
        if self.tilemap_cam_cell != key {
            self.tilemap_cam_cell = key;
            let mut row: usize = 0;
            while row < 32 {
                let mut col: usize = 0;
                while col < 64 {
                    let wx = (cell_x0 + col as i32) * 8;
                    let wy = (cell_y0 + row as i32) * 8;
                    let word = match self.level.as_ref() {
                        Some(l) => l.tile_word_at(wx, wy, false),
                        None => 0,
                    };
                    let addr = gfx::PLANE_A_BASE + (row * gfx::PLANE_CELLS_W + col) * 2;
                    gfx::write_vram_word(&mut self.vdp, addr, word);
                    let bx0 = (bg_cell_x0 + col as i32) * 8;
                    // Negative BG window cells read the
                    // plane-width-wrapped content (title
                    // capture-proven 100.00%; GHZ water
                    // band bottom-left).
                    let bx = if bx0 < 0 { bx0 + 512 } else { bx0 };
                    let by = (bg_cell_y0 + row as i32) * 8;
                    let bword = match self.level.as_ref() {
                        Some(l) => l.tile_word_at(bx, by, true),
                        None => 0,
                    };
                    let baddr = gfx::PLANE_B_BASE + (row * gfx::PLANE_CELLS_W + col) * 2;
                    gfx::write_vram_word(&mut self.vdp, baddr, bword);
                    col = col + 1;
                }
                row = row + 1;
            }
        }
        let ha = -(cam_x.rem_euclid(8));
        let mut line: usize = 0;
        while line < 224 {
            let hb = bg_origin_x - deform[line].1;
            gfx::write_hscroll_line(&mut self.vdp, line, ha, hb);
            line = line + 1;
        }
        self.vdp.vsram[0] = (cam_y.rem_euclid(8)) as u16;
        self.vdp.vsram[1] = (bg_cam_y.rem_euclid(8)) as u16;
        self.vdp.write_register(17, 0);
        self.vdp.write_register(18, 0);
        self.render_sprites(cam_x, cam_y);
        self.render_hud();
        self.apply_palette_cycle();
        self.vdp.waterline_row = match self.level.as_ref() {
            Some(l) if l.has_water && self.real_level => l.water_level - cam_y,
            _ => -1,
        };
    }

    /// Write mapping pieces as sprites. Returns new sprite
    /// count. Piece tile word = gfx word + piece tile (as the
    /// original); flips mirror piece positions and toggle
    /// tile flip bits.
    fn write_pieces(
        &mut self,
        mut count: usize,
        frames: &[SpriteFrame],
        frame: usize,
        gfx_word: u16,
        origin_x: i32,
        origin_y: i32,
        flip_x: bool,
        flip_y: bool,
    ) -> usize {
        if frames.is_empty() {
            return count;
        }
        let frame = &frames[frame % frames.len()];
        let mut i = 0;
        while i < frame.pieces.len() && count < 80 {
            let piece = &frame.pieces[i];
            let w = piece.width_tiles as i32 * 8;
            let h = piece.height_tiles as i32 * 8;
            let mut px = origin_x + piece.x as i32;
            let mut py = origin_y + piece.y as i32;
            if flip_x {
                px = origin_x - (piece.x as i32) - w;
            }
            if flip_y {
                py = origin_y - (piece.y as i32) - h;
            }
            if px > -64 && px < 384 && py > -64 && py < 288 {
                let mut word = gfx_word.wrapping_add(piece.tile);
                if flip_x {
                    word ^= 0x0800;
                }
                if flip_y {
                    word ^= 0x1000;
                }
                let link = if count + 1 < 80 { (count + 1) as u8 } else { 0 };
                gfx::write_sprite(
                    &mut self.vdp,
                    count,
                    px,
                    py,
                    piece.width_tiles,
                    piece.height_tiles,
                    word,
                    link,
                );
                count += 1;
            }
            i += 1;
        }
        count
    }

    /// Sonic animation frame from state, using the real anim
    /// scripts' frame lists where loaded (walk 0, run 1,
    /// roll 2, idle 5, look-up 6, duck 7).
    fn sonic_anim_frame(&self) -> usize {
        // Ending script stage4 / $87 non-emerald wait:
        // Sonic mappings frame 3 (capture v176 lane E).
        if let Some(e) = self.ending.as_ref() {
            if e.stage == 4 || (e.stage == 6 && e.sub == 16) {
                return 3;
            }
        }
        let script_frames = |script: usize, fallback: &[u8]| -> usize {
            match self.sonic_anim.as_ref() {
                Some(scripts) if script < scripts.len() => {
                    let frames = &scripts[script].frames;
                    let mut usable: Vec<u8> = Vec::new();
                    let mut i = 0;
                    while i < frames.len() && frames[i] < 0xF0 {
                        usable.push(frames[i]);
                        i += 1;
                    }
                    if usable.is_empty() {
                        fallback[0] as usize
                    } else {
                        usable[(self.frame as usize / 6) % usable.len()] as usize
                    }
                }
                _ => fallback[(self.frame as usize / 6) % fallback.len()] as usize,
            }
        };
        if self.player.pole_grabbed {
            // Anim $11 (script $13B48 entry 17:
            // duration 4, frames $41,$42 loop).
            return if (self.frame / 4) % 2 == 0 {
                0x41
            } else {
                0x42
            };
        }
        if self.player.dead {
            return 65;
        }
        if self.player.hurt_state {
            return 64;
        }
        if self.player.rolling || self.player.jumping {
            return script_frames(2, &[46, 47, 48, 49, 50]);
        }
        if self.player.airborne {
            return 60; // spring/fall frame (provisional)
        }
        let speed = self.player.gsp.abs();
        if speed > 0x600 {
            return script_frames(1, &[30, 31, 32, 33]);
        }
        if speed > 0 {
            return script_frames(0, &[8, 9, 10, 11, 6, 7]);
        }
        if self.pad.up {
            return 58;
        }
        if self.pad.down {
            return 5;
        }
        1 // idle (capture-proven at GHZ1 start)
    }

    fn render_sprites(&mut self, cam_x: i32, cam_y: i32) {
        if self.real_level && !self.rom.is_empty() {
            self.render_sprites_real(cam_x, cam_y);
            return;
        }
        // Collect visible objects sorted by priority, cap 79
        // (+ player). Placeholder tile art keyed by object id
        // for the synthetic level.
        let mut count: usize = 0;
        // Player first (highest priority in original order).
        let blink = self.player.hurt_timer > 0 && (self.frame / 4) % 2 == 0;
        if !blink {
            let px = self.player.x_px() - cam_x - 12;
            let py = self.player.y_px() - cam_y - self.player.height as i32;
            let tile: u16 = if self.player.rolling || self.player.jumping {
                0x210
            } else if self.player.gsp.abs() > 0x400 {
                0x208
            } else {
                0x200
            };
            let word = gfx::tile_word(tile, 1, true, self.player.facing_left, false);
            gfx::write_sprite(&mut self.vdp, 0, px, py, 3, 4, word, 1);
            count = 1;
        }
        let mut idx: usize = 0;
        while idx < objects::MAX_OBJECTS && count < 80 {
            let obj = match self.objects.get(idx) {
                Some(o) => o,
                None => {
                    idx = idx + 1;
                    continue;
                }
            };
            if !obj.alive {
                idx = idx + 1;
                continue;
            }
            let sx = obj.x_px() - cam_x - obj.width as i32;
            let sy = obj.y_px() - cam_y - obj.height as i32;
            if sx < -64 || sx > 384 || sy < -64 || sy > 288 {
                idx = idx + 1;
                continue;
            }
            let w_cells = ((obj.width as u16 * 2 + 7) / 8).clamp(1, 4) as u8;
            let h_cells = ((obj.height as u16 * 2 + 7) / 8).clamp(1, 4) as u8;
            let tile = 0x100 + ((obj.id as u16 & 0x3F) << 2) + (obj.frame as u16 & 3);
            let word = gfx::tile_word(
                tile & 0x3FF,
                obj.palette & 3,
                obj.priority & 1 != 0,
                obj.render_flip_x,
                obj.render_flip_y,
            );
            let link = if count + 1 < 80 { (count + 1) as u8 } else { 0 };
            gfx::write_sprite(&mut self.vdp, count, sx, sy, w_cells, h_cells, word, link);
            count = count + 1;
            idx = idx + 1;
        }
        if count == 0 {
            gfx::clear_sprites(&mut self.vdp);
        } else {
            // Terminate chain at last sprite.
            let base = gfx::SPRITE_BASE + (count - 1) * 8;
            let size = self.vdp.vram[base + 2];
            gfx::write_vram_word(&mut self.vdp, base + 2, (size as u16) << 8);
        }
        // Boss sprite (absent pre-spawn, v173 gating).
        if let Some(boss) = self.boss.as_ref().filter(|b| {
            b.activated
                && (b.zone != zones::ZONE_FZ
                    || b.fz.phase != 2
                    || b.machine_active)
        }) {
            if count < 80 {
                let bx = (boss.x >> 8) - cam_x - 24;
                let by = (boss.y >> 8) - cam_y - 24;
                let word = gfx::tile_word(0x2C0, 2, true, false, false);
                gfx::write_sprite(&mut self.vdp, count, bx, by, 4, 4, word, 0);
                // v176: $85 machine parts render from
                // spawn, concurrent with $82 intro
                // sprite (placeholder at main_x/y).
                if boss.zone == zones::ZONE_FZ
                    && boss.machine_active
                    && boss.fz.phase < 2
                    && count + 1 < 80
                {
                    let mx = (boss.fz.main_x >> 8) - cam_x - 24;
                    let my = (boss.fz.main_y >> 8) - cam_y - 24;
                    gfx::write_sprite(
                        &mut self.vdp, count + 1, mx, my, 4, 4,
                        word, 0,
                    );
                    let base = gfx::SPRITE_BASE + count * 8;
                    let size = self.vdp.vram[base + 2];
                    gfx::write_vram_word(
                        &mut self.vdp,
                        base + 2,
                        ((size as u16) << 8)
                            | ((count + 1) as u16),
                    );
                }
                if count > 0 {
                    let base = gfx::SPRITE_BASE + (count - 1) * 8;
                    let size = self.vdp.vram[base + 2];
                    gfx::write_vram_word(
                        &mut self.vdp,
                        base + 2,
                        ((size as u16) << 8) | (count as u16),
                    );
                }
            }
        }
    }

    fn render_sprites_real(&mut self, cam_x: i32, cam_y: i32) {
        let mut count: usize = 0;
        // HUD first, as in the original sprite buffer.
        count = self.render_hud_sprites(count);
        // Player via DPLC + mappings. Ending $87 pose
        // replaces the player sprite (mappings $5680).
        let ending_pose = self
            .ending
            .as_ref()
            .map(|e| e.pose)
            .unwrap_or(false);
        let blink = ending_pose
            || (self.player.hurt_timer > 0 && (self.frame / 4) % 2 == 0);
        if !blink {
            let frame = self.sonic_anim_frame();
            if self.sonic_dplc_frame != frame as i32 {
                let rom = std::mem::take(&mut self.rom);
                romdata::load_sonic_dplc(&mut self.vdp, &rom, frame);
                self.rom = rom;
                self.sonic_dplc_frame = frame as i32;
            }
            let px = self.player.x_px() - cam_x;
            let py = self.player.y_px() - cam_y;
            if let Some(frames) = self.sonic_mappings.take() {
                count = self.write_pieces(
                    count,
                    &frames,
                    frame,
                    romdata::SONIC_GFX | 0x8000,
                    px,
                    py,
                    self.player.facing_left,
                    false,
                );
                self.sonic_mappings = Some(frames);
            }
            // Invincibility stars are real $38 objects
            // (subtypes 1-4), rendered below.
        }
        // Ending sprites in ROM priority order
        // (BuildSprites $D65E buckets): $89 text
        // priority0, $88 orbit priority1, $87 pose
        // priority2, then animals priority6 in the
        // object loop below; 80-piece cap therefore
        // truncates animals first.
        if self.ending.is_some() {
            let (pose, frame, orbit_active, orbit, text_active, text_x) =
                match self.ending.as_ref() {
                    Some(e) => (
                        e.pose,
                        e.frame as usize,
                        e.orbit_active,
                        e.orbit,
                        e.text_active,
                        e.text_x,
                    ),
                    None => (false, 0, false, [(0, 0, 0, 0, 0, 0, 0); 6], false, 0),
                };
            if text_active {
                if let Some((map_off, gfx_word, _)) = romdata::attribution(0x89) {
                    if self.obj_mappings[0x89].is_none() {
                        self.obj_mappings[0x89] =
                            romdata::mappings_at(&self.rom, map_off);
                    }
                    if let Some(frames) = self.obj_mappings[0x89].take() {
                        count = self.write_pieces(
                            count,
                            &frames,
                            0,
                            gfx_word,
                            text_x - 128,
                            216 - 128,
                            false,
                            false,
                        );
                        self.obj_mappings[0x89] = Some(frames);
                    }
                }
            }
            if orbit_active {
                if let Some((map_off, gfx_word, _)) = romdata::attribution(0x88) {
                    if self.obj_mappings[0x88].is_none() {
                        self.obj_mappings[0x88] =
                            romdata::mappings_at(&self.rom, map_off);
                    }
                    if let Some(frames) = self.obj_mappings[0x88].take() {
                        let mut i = 0;
                        while i < 6 {
                            count = self.write_pieces(
                                count,
                                &frames,
                                i + 1,
                                gfx_word,
                                orbit[i].5 - cam_x,
                                orbit[i].6 - cam_y,
                                false,
                                false,
                            );
                            i += 1;
                        }
                        self.obj_mappings[0x88] = Some(frames);
                    }
                }
            }
            if pose {
                if let Some((map_off, gfx_word, _)) = romdata::attribution(0x87) {
                    if self.obj_mappings[0x87].is_none() {
                        self.obj_mappings[0x87] =
                            romdata::mappings_at(&self.rom, map_off);
                    }
                    if let Some(frames) = self.obj_mappings[0x87].take() {
                        count = self.write_pieces(
                            count,
                            &frames,
                            frame,
                            gfx_word,
                            self.player.x_px() - cam_x,
                            self.player.y_px() - cam_y,
                            false,
                            false,
                        );
                        self.obj_mappings[0x87] = Some(frames);
                    }
                }
            }
        }
        // Objects via attribution mappings.
        let mut idx: usize = 0;
        while idx < objects::MAX_OBJECTS && count < 80 {
            let (id, ox, oy, frame, flip_x, flip_y, obj_map,
                 obj_gfx, extra) =
                match self.objects.get(idx) {
                    Some(o) if o.alive => (
                        o.id,
                        o.x_px() - cam_x,
                        o.y_px() - cam_y,
                        o.frame as usize,
                        o.render_flip_x,
                        o.render_flip_y,
                        o.map_off,
                        o.gfx_word,
                        o.extra,
                    ),
                    _ => {
                        idx += 1;
                        continue;
                    }
                };
            if ox < -96 || ox > 416 || oy < -96 || oy > 320 {
                idx += 1;
                continue;
            }
            // Per-object override (animals) wins over the
            // id attribution entry; usize::MAX marks an
            // animal whose subtype had no table entry.
            let (map_off, gfx_word) = if obj_map != 0 && obj_map != usize::MAX {
                (obj_map, obj_gfx)
            } else if obj_map == usize::MAX {
                (0, 0)
            } else {
                match romdata::attribution(id) {
                    Some(a) => (a.0, a.1),
                    None => (0, 0),
                }
            };
            if map_off != 0 {
                if obj_map != 0 {
                    // Animal mappings: cache keyed by offset.
                    let mut slot: Option<usize> = None;
                    let mut i = 0;
                    while i < self.animal_mappings.len() {
                        if self.animal_mappings[i].0 == map_off {
                            slot = Some(i);
                        }
                        i += 1;
                    }
                    let slot = match slot {
                        Some(v) => v,
                        None => {
                            let parsed = romdata::mappings_at(&self.rom, map_off)
                                .unwrap_or_default();
                            self.animal_mappings.push((map_off, parsed));
                            self.animal_mappings.len() - 1
                        }
                    };
                    let frames = std::mem::take(&mut self.animal_mappings[slot].1);
                    if id == objects::ID_STAIRCASE {
                        // ROM $10E90: four step children at
                        // centre-48+32*i, y + offset byte
                        // $38..$3B (reversed when flipped),
                        // frame 0 map $1103C gfx $4000.
                        let mut i = 0;
                        while i < 4 {
                            let oi = if flip_x { 3 - i } else { i };
                            count = self.write_pieces(
                                count, &frames, 0, gfx_word,
                                ox - 48 + 32 * i as i32,
                                oy + extra[4 + oi] as i32,
                                flip_x, flip_y);
                            i += 1;
                        }
                    } else {
                        count = self.write_pieces(
                            count, &frames, frame, gfx_word, ox, oy, flip_x, flip_y,
                        );
                    }
                    self.animal_mappings[slot].1 = frames;
                } else {
                    // Lazily parse + cache mappings per object id.
                    if (id as usize) < self.obj_mappings.len()
                        && self.obj_mappings[id as usize].is_none()
                    {
                        let parsed = romdata::mappings_at(&self.rom, map_off);
                        self.obj_mappings[id as usize] = parsed;
                    }
                    if (id as usize) < self.obj_mappings.len() {
                        if let Some(frames) = self.obj_mappings[id as usize].take() {
                            if id == objects::ID_BRIDGE {
                                // ROM $7342: count segment
                                // children 16px apart from
                                // x-((count>>1)<<4), each
                                // y = origin + dip_i
                                // ($7620), frame 0.
                                let bcount =
                                    (extra[4] as i32).clamp(1, 15);
                                let mut i = 0;
                                while i < bcount {
                                    let dip = objects::bridge_dip(
                                        bcount,
                                        extra[1] as i32,
                                        extra[0] as i32,
                                        i,
                                    );
                                    count = self.write_pieces(
                                        count, &frames, 0, gfx_word,
                                        ox - (bcount / 2) * 16 + 16 * i,
                                        (extra[3] as i32 - cam_y) + dip,
                                        flip_x, flip_y);
                                    i += 1;
                                }
                            } else {
                                count = self.write_pieces(
                                    count, &frames, frame, gfx_word, ox, oy, flip_x, flip_y,
                                );
                            }
                            self.obj_mappings[id as usize] = Some(frames);
                        }
                    }
                }
            } else {
                // No validated mappings: small placeholder so
                // the object is visible, documented in PLAN.md.
                let link = if count + 1 < 80 { (count + 1) as u8 } else { 0 };
                gfx::write_sprite(
                    &mut self.vdp,
                    count,
                    ox - 8,
                    oy - 8,
                    2,
                    2,
                    gfx::tile_word(0x100 + (id as u16 & 0x3F), 0, true, flip_x, flip_y),
                    link,
                );
                count += 1;
            }
            idx += 1;
        }
        // Boss: Eggman mappings attributed to id $3D (code600,
        // lower confidence); art via boss PLC not yet bound,
        // so this may show wrong tiles. Documented.
        if let Some(boss) = self.boss.as_ref().filter(|b| {
            b.activated
                && (b.zone != zones::ZONE_FZ
                    || b.fz.phase != 2
                    || b.machine_active)
        }) {
            let bx = (boss.x >> 8) - cam_x;
            let by = (boss.y >> 8) - cam_y;
            // v176 machine sprite coords (extracted
            // before mutable write_pieces borrow).
            let machine_xy = if boss.zone == zones::ZONE_FZ
                && boss.machine_active
                && boss.fz.phase < 2
            {
                Some((
                    (boss.fz.main_x >> 8) - cam_x,
                    (boss.fz.main_y >> 8) - cam_y,
                ))
            } else {
                None
            };
            if bx > -96 && bx < 416 && by > -96 && by < 320 {
                if let Some((map_off, gfx_word, _)) = romdata::attribution(0x3D) {
                    if map_off != 0 {
                        if self.obj_mappings[0x3D].is_none() {
                            self.obj_mappings[0x3D] =
                                romdata::mappings_at(&self.rom, map_off);
                        }
                        if let Some(frames) = self.obj_mappings[0x3D].take() {
                            count = self.write_pieces(
                                count, &frames, 0, gfx_word, bx, by, false, false,
                            );
                            // v176: $85 machine renders
                            // from spawn alongside the
                            // $82 intro sprite.
                            if let Some((mx, my)) =
                                machine_xy
                            {
                                if mx > -96 && mx < 416
                                    && my > -96 && my < 320
                                {
                                    count = self.write_pieces(
                                        count, &frames, 0,
                                        gfx_word, mx, my,
                                        false, false,
                                    );
                                }
                            }
                            self.obj_mappings[0x3D] = Some(frames);
                        }
                    }
                }
            }
        }
        // MZ $74 flames (map $B36E gfx $0345, anim
        // $E4C4 script0 dur5 frames 0,$20,1,$21;
        // expire anim1 frame2).
        let mut flame_draw: Vec<(i32, i32, usize, bool)> = Vec::new();
        if let Some(boss) = self.boss.as_ref() {
            if boss.zone == zones::ZONE_MZ {
                let mut fi = 0;
                while fi < boss.flames.len() {
                    let f = &boss.flames[fi];
                    let fx = (f.x >> 8) - cam_x;
                    let fy = (f.y >> 8) - cam_y;
                    if fx > -64 && fx < 384 && fy > -64 && fy < 288 {
                        let (frame, flip) =
                            if f.state == zones::FLAME_EXPIRE {
                                (2usize, false)
                            } else {
                                let step =
                                    ((self.frame / 5) % 4) as usize;
                                ([0usize, 0, 1, 1][step], step % 2 == 1)
                            };
                        flame_draw.push((fx, fy, frame, flip));
                    }
                    fi += 1;
                }
            }
        }
        if !flame_draw.is_empty() {
            if let Some((map_off, gfx_word, _)) =
                romdata::attribution(0x74)
            {
                if map_off != 0 {
                    if self.obj_mappings[0x74].is_none() {
                        self.obj_mappings[0x74] =
                            romdata::mappings_at(&self.rom, map_off);
                    }
                    if let Some(frames) = self.obj_mappings[0x74].take() {
                        let mut fi = 0;
                        while fi < flame_draw.len() && count < 80 {
                            let (fx, fy, frame, flip) = flame_draw[fi];
                            count = self.write_pieces(
                                count, &frames, frame, gfx_word, fx,
                                fy, flip, false,
                            );
                            fi += 1;
                        }
                        self.obj_mappings[0x74] = Some(frames);
                    }
                }
            }
        }
        if count == 0 {
            gfx::clear_sprites(&mut self.vdp);
        } else {
            let base = gfx::SPRITE_BASE + (count - 1) * 8;
            let size = self.vdp.vram[base + 2];
            gfx::write_vram_word(&mut self.vdp, base + 2, (size as u16) << 8);
        }
    }

    /// Real HUD: all mapping pieces (labels + digit slots +
    /// lives) at origin (16,136) exactly as the capture
    /// sprite buffer; digit tile slots are filled from the
    /// real glyph art at $1CADA. Score cells (tiles $6E2+,
    /// 8 cells): 'E', blanks, score right-aligned. Time
    /// cells ($6F2+, 4): M:SS. Rings cells ($6FA+, 3):
    /// right-aligned. Lives digit tile $7DE (last cell of
    /// the SONIC x piece) gets the small digit glyph.
    fn render_hud_sprites(&mut self, mut count: usize) -> usize {
        // Ending HUD $1C584: rings0, flash from
        // $FE05 bit3 (tick bit3 clear = frame1);
        // time frozen 0:00 ($FE1E=0, $1C6B8).
        let ending_tick = self.ending.as_ref().map(|e| e.tick);
        let rings_flash = self.player.rings == 0
            && match ending_tick {
                Some(t) => t & 8 == 0,
                None => (self.frame / 16) % 2 == 0,
            };
        let time_flash = ending_tick.is_none()
            && self.act_frames >= 60 * 540
            && (self.frame / 16) % 2 == 0;
        let hud_frame = match (time_flash, rings_flash) {
            (true, true) => 3,
            (true, false) => 2,
            (false, true) => 1,
            (false, false) => 0,
        };
        // Fill digit slots.
        let rom = std::mem::take(&mut self.rom);
        let score = self.score.score.min(999999);
        let mut cells = [12u8; 8];
        cells[0] = 11; // 'E'
        let mut v = score;
        let mut ci = 7usize;
        loop {
            cells[ci] = (v % 10) as u8;
            v /= 10;
            if v == 0 || ci <= 2 {
                break;
            }
            ci -= 1;
        }
        let mut i = 0;
        while i < 8 {
            romdata::load_hud_glyph(&mut self.vdp, &rom, cells[i], 0x6E2 + (i as u16) * 2);
            i += 1;
        }
        let (mins, secs) = level::format_time(
            if ending_tick.is_some() {
                0
            } else {
                self.act_frames
            },
        );
        let tcells = [mins, 10, secs[0], secs[1]];
        let mut i = 0;
        while i < 4 {
            romdata::load_hud_glyph(&mut self.vdp, &rom, tcells[i], 0x6F2 + (i as u16) * 2);
            i += 1;
        }
        let rings = self.player.rings.min(999);
        let mut rcells = [12u8; 3];
        let mut v = rings as u32;
        let mut ci = 2usize;
        loop {
            rcells[ci] = (v % 10) as u8;
            v /= 10;
            if v == 0 || ci == 0 {
                break;
            }
            ci -= 1;
        }
        let mut i = 0;
        while i < 3 {
            romdata::load_hud_glyph(&mut self.vdp, &rom, rcells[i], 0x6FA + (i as u16) * 2);
            i += 1;
        }
        let lives = self.flow.lives.max(0) as u8;
        // Capture GHZ937: lives digit sits in the lower
        // slot (0x7DF); 0x7DE is the 'C' of SONIC from the
        // PLC art and must not be overwritten. The previous
        // code drew the digit at 0x7DE and a clamped '9'
        // at 0x7DF (Task B GHZ residual, 97.7804% frame).
        romdata::load_lives_glyph(&mut self.vdp, &rom, lives % 10, 0x7DF);
        self.rom = rom;
        if let Some(frames) = self.hud_mappings.take() {
            count = self.write_pieces(
                count,
                &frames,
                hud_frame,
                romdata::HUD_GFX,
                16,
                136,
                false,
                false,
            );
            self.hud_mappings = Some(frames);
        }
        count
    }

    fn render_hud(&mut self) {
        if self.real_level && !self.rom.is_empty() {
            // HUD is sprites in real mode (render_hud_sprites);
            // window plane stays disabled. Title card text is
            // drawn as sprites by render_title_card.
            self.vdp.write_register(18, 0);
            self.render_title_card();
            return;
        }
        let key = (
            self.score.score,
            self.act_frames / 60,
            self.player.rings,
            self.flow.lives,
            self.debug_placement,
        );
        if key == self.hud_cache && self.player.rings != 0 {
            self.vdp.write_register(18, 4);
            return;
        }
        self.hud_cache = key;
        // Window plane top strip (HUD) for the synthetic level.
        self.vdp.write_register(18, 4); // window rows 0..31
        gfx::clear_plane(&mut self.vdp, gfx::WINDOW_BASE);
        gfx::write_text(&mut self.vdp, gfx::WINDOW_BASE, 1, 1, "SCORE", 0, true);
        gfx::write_number(
            &mut self.vdp,
            gfx::WINDOW_BASE,
            7,
            1,
            &level::format_score(self.score.score),
            0,
            true,
        );
        gfx::write_text(&mut self.vdp, gfx::WINDOW_BASE, 1, 2, "TIME", 0, true);
        let (mins, secs) = level::format_time(self.act_frames);
        gfx::write_number(&mut self.vdp, gfx::WINDOW_BASE, 7, 2, &[mins], 0, true);
        gfx::write_text(&mut self.vdp, gfx::WINDOW_BASE, 8, 2, ":", 0, true);
        gfx::write_number(&mut self.vdp, gfx::WINDOW_BASE, 9, 2, &secs, 0, true);
        let ring_flash = self.player.rings == 0 && (self.frame / 16) % 2 == 0;
        if !ring_flash {
            gfx::write_text(&mut self.vdp, gfx::WINDOW_BASE, 1, 3, "RINGS", 0, true);
            gfx::write_number(
                &mut self.vdp,
                gfx::WINDOW_BASE,
                7,
                3,
                &level::format_rings(self.player.rings),
                0,
                true,
            );
        }
        gfx::write_text(&mut self.vdp, gfx::WINDOW_BASE, 1, 26, "SONIC X", 0, true);
        let lives = self.flow.lives.max(0) as u8;
        gfx::write_number(&mut self.vdp, gfx::WINDOW_BASE, 9, 26, &[lives % 10], 0, true);
        if self.debug_placement {
            gfx::write_text(&mut self.vdp, gfx::WINDOW_BASE, 24, 1, "DEBUG", 0, true);
            gfx::write_text(
                &mut self.vdp,
                gfx::WINDOW_BASE,
                24,
                2,
                objects::object_name(self.debug_object_id),
                0,
                true,
            );
        }
    }

    /// Title-card sprites (real mode), appended after the
    /// current sprite chain. ROM $34 object ($C304):
    /// frame = internal zone ($FE10: GHZ0 LZ1 MZ2 SLZ3
    /// SYZ4 SBZ5; SBZ3 $0103 -> 5, Final $0502 -> 11),
    /// ZONE frame 6, act frame 7+act (act 3 -> 9), oval
    /// frame 10; y 80/100/106/96 ($C438). Start/target x
    /// per internal zone from table $C448 (screen = ROM
    /// x - 128); slide-in 16 px/frame toward target
    /// (routine 2, $C3B4), static 60 gameplay frames,
    /// then out 32 px/frame (routine 4, $C3DA; capture
    /// GHZ card static 937-996, leaves 997+).
    /// Play-order zone must go through play_to_rom first:
    /// using it directly rendered SLZ3 as SPRING YARD.
    fn card_targets(&self) -> (usize, [(i32, i32); 4]) {
        // (zone frame, [(start, target) x4]) screen coords.
        match (self.flow.zone, self.flow.act) {
            (5, 2) => (5, [( -128, 160), (-380, 196),
                            (924, 220), (412, 220)]),
            (6, _) => (11, [(-128, 160), (-412, 164),
                            (876, 876), (364, 172)]),
            _ => {
                let (rz, _) = romdata::play_to_rom(
                    self.flow.zone, self.flow.act);
                match rz {
                    1 => (1, [(-128, 160), (-396, 180),
                              (908, 204), (396, 204)]),
                    2 => (2, [(-128, 160), (-416, 160),
                              (888, 184), (376, 184)]),
                    4 | 5 => (rz as usize,
                              [(-128, 160), (-380, 196),
                               (924, 220), (412, 220)]),
                    _ => (rz as usize,
                          [(-128, 160), (-388, 188),
                           (916, 212), (404, 212)]),
                }
            }
        }
    }

    fn card_offsets(&self) -> [(i32, i32); 4] {
        let (_, pieces) = self.card_targets();
        let t = self.title_card_timer as i32;
        let mut out = [(0, 0); 4];
        let mut i = 0;
        while i < 4 {
            let (start, target) = pieces[i];
            out[i].0 = if t < self.card_frames() as i32 {
                // 16 px/frame toward target, exact stops
                // (all ROM distances divisible by 16).
                let d = target - start;
                start + d.signum() * (16 * t).min(d.abs())
            } else {
                let p = t - self.card_frames() as i32;
                let slide = if p <= 60 { 0 } else { 32 * (p - 60) };
                // Zone name + ZONE leave left, oval/ACT right.
                if i < 2 { target - slide } else { target + slide }
            };
            out[i].1 = [80, 100, 106, 96][i];
            i += 1;
        }
        out
    }

    fn write_card_sprites(&mut self, mut count: usize) -> usize {
        if self.title_card_timer >= self.card_frames() + 120 {
            return count;
        }
        let (zone_frame, _) = self.card_targets();
        let offsets = self.card_offsets();
        let act_frame = 7 + (self.flow.act.min(2) as usize);
        let frames_idx = [zone_frame, 6, act_frame, 10];
        if let Some(frames) = self.card_mappings.take() {
            let mut i = 0;
            while i < 4 {
                count = self.write_pieces(
                    count, &frames, frames_idx[i],
                    romdata::CARD_GFX, offsets[i].0,
                    offsets[i].1, false, false);
                i += 1;
            }
            self.card_mappings = Some(frames);
        }
        count
    }

    /// Card phase frame: black background, card sprites
    /// only (capture 760/900 palette is pal0-only, card
    /// text white/yellow/red on black). The level palette
    /// is restored when gameplay starts by render_level's
    /// palette cycle baseline; here we force lines 1-3 and
    /// backdrop black and set pal0 to the HUD line.
    fn render_card_phase(&mut self) {
        if self.dev_fast {
            return;
        }
        gfx::clear_plane(&mut self.vdp, gfx::PLANE_A_BASE);
        gfx::clear_plane(&mut self.vdp, gfx::PLANE_B_BASE);
        gfx::clear_sprites(&mut self.vdp);
        let mut line: usize = 0;
        while line < 224 {
            gfx::write_hscroll_line(&mut self.vdp, line, 0, 0);
            line += 1;
        }
        self.vdp.vsram[0] = 0;
        self.vdp.vsram[1] = 0;
        self.vdp.write_register(7, 0x00);
        self.vdp.write_register(17, 0);
        self.vdp.write_register(18, 0);
        // Palette: HUD line only, rest black (capture 760).
        let rom = std::mem::take(&mut self.rom);
        let mut i = 0;
        while i < 64 {
            self.vdp.cram[i] = 0;
            i += 1;
        }
        romdata::apply_palette(&mut self.vdp, &rom, 18);
        self.rom = rom;
        let count = self.write_card_sprites(0);
        if count > 0 {
            let base = gfx::SPRITE_BASE + (count - 1) * 8;
            let size = self.vdp.vram[base + 2];
            gfx::write_vram_word(&mut self.vdp, base + 2, (size as u16) << 8);
        }
        // Force tilemap rewrite + palette restore at
        // gameplay start.
        self.tilemap_cam_cell = (i32::MIN, i32::MIN);
        if self.title_card_timer + 1 >= self.card_frames() {
            self.restore_level_palette();
        }
    }

    fn restore_level_palette(&mut self) {
        let rom = std::mem::take(&mut self.rom);
        romdata::apply_palette(&mut self.vdp, &rom, 18);
        // Zone palette id from LevelHeaders via romdata:
        // GHZ 4, LZ 5, MZ 6, SLZ 7, SYZ 8, SBZ 9, FZ 19
        // (play order mapping; SBZ3/FZ handled in
        // start_level, here the common case).
        let pal_id = match self.flow.zone {
            0 => 4,
            1 => 6,
            2 => 8,
            3 => 5,
            4 => 7,
            5 => 9,
            _ => 19,
        };
        romdata::apply_palette(&mut self.vdp, &rom, pal_id);
        self.rom = rom;
        self.vdp.write_register(7, 0x20);
    }

    /// Append card sprites after the gameplay sprite chain.
    fn render_title_card(&mut self) {
        if self.title_card_timer >= self.card_frames() + 120 {
            return;
        }
        let mut count: usize = 0;
        let mut index: usize = 0;
        loop {
            if count >= 80 {
                break;
            }
            count += 1;
            let link = self.vdp.vram[gfx::SPRITE_BASE + index * 8 + 3] as usize;
            if link == 0 || link >= 80 {
                break;
            }
            index = link;
        }
        if count >= 80 {
            return;
        }
        if count > 0 {
            let base = gfx::SPRITE_BASE + (count - 1) * 8;
            let size = self.vdp.vram[base + 2];
            gfx::write_vram_word(
                &mut self.vdp,
                base + 2,
                ((size as u16) << 8) | (count as u16),
            );
        }
        let count = self.write_card_sprites(count);
        if count > 0 {
            let base = gfx::SPRITE_BASE + (count - 1) * 8;
            let size = self.vdp.vram[base + 2];
            gfx::write_vram_word(&mut self.vdp, base + 2, (size as u16) << 8);
        }
    }

    fn render_act_clear_card(&mut self) {
        if self.real_level && !self.rom.is_empty() {
            // Real act-clear card art not yet bound; HUD
            // sprites already show score/time/rings tallying.
            return;
        }
        let info = zones::zone_info(self.flow.zone);
        gfx::write_text(&mut self.vdp, gfx::WINDOW_BASE, 12, 8, "SONIC GOT", 0, true);
        gfx::write_text(&mut self.vdp, gfx::WINDOW_BASE, 12, 10, info.name, 0, true);
        gfx::write_text(&mut self.vdp, gfx::WINDOW_BASE, 24, 10, "ZONE", 0, true);
        if self.act_clear_timer > 120 {
            if let Some(tally) = self.tally.as_ref() {
                gfx::write_text(&mut self.vdp, gfx::WINDOW_BASE, 10, 14, "TIME BONUS", 0, true);
                gfx::write_number(
                    &mut self.vdp,
                    gfx::WINDOW_BASE,
                    24,
                    14,
                    &level::format_score(tally.time_bonus_left),
                    0,
                    true,
                );
                gfx::write_text(&mut self.vdp, gfx::WINDOW_BASE, 10, 16, "RING BONUS", 0, true);
                gfx::write_number(
                    &mut self.vdp,
                    gfx::WINDOW_BASE,
                    24,
                    16,
                    &level::format_score(tally.ring_bonus_left),
                    0,
                    true,
                );
            }
        }
    }

    fn render_special(&mut self) {
        if self.dev_fast {
            return;
        }
        // Original composition: BG planes (birds/clouds,
        // scrolled per line), every visible maze block as a
        // sprite (pre-rotated wall art, block table $1B738),
        // Sonic ball sprite centred (160, 112), no HUD.
        // Synthetic (no-ROM) mode keeps the flat-colour
        // fallback so the constructed maze stays readable.
        let (angle, px, py, frame) = match self.special.as_ref() {
            Some(ss) => {
                let (x, y) = ss.player_pos_px();
                (ss.angle(), x, y, ss.frame())
            }
            None => (0, 0, 0, 0),
        };
        if self.rom.is_empty() {
            self.vdp.render(&mut self.fb);
            let mut y: i32 = 0;
            while y < SCREEN_H as i32 {
                let mut x: i32 = 0;
                while x < SCREEN_W as i32 {
                    let (mx, my) =
                        special::ss_map_pixel(x - 160, y - 112, angle, px, py);
                    let id = match self.special.as_ref() {
                        Some(ss) => ss.block_at(
                            (mx - special::SS_ORIGIN_X).div_euclid(special::SS_BLOCK_PX),
                            (my - special::SS_ORIGIN_Y).div_euclid(special::SS_BLOCK_PX),
                        ),
                        None => 0,
                    };
                    let id = if id > special::SS_MAX_ID { 0 } else { id };
                    let (r, g, b) = ss_block_color(id, mx, my);
                    self.fb.set_pixel(x as usize, y as usize, r, g, b);
                    x = x + 1;
                }
                y = y + 1;
            }
            return;
        }
        // BG state from the $4962 cycle: plane A/B bases
        // and vscrolls cycle through the birds bands and
        // clouds halves, palette windows cycle in the
        // buffer (displayed palette lags one VInt, as the
        // DMA precedes the step). The hscroll table was
        // written by deform() after the previous draw.
        if let Some(bg) = self.ss_bg.as_ref() {
            self.vdp.write_register(2, bg.reg2());
            self.vdp.write_register(4, bg.reg4());
            self.vdp.vsram[0] = bg.vscroll_a();
            self.vdp.vsram[1] = bg.vscroll_b();
            self.vdp.cram = *bg.palette_disp();
        }
        self.vdp.write_register(17, 0);
        self.vdp.write_register(18, 0);
        self.vdp.waterline_row = -1;
        // Collect visible blocks first (row-major cell
        // order, 16x16 window around the player cell, as
        // the original draw routine $1B14E): screen centre
        // = (160,112) + R(angle & $FC) * (cell centre -
        // player pos), clockwise in y-down space.
        let pos_angle = angle & 0xFC;
        let sin = special::ss_sin(pos_angle);
        let cos = special::ss_cos(pos_angle);
        let pcx = (px - special::SS_ORIGIN_X).div_euclid(special::SS_BLOCK_PX);
        let pcy = (py - special::SS_ORIGIN_Y).div_euclid(special::SS_BLOCK_PX);
        let mut cells: Vec<(u8, i32, i32)> = Vec::new();
        if let Some(ss) = self.special.as_ref() {
            let mut cy = pcy - 8;
            while cy < pcy + 8 {
                let mut cx = pcx - 8;
                while cx < pcx + 8 {
                    let id = ss.block_at(cx, cy);
                    if id != 0 && id <= special::SS_MAX_ID {
                        let (ccx, ccy) = special::ss_cell_centre(cx, cy);
                        let dx = ccx - px;
                        let dy = ccy - py;
                        // Floor, not rounded: capture sprite
                        // buffer centres match this exactly
                        // (36/36 at attract RAM 10438, 38/38
                        // at 9900); +128 rounding shifted
                        // most maze sprites by 1px.
                        let sx = 160 + (dx * cos - dy * sin).div_euclid(256);
                        let sy = 112 + (dx * sin + dy * cos).div_euclid(256);
                        if sx > -32 && sx < 352 && sy > -32 && sy < 256 {
                            cells.push((id, sx, sy));
                        }
                    }
                    cx += 1;
                }
                cy += 1;
            }
        }
        let table = romdata::special_block_table(&self.rom);
        // Block animation phases ($1B290 timers $FEC0-$FEC7,
        // advanced in the stage draw phase): ring 0-3 and
        // GOAL/UP/DOWN/mint/emerald toggle every 8 frames,
        // glass 0-3 every 5, wall flash phase decrements
        // mod 8 every 8.
        let (toggle, ring_frame, glass_frame, flash_phase) =
            match self.special.as_ref() {
                Some(ss) => (
                    ss.toggle_frame(),
                    ss.ring_frame(),
                    ss.glass_frame(),
                    ss.flash_phase(),
                ),
                None => (0, 0, 0, 0),
            };
        let wall_frame = special::ss_wall_frame(angle);
        let mut count: usize = 0;
        // Sonic first (sprite 0): roll anim script frames
        // via DPLC, origin (160, 112), gfx $0780 pal0.
        // The roll index is stateful in the stage
        // (inertia-scaled duration, capture-derived:
        // special::ss_roll_duration); frame is only the
        // stage frame counter.
        let roll_idx = match self.special.as_ref() {
            Some(ss) => ss.sonic_roll_idx(),
            None => (frame / 5) as usize % 5,
        };
        // Facing flip from status bit0 (capture render
        // byte $85 vs $84 at attract RAM 10438 vs 9958;
        // without it the ball shading is mirrored).
        let sonic_flip_x = match self.special.as_ref() {
            Some(ss) => ss.facing_left(),
            None => false,
        };
        let roll_frame = {
            let mut f = 46 + roll_idx;
            if let Some(scripts) = self.sonic_anim.as_ref() {
                if scripts.len() > 2 {
                    let frames = &scripts[2].frames;
                    let mut usable: Vec<u8> = Vec::new();
                    let mut i = 0;
                    while i < frames.len() && frames[i] < 0xF0 {
                        usable.push(frames[i]);
                        i += 1;
                    }
                    if !usable.is_empty() {
                        f = usable[roll_idx % usable.len()] as usize;
                    }
                }
            }
            f
        };
        if self.sonic_dplc_frame != roll_frame as i32 {
            let rom = std::mem::take(&mut self.rom);
            romdata::load_sonic_dplc(&mut self.vdp, &rom, roll_frame);
            self.rom = rom;
            self.sonic_dplc_frame = roll_frame as i32;
        }
        if let Some(frames) = self.sonic_mappings.take() {
            count = self.write_pieces(
                count,
                &frames,
                roll_frame,
                romdata::SONIC_GFX | 0x8000,
                160,
                112,
                sonic_flip_x,
                false,
            );
            self.sonic_mappings = Some(frames);
        }
        // Blocks in cell order, cap 80 sprites. Mappings
        // are parsed per distinct map offset per frame
        // (<= 10 small tables).
        let mut map_cache: Vec<(usize, Vec<crate::objects::SpriteFrame>)> = Vec::new();
        let mut ci = 0;
        while ci < cells.len() && count < 80 {
            let (id, sx, sy) = cells[ci];
            ci += 1;
            let entry = &table[(id - 1) as usize];
            let frame_idx = match id {
                0x01..=0x24 => wall_frame,
                special::SS_RING => ring_frame,
                special::SS_GOAL
                | special::SS_UP
                | special::SS_DOWN
                | special::SS_MINT
                | 0x3B..=0x40 => toggle,
                special::SS_GLASS_FIRST..=special::SS_GLASS_LAST => glass_frame,
                _ => entry.frame as usize,
            };
            let mut gfx_word = entry.gfx;
            // Wall palette flash: gfx word from the ROM
            // table $1B43A for flashing ids (neighbouring
            // palette 2 of 8 phases, staggered by id).
            if let Some(word) = romdata::ss_wall_flash_gfx(&self.rom, id, flash_phase) {
                gfx_word = word;
            }
            let mut mi = 0;
            let mut found = false;
            while mi < map_cache.len() {
                if map_cache[mi].0 == entry.map {
                    found = true;
                    break;
                }
                mi += 1;
            }
            if !found {
                if let Some(frames) = romdata::special_mappings(&self.rom, entry.map) {
                    map_cache.push((entry.map, frames));
                    mi = map_cache.len() - 1;
                    found = true;
                }
            }
            if found {
                // write_pieces needs &mut self; take the
                // frame list out of the cache meanwhile.
                let frames = std::mem::take(&mut map_cache[mi].1);
                count = self.write_pieces(count, &frames, frame_idx, gfx_word, sx, sy, false, false);
                map_cache[mi].1 = frames;
            }
        }
        if count == 0 {
            gfx::clear_sprites(&mut self.vdp);
        } else {
            let base = gfx::SPRITE_BASE + (count - 1) * 8;
            let size = self.vdp.vram[base + 2];
            gfx::write_vram_word(&mut self.vdp, base + 2, (size as u16) << 8);
        }
        self.vdp.render(&mut self.fb);
    }

    /// Sega / Presents / title screens from real art, maps
    /// and palettes (capture-proven composition, PLAN.md).
    /// Art loads once per screen entry; sprites/scroll are
    /// rewritten per frame for the title animation.
    fn render_screen_real(&mut self) {
        let mode = self.flow.mode;
        let just_loaded = self.screen_loaded != mode;
        if just_loaded {
            self.screen_loaded = mode;
            let mut vi: usize = 0;
            while vi < self.vdp.vram.len() {
                self.vdp.vram[vi] = 0;
                vi += 1;
            }
            gfx::setup_vdp(&mut self.vdp);
            gfx::clear_plane(&mut self.vdp, gfx::PLANE_A_BASE);
            gfx::clear_plane(&mut self.vdp, gfx::PLANE_B_BASE);
            gfx::clear_plane(&mut self.vdp, gfx::WINDOW_BASE);
            gfx::clear_sprites(&mut self.vdp);
            let rom = std::mem::take(&mut self.rom);
            if mode == flow::MODE_SEGA {
                // Static end state of the shine sweep,
                // capture RAM palette frames 161-325. Sweep
                // (89-160) and fades not yet reproduced.
                romdata::apply_palette(&mut self.vdp, &rom, 0);
                self.vdp.cram[2] = 0x0EEA;
                self.vdp.cram[3] = 0x0EE4;
                self.vdp.cram[4] = 0x0EC0;
                self.vdp.cram[5] = 0x0EA0;
                self.vdp.cram[6] = 0x0E80;
                let mut line = 1;
                while line < 4 {
                    let mut i = 0;
                    while i < 16 {
                        self.vdp.cram[line * 16 + i] = if i == 0 { 0x0EEE } else { 0x0E00 };
                        i += 1;
                    }
                    line += 1;
                }
                romdata::load_nemesis_to_vram(&mut self.vdp, &rom, romdata::OFF_SEGA_ART, 0);
                romdata::load_enigma_map_range(&mut self.vdp, &rom, romdata::OFF_SEGA_MAP, gfx::PLANE_B_BASE, 8, 10, 24, 0, 192);
                romdata::load_enigma_map_range(&mut self.vdp, &rom, romdata::OFF_SEGA_MAP, gfx::PLANE_A_BASE, 0, 0, 40, 192, 1120);
                self.vdp.write_register(7, 0x00);
            } else if mode == flow::MODE_PRESENTS {
                // Palette 18 line 0 only, rest black; text
                // sprites frame 10 at origin (160,112), art
                // $61F76 at tile $A6. Capture 400 exact in
                // sim (diff 0).
                let mut i = 0;
                while i < 64 { self.vdp.cram[i] = 0; i += 1; }
                romdata::apply_palette(&mut self.vdp, &rom, 18);
                romdata::load_nemesis_to_vram(&mut self.vdp, &rom, romdata::OFF_PRESENTS_ART, 0xA6 * 32);
                self.vdp.write_register(7, 0x00);
            } else {
                // Title: palette 1 + GHZ continuation, GHZ
                // BG art (PLC4/5) on plane B, emblem art at
                // tile 512 + 34x22 map at cell (3,4) on
                // plane A, Sonic art at tile 768, TM at
                // tile $510. Capture-proven in sim.
                romdata::apply_palette(&mut self.vdp, &rom, 1);
                romdata::apply_palette_continuation(&mut self.vdp, &rom, 4);
                // Title lake/backdrop color: pal2 idx0 is
                // $0800 on title, $0E80 in GHZ (capture RAM).
                self.vdp.cram[32] = 0x0800;
                romdata::execute_plc(&mut self.vdp, &rom, 4);
                romdata::execute_plc(&mut self.vdp, &rom, 5);
                romdata::load_nemesis_to_vram(&mut self.vdp, &rom, romdata::OFF_EMBLEM_ART, 512 * 32);
                romdata::load_nemesis_to_vram(&mut self.vdp, &rom, romdata::OFF_TITLE_SONIC_ART, 768 * 32);
                romdata::load_nemesis_to_vram(&mut self.vdp, &rom, romdata::OFF_TITLE_TM_ART, 0x510 * 32);
                romdata::load_enigma_map_range(&mut self.vdp, &rom, romdata::OFF_EMBLEM_MAP, gfx::PLANE_A_BASE, 3, 4, 34, 0, 748);
                // GHZ BG level data for the scrolling
                // title background; the plane B tilemap
                // itself is (re)written per frame below
                // whenever the BG origin cell changes.
                // start_level reloads self.level when a
                // game/demo begins, so stashing GHZ1 here
                // does not leak into gameplay.
                self.level = romdata::load_level(&rom, 0, 0).map(|loaded| loaded.level);
                self.vdp.write_register(7, 0x20);
            }
            self.rom = rom;
            self.vdp.write_register(17, 0);
            self.vdp.write_register(18, 0);
            self.fade_base = self.vdp.cram;
        }
        // Fades/shine (boot-dense capture): generic fade
        // ~21f component steps; Sega shine gradient steps
        // every 5f early, fade-out last 21f; Presents
        // fade in/out; title fade-in. Static settled
        // frames keep factor 14/14 (100% pinned).
        {
            let t = self.flow.timer as i32;
            let factor = match mode {
                flow::MODE_SEGA => {
                    if t < 256 { 14 } else { (277 - t).max(0) * 14 / 21 }
                }
                flow::MODE_PRESENTS => {
                    if t < 21 { t * 14 / 21 } else if t > 110 { (131 - t).max(0) * 14 / 21 } else { 14 }
                }
                flow::MODE_TITLE => {
                    if t < 21 { t * 14 / 21 } else { 14 }
                }
                _ => 14,
            };
            let mut i = 0;
            while i < 64 {
                let c = self.fade_base[i] as i32;
                let r = ((c >> 1) & 7) * factor / 14;
                let g = ((c >> 5) & 7) * factor / 14;
                let b = ((c >> 9) & 7) * factor / 14;
                self.vdp.cram[i] = ((b << 9) | (g << 5) | (r << 1)) as u16;
                i += 1;
            }
            if mode == flow::MODE_SEGA && t < 70 {
                // Shine sweep: gradient indices 2-6 step
                // toward end values every 5f.
                let step = (t / 5).min(14);
                let ends = [0x0EEAu16, 0x0EE4, 0x0EC0, 0x0EA0, 0x0E80];
                let mut k = 0;
                while k < 5 {
                    let e = ends[k] as i32;
                    let r = (((e >> 1) & 7) * step / 14) as u16;
                    let g = (((e >> 5) & 7) * step / 14) as u16;
                    let b = (((e >> 9) & 7) * step / 14) as u16;
                    self.vdp.cram[2 + k] = (b << 9) | (g << 5) | (r << 1);
                    k += 1;
                }
            }
        }
        // Per-frame scroll + sprites. The title camera
        // scrolls +2 px/frame once Sonic has risen
        // (capture RAM $F700: cam_x 0 until title age
        // 59, 2 at age 60, 208 at age 163); bg1 = 3/8
        // cam_x, bg2 = 1/2 cam_x, bg y 14, with the GHZ
        // fixed-point water band below line 138.
        let title_cam_x = if self.flow.timer < 60 {
            0
        } else {
            2 * (self.flow.timer - 59) as i32
        };
        let title_bg1_x = title_cam_x * 3 / 8;
        let title_bg_origin_x = (title_bg1_x.div_euclid(8) - 16) * 8;
        if mode == flow::MODE_TITLE {
            // BG tilemap window origin bg1-128, as in
            // render_level; rewrite when its cell
            // changes (cache key second slot is a title
            // sentinel render_level never produces).
            let key = (title_bg_origin_x.div_euclid(8), i32::MAX);
            if just_loaded || self.tilemap_cam_cell != key {
                self.tilemap_cam_cell = key;
                let mut row: usize = 0;
                while row < 32 {
                    let mut col: usize = 0;
                    while col < 64 {
                        let bx0 = title_bg_origin_x + col as i32 * 8;
                        let bx = if bx0 < 0 { bx0 + 512 } else { bx0 };
                        let by = row as i32 * 8;
                        let word = match self.level.as_ref() {
                            Some(l) => l.tile_word_at(bx, by, true),
                            None => 0,
                        };
                        let addr =
                            gfx::PLANE_B_BASE + (row * gfx::PLANE_CELLS_W + col) * 2;
                        gfx::write_vram_word(&mut self.vdp, addr, word);
                        col += 1;
                    }
                    row += 1;
                }
            }
        }
        let title_step = ((1024 - title_cam_x) << 8).div_euclid(208);
        let mut line: usize = 0;
        while line < 224 {
            let hb = if mode == flow::MODE_TITLE {
                let band = if line <= 97 {
                    title_bg1_x
                } else if line <= 138 {
                    title_cam_x / 2
                } else {
                    (title_cam_x * 128 - (line as i32 - 138) * title_step) >> 8
                };
                title_bg_origin_x - band
            } else {
                0
            };
            gfx::write_hscroll_line(&mut self.vdp, line, 0, hb);
            line += 1;
        }
        self.vdp.vsram[0] = 0;
        self.vdp.vsram[1] = if mode == flow::MODE_TITLE { 14 } else { 0 };
        if mode == flow::MODE_PRESENTS {
            gfx::clear_sprites(&mut self.vdp);
            let mut count = 0usize;
            if self.flow.timer < 103 {
                if let Some(frames) = self.presents_mappings.take() {
                    count = self.write_pieces(count, &frames, 10, romdata::PRESENTS_GFX, 160, 112, false, false);
                    self.presents_mappings = Some(frames);
                }
            }
            if count > 0 {
                let base = gfx::SPRITE_BASE + (count - 1) * 8;
                let size = self.vdp.vram[base + 2];
                gfx::write_vram_word(&mut self.vdp, base + 2, (size as u16) << 8);
            }
        } else if mode == flow::MODE_TITLE {
            self.render_title_sprites();
            self.apply_title_palette_cycle();
            if self.music_mode != MUSIC_TITLE {
                self.play_music_mode(MUSIC_TITLE);
            }
        } else {
            gfx::clear_sprites(&mut self.vdp);
        }
    }

    /// Title sprites in capture order: TM, 30 masking
    /// sprites (tile $200, 4x4, x=-48, y=104/136/168) that
    /// fill the per-line sprite limit so Sonic is hidden
    /// behind the emblem ribbon, then Sonic pieces.
    /// Sonic rise/wag timing is capture-proven (idle-
    /// dense object slot 1): frame 0 at origin y 94
    /// until title age 47, rises 8 px/frame ages 48-56
    /// to y 22, frames 1-7 every 8 frames from age 64
    /// (frame 6 at age 104, frame 7 at 112), then the
    /// finger wag alternates frames 6/7 every 8 frames.
    /// There is no PRESS START text on the Sonic 1
    /// title screen (capture frame 660/900 verified:
    /// emblem, Sonic, TM, (c)SEGA 1991 only). Object
    /// $0F slot 2 toggles an invisible frame 32/32 and
    /// writes no sprites (capture RAM sprite buffer
    /// identical across the toggle) — nothing to render.
    /// Former PRESS START UNVERIFIED item closed.
    fn render_title_sprites(&mut self) {
        gfx::clear_sprites(&mut self.vdp);
        let mut count = 0usize;
        // TM sprite tile $510 pal1 at (232,116) size 2x1.
        gfx::write_sprite(&mut self.vdp, count, 232, 116, 2, 1, 0x2510, 1);
        count += 1;
        let mut i = 0;
        while i < 30 {
            let y = 104 + (i / 10) * 32;
            let link = (count + 1) as u8;
            gfx::write_sprite(&mut self.vdp, count, -48, y, 4, 4, 0x0200, link);
            count += 1;
            i += 1;
        }
        let t = self.flow.timer;
        let (frame, oy) = if t < 48 {
            (0usize, 94i32)
        } else if t < 57 {
            // Rise: origin y 94 -> 22, 8 px/frame,
            // frame 0 throughout.
            (0usize, 94 - 8 * (t - 47) as i32)
        } else if t < 64 {
            (0usize, 22i32)
        } else if t < 104 {
            (1 + ((t - 64) / 8) as usize, 22i32)
        } else {
            (6 + (((t - 104) / 8) % 2) as usize, 22i32)
        };
        if let Some(frames) = self.title_sonic_mappings.take() {
            count = self.write_pieces(count, &frames, frame, romdata::TITLE_SONIC_GFX, 112, oy, false, false);
            self.title_sonic_mappings = Some(frames);
        }
        if count > 0 {
            let base = gfx::SPRITE_BASE + (count - 1) * 8;
            let size = self.vdp.vram[base + 2];
            gfx::write_vram_word(&mut self.vdp, base + 2, (size as u16) << 8);
        }
    }

    fn render_screen(&mut self) {
        if self.dev_fast {
            return;
        }
        if !self.rom.is_empty()
            && (self.flow.mode == flow::MODE_SEGA || self.flow.mode == flow::MODE_PRESENTS || self.flow.mode == flow::MODE_TITLE)
        {
            self.render_screen_real();
            return;
        }
        self.screen_loaded = 0xFF;
        gfx::setup_vdp(&mut self.vdp);
        gfx::load_font(&mut self.vdp);
        gfx::load_synthetic_tiles(&mut self.vdp, 0, 0x400);
        gfx::clear_plane(&mut self.vdp, gfx::PLANE_A_BASE);
        gfx::clear_plane(&mut self.vdp, gfx::PLANE_B_BASE);
        gfx::clear_plane(&mut self.vdp, gfx::WINDOW_BASE);
        gfx::clear_sprites(&mut self.vdp);
        self.set_screen_palette();
        // Scrolling patterned background on plane B.
        let mut row: usize = 0;
        while row < 28 {
            let mut col: usize = 0;
            while col < 40 {
                let tile = 0x20 + (((col + row) % 8) as u16);
                let addr = gfx::PLANE_B_BASE + (row * gfx::PLANE_CELLS_W + col) * 2;
                gfx::write_vram_word(
                    &mut self.vdp,
                    addr,
                    gfx::tile_word(tile, 3, false, false, false),
                );
                col = col + 1;
            }
            row = row + 1;
        }
        let mut line: usize = 0;
        while line < 224 {
            let scroll = -(((self.frame as i32) / 2 + line as i32 / 4) % 512);
            gfx::write_hscroll_line(&mut self.vdp, line, 0, scroll);
            line = line + 1;
        }
        self.vdp.vsram[0] = 0;
        self.vdp.vsram[1] = 0;

        match self.flow.mode {
            flow::MODE_SEGA => {
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 17, 13, "SEGA", 0, true);
                if self.flow.timer == 1 {
                    self.play_sfx(SFX_SEGA);
                }
            }
            flow::MODE_PRESENTS => {
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 13, 11, "SONIC TEAM", 0, true);
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 14, 14, "PRESENTS", 0, true);
            }
            flow::MODE_TITLE => {
                if self.music_mode != MUSIC_TITLE {
                    self.play_music_mode(MUSIC_TITLE);
                }
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 8, 6, "SONIC THE HEDGEHOG", 0, true);
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 11, 9, "PRESS START BUTTON", 0, true);
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 7, 24, "1991 SEGA", 0, true);
                gfx::write_text(
                    &mut self.vdp,
                    gfx::PLANE_A_BASE,
                    7,
                    26,
                    "NATIVE RUST PORT - SYNTHETIC DATA",
                    0,
                    true,
                );
                // Sonic placeholder sprite, bobbing.
                let bob = ((self.frame / 8) % 8) as i32;
                let word = gfx::tile_word(0x200, 1, true, false, false);
                gfx::write_sprite(&mut self.vdp, 0, 148, 120 + bob, 3, 4, word, 0);
            }
            flow::MODE_LEVEL_SELECT => {
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 13, 2, "LEVEL SELECT", 0, true);
                let mut i: u8 = 0;
                while i < 19 {
                    if let Some((z, a)) = zones::level_from_index(i) {
                        let info = zones::zone_info(z);
                        let y = 4 + (i as usize);
                        let cursor = if i == self.flow.level_select_cursor {
                            ">"
                        } else {
                            " "
                        };
                        gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 8, y, cursor, 0, true);
                        gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 10, y, info.name, 0, true);
                        gfx::write_number(
                            &mut self.vdp,
                            gfx::PLANE_A_BASE,
                            26,
                            y,
                            &[a + 1],
                            0,
                            true,
                        );
                    }
                    i = i + 1;
                }
                let cursor = if self.flow.level_select_cursor == 19 { ">" } else { " " };
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 8, 23, cursor, 0, true);
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 10, 23, "SPECIAL STAGE", 0, true);
                let cursor = if self.flow.level_select_cursor == 20 { ">" } else { " " };
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 8, 24, cursor, 0, true);
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 10, 24, "SOUND TEST", 0, true);
                // Hex id $80-$CF (ROM display).
                let hex: [&str; 16] = [
                    "0", "1", "2", "3", "4", "5", "6", "7",
                    "8", "9", "A", "B", "C", "D", "E", "F",
                ];
                let rom_id = self.flow.sound_test_rom_id();
                gfx::write_text(
                    &mut self.vdp,
                    gfx::PLANE_A_BASE,
                    26,
                    24,
                    hex[(rom_id >> 4) as usize],
                    0,
                    true,
                );
                gfx::write_text(
                    &mut self.vdp,
                    gfx::PLANE_A_BASE,
                    27,
                    24,
                    hex[(rom_id & 0x0F) as usize],
                    0,
                    true,
                );
                if self.flow.debug_mode {
                    gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 28, 2, "DEBUG ON", 0, true);
                }
            }
            flow::MODE_CONTINUE => {
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 14, 10, "CONTINUE", 0, true);
                let left = 10 - (self.flow.timer / 60).min(10) as u8;
                gfx::write_number(
                    &mut self.vdp,
                    gfx::PLANE_A_BASE,
                    19,
                    13,
                    &[left / 10, left % 10],
                    0,
                    true,
                );
            }
            flow::MODE_GAME_OVER => {
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 15, 13, "GAME OVER", 0, true);
            }
            flow::MODE_ENDING => {
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 10, 8, "SONIC GOT THROUGH", 0, true);
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 13, 10, "FINAL ZONE", 0, true);
                let n = self.flow.emerald_count();
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 10, 14, "CHAOS EMERALDS", 0, true);
                gfx::write_number(&mut self.vdp, gfx::PLANE_A_BASE, 26, 14, &[n], 0, true);
                if n >= 6 {
                    gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 8, 17, "SONIC GOT THEM ALL", 0, true);
                } else {
                    gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 8, 17, "TRY AGAIN SONIC", 0, true);
                }
            }
            flow::MODE_CREDITS => {
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 16, 4, "CREDITS", 0, true);
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 8, 8, "ORIGINAL GAME SEGA 1991", 0, true);
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 8, 11, "NATIVE RUST PORT", 0, true);
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 8, 14, "GAMEPKG NATIVE SERVICES", 0, true);
                gfx::write_text(&mut self.vdp, gfx::PLANE_A_BASE, 8, 17, "THANK YOU FOR PLAYING", 0, true);
            }
            _ => (),
        }
    }

    pub fn framehash(&self) -> u32 {
        self.fb.framehash(self.frame)
    }

    // Audio hash for determinism checks (FNV-1a over PCM).
    pub fn audio_hash(samples: &[i16]) -> u32 {
        let mut hash: u32 = 0x811c9dc5;
        let mut i: usize = 0;
        while i < samples.len() {
            hash = hash ^ ((samples[i] as u16) & 0xff) as u32;
            hash = hash.wrapping_mul(0x01000193);
            hash = hash ^ (((samples[i] as u16) >> 8) & 0xff) as u32;
            hash = hash.wrapping_mul(0x01000193);
            i = i + 1;
        }
        hash
    }
}

fn ss_block_color(id: u8, mx: i32, my: i32) -> (u8, u8, u8) {
    match id {
        0 => (16, 16, 64),
        special::SS_RING => (255, 215, 0),
        special::SS_GOAL => (255, 64, 64),
        special::SS_BUMPER => (255, 128, 0),
        special::SS_R => (255, 0, 255),
        special::SS_UP => (0, 255, 128),
        special::SS_DOWN => (128, 0, 255),
        special::SS_EXTRA_LIFE => (0, 255, 255),
        special::SS_GHOST => (128, 128, 160),
        _ => {
            if id >= special::SS_EMERALD_FIRST && id <= special::SS_EMERALD_LAST {
                (0, 255, 200)
            } else if id >= special::SS_GLASS_FIRST && id <= special::SS_GLASS_LAST {
                (160, 220, 255)
            } else if (mx.div_euclid(24) + my.div_euclid(24)) % 2 == 0 {
                (64, 96, 192)
            } else {
                (48, 72, 160)
            }
        }
    }
}

// ---- synthetic SMPS data ------------------------------------
//
// Original loops/one-shots in documented SMPS format,
// standing in for ROM song/SFX data. Note byte = MIDI + 117
// (0x81 = C0 ... 0xBA = A4). Durations in sequencer ticks.

pub const SFX_RING: u8 = 0;
pub const SFX_JUMP: u8 = 1;
pub const SFX_SPRING: u8 = 2;
pub const SFX_HURT: u8 = 3;
pub const SFX_EXPLOSION: u8 = 4;
pub const SFX_MONITOR: u8 = 5;
pub const SFX_CHECKPOINT: u8 = 6;
pub const SFX_EXTRA_LIFE: u8 = 7;
pub const SFX_PAUSE: u8 = 8;
pub const SFX_SEGA: u8 = 9;
pub const SFX_BOSS_HIT: u8 = 10;
pub const SFX_SPLASH: u8 = 11;
pub const SFX_BUBBLE: u8 = 12;
pub const SFX_BUTTON: u8 = 13;
pub const SFX_TELEPORT: u8 = 14;
pub const SFX_GIANT_RING: u8 = 15;
pub const SFX_ACT_CLEAR: u8 = 16;
pub const SFX_EMERALD: u8 = 17;
pub const SFX_SIGNPOST: u8 = 18;
pub const SFX_TELEPORT_IN: u8 = 19;

fn note(midi: u8) -> u8 {
    midi.wrapping_add(117)
}

// One FM voice, 25 bytes: feedback/algorithm, then operator
// groups (detune/multiple, rate/attack, decay1, decay2,
// sustain/release, total level) in documented order.
fn fm_voice(algorithm: u8, feedback: u8, multiple: u8, total_level: u8) -> [u8; 25] {
    let mut v = [0u8; 25];
    v[0] = (feedback << 3) | (algorithm & 7);
    let mut op: usize = 0;
    while op < 4 {
        v[1 + op] = multiple; // detune 0, multiple
        v[5 + op] = 0x1F; // rate scaling 0, attack 31
        v[9 + op] = 0x08; // decay1
        v[13 + op] = 0x02; // decay2
        v[17 + op] = 0x2F; // sustain 2, release 15
        v[21 + op] = total_level;
        op = op + 1;
    }
    v
}

fn push_jump(stream: &mut Vec<u8>, stream_start: usize) {
    // F6 jump back to stream start (target = after the
    // flag + offset bytes, minus 1, plus offset).
    let after = stream_start + stream.len() + 3;
    let off = (stream_start as i32 - after as i32 + 1) as i16;
    stream.push(0xF6);
    stream.push((off >> 8) as u8);
    stream.push((off & 0xFF) as u8);
}

// Build a looping song: fm_count FM tracks (6 = first is
// DAC), psg_count PSG tracks. Melody is an original
// pentatonic loop; harmony/bass derive by transpose.
pub fn synthetic_song(fm_count: usize, psg_count: usize, with_dac: bool) -> Vec<u8> {
    let fm_count = fm_count.min(6);
    let psg_count = psg_count.min(3);
    let header_len = 6 + fm_count * 4 + psg_count * 6;
    let melody: [u8; 16] = [72, 76, 79, 76, 81, 79, 76, 74, 72, 76, 79, 84, 81, 79, 76, 74];
    let bass: [u8; 8] = [48, 48, 55, 55, 53, 53, 50, 55];

    let mut streams: Vec<Vec<u8>> = Vec::new();
    let mut starts: Vec<usize> = Vec::new();
    let mut pos = header_len;
    let mut ch: usize = 0;
    while ch < fm_count {
        starts.push(pos);
        let mut s: Vec<u8> = Vec::new();
        if with_dac && fm_count >= 6 && ch == 0 {
            // DAC drum pattern: sample 0x81 hits.
            let mut i = 0;
            while i < 8 {
                s.push(0x81);
                s.push(15);
                s.push(0x80);
                s.push(15);
                i = i + 1;
            }
        } else {
            s.push(0xEF);
            s.push((ch % 2) as u8);
            s.push(0xE0);
            s.push(0xC0); // pan center
            let transpose: i32 = match ch % 4 {
                0 => 0,
                1 => -12,
                2 => 7,
                _ => -5,
            };
            let mut i: usize = 0;
            while i < melody.len() {
                let m = (melody[i] as i32 + transpose).clamp(24, 96) as u8;
                s.push(note(m));
                s.push(15);
                i = i + 1;
            }
        }
        push_jump(&mut s, pos);
        pos = pos + s.len();
        streams.push(s);
        ch = ch + 1;
    }
    let mut p: usize = 0;
    while p < psg_count {
        starts.push(pos);
        let mut s: Vec<u8> = Vec::new();
        let mut i: usize = 0;
        while i < bass.len() {
            let m = (bass[i] as i32 + (p as i32) * 12).clamp(24, 96) as u8;
            s.push(note(m));
            s.push(30);
            i = i + 1;
        }
        push_jump(&mut s, pos);
        pos = pos + s.len();
        streams.push(s);
        p = p + 1;
    }
    let voice_start = pos;

    let mut song: Vec<u8> = Vec::new();
    song.extend_from_slice(&(voice_start as u16).to_be_bytes());
    song.push(fm_count as u8);
    song.push(psg_count as u8);
    song.push(1); // tempo divider
    song.push(2); // main tempo: tick every 2 frames
    let mut i: usize = 0;
    while i < fm_count {
        song.extend_from_slice(&(starts[i] as u16).to_be_bytes());
        song.push(0);
        song.push(0);
        i = i + 1;
    }
    let mut j: usize = 0;
    while j < psg_count {
        song.extend_from_slice(&(starts[fm_count + j] as u16).to_be_bytes());
        song.push(0);
        song.push(4); // volume
        song.push(0);
        song.push(0);
        j = j + 1;
    }
    let mut k: usize = 0;
    while k < streams.len() {
        song.extend_from_slice(&streams[k]);
        k = k + 1;
    }
    song.extend_from_slice(&fm_voice(4, 3, 1, 24));
    song.extend_from_slice(&fm_voice(7, 0, 2, 32));
    song
}

// One-shot SFX: single FM or PSG channel, short envelope of
// notes. Real SMPS SFX format: voice ptr, divider, count,
// channel entries, stream.
pub fn synthetic_sfx(kind: u8) -> Vec<u8> {
    let (chan_id, notes): (u8, &[u8]) = match kind {
        SFX_RING => (0x80, &[note(96), 4, note(101), 12, 0xF2]),
        SFX_JUMP => (0x80, &[note(72), 3, note(79), 3, note(84), 6, 0xF2]),
        SFX_SPRING => (0x80, &[note(60), 3, note(72), 3, note(84), 8, 0xF2]),
        SFX_HURT => (0xA0, &[note(72), 4, note(65), 4, note(60), 10, 0xF2]),
        SFX_EXPLOSION => (0xE0, &[note(48), 20, 0xF2]),
        SFX_MONITOR => (0x80, &[note(84), 4, note(88), 4, note(91), 10, 0xF2]),
        SFX_CHECKPOINT => (0x80, &[note(79), 4, note(84), 12, 0xF2]),
        SFX_EXTRA_LIFE => (
            0x80,
            &[note(72), 6, note(76), 6, note(79), 6, note(84), 18, 0xF2],
        ),
        SFX_PAUSE => (0x80, &[note(84), 6, 0xF2]),
        SFX_SEGA => (0x80, &[note(67), 12, note(72), 12, note(76), 12, note(79), 30, 0xF2]),
        SFX_BOSS_HIT => (0xE0, &[note(55), 8, 0xF2]),
        SFX_SPLASH => (0xE0, &[note(60), 12, 0xF2]),
        SFX_BUBBLE => (0x80, &[note(88), 6, 0xF2]),
        SFX_BUTTON => (0x80, &[note(76), 5, 0xF2]),
        SFX_TELEPORT => (0xA0, &[note(60), 3, note(72), 3, note(84), 3, note(96), 8, 0xF2]),
        SFX_GIANT_RING => (0x80, &[note(84), 4, note(91), 4, note(96), 16, 0xF2]),
        SFX_ACT_CLEAR => (
            0x80,
            &[note(72), 8, note(76), 8, note(79), 8, note(84), 24, 0xF2],
        ),
        SFX_EMERALD => (0x80, &[note(84), 6, note(88), 6, note(91), 6, note(96), 24, 0xF2]),
        _ => (0x80, &[note(72), 6, 0xF2]),
    };
    let header_len = 4 + 6;
    let mut data: Vec<u8> = Vec::new();
    data.extend_from_slice(&(header_len as u16).to_be_bytes()); // voice ptr (unused for PSG)
    data.push(1); // divider
    data.push(1); // channel count
    data.push(0x80);
    data.push(chan_id);
    data.extend_from_slice(&(header_len as u16).to_be_bytes());
    data.push(0); // transpose
    data.push(0); // volume
    data.extend_from_slice(notes);
    data
}

// Phase 0 test pattern (no-ROM screen). Unchanged: the
// no-ROM framehash baseline depends on these exact pixels.
pub fn render_test_pattern(fb: &mut FrameBuffer, frame: u64, rom_loaded: bool) {
    let mut y: usize = 0;
    while y < SCREEN_H {
        let band = ((y / 16) + (frame as usize / 8)) % 4;
        let (r, g, b) = if rom_loaded {
            match band {
                0 => (0, 0, 64),
                1 => (0, 32, 128),
                2 => (0, 64, 192),
                _ => (32, 96, 224),
            }
        } else {
            match band {
                0 => (64, 0, 0),
                1 => (128, 16, 0),
                2 => (192, 32, 0),
                _ => (224, 64, 32),
            }
        };
        fb.fill_rect(0, y, SCREEN_W, 1, r, g, b);
        y = y + 1;
    }
    fb.fill_rect(0, 0, SCREEN_W, 2, 255, 255, 255);
    fb.fill_rect(0, SCREEN_H - 2, SCREEN_W, 2, 255, 255, 255);
    fb.fill_rect(0, 0, 2, SCREEN_H, 255, 255, 255);
    fb.fill_rect(SCREEN_W - 2, 0, 2, SCREEN_H, 255, 255, 255);
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn mz1_dyn_west_bottom_and_east() {
        // ROM $6FBA: entry0 bottom 464/544/832 by
        // camx, camy>=832 -> entry1; west-bottom
        // camx<2704 top/bottom 832/1280, camy>=880
        // -> entry2 (stays, bottom 1280; camy<880
        // -> entry1, camy>=1280 -> entry3); east
        // camx>=2704 stays entry1 bottom 832,
        // camx>=3584 top 0 bottom unchanged;
        // entry3 camx>=3696 bottom 1280,
        // >=5168 -> 528.
        let mut t = [0, 6079, 0, 464];
        assert_eq!(mz1_dyn(0, 1000, 464, &mut t), 0);
        assert_eq!(t[3], 464);
        assert_eq!(mz1_dyn(0, 2000, 544, &mut t), 0);
        assert_eq!(t[3], 544);
        assert_eq!(mz1_dyn(0, 3400, 832, &mut t), 1);
        assert_eq!(t[3], 832);
        assert_eq!(mz1_dyn(1, 2500, 900, &mut t), 2);
        assert_eq!((t[2], t[3]), (832, 1280));
        assert_eq!(mz1_dyn(2, 2500, 900, &mut t), 2);
        assert_eq!(t[3], 1280);
        assert_eq!(mz1_dyn(2, 2500, 1280, &mut t), 3);
        assert_eq!(t[2], 1280);
        assert_eq!(mz1_dyn(2, 2500, 700, &mut t), 1);
        assert_eq!(mz1_dyn(1, 3000, 900, &mut t), 1);
        assert_eq!(t[3], 832);
        t[3] = 1280;
        assert_eq!(mz1_dyn(1, 3600, 900, &mut t), 1);
        assert_eq!((t[2], t[3]), (0, 1280));
        assert_eq!(mz1_dyn(1, 2500, 700, &mut t), 0);
        assert_eq!(mz1_dyn(3, 4000, 900, &mut t), 3);
        assert_eq!((t[2], t[3]), (0, 1280));
        assert_eq!(mz1_dyn(3, 5200, 528, &mut t), 3);
        assert_eq!(t[3], 528);
        // ROM $708A MZ3: bottom 1824, camx>=5472
        // bottom 528, camx>=6128 stage1 right=camx.
        let mut t3 = [0, 6144, 0, 1824];
        assert_eq!(mz3_dyn(0, 5000, &mut t3), 0);
        assert_eq!(t3[3], 1824);
        assert_eq!(mz3_dyn(0, 5500, &mut t3), 0);
        assert_eq!(t3[3], 528);
        assert_eq!(mz3_dyn(0, 6200, &mut t3), 1);
        assert_eq!(mz3_dyn(1, 6200, &mut t3), 1);
        assert_eq!(t3[1], 6200);
    }


    #[test]
    fn water_machine_v116() {
        // LZ1 $3C64: camx/Sonic-y/stage targets.
        assert_eq!(water_machine(0, 1000, 900, 184, 184, 0), (184, 184, 0));
        assert_eq!(water_machine(0, 2000, 400, 184, 184, 0).1, 264);
        assert_eq!(water_machine(0, 4000, 400, 264, 264, 0).1, 232);
        assert_eq!(water_machine(0, 3500, 900, 264, 264, 0).1, 792);
        assert_eq!(water_machine(0, 4500, 900, 792, 792, 0).1, 1480);
        assert_eq!(water_machine(0, 5100, 900, 935, 1480, 0), (936, 936, 0));
        assert_eq!(water_machine(0, 5100, 900, 936, 936, 0), (936, 936, 1));
        assert_eq!(water_machine(0, 5100, 900, 936, 936, 1), (935, 264, 2));
        assert_eq!(water_machine(0, 5100, 400, 936, 936, 1), (936, 936, 1));
        // LZ2 $3CF6 / SBZ3 $3E1C camx targets.
        assert_eq!(water_machine(1, 1000, 900, 808, 808, 0).1, 808);
        assert_eq!(water_machine(1, 2000, 900, 808, 808, 0).1, 968);
        assert_eq!(water_machine(1, 3000, 900, 968, 968, 0).1, 1064);
        assert_eq!(water_machine(3, 3000, 900, 552, 552, 0).1, 552);
        assert_eq!(water_machine(3, 4000, 900, 552, 552, 0).1, 1224);
        // LZ3 $3D18 stage0 instant current.
        assert_eq!(water_machine(2, 2000, 1200, 2304, 2304, 0), (1224, 1224, 1));
        assert_eq!(water_machine(2, 2000, 400, 2304, 2304, 0), (2304, 2304, 0));
    }

    fn synthetic_rom() -> Vec<u8> {
        let mut rom = vec![0u8; 512 * 1024];
        rom[0x100..0x110].copy_from_slice(b"SEGA GENESIS    ");
        rom[0x120..0x132].copy_from_slice(b"SONIC THE HEDGEHOG");
        rom[0x180..0x18e].copy_from_slice(b"GM 00001009-01");
        rom[0x200] = 0x4e;
        rom[0x201] = 0x75;
        rom[0x1000] = 0x12;
        rom[0x1001] = 0x34;
        let mut sum: u32 = 0;
        let mut offset: usize = 0x200;
        while offset + 1 < rom.len() {
            sum = sum.wrapping_add(read_u16_be(&rom, offset) as u32);
            offset = offset + 2;
        }
        let checksum = (sum & 0xffff) as u16;
        rom[0x18e] = (checksum >> 8) as u8;
        rom[0x18f] = (checksum & 0xff) as u8;
        rom
    }

    #[test]
    fn teleporter_paths_match_rom_table() {
        // ROM $168AC waypoint table (code $16668).
        assert_eq!(teleport_destination(0), (1940, 396));
        assert_eq!(teleport_destination(1), (148, 908));
        assert_eq!(teleport_destination(2), (2196, 400));
        assert_eq!(teleport_destination(3), (2196, 1680));
        assert_eq!(teleport_destination(4), (3988, 1424));
        assert_eq!(teleport_destination(5), (4756, 1168));
        assert_eq!(teleport_destination(6), (5268, 1424));
        assert_eq!(teleport_destination(7), (2196, 144));
        assert_eq!(teleport_path(2).len(), 7);
        assert_eq!(teleport_path(6).len(), 7);
        // Leg velocity: dominant axis 16 px/frame.
        assert_eq!(
            teleport_leg((5524, 144), (5524, -24)),
            (0, -0x1000, 168 * 16)
        );
        let (vx, vy, timer) = teleport_leg((5268, -144), (5268, -624));
        assert_eq!((vx, vy, timer), (0, -0x1000, 480 * 16));
    }

    #[test]
    fn header_parses_and_checksum_verifies() {
        let rom = synthetic_rom();
        let header = parse_header(&rom).expect("synthetic ROM parses");
        assert!(header.checksum_ok());
        assert_eq!(header.revision(), Some(1));
    }

    #[test]
    fn corrupted_rom_fails_checksum() {
        let mut rom = synthetic_rom();
        rom[0x2000] = 0xff;
        let header = parse_header(&rom).expect("header still parses");
        assert!(!header.checksum_ok());
        assert!(Sonic::new(rom).is_err());
    }

    #[test]
    fn non_genesis_rom_rejected() {
        let rom = vec![0u8; 512 * 1024];
        assert!(parse_header(&rom).is_err());
        assert!(Sonic::new(rom).is_err());
    }

    #[test]
    fn tick_advances_frame_and_hash() {
        let mut sonic = Sonic::new(synthetic_rom()).expect("valid ROM");
        sonic.tick();
        let h1 = sonic.framehash();
        sonic.tick();
        let h2 = sonic.framehash();
        assert_eq!(sonic.frame, 2);
        assert_ne!(h1, h2);
    }

    #[test]
    fn sega_title_game_flow() {
        let mut sonic = Sonic::new_synthetic();
        let mut i = 0;
        while sonic.flow.mode != flow::MODE_TITLE && i < 600 {
            sonic.tick();
            i = i + 1;
        }
        assert_eq!(sonic.flow.mode, flow::MODE_TITLE);
        sonic.pad.start = true;
        sonic.tick();
        sonic.pad.start = false;
        assert_eq!(sonic.flow.mode, flow::MODE_LEVEL);
        assert!(sonic.level.is_some());
    }

    #[test]
    fn fade_sites_and_stop_all_inits_v170() {
        // 4 ROM $E0 sites only (v170 lane C): StartGame,
        // demo timeout, level entry (not demo), ending
        // Start-skip. Death/act-clear/SS-pick: no fade.
        // Zone song loads 29f after start_level (load
        // gap, v171 lane C); tick through it where a
        // playing song is needed below.
        let mut sonic = Sonic::new_synthetic();
        sonic.start_level(0, 0);
        let mut i = 0;
        while i < 29 {
            sonic.tick();
            i += 1;
        }
        assert!(sonic.smps.music_playing());
        sonic.play_sfx(SFX_RING);
        assert!(sonic.smps.sfx_playing());
        // Level entry fades (kills SFX); fade runs
        // during the 29f gap, song load cancels it.
        sonic.start_level(0, 0);
        assert!(!sonic.smps.sfx_playing());
        assert!(sonic.smps.fading());
        let mut i = 0;
        while i < 29 {
            sonic.tick();
            i += 1;
        }
        assert!(!sonic.smps.fading());
        // Demo level entry: fade skipped, SFX survives.
        sonic.play_sfx(SFX_RING);
        assert!(sonic.smps.sfx_playing());
        sonic.level_entry_demo = true;
        sonic.start_level(0, 0);
        sonic.level_entry_demo = false;
        assert!(sonic.smps.sfx_playing());
        // Act-clear: no fade, jingle replaces song.
        sonic.begin_act_clear();
        assert!(!sonic.smps.fading());
        // SS pick: no fade.
        let mut sonic = Sonic::new_synthetic();
        sonic.start_level(0, 0);
        let mut i = 0;
        while i < 29 {
            sonic.tick();
            i += 1;
        }
        sonic.play_sfx(SFX_RING);
        sonic.flow.mode = flow::MODE_SPECIAL;
        sonic.handle_flow_event(flow::EVENT_START_GAME);
        assert!(sonic.smps.sfx_playing());
        // Ending has no Start-skip (v176 lane E); scene drives credits.
        let mut sonic = Sonic::new_synthetic();
        sonic.start_level(0, 0);
        // Title init stop-all: SFX killed, title music on.
        sonic.play_sfx(SFX_RING);
        assert!(!sonic.smps.sfx_playing());
        sonic.handle_flow_event(flow::EVENT_TO_TITLE);
        assert!(!sonic.smps.fading());
        assert!(sonic.smps.music_playing());
        sonic.play_sfx(SFX_RING);
        assert!(sonic.smps.sfx_playing());
        sonic.handle_flow_event(flow::EVENT_TO_TITLE);
        assert!(!sonic.smps.sfx_playing());
        assert!(sonic.smps.music_playing());
        // Sega init stop-all: everything off.
        sonic.play_sfx(SFX_RING);
        sonic.handle_flow_event(flow::EVENT_GAME_OVER_DONE);
        assert!(!sonic.smps.music_playing());
        assert!(!sonic.smps.sfx_playing());
        assert_eq!(sonic.flow.mode, flow::MODE_SEGA);
        // Ending init stop-all, then ending music.
        sonic.start_level(0, 0);
        let mut i = 0;
        while i < 29 {
            sonic.tick();
            i += 1;
        }
        sonic.play_sfx(SFX_RING);
        sonic.enter_ending();
        assert!(!sonic.smps.sfx_playing());
        assert!(sonic.smps.music_playing());
        assert_eq!(sonic.flow.mode, flow::MODE_ENDING);
    }

    #[test]
    fn ending_animate_orbit_text_v176() {
        // AnimateSprite $A718: period speed+1, $FA
        // advances sub, $FE jumps back (synthetic
        // script at the $5516 layout, not ROM data).
        let mut sonic = Sonic::new_synthetic();
        sonic.rom = vec![0u8; 512 * 1024];
        sonic.rom[0x5516] = 0;
        sonic.rom[0x5517] = 6;
        sonic.rom[0x551C] = 3;
        sonic.rom[0x551D] = 1;
        sonic.rom[0x551E] = 0;
        sonic.rom[0x551F] = 2;
        sonic.rom[0x5520] = 0xFA;
        let mut e = EndingState::new(true);
        e.stage = 6;
        e.sub = 4;
        e.anim = 0;
        e.anim_prev = 1;
        sonic.ending = Some(e);
        sonic.ending_animate();
        assert_eq!(sonic.ending.as_ref().unwrap().frame, 1);
        let mut i = 0;
        while i < 3 {
            sonic.ending_animate();
            i += 1;
        }
        assert_eq!(sonic.ending.as_ref().unwrap().frame, 1);
        sonic.ending_animate();
        assert_eq!(sonic.ending.as_ref().unwrap().frame, 0);
        let mut i = 0;
        while i < 8 {
            sonic.ending_animate();
            i += 1;
        }
        assert_eq!(sonic.ending.as_ref().unwrap().frame, 2);
        assert_eq!(sonic.ending.as_ref().unwrap().sub, 6);
        // $89 slide: -32 -> 192 at 16/f, timer 120
        // (121 decrements) -> credits + music $91.
        sonic.ending_spawn_text();
        let mut frames = 0;
        while sonic.flow.mode != flow::MODE_CREDITS && frames < 300 {
            if sonic.ending_text_update() {
                break;
            }
            frames += 1;
        }
        assert_eq!(frames, 134);
        assert_eq!(sonic.flow.mode, flow::MODE_CREDITS);
        assert_eq!(sonic.current_music_id, 0x91);
    }

    #[test]
    fn level_music_load_gap_29f_v171() {
        // Pin (v171 lane C): start_level tick T queues
        // the fade; steps at T+4/+8/+12/+16/+20, none
        // at +24/+28 (7f driver stall T+21..T+27), old
        // song still current at T+28, zone song loads
        // at T+29 cancelling the fade. SFX refused
        // during the gap.
        let mut sonic = Sonic::new_synthetic();
        sonic.start_level(0, 0);
        let mut i = 0;
        while i < 29 {
            sonic.tick();
            i += 1;
        }
        assert!(sonic.smps.music_playing());
        assert!(!sonic.smps.fading());
        let old_id = sonic.current_music_id;
        sonic.start_level(0, 1);
        assert!(sonic.smps.fading());
        sonic.play_sfx(SFX_RING);
        assert!(!sonic.smps.sfx_playing());
        let mut step_frames: Vec<i32> = Vec::new();
        let mut prev = sonic.smps.fade_level();
        let mut t = 0;
        while t < 28 {
            sonic.tick();
            t += 1;
            let lvl = sonic.smps.fade_level();
            if lvl != prev {
                step_frames.push(t);
                prev = lvl;
            }
        }
        assert_eq!(step_frames, vec![4, 8, 12, 16, 20]);
        assert!(sonic.smps.fading());
        sonic.tick(); // T+29: zone song loads
        assert!(!sonic.smps.fading());
        assert!(sonic.smps.music_playing());
        assert_eq!(sonic.level_music_delay, 0);
        let _ = old_id;
        // Demo entry: same 29f delay (fade queued at
        // title timeout in ROM; measured identical).
        sonic.level_entry_demo = true;
        sonic.start_level(0, 0);
        sonic.level_entry_demo = false;
        assert_eq!(sonic.level_music_delay, 29);
        let mut i = 0;
        while i < 29 {
            sonic.tick();
            i += 1;
        }
        assert_eq!(sonic.level_music_delay, 0);
        assert!(sonic.smps.music_playing());
    }

    #[test]
    fn sound_test_play_path_v170() {
        let mut sonic = Sonic::new_synthetic();
        sonic.flow.mode = flow::MODE_LEVEL_SELECT;
        sonic.flow.level_select_cursor = 20;
        // $81 music plays.
        sonic.flow.sound_test_id = 0x81 - 0x80;
        sonic.handle_flow_event(flow::EVENT_SOUND_TEST_PLAY);
        assert!(sonic.smps.music_playing());
        assert_eq!(sonic.current_music_id, 0x81);
        // $94 refused overseas: nothing changes.
        sonic.smps.stop_all();
        sonic.flow.sound_test_id = 0x94 - 0x80;
        sonic.handle_flow_event(flow::EVENT_SOUND_TEST_PLAY);
        assert!(!sonic.smps.music_playing());
        assert!(!sonic.smps.sfx_playing());
        // $9F refused overseas too (credits unreachable).
        sonic.flow.sound_test_id = 0x9F - 0x80;
        sonic.handle_flow_event(flow::EVENT_SOUND_TEST_PLAY);
        assert_eq!(sonic.flow.mode, flow::MODE_LEVEL_SELECT);
        // $A5 SFX plays.
        sonic.flow.sound_test_id = 0xA5 - 0x80;
        sonic.handle_flow_event(flow::EVENT_SOUND_TEST_PLAY);
        assert!(sonic.smps.sfx_playing());
        // JP credits gate: $9E credits + $91, $9F ending.
        sonic.flow.code.credits_unlocked = true;
        sonic.flow.sound_test_id = 0x9E - 0x80;
        sonic.handle_flow_event(flow::EVENT_SOUND_TEST_PLAY);
        assert_eq!(sonic.flow.mode, flow::MODE_CREDITS);
        assert_eq!(sonic.current_music_id, 0x91);
        sonic.flow.mode = flow::MODE_LEVEL_SELECT;
        sonic.flow.sound_test_id = 0x9F - 0x80;
        sonic.handle_flow_event(flow::EVENT_SOUND_TEST_PLAY);
        assert_eq!(sonic.flow.mode, flow::MODE_ENDING);
        assert!(sonic.smps.music_playing());
    }

    #[test]
    fn bg_fraction_retained_and_checkpoint_snapshot_v170() {
        let mut sonic = Sonic::new_synthetic();
        sonic.start_level(0, 0);
        sonic.bg_scroll.x16 |= 0x1234;
        sonic.bg_scroll.y16 |= 0x5678;
        // Fraction words retained across a load seed.
        sonic.start_level(1, 0);
        assert_eq!(sonic.bg_scroll.x16 & 0xFFFF, 0x1234);
        assert_eq!(sonic.bg_scroll.y16 & 0xFFFF, 0x5678);
        // Checkpoint respawn restores lamppost snapshot
        // high words, not pre-death values.
        sonic.checkpoint = Some((500, 200));
        sonic.checkpoint_bg = Some((1500, 700));
        sonic.bg_scroll.x16 = (9999 << 16) | 0x2222;
        sonic.bg_scroll.y16 = (8888 << 16) | 0x3333;
        sonic.start_level(1, 0); // MZ: y snapshot kept
        assert_eq!(sonic.bg_scroll.x(), 1500);
        assert_eq!(sonic.bg_scroll.y(), 700);
        assert_eq!(sonic.bg_scroll.x16 & 0xFFFF, 0x2222);
        assert_eq!(sonic.bg_scroll.y16 & 0xFFFF, 0x3333);
    }

    #[test]
    fn level_play_moves_player_and_collects() {
        let mut sonic = Sonic::new_synthetic();
        sonic.start_level(0, 0);
        let start_x = sonic.player.x_px();
        sonic.pad.right = true;
        let mut i = 0;
        while i < 240 {
            sonic.tick();
            i = i + 1;
        }
        assert!(sonic.player.x_px() > start_x + 50, "player moved right");
        // Audio produced and non-silent (music playing).
        assert!(sonic.audio_out.len() >= 800 * 2 * 200);
        let peak = sonic.audio_out.iter().map(|v| (*v as i32).abs()).max().unwrap_or(0);
        assert!(peak > 100, "audio peak {}", peak);
    }

    #[test]
    fn determinism_same_inputs_same_hashes() {
        let run = || {
            let mut sonic = Sonic::new_synthetic();
            sonic.start_level(0, 0);
            sonic.pad.right = true;
            let mut i = 0;
            while i < 300 {
                if i == 100 {
                    sonic.pad.b = true;
                }
                if i == 112 {
                    sonic.pad.b = false;
                }
                sonic.tick();
                i = i + 1;
            }
            (sonic.framehash(), Sonic::audio_hash(&sonic.audio_out))
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn player_runs_up_slope_and_across_level() {
        // Regression: floor-sensor surface preference and
        // slope wall gating. Holding right from spawn must
        // carry Sonic up the 45-degree slope, across the
        // plateau, and well into the level.
        let mut sonic = Sonic::new_synthetic();
        sonic.start_level(0, 0);
        // Isolate the slope regression from the synthetic
        // Buzz Bomber: with the ROM-accurate 30-tick
        // missile hang its shot knockback-loops Sonic
        // before the plateau (v147 lane B).
        sonic.player.invincible_timer = 60000;
        sonic.pad.right = true;
        // Jump the solid shield monitor at x=235: the
        // run previously cleared it only via Buzz missile
        // knockback, which the ROM-accurate hang removed.
        let mut max_x = 0;
        let mut i = 0;
        while i < 600 {
            sonic.pad.b = sonic.player.x_px() >= 205
                && sonic.player.x_px() < 225;
            sonic.tick();
            if sonic.player.x_px() > max_x {
                max_x = sonic.player.x_px();
            }
            i = i + 1;
        }
        assert!(max_x > 260, "max_x {}", max_x);
    }

    #[test]
    fn scripted_playthrough_clears_act() {
        // Drive: run right with two jumps; must pass the
        // signpost, tally, and advance to act 2.
        let mut sonic = Sonic::new_synthetic();
        sonic.start_level(0, 0);
        let mut frame: u64 = 0;
        while frame < 1500 {
            // Second jump retimed after the ROM AnglePos
            // quadrant-boundary fix changed the slope-down
            // trajectory (angle $20 is floor quadrant).
            let jump = (frame >= 55 && frame < 75) || (frame >= 120 && frame < 140);
            sonic.pad.right = true;
            sonic.pad.b = jump;
            sonic.tick();
            frame = frame + 1;
            if sonic.flow.act == 1 && sonic.flow.mode == flow::MODE_LEVEL {
                break;
            }
        }
        assert_eq!(sonic.flow.act, 1, "advanced to act 2, mode {}", sonic.flow.mode);
        assert!(sonic.score.score > 0, "tally added score");
    }

    #[test]
    fn special_stage_runs_and_finishes_or_progresses() {
        let mut sonic = Sonic::new_synthetic();
        sonic.start_level(0, 0);
        sonic.start_special_stage();
        let mut i = 0;
        while i < 600 && sonic.flow.mode == flow::MODE_SPECIAL {
            sonic.tick();
            i = i + 1;
        }
        // Either finished back to level or still rotating;
        // both are live states, never a hang/panic.
        assert!(
            sonic.flow.mode == flow::MODE_SPECIAL
                || sonic.flow.mode == flow::MODE_LEVEL
        );
    }

    #[test]
    fn heavy_bench_scene_full_objects() {
        let mut sonic = Sonic::new_synthetic();
        sonic.setup_heavy_bench();
        assert!(sonic.objects.active_count() >= 120);
        let mut i = 0;
        while i < 120 {
            sonic.tick();
            i = i + 1;
        }
        assert_eq!(sonic.flow.mode, flow::MODE_LEVEL);
    }


    #[test]
    fn palette_cycle_v130() {
        // Synthetic ROM image with PalCycle tables.
        let mut sonic = Sonic::new_synthetic();
        sonic.rom = vec![0u8; 0x2000];
        let put = |rom: &mut Vec<u8>, off: usize, w: u16| {
            rom[off] = (w >> 8) as u8;
            rom[off + 1] = w as u8;
        };
        // LZ rows $1BA6, conveyor $1BC6/$1BD8.
        let mut i = 0;
        while i < 16 {
            put(&mut sonic.rom, 0x1BA6 + i * 2, 0x100 + i as u16);
            i += 1;
        }
        i = 0;
        while i < 9 {
            put(&mut sonic.rom, 0x1BC6 + i * 2, 0x200 + i as u16);
            put(&mut sonic.rom, 0x1BD8 + i * 2, 0x300 + i as u16);
            i += 1;
        }
        // SYZ $1C52, SLZ $1C76/$1C96.
        i = 0;
        while i < 18 {
            put(&mut sonic.rom, 0x1C52 + i * 2, 0x400 + i as u16);
            i += 1;
        }
        i = 0;
        while i < 16 {
            put(&mut sonic.rom, 0x1C76 + i * 2, 0x500 + i as u16);
            i += 1;
        }
        i = 0;
        while i < 8 {
            put(&mut sonic.rom, 0x1C96 + i * 2, 0x600 + i as u16);
            i += 1;
        }
        sonic.real_level = true;
        // LZ: act_frames2 -> af3 step1 row1; counter
        // gates frame&7 in {0,3,6}, forward wrap.
        sonic.flow.zone = zones::ZONE_LZ;
        sonic.flow.act = 0;
        sonic.act_frames = 2;
        sonic.frame = 1;
        sonic.update_palette_cycle_state();
        assert_eq!(sonic.pal_lz_counter, 0);
        sonic.frame = 3;
        sonic.update_palette_cycle_state();
        assert_eq!(sonic.pal_lz_counter, 1);
        sonic.apply_palette_cycle();
        assert_eq!(sonic.vdp.cram[43], 0x104);
        assert_eq!(sonic.vdp.cram_under[46], 0x107);
        assert_eq!(sonic.vdp.cram[59], 0x203);
        assert_eq!(sonic.vdp.cram_under[61], 0x305);
        // MZ: no cycle (ROM rts).
        sonic.flow.zone = zones::ZONE_MZ;
        sonic.vdp.cram[59] = 0x777;
        sonic.apply_palette_cycle();
        assert_eq!(sonic.vdp.cram[59], 0x777);
        // SYZ: af8 step1, idx43,45,46 (44 untouched).
        sonic.flow.zone = zones::ZONE_SYZ;
        sonic.act_frames = 7;
        sonic.vdp.cram[44] = 0x777;
        sonic.apply_palette_cycle();
        assert_eq!(sonic.vdp.cram[43], 0x403);
        assert_eq!(sonic.vdp.cram[44], 0x777);
        assert_eq!(sonic.vdp.cram[45], 0x404);
        assert_eq!(sonic.vdp.cram[46], 0x405);
        // SLZ: af6 step1.
        sonic.flow.zone = zones::ZONE_SLZ;
        sonic.act_frames = 5;
        sonic.apply_palette_cycle();
        assert_eq!(sonic.vdp.cram[55], 0x504);
        assert_eq!(sonic.vdp.cram[58], 0x507);
        assert_eq!(sonic.vdp.cram[59], 0x602);
        assert_eq!(sonic.vdp.cram[61], 0x603);
    }

    #[test]
    fn animated_art_v131() {
        // ROM $1C024 AnimateLevelGfx (v131 decode).
        let mut sonic = Sonic::new_synthetic();
        sonic.rom = vec![0u8; 0x69000];
        sonic.rom[0x67556] = 0xA0;
        sonic.rom[0x67656] = 0xA1;
        sonic.rom[0x67756] = 0xA2;
        sonic.rom[0x67856] = 0xA3;
        sonic.rom[0x6785A] = 0xA4;
        sonic.rom[0x67E56] = 0xB0;
        sonic.rom[0x68156] = 0xC0;
        sonic.rom[0x68216] = 0xC1;
        sonic.rom[0x670D6] = 0xD0;
        sonic.rom[0x67256] = 0xD1;
        sonic.rom[0x673D6] = 0xD2;
        // MZ: 3 sets, third set is MZ (not SBZ), lava
        // chunk1 shift4 at act_frames0.
        sonic.act_frames = 0;
        sonic.init_animated_art(zones::ZONE_MZ);
        assert_eq!(sonic.anim_sets.len(), 3);
        assert_eq!(sonic.vdp.vram[0x5C40], 0xA0);
        assert_eq!(sonic.vdp.vram[0x5A40], 0xA3);
        assert_eq!(sonic.vdp.vram[0x5A40 + 128], 0xA4);
        assert_eq!(sonic.vdp.vram[0x5E40], 0xB0);
        // MZ set1 counter%3: counter3 -> frame0, not 3.
        sonic.anim_sets[0].6 = 3;
        sonic.copy_anim_frame(0);
        assert_eq!(sonic.vdp.vram[0x5C40], 0xA0);
        sonic.anim_sets[0].6 = 2;
        sonic.copy_anim_frame(0);
        assert_eq!(sonic.vdp.vram[0x5C40], 0xA2);
        // SBZ smoke x2: counter0 frame duplicated.
        sonic.init_animated_art(zones::ZONE_SBZ);
        assert_eq!(sonic.anim_sets.len(), 2);
        assert_eq!(sonic.vdp.vram[0x8900], 0xC0);
        assert_eq!(sonic.vdp.vram[0x8900 + 192], 0xC0);
        assert_eq!(sonic.vdp.vram[0x8A80], 0xC0);
        sonic.anim_sets[0].6 = 1;
        sonic.copy_anim_frame(0);
        assert_eq!(sonic.vdp.vram[0x8900 + 192], 0xC1);
        // Hold on counter wrap to 0: hold $B4, timer 7;
        // priority return leaves set1 timer untouched.
        sonic.anim_sets[0].6 = 7;
        sonic.anim_sets[0].7 = 0;
        sonic.anim_sets[0].9 = 0;
        sonic.anim_sets[1].7 = 99;
        sonic.update_animated_art();
        assert_eq!(sonic.anim_sets[0].7, 7);
        assert_eq!(sonic.anim_sets[0].9, 0xB4);
        assert_eq!(sonic.anim_sets[1].7, 99);
        // FZ: reload7, table counter4 -> frame2.
        sonic.init_animated_art(zones::ZONE_FZ);
        assert_eq!(sonic.anim_sets.len(), 4);
        assert_eq!(sonic.anim_sets[0].5, 7);
        assert_eq!(sonic.vdp.vram[0x6D80], 0xD0);
        sonic.anim_sets[1].6 = 4;
        sonic.copy_anim_frame(1);
        assert_eq!(sonic.vdp.vram[0x6D80], 0xD2);
        sonic.anim_sets[1].6 = 1;
        sonic.copy_anim_frame(1);
        assert_eq!(sonic.vdp.vram[0x6D80], 0xD0);
        // LZ/SYZ/SLZ: rts, no sets.
        sonic.init_animated_art(zones::ZONE_LZ);
        assert_eq!(sonic.anim_sets.len(), 0);
    }

    #[test]
    fn fz_ram_anim_v135() {
        // ROM $51BC: Kosinski $6175E -> RAM $9400
        // ($1000 bytes); $1C2A2 waterfall dual copy
        // $6B80+$7200 reload7, $1C33C RAM $9800
        // table 00 01 02 01 -> $7000 reload$E,
        // $1C37A RAM $9E00 -> $6800 reload$B.
        let mut sonic = Sonic::new_synthetic();
        sonic.rom = vec![0u8; 0x69000];
        // Kosinski stream at $6175E: literals ABCD +
        // inline match (decompress.rs test vector).
        let stream: [u8; 10] = [
            0xCF, 0x02, b'A', b'B', b'C', b'D', 0xFC, 0, 0, 0,
        ];
        sonic.rom[0x6175E..0x6175E + 10].copy_from_slice(&stream);
        sonic.rom[0x66CD6] = 0xE0;
        sonic.rom[0x66ED6] = 0xE1;
        sonic.init_animated_art(zones::ZONE_FZ);
        assert_eq!(&sonic.fz_ram_art, b"ABCDABCDA");
        assert_eq!(sonic.anim_sets.len(), 4);
        assert_eq!(sonic.anim_sets[2].1, 0x7000);
        assert_eq!(sonic.anim_sets[2].5, 14);
        assert_eq!(sonic.anim_sets[3].1, 0x6800);
        assert_eq!(sonic.anim_sets[3].5, 11);
        // Full synthetic buffer: frame markers.
        sonic.fz_ram_art = vec![0u8; 0x1000];
        sonic.fz_ram_art[0] = 0xF0;
        sonic.fz_ram_art[0x200] = 0xF1;
        sonic.fz_ram_art[0x400] = 0xF2;
        sonic.fz_ram_art[0x600] = 0xF3;
        sonic.fz_ram_art[0x800] = 0xF4;
        sonic.fz_ram_art[0xA00] = 0xF5;
        sonic.fz_ram_art[0xC00] = 0xF6;
        sonic.fz_ram_art[0xE00] = 0xF7;
        // Waterfall counter1 -> frame0 both copies;
        // counter2 -> frame1.
        sonic.anim_sets[0].6 = 1;
        sonic.copy_anim_frame(0);
        assert_eq!(sonic.vdp.vram[0x6B80], 0xE0);
        assert_eq!(sonic.vdp.vram[0x7200], 0xF0);
        sonic.anim_sets[0].6 = 2;
        sonic.copy_anim_frame(0);
        assert_eq!(sonic.vdp.vram[0x6B80], 0xE1);
        assert_eq!(sonic.vdp.vram[0x7200], 0xF1);
        // Table sets: counter1->frame0, 2->1, 3->2,
        // 4->1 (pre-increment counter&3 table).
        for (counter, want7000, want6800) in
            [(1u8, 0xF2u8, 0xF5u8), (2, 0xF3, 0xF6), (3, 0xF4, 0xF7), (4, 0xF3, 0xF6)]
        {
            sonic.anim_sets[2].6 = counter;
            sonic.anim_sets[3].6 = counter;
            sonic.copy_anim_frame(2);
            sonic.copy_anim_frame(3);
            assert_eq!(sonic.vdp.vram[0x7000], want7000);
            assert_eq!(sonic.vdp.vram[0x6800], want6800);
        }
        // Priority: waterfall expiry returns, later
        // timers untouched ($1C2F0 bra copy).
        for i in 0..4 {
            sonic.anim_sets[i].7 = 0;
        }
        sonic.update_animated_art();
        assert_eq!(sonic.anim_sets[0].7, 7);
        assert_eq!(sonic.anim_sets[1].7, 0);
        assert_eq!(sonic.anim_sets[2].7, 0);
        assert_eq!(sonic.anim_sets[3].7, 0);
    }

    #[test]
    fn anim_priority_v134() {
        // ROM $1C054 GHZ: set0 expiry returns, set1/2
        // timers untouched. $1C112 MZ: set0 falls
        // through, set1 expiry returns, set2 untouched.
        // $1C1EC SBZ: hold decrements, timer untouched.
        let mut sonic = Sonic::new_synthetic();
        sonic.rom = vec![0u8; 0x69000];
        sonic.init_animated_art(zones::ZONE_GHZ);
        for i in 0..3 {
            sonic.anim_sets[i].7 = 0;
        }
        let (c1, c2) = (sonic.anim_sets[1].6, sonic.anim_sets[2].6);
        sonic.update_animated_art();
        assert_eq!(sonic.anim_sets[0].7, 5);
        assert_eq!(sonic.anim_sets[1].7, 0);
        assert_eq!(sonic.anim_sets[2].7, 0);
        assert_eq!(sonic.anim_sets[1].6, c1);
        assert_eq!(sonic.anim_sets[2].6, c2);
        sonic.init_animated_art(zones::ZONE_MZ);
        for i in 0..3 {
            sonic.anim_sets[i].7 = 0;
        }
        sonic.update_animated_art();
        assert_eq!(sonic.anim_sets[0].6, 1);
        assert_eq!(sonic.anim_sets[1].6, 1);
        assert_eq!(sonic.anim_sets[2].7, 0);
        sonic.init_animated_art(zones::ZONE_SBZ);
        sonic.anim_sets[0].9 = 3;
        sonic.anim_sets[0].7 = 0;
        sonic.anim_sets[1].9 = 0;
        sonic.anim_sets[1].7 = 5;
        sonic.update_animated_art();
        assert_eq!(sonic.anim_sets[0].9, 2);
        assert_eq!(sonic.anim_sets[0].7, 0);
        assert_eq!(sonic.anim_sets[1].7, 4);
    }

    #[test]
    fn giant_ring_stream_f7be_v133() {
        // ROM $9E1C/$1C510: rings>=50 giant ring sets
        // $F7BE=$C40; 7 chunks $1C0 ROM $6A324.. ->
        // VRAM $8000..$8C40, top chunk first.
        let mut sonic = Sonic::new_synthetic();
        sonic.rom = vec![0u8; 0x6B000];
        sonic.rom[0x6A324] = 0xA0;
        sonic.rom[0x6A324 + 0x1C0] = 0xA1;
        sonic.rom[0x6AF63] = 0xA2;
        sonic.objects.spawn(objects::ID_GIANT_RING, 500, 200, 0);
        sonic.player.rings = 49;
        sonic.update_animated_art();
        assert_eq!(sonic.giant_stream, 0);
        assert_eq!(sonic.vdp.vram[0x8000], 0);
        sonic.player.rings = 50;
        sonic.update_animated_art();
        assert_eq!(sonic.giant_stream, 0xA80);
        assert_eq!(sonic.vdp.vram[0x8A80], sonic.rom[0x6ADA4]);
        assert_eq!(sonic.vdp.vram[0x8C3F], 0xA2);
        assert_eq!(sonic.vdp.vram[0x8000], 0);
        let mut n = 0;
        while sonic.giant_stream != 0 && n < 10 {
            sonic.update_animated_art();
            n += 1;
        }
        assert_eq!(n, 6);
        assert_eq!(sonic.vdp.vram[0x8000], 0xA0);
        assert_eq!(sonic.vdp.vram[0x81C0], 0xA1);
    }

    #[test]
    fn synthetic_song_and_sfx_parse() {
        let mut smps = Smps::new();
        let song = synthetic_song(6, 3, true);
        assert!(smps.play_music(&song).is_ok());
        assert!(smps.music_playing());
        let mut kind: u8 = 0;
        while kind <= SFX_EMERALD {
            let data = synthetic_sfx(kind);
            assert!(smps.play_sfx(&data, 0x70).is_ok(), "sfx {}", kind);
            kind = kind + 1;
        }
    }
}

// --- dev-tools Clone impls (Task B planner) ---
// Manual impls (no derive in the guest), cfg-gated:
// the shipped guest build never enables dev-tools,
// so these do not exist in the package. They let the
// dev harness clone engine state for lookahead search.
// In dev_fast mode output-only state (framebuffer, VDP,
// work RAM, DMA queue, sprite-mapping caches, SS BG,
// audio buffers, SMPS/YM/PSG synth state, anim-script
// caches) clones as fresh/empty: dev_fast tick
// never renders or synthesises, and no gameplay rule
// reads that state, so search evolution is identical
// (records are still replay-verified in full mode).
#[cfg(feature = "dev-tools")]
impl Clone for RomHeader {
    fn clone(&self) -> RomHeader {
        RomHeader {
            console: self.console.clone(),
            domestic_title: self.domestic_title.clone(),
            serial: self.serial.clone(),
            checksum_stored: self.checksum_stored.clone(),
            checksum_computed: self.checksum_computed.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for Placement {
    fn clone(&self) -> Placement {
        Placement {
            id: self.id.clone(),
            x: self.x.clone(),
            y: self.y.clone(),
            subtype: self.subtype.clone(),
            remember: self.remember.clone(),
            flip_x: self.flip_x.clone(),
            flip_y: self.flip_y.clone(),
            slot: self.slot.clone(),
            done: self.done.clone(),
            suppress: self.suppress.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for Sonic {
    fn clone(&self) -> Sonic {
        Sonic {
            rom: self.rom.clone(),
            header: self.header.clone(),
            pad: self.pad.clone(),
            fb: if self.dev_fast { FrameBuffer { rgba: Vec::new() } } else { self.fb.clone() },
            frame: self.frame.clone(),
            vdp: if self.dev_fast { Vdp::new() } else { self.vdp.clone() },
            dma_queue: if self.dev_fast { DmaQueue::new() } else { self.dma_queue.clone() },
            ram: if self.dev_fast { Vec::new() } else { self.ram.clone() },
            flow: self.flow.clone(),
            player: self.player.clone(),
            objects: self.objects.clone(),
            placements: self.placements.clone(),
            respawn: self.respawn.clone(),
            level: if self.dev_strip_level { None } else { self.level.clone() },
            camera: self.camera.clone(),
            bg_scroll: self.bg_scroll.clone(),
            score: self.score.clone(),
            tally: self.tally.clone(),
            special: self.special.clone(),
            ss_bg: if self.dev_fast { None } else { self.ss_bg.clone() },
            boss: self.boss.clone(),
            ym: if self.dev_fast { Ym2612::new_empty() } else { self.ym.clone() },
            psg: if self.dev_fast { Psg::new() } else { self.psg.clone() },
            smps: if self.dev_fast { Smps::new() } else { self.smps.clone() },
            audio_out: if self.dev_fast { Vec::new() } else { self.audio_out.clone() },
            config: self.config.clone(),
            demo: self.demo.clone(),
            demo_timer: self.demo_timer.clone(),
            ss_demo_delay: self.ss_demo_delay.clone(),
            water_target: self.water_target.clone(),
            water_current: self.water_current.clone(),
            water_stage: self.water_stage.clone(),
            chant_pos: self.chant_pos.clone(),
            fade_base: self.fade_base.clone(),
            act_frames: self.act_frames.clone(),
            checkpoint: self.checkpoint.clone(),
            checkpoint_dyn: self.checkpoint_dyn.clone(),
            checkpoint_bg: self.checkpoint_bg.clone(),
            level_entry_demo: self.level_entry_demo.clone(),
            teleport: self.teleport.clone(),
            palette_cycle: self.palette_cycle.clone(),
            pal_lz_counter: self.pal_lz_counter.clone(),
            pal_sbz_counter: self.pal_sbz_counter.clone(),
            pal_sbz_timer: self.pal_sbz_timer.clone(),
            pal_sbz_timers: self.pal_sbz_timers.clone(),
            pal_sbz_steps: self.pal_sbz_steps.clone(),
            level_events: self.level_events.clone(),
            boundary_targets: self.boundary_targets.clone(),
            dyn_event_stage: self.dyn_event_stage.clone(),
            death_timer: self.death_timer.clone(),
            act_clear_timer: self.act_clear_timer.clone(),
            music_mode: self.music_mode.clone(),
            level_music_delay: self.level_music_delay.clone(),
            debug_placement: self.debug_placement.clone(),
            debug_object_id: self.debug_object_id.clone(),
            rng: self.rng.clone(),
            prev_bits: self.prev_bits.clone(),
            tilemap_cam_cell: self.tilemap_cam_cell.clone(),
            hud_cache: self.hud_cache.clone(),
            events: self.events.clone(),
            audio_buf: if self.dev_fast { Vec::new() } else { self.audio_buf.clone() },
            return_zone: self.return_zone.clone(),
            return_act: self.return_act.clone(),
            ss_stage: self.ss_stage.clone(),
            exit_pending: self.exit_pending.clone(),
            osc_val: self.osc_val.clone(),
            osc_sq_val: self.osc_sq_val.clone(),
            osc_sq_speed: self.osc_sq_speed.clone(),
            osc_sq_dir: self.osc_sq_dir.clone(),
            osc_circ_val: self.osc_circ_val.clone(),
            osc_circ_speed: self.osc_circ_speed.clone(),
            osc_circ_dir: self.osc_circ_dir.clone(),
            osc_speed: self.osc_speed.clone(),
            osc_timer: self.osc_timer.clone(),
            osc_age: self.osc_age.clone(),
            pre_player_y: self.pre_player_y.clone(),
            exit_signpost_x: self.exit_signpost_x.clone(),
            real_level: self.real_level.clone(),
            level_music_id: self.level_music_id.clone(),
            current_music_id: self.current_music_id.clone(),
            music_restore_timer: self.music_restore_timer.clone(),
            screen_loaded: self.screen_loaded.clone(),
            sonic_mappings: if self.dev_fast { None } else { self.sonic_mappings.clone() },
            sonic_anim: self.sonic_anim.clone(),
            hud_mappings: if self.dev_fast { None } else { self.hud_mappings.clone() },
            presents_mappings: if self.dev_fast { None } else { self.presents_mappings.clone() },
            title_sonic_mappings: if self.dev_fast { None } else { self.title_sonic_mappings.clone() },
            card_mappings: if self.dev_fast { None } else { self.card_mappings.clone() },
            obj_mappings: if self.dev_fast { vec![None; self.obj_mappings.len()] } else { self.obj_mappings.clone() },
            obj_anim: if self.dev_fast { vec![None; self.obj_anim.len()] } else { self.obj_anim.clone() },
            animal_mappings: if self.dev_fast { Vec::new() } else { self.animal_mappings.clone() },
            sonic_dplc_frame: self.sonic_dplc_frame.clone(),
            animal_art_loaded: self.animal_art_loaded.clone(),
            title_card_timer: self.title_card_timer.clone(),
            anim_sets: self.anim_sets.clone(),
            giant_stream: self.giant_stream.clone(),
            fz_ram_art: if self.dev_fast { Vec::new() } else { self.fz_ram_art.clone() },
            dev_fast: self.dev_fast.clone(),
            dev_strip_level: self.dev_strip_level.clone(),
            ending: self.ending.clone(),
        }
    }
}
