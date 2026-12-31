// Zone / act structure, boss state machines, and dynamic
// level events for Sonic the Hedgehog (Genesis, 1991).
//
// Original Rust reimplementation of documented behavior.
// Zone order and act counts are the game's public structure:
// six zones of three acts, then Final Zone (one act). Scrap
// Brain Act 3 famously reuses the Labyrinth tileset/engine
// with a Scrap Brain palette. Bosses take 8 hits ($21=8 in
// every Eggman init) except Final Zone, whose init sets
// $21=$10 = 16 hits (ROM $1985C, v169 lane A).
//
// The per-zone gimmick lists below name the documented
// objects/events each zone uses; their behaviors live in
// objects.rs, their placement comes from ROM object-layout
// data at runtime (never bundled).

pub const ZONE_GHZ: u8 = 0; // Green Hill
pub const ZONE_MZ: u8 = 1; // Marble
pub const ZONE_SYZ: u8 = 2; // Spring Yard
pub const ZONE_LZ: u8 = 3; // Labyrinth
pub const ZONE_SLZ: u8 = 4; // Star Light
pub const ZONE_SBZ: u8 = 5; // Scrap Brain
pub const ZONE_FZ: u8 = 6; // Final Zone
pub const ZONE_COUNT: u8 = 7;

pub struct ZoneInfo {
    pub name: &'static str,
    pub acts: u8,
    // SMPS music id index (order in the driver's song table).
    pub music_index: u8,
    // level::deformation_table style id.
    pub deformation_style: u8,
    pub has_water: bool,
    pub boss_name: &'static str,
}

pub fn zone_info(zone: u8) -> ZoneInfo {
    match zone {
        ZONE_GHZ => ZoneInfo {
            name: "GREEN HILL",
            acts: 3,
            music_index: 0,
            deformation_style: 1,
            has_water: false,
            boss_name: "wrecking ball",
        },
        ZONE_MZ => ZoneInfo {
            name: "MARBLE",
            acts: 3,
            music_index: 1,
            deformation_style: 2,
            has_water: false,
            boss_name: "lava burner",
        },
        ZONE_SYZ => ZoneInfo {
            name: "SPRING YARD",
            acts: 3,
            music_index: 2,
            deformation_style: 3,
            has_water: false,
            boss_name: "spike ball",
        },
        ZONE_LZ => ZoneInfo {
            name: "LABYRINTH",
            acts: 3,
            music_index: 3,
            deformation_style: 4,
            has_water: true,
            boss_name: "rising water chase",
        },
        ZONE_SLZ => ZoneInfo {
            name: "STAR LIGHT",
            acts: 3,
            music_index: 4,
            deformation_style: 5,
            has_water: false,
            boss_name: "seesaw spike dropper",
        },
        ZONE_SBZ => ZoneInfo {
            name: "SCRAP BRAIN",
            acts: 3,
            music_index: 5,
            deformation_style: 6,
            has_water: false,
            boss_name: "trap door (no Eggman fight in act 2)",
        },
        _ => ZoneInfo {
            name: "FINAL",
            acts: 1,
            music_index: 6,
            deformation_style: 6,
            has_water: false,
            boss_name: "piston machine",
        },
    }
}

// Act 3 of Scrap Brain runs on the Labyrinth engine/tileset.
pub fn engine_zone(zone: u8, act: u8) -> u8 {
    if zone == ZONE_SBZ && act == 2 {
        ZONE_LZ
    } else {
        zone
    }
}

// Progression: (zone, act) -> next (zone, act), None after
// Final Zone (ending). Act is 0-based.
pub fn next_level(zone: u8, act: u8) -> Option<(u8, u8)> {
    let info = zone_info(zone);
    if act + 1 < info.acts {
        return Some((zone, act + 1));
    }
    if zone + 1 < ZONE_COUNT {
        return Some((zone + 1, 0));
    }
    None
}

// Linear level index 0..18 (GHZ1=0 ... FZ=18) used by level
// select and demo rotation. 19 levels total.
pub fn level_index(zone: u8, act: u8) -> u8 {
    let mut idx: u8 = 0;
    let mut z: u8 = 0;
    while z < zone && z < ZONE_COUNT {
        idx = idx + zone_info(z).acts;
        z = z + 1;
    }
    idx + act
}

pub fn level_from_index(mut idx: u8) -> Option<(u8, u8)> {
    let mut z: u8 = 0;
    while z < ZONE_COUNT {
        let acts = zone_info(z).acts;
        if idx < acts {
            return Some((z, idx));
        }
        idx = idx - acts;
        z = z + 1;
    }
    None
}

// Documented gimmicks per zone (behavior in objects.rs,
// placement from ROM). Returned as a static list for PLAN /
// coverage tracking; not used by gameplay code paths.
pub fn zone_gimmicks(zone: u8) -> &'static [&'static str] {
    match zone {
        ZONE_GHZ => &[
            "loops", "collapsing ledges", "swinging platforms", "bridges",
            "waterfalls", "spike logs (rotating)", "moto bug", "crabmeat",
            "buzz bomber", "chopper", "newtron", "wrecking ball boss",
        ],
        ZONE_MZ => &[
            "lava pools", "lava balls", "lava geysers", "pushable blocks",
            "spike crushers", "caterkiller", "batbrain", "lava burner boss",
        ],
        ZONE_SYZ => &[
            "bumpers", "spike balls on chains", "moving blocks",
            "roller", "crabmeat", "spike ball boss",
        ],
        ZONE_LZ => &[
            "water level", "air bubbles / vents", "water currents",
            "conveyor belts", "spear traps", "jaws", "burrobot",
            "orbinaut", "rising water boss chase",
        ],
        ZONE_SLZ => &[
            "seesaws", "fan wind", "spike balls", "bomb", "orbinaut",
            "seesaw boss",
        ],
        ZONE_SBZ => &[
            "saws", "flamethrowers", "electric orbs", "teleporters",
            "conveyor belts", "ball hog", "slicer", "asteron", "basaran",
            "caterkiller",
        ],
        _ => &["pistons", "electric orbs", "final boss machine"],
    }
}

// ---- Boss state machine -------------------------------------
//
// Per-zone Eggman machines decoded from ROM (v170 lane B):
// GHZ $3D wait/move patrol + $48 pendulum, MZ $73 (v79/v142),
// SYZ $75 column attack + spike child + $76 floor blocks,
// LZ $77 waypoint flee (SBZ3 maps to it), SLZ $7A patrol /
// seesaw alignment / $7B spike drops, FZ $82 intro (16 hits)
// + $83 piston floor + $85 machine (8 crush hits, $84 orb
// pillars, $86 electric orbs). Positions are fixed point
// (256 = 1 px), velocities in 1/256 px/frame. The caller
// renders from these fields and applies touch rules (ROM
// ReactToItem $1ADE6, v169 lane A): a counted hit needs
// invincibility or the curl animation ($1C=2) and bounces
// vx,vy = (-v)>>1 on both axes; attachment hazards hurt
// regardless of rolling. DynScr spawn x for GHZ/SYZ/LZ is
// not in ObjPos and remains unproven (flagged per zone);
// every pattern bound/timing below is ROM-decoded.

pub const BOSS_ENTER: u8 = 0;
pub const BOSS_FIGHT: u8 = 1;
pub const BOSS_DEFEATED: u8 = 2; // explosions, then retreat
pub const BOSS_RETREAT: u8 = 3;
pub const BOSS_DONE: u8 = 4;

/// MZ boss flame $74 (ROM $186A4, v169 lane B s3.2).
/// States are the ROM sub-state $25 values plus the
/// subtype-0 stationary/expire routines:
/// 0 hover/fall, 2 split, 4 spread, 6 fall/respawn,
/// 8 stationary (routine 4, $29 counts down from 103),
/// 10 expire anim (collision cleared, y-=4, frame 2).
pub const FLAME_HOVER: u8 = 0;
pub const FLAME_SPLIT: u8 = 2;
pub const FLAME_SPREAD: u8 = 4;
pub const FLAME_FALL: u8 = 6;
pub const FLAME_STATIONARY: u8 = 8;
pub const FLAME_EXPIRE: u8 = 10;

pub struct Flame {
    pub x: i32,
    pub y: i32,
    pub xvel: i32,
    pub yvel: i32,
    pub state: u8,
    /// $29: hover 30, spreader respawn count 3,
    /// stationary life 103.
    pub timer: i16,
    /// $30: previous x px (16px-boundary spawn test).
    pub prev_x: i32,
    /// $32/$38: last stationary-spawn point; the
    /// spreader respawns here after falling off.
    pub spawn_x: i32,
    pub spawn_y: i32,
    pub age: u16,
}

impl Flame {
    pub fn new(x: i32, y: i32) -> Flame {
        Flame {
            x,
            y,
            xvel: 0,
            yvel: 0,
            state: FLAME_HOVER,
            timer: 30,
            prev_x: x >> 8,
            spawn_x: x >> 8,
            spawn_y: y >> 8,
            age: 0,
        }
    }

    /// Collision $8B (React half 8x8) is set when the
    /// hover timer underflows and cleared only for the
    /// expire anim; hover has no collision.
    pub fn hazardous(&self) -> bool {
        match self.state {
            FLAME_HOVER => self.timer < 0,
            FLAME_EXPIRE => false,
            _ => true,
        }
    }
}

/// SYZ $76 floor spike block (ROM $19692): 10 blocks at
/// x=11280+32k, y=1410. State 0 idle (solid, top 1393,
/// d1=27), 1 exploded (fragments, non-solid), 2 carried
/// back under the boss (non-solid, never restored: a
/// second attack on the column is the no-block attack).
/// No collision byte ever: solid + fragment visual only.
pub struct SyzBlock {
    pub state: u8,
    pub x: i32,
    pub y: i32,
}

impl Copy for SyzBlock {}
impl Clone for SyzBlock {
    fn clone(&self) -> SyzBlock {
        *self
    }
}

/// Arena seesaw snapshot fed by the caller each frame
/// (SLZ3 $5E subtype $FF at 8252/8352/8452, y724):
/// tilt $1A, target $3A, standing status bit3, Sonic
/// yvel copy $38.
pub struct SeesawInfo {
    pub present: bool,
    pub x: i32,
    pub y: i32,
    pub tilt: i16,
    pub target: i16,
    pub standing: bool,
    pub sonic_vy: i32,
}

impl Copy for SeesawInfo {}
impl Clone for SeesawInfo {
    fn clone(&self) -> SeesawInfo {
        *self
    }
}

impl SeesawInfo {
    pub fn absent() -> SeesawInfo {
        SeesawInfo {
            present: false,
            x: 0,
            y: 0,
            tilt: 0,
            target: 0,
            standing: false,
            sonic_vy: 0,
        }
    }
}

/// SLZ $7B seesaw spike (ROM $18CCE). States: 0 fall to
/// seesaw surface, 1 rest (240f, then fragment explode),
/// 2 flight (launched by plank tilt; boss-hit test,
/// landing explodes), 3 explode (cosmetic, no hazard;
/// fragment collision $98 box undecoded, recorded).
pub struct SlzSpike {
    pub x: i32,
    pub y: i32,
    pub xvel: i32,
    pub yvel: i32,
    pub state: u8,
    /// $3A side: 0 east, 2 west.
    pub side: i16,
    pub seesaw: usize,
    pub timer: i16,
    pub fragments: bool,
}

/// FZ $86 electric orb (ROM $1A7DA routine 8): state 0
/// move to target x, 1 homing fall with collision $9A
/// (React half 12x12).
pub struct ElecOrb {
    pub x: i32,
    pub y: i32,
    pub xvel: i32,
    pub yvel: i32,
    pub state: u8,
    pub timer: i16,
    pub target_x: i32,
}

/// FZ subsystem state: phase 0 = $82 intro Eggman
/// (8544,1444, 16 hits), 1 = $83 piston floor shrinking
/// west-to-east, 2 = $85 machine (sub-states $34: 0 wait
/// camera, 2 orb crush, 4 electric, 6 defeat fall,
/// 8 flee east, 10 land, 12 Eggman emerge, 14 final
/// flee). $84 orb pillars: base positions table $1A462,
/// offset $3C in fixed point toward centre, state
/// 0 idle / 1 active / 2 inactive-return.
pub struct FzState {
    pub phase: u8,
    pub intro_sub: u8,
    pub timer: i16,
    pub piston_frame: u8,
    pub piston_acc: i16,
    pub piston_active: bool,
    pub machine_sub: u8,
    pub machine_hits: u8,
    // $82 intro hits $21=16, separate object from
    // $85 machine hits $21=8 (v176 concurrency:
    // both live at once; hits_left mirrors intro
    // until crush sub2 starts, then machine).
    pub intro_hits: u8,
    pub crush_invuln: i16,
    pub active_orb: i8,
    pub orb_off: [i32; 4],
    pub orb_state: [u8; 4],
    pub elec: Vec<ElecOrb>,
    pub elec_spawned: bool,
    pub main_x: i32,
    pub main_y: i32,
}

impl FzState {
    pub fn new() -> FzState {
        FzState {
            phase: 0,
            intro_sub: 0,
            timer: 0,
            piston_frame: 0,
            piston_acc: 0,
            piston_active: false,
            machine_sub: 0,
            machine_hits: 8,
            intro_hits: 16,
            crush_invuln: 0,
            active_orb: -1,
            orb_off: [0; 4],
            orb_state: [0; 4],
            elec: Vec::new(),
            elec_spawned: false,
            main_x: 9488 * 256,
            main_y: 1390 * 256,
        }
    }

    /// $84 base positions (ROM $1A462): lower pair
    /// (9424,1568) (9552,1568), upper (9360,1216)
    /// (9488,1216). Subtypes 0,2,4,6.
    pub fn orb_base(i: usize) -> (i32, i32) {
        match i {
            0 => (9424, 1568),
            1 => (9552, 1568),
            2 => (9360, 1216),
            _ => (9488, 1216),
        }
    }

    pub fn orb_pos(&self, i: usize) -> (i32, i32) {
        let (bx, by) = FzState::orb_base(i);
        (bx * 256, by * 256 + self.orb_off[i])
    }
}

pub struct Boss {
    pub zone: u8,
    pub state: u8,
    pub x: i32,
    pub y: i32,
    pub xvel: i32,
    pub yvel: i32,
    pub hits_left: u8,
    pub invuln_timer: u16,
    pub timer: u16,
    pub phase: u8,
    // Bob/pendulum angle byte $3F (256 = turn), += 2/f.
    pub swing_angle: u8,
    pub arena_left: i32,
    pub arena_right: i32,
    pub base_y: i32,
    // ROM DynScrResize $6D6C spawn latch (v173 lane
    // C decode): the boss object does not exist
    // until its camera threshold; the guest creates
    // it at load and parks it unactivated (no
    // update/collision/render/solids) until then.
    // Latches once spawned (stage $F742 never
    // un-spawns). FZ `activated` is the $82 intro
    // latch (SBZ2 DynScr $729A camx>=8032; guest
    // FZ load cam8352, so frame 1).
    pub activated: bool,
    // FZ $85 machine spawn latch (ROM DynScr
    // $72F6: camx>=8960 spawns $85 only, $F7AA=1,
    // no music; v174 lane C). $84/$86 exist only
    // as $85-init children, so machine update/
    // solids/render gate on this, not phase alone.
    pub machine_active: bool,
    // SYZ $76 blocks spawn earlier (camx>=10944)
    // than the boss (camx>=11264); solids gate on
    // this for SYZ, on `activated` elsewhere.
    pub blocks_active: bool,
    // ROM sub-state $25 / SYZ attack step $28 / timer $3C.
    pub sub: u8,
    pub sub2: u8,
    pub sub_timer: i16,
    // Anchor $30/$38 (display x/y copy $8/$C may carry
    // bob/sway/wiggle offsets from the anchor).
    pub anchor_x: i32,
    pub anchor_y: i32,
    // Status bit0 facing (patrol direction).
    pub facing: bool,
    // SYZ spike child $3C extend counter, hazard-off
    // flag ($29), attack latch $3D, $76 block column.
    pub spike_c: i16,
    pub spike_off: bool,
    pub latch: u8,
    pub block_col: i8,
    pub blocks: [SyzBlock; 10],
    // SLZ $7B spikes + caller-fed arena seesaws.
    pub spikes: Vec<SlzSpike>,
    pub seesaws: [SeesawInfo; 3],
    pub drop_seesaw: usize,
    // Caller outputs for this frame: Sonic launch vy
    // ($7B land, vx unchanged), seesaw target write,
    // raw SFX id, boss-defeat score.
    pub pending_launch_vy: Option<i32>,
    pub pending_seesaw_target: Option<(usize, i16)>,
    pub pending_sfx: u8,
    // Second same-frame SFX (v176: $83 piston $CB
    // and $85 crush/electric $B7/$AC/$B1 can fire
    // the same frame once concurrent).
    pub pending_sfx2: u8,
    pub score_pending: bool,
    // Player y fed by the caller (LZ vy scaling, FZ).
    pub player_y_in: i32,
    // LZ defeat flag $3D (8 hits: flee velocity doubles,
    // no DEFEATED state; the chase completes regardless).
    pub defeated_flag: bool,
    pub pend_spawned: bool,
    pub fz: FzState,
    // Deterministic RNG for $85 orb-pair / $86 target
    // selection (ROM RandomNumber; seed unproven).
    pub rng: u32,
    // MZ $73 timers: wait-phase $3C, lava-spawn $34.
    pub wait_timer: i16,
    pub lava_timer: i16,
    // MZ flame $74 (v142 ROM $1849E/$186A4): spawned
    // once at wait start at boss x, y+24, subtype1:
    // hover timer $29=30 with no collision, then
    // collision $8B and fall yvel+=$18/f, delete
    // y>744. Floor split/spread ($18782) residual.
    // flame_timer: -2 inactive, >=0 hover, -1 fall.
    pub flame_x: i32,
    pub flame_y: i32,
    pub flame_yvel: i32,
    pub flame_timer: i16,
    /// All live $74 flames (split/spread/stationary);
    /// flame_x/y/yvel/timer above mirror flames[0] for
    /// the dev harness. flame_spawned is set on the
    /// boss-spawn frame so the caller queues sfx $AE.
    pub flames: Vec<Flame>,
    pub flame_spawned: bool,
    // GHZ wrecking ball $48 (ROM $17AFC/$7B7A, v169
    // lane A): pendulum angle word $26 init $4080,
    // angular velocity $3E init -$200, +-8/frame
    // between -$200 and +$200 (direction flag $3D,
    // here pend_dir), period 256f. Chain length $32
    // grows 0->32 at 1/f (pivot = boss_y + chain);
    // ball distance $3C grows 1/f toward 96 (chain
    // children targets 0/16/32/48/64, ball 96).
    pub pend_angle: i32,
    pub pend_vel: i32,
    pub pend_dir: i32,
    pub chain_len: i32,
    pub ball_dist: i32,
}

// ReactToItem boss bounce (ROM $1AF40): on a counted
// hit, neg.w then asr.w on both velocities. There is
// no flat -$400; that only results from falling at
// vy=+$800. Rising into the boss bounces downward.
pub fn boss_bounce(vx: i32, vy: i32) -> (i32, i32) {
    ((-vx) >> 1, (-vy) >> 1)
}

// Counted-hit condition (ROM $1AF30): invincible, or
// curled (anim $1C=2, the roll/jump-curl). An uncurled
// jump (spring/seesaw/hurt launch) hurts instead.
// Whether a spindash animation would count is unproven
// from the decode; Sonic 1 / this guest has no spindash
// state, so nothing maps to it.
pub fn boss_hit_counts(invincible: bool, curled: bool) -> bool {
    invincible || curled
}

impl Boss {
    pub fn new(zone: u8, arena_left_px: i32, arena_right_px: i32, base_y_px: i32) -> Boss {
        // Absolute ROM spawns where decoded (v170 lane B):
        // MZ $73 DynScr $708A 6640,556; SLZ $7A 8584,552;
        // SYZ $75 y1242 (spawn x unproven: guest arena
        // east, entry west to patrol bound 11576); GHZ
        // $3D spawn unproven (11008,760 chosen so the
        // proven descend-to-824 / west-to-10752 legs land
        // the patrol at y760, hittable from the arena
        // floor); LZ $77 y1472 (spawn x unproven: 7584,
        // the Sonic-x trigger); FZ $82 8544,1444.
        // SBZ maps to the LZ pattern (SBZ3 is the LZ4
        // layout; the real level has no capsule, so no
        // boss spawns there in the guest).
        let (sx, sy) = match zone {
            ZONE_MZ => (6640 * 256, 556 * 256),
            ZONE_GHZ => (10848 * 256, 640 * 256),
            ZONE_SYZ => (11696 * 256, 1242 * 256),
            ZONE_SLZ => (8584 * 256, 552 * 256),
            ZONE_LZ | ZONE_SBZ => (7696 * 256, 1472 * 256),
            ZONE_FZ => (8544 * 256, 1444 * 256),
            _ => ((arena_right_px + 64) * 256, (base_y_px - 96) * 256),
        };
        let mut blocks = [SyzBlock { state: 0, x: 0, y: 1410 * 256 }; 10];
        let mut bi = 0;
        while bi < 10 {
            blocks[bi].x = (11280 + 32 * bi as i32) * 256;
            bi += 1;
        }
        Boss {
            zone: zone,
            state: BOSS_ENTER,
            x: sx,
            y: sy,
            xvel: 0,
            yvel: 0,
            // $21 hits: 8 generic; FZ $82 intro $10=16
            // (machine $85 resets to 8 in phase 2).
            hits_left: if zone == ZONE_FZ { 16 } else { 8 },
            invuln_timer: 0,
            timer: 0,
            phase: 0,
            swing_angle: 0,
            arena_left: arena_left_px * 256,
            arena_right: arena_right_px * 256,
            base_y: base_y_px * 256,
            activated: false,
            machine_active: false,
            blocks_active: false,
            sub: 0,
            sub2: 0,
            sub_timer: 0,
            anchor_x: sx,
            anchor_y: sy,
            facing: false,
            spike_c: 0,
            spike_off: false,
            latch: 0,
            block_col: -1,
            blocks: blocks,
            spikes: Vec::new(),
            seesaws: [SeesawInfo::absent(); 3],
            drop_seesaw: 0,
            pending_launch_vy: None,
            pending_seesaw_target: None,
            pending_sfx: 0,
            pending_sfx2: 0,
            score_pending: false,
            player_y_in: 0,
            defeated_flag: false,
            pend_spawned: false,
            fz: FzState::new(),
            rng: 0,
            wait_timer: 0,
            lava_timer: 0,
            flame_x: 0,
            flame_y: 0,
            flame_yvel: 0,
            flame_timer: -2,
            flames: Vec::new(),
            flame_spawned: false,
            pend_angle: 0x4080,
            pend_vel: -0x200,
            pend_dir: 1,
            chain_len: 0,
            ball_dist: 0,
        }
    }

    fn next_rng(&mut self) -> u32 {
        // ROM RandomNumber $29B4 exact: state $F636,
        // 0 seeds $2A6D365A; d1 = 41*state (asl2+add,
        // asl3+add); result = low16+high16 of d1;
        // stored state = result<<16 | low16(d1).
        if self.rng == 0 {
            self.rng = 0x2A6D_365A;
        }
        let d1 = self.rng.wrapping_mul(41);
        let result = (d1 as u16).wrapping_add((d1 >> 16) as u16);
        self.rng = ((result as u32) << 16) | (d1 as u16) as u32;
        result as u32
    }

    // ReactToItem body overlap (ROM $1ADE6): every
    // Eggman boss init sets collision $20=$0F (GHZ $3D
    // $1777E, MZ $73 $18260, SYZ $75 $1912A, LZ $77
    // $17E6A, SLZ $7A $188F4, FZ $82 $1985C), and
    // React_Sizes $1AE2E entry ($0F-1) is 24x24
    // half-extents. Overlap is |dx| <= 24+8 and
    // |dy| <= 24+obHeight-3 (obHeight 14 curled, 19
    // standing), inclusive.
    pub fn touches(
        &self,
        player_x: i32,
        player_y: i32,
        player_height: i32,
    ) -> bool {
        (player_x - self.x).abs() <= 32 * 256
            && (player_y - self.y).abs()
                <= (21 + player_height) * 256
    }

    /// Body React collision exists this frame: FZ
    /// $85 machine has none on its body (crush is
    /// solid-top + curl) until the emerged Eggman
    /// (machine sub >= 12, col $0F $1A1C6); the $82
    /// intro Eggman (col $0F $1985C) is hazardous
    /// at boss x/y while phase < 2 and sub < 12
    /// (v176 concurrency: both objects live).
    pub fn body_hazardous(&self) -> bool {
        !(self.zone == ZONE_FZ
            && self.fz.phase == 2
            && self.fz.machine_sub < 12)
    }

    // Register a player hit. Returns true when the hit
    // counted (not during post-hit invulnerability).
    pub fn hit(&mut self) -> bool {
        if self.state != BOSS_FIGHT || self.invuln_timer > 0 {
            return false;
        }
        // FZ $82 intro hit (v176): separate hits
        // counter; never defeats, never clobbers
        // machine hits. hits_left mirror follows
        // crush start (sub >= 2), not piston end.
        if self.zone == ZONE_FZ
            && self.fz.phase < 2
            && self.fz.machine_sub < 12
        {
            if self.fz.intro_hits > 0 {
                self.fz.intro_hits -= 1;
            }
            self.hits_left = if self.fz.machine_sub >= 2 {
                self.fz.machine_hits
            } else {
                self.fz.intro_hits
            };
            self.invuln_timer = 32;
            return true;
        }
        if self.hits_left > 0 {
            self.hits_left = self.hits_left - 1;
        }
        // Hit flash $3E: MZ $73 sets 40 (ROM $18364),
        // other bosses 32 (GHZ $1781E, LZ $17F60, SLZ
        // $18A18, SYZ $1922A). ROM sets and decrements
        // the same frame; update() decrementing before
        // the touch check compensates exactly, so the
        // next counted hit is 32/40 frames later in
        // both. During invuln ROM clears collision
        // $20=0: no body touch at all (caller gates).
        self.invuln_timer = if self.zone == ZONE_MZ {
            40
        } else {
            32
        };
        if self.hits_left == 0 {
            match self.zone {
                // LZ $77: $3D defeat flag only; flee
                // velocity doubles, chase completes.
                ZONE_LZ | ZONE_SBZ => {
                    self.defeated_flag = true;
                    self.score_pending = true;
                }
                // FZ: intro hits never defeat; emerged
                // Eggman final hit just flees (sub14).
                ZONE_FZ => {
                    if self.fz.machine_sub >= 12 {
                        self.fz.machine_sub = 14;
                        self.xvel = 384;
                        self.yvel = -24;
                        self.score_pending = true;
                    }
                }
                _ => {
                    self.state = BOSS_DEFEATED;
                    // Defeat-wait timers: GHZ $B3=179,
                    // SYZ $B4=180, SLZ $78=120, MZ 180.
                    self.timer = match self.zone {
                        ZONE_GHZ => 179,
                        ZONE_SLZ => 120,
                        _ => 180,
                    };
                    self.xvel = 0;
                    self.score_pending = true;
                }
            }
        }
        true
    }

    // Attachment hazard (ROM type-$80 React objects):
    // (x, y, halfw, halfh) fixed point / px, or None.
    // Overlap is the React formula, inclusive:
    // |dx| <= halfw+8, |dy| <= halfh+h-3. Half-extents
    // are React_Sizes $1AE2E entries: GHZ ball $48 col
    // $81 -> 20x20; SYZ spike col $84 -> 4x16; SLZ
    // spike $7B / MZ flame $74 col $8B -> 8x8; FZ
    // electric orb col $9A -> 12x12. SLZ/FZ callers
    // check every spike/orb; this returns the first.
    pub fn hazard(&self) -> Option<(i32, i32, i32, i32)> {
        match self.zone {
            ZONE_MZ => {
                let mut i = 0;
                while i < self.flames.len() {
                    if self.flames[i].hazardous() {
                        return Some((
                            self.flames[i].x,
                            self.flames[i].y,
                            8,
                            8,
                        ));
                    }
                    i += 1;
                }
                None
            }
            ZONE_LZ | ZONE_SBZ => {
                // Sprite-only children, no $20 ever set.
                None
            }
            ZONE_GHZ => {
                if !self.pend_spawned {
                    return None;
                }
                // $48 pendulum: pivot (boss_x,
                // boss_y+chain), ball at dist along
                // angle via CalcSine.
                let a = ((self.pend_angle >> 8) & 0xFF) as u8;
                let hx = self.x
                    + self.ball_dist * crate::player::cos256(a);
                let hy = self.y + self.chain_len * 256
                    + self.ball_dist * crate::player::sin256(a);
                Some((hx, hy, 20, 20))
            }
            ZONE_SYZ => {
                // Spike child $195F6: x=boss_x,
                // y=boss_y+($3C>>2); collision $84 set
                // iff boss col != 0 and $29 == 0 (off
                // during a block attack's bottom/wait/
                // rise/return, on in patrol/descent and
                // the whole no-block attack).
                if self.spike_off || self.invuln_timer > 0 {
                    None
                } else {
                    Some((
                        self.x,
                        self.y + ((self.spike_c as i32) >> 2) * 256,
                        4,
                        16,
                    ))
                }
            }
            ZONE_SLZ => {
                let mut i = 0;
                while i < self.spikes.len() {
                    if self.spikes[i].state < 3 {
                        return Some((
                            self.spikes[i].x,
                            self.spikes[i].y,
                            8,
                            8,
                        ));
                    }
                    i += 1;
                }
                None
            }
            _ => {
                // FZ: only the $86 electric orbs carry a
                // React hazard in the machine phase; the
                // invented triangle hazard is deleted.
                let mut i = 0;
                while i < self.fz.elec.len() {
                    if self.fz.elec[i].state == 1 {
                        return Some((
                            self.fz.elec[i].x,
                            self.fz.elec[i].y,
                            12,
                            12,
                        ));
                    }
                    i += 1;
                }
                None
            }
        }
    }

    fn sync_flame_mirror(&mut self) {
        if self.flames.is_empty() {
            self.flame_timer = -2;
            self.flame_yvel = 0;
        } else {
            let f = &self.flames[0];
            self.flame_x = f.x;
            self.flame_y = f.y;
            self.flame_yvel = f.yvel;
            self.flame_timer = if f.state == FLAME_HOVER {
                f.timer
            } else {
                -1
            };
        }
    }

    /// $74 state machine (ROM $1874A sub-states).
    /// Floor contact is the caller probe sign only;
    /// the probe point (x, y+8) is the guest choice,
    /// ROM probe-point semantics undecoded (lane B).
    fn update_flames(&mut self, floor: &[i32]) {
        let mut spawned: Vec<Flame> = Vec::new();
        let mut i = 0;
        while i < self.flames.len() {
            let dist = if i < floor.len() {
                floor[i]
            } else {
                i32::MAX / 2
            };
            let mut delete = false;
            {
                let f = &mut self.flames[i];
                f.age = f.age.wrapping_add(1);
                match f.state {
                    FLAME_HOVER => {
                        // $18752: $29-- each frame; on
                        // underflow (31st) collision $8B,
                        // gravity $18/f; floor contact
                        // (dist<0, pre-move) -> split next
                        // frame.
                        f.timer -= 1;
                        if f.timer < 0 {
                            f.yvel += 0x18;
                            if dist < 0 {
                                f.state = FLAME_SPLIT;
                            }
                        }
                        f.x += f.xvel;
                        f.y += f.yvel;
                    }
                    FLAME_SPLIT => {
                        // $18782: y-=2, xvel +$A0 east,
                        // $30=x, $38=y, $29=3; clone
                        // west at -$A0; both spread.
                        f.y -= 2 * 256;
                        f.xvel = 0xA0;
                        f.yvel = 0;
                        f.prev_x = f.x >> 8;
                        f.spawn_x = f.x >> 8;
                        f.spawn_y = f.y >> 8;
                        f.timer = 3;
                        f.state = FLAME_SPREAD;
                        let mut clone = Flame::new(f.x, f.y);
                        clone.state = FLAME_SPREAD;
                        clone.xvel = -0xA0;
                        clone.timer = 3;
                        clone.prev_x = f.prev_x;
                        clone.spawn_x = f.spawn_x;
                        clone.spawn_y = f.spawn_y;
                        spawned.push(clone);
                        f.x += f.xvel;
                        f.y += f.yvel;
                    }
                    FLAME_SPREAD => {
                        // $187F0: ran off floor -> fall;
                        // x>$1940=6464 -> expire routine;
                        // crossed a 16px boundary ->
                        // stationary subtype-0 flame
                        // ($29=103) at current x,y and
                        // $32=x; always $30=x.
                        if dist >= 0 {
                            f.state = FLAME_FALL;
                        } else if (f.x >> 8) > 6464 {
                            f.state = FLAME_STATIONARY;
                            f.xvel = 0;
                            f.yvel = 0;
                        } else {
                            let x = f.x >> 8;
                            if x != f.prev_x
                                && (x & 0x10) != (f.prev_x & 0x10)
                            {
                                let mut st =
                                    Flame::new(f.x, f.y);
                                st.state = FLAME_STATIONARY;
                                st.timer = 103;
                                spawned.push(st);
                                // $32=x only; $38 respawn
                                // y stays the split y.
                                f.spawn_x = x;
                            }
                            f.prev_x = x;
                        }
                        f.x += f.xvel;
                        f.y += f.yvel;
                    }
                    FLAME_FALL => {
                        // $18832: yvel+=$24; floor contact
                        // $29--; 0 deletes, else respawn
                        // at last spawn point ($32,$38)
                        // and spread again. $29=3 at split
                        // gives two respawns then delete
                        // on the third contact.
                        f.yvel += 0x24;
                        if dist < 0 {
                            f.timer -= 1;
                            if f.timer == 0 {
                                delete = true;
                            } else {
                                f.yvel = 0;
                                f.x = f.spawn_x << 8;
                                f.y = f.spawn_y << 8;
                                f.prev_x = f.spawn_x;
                                f.state = FLAME_SPREAD;
                            }
                        }
                        if !delete {
                            f.x += f.xvel;
                            f.y += f.yvel;
                        }
                    }
                    FLAME_STATIONARY => {
                        // Routine 4 $18886: $29-- from
                        // 103; at 0 expire anim, y-=4,
                        // collision cleared.
                        f.timer -= 1;
                        if f.timer == 0 {
                            f.state = FLAME_EXPIRE;
                            f.age = 0;
                            f.y -= 4 * 256;
                        }
                    }
                    _ => {
                        // Expire anim 1 (dur5 frame2 $FC):
                        // frame2 shown transition+5f, $FC
                        // on the 6th call, delete next
                        // frame: 7f display (v170 lane B
                        // s6; guest showed 6f).
                        if f.age > 6 {
                            delete = true;
                        }
                    }
                }
                if f.y > 744 * 256 {
                    delete = true;
                }
            }
            if delete {
                self.flames.remove(i);
            } else {
                i += 1;
            }
        }
        let mut j = 0;
        while j < spawned.len() {
            if self.flames.len() < 64 {
                self.flames.push(spawned.remove(j));
            } else {
                j += 1;
            }
        }
        self.sync_flame_mirror();
    }

    // Hazard centre only (dev harness / trace); zones
    // with no attachment hazard report off-arena.
    pub fn hazard_pos(&self) -> (i32, i32) {
        match self.hazard() {
            Some((hx, hy, _, _)) => (hx, hy),
            None => (-10000 * 256, -10000 * 256),
        }
    }

    pub fn update(&mut self, player_x: i32) {
        // Test/dev entry: camera past every DynScr
        // threshold, preserving always-active
        // behaviour for unit tests.
        self.update_with_floor(player_x, i32::MAX / 2, 0, &[]);
    }

    fn bob_offset(&mut self) -> i32 {
        // Display bob sin(angle+=2)>>6 px (GHZ/SLZ).
        self.swing_angle = self.swing_angle.wrapping_add(2);
        (crate::player::sin256(self.swing_angle) >> 6) * 256
    }

    fn update_pendulum(&mut self) {
        if !self.pend_spawned {
            return;
        }
        if self.chain_len < 32 {
            self.chain_len += 1;
        }
        if self.ball_dist < 96 {
            self.ball_dist += 1;
        }
        if self.chain_len >= 32 {
            self.pend_vel += 8 * self.pend_dir;
            if self.pend_vel >= 0x200 {
                self.pend_vel = 0x200;
                self.pend_dir = -1;
            } else if self.pend_vel <= -0x200 {
                self.pend_vel = -0x200;
                self.pend_dir = 1;
            }
            self.pend_angle += self.pend_vel;
        }
    }

    /// GHZ $3D (ROM $17700): sub0 descend vy=256 to
    /// y824; sub2 vx=-256 vy=-64 to x10752, spawn $48
    /// pendulum, timer119; sub4 wait (first 120f, then
    /// 64f: sub6 end sets timer63); sub6 move (first
    /// from centre timer127 vx=+-64, then timer63
    /// vx=+-256), flip facing, wait... Patrol is
    /// x10720..10784 (63px moves), period 127f after
    /// the first wait; display y = anchor + sin>>6.
    fn update_ghz(&mut self) {
        match self.sub {
            0 => {
                self.yvel = 256;
                self.anchor_y += self.yvel;
                if self.anchor_y >= 824 * 256 {
                    self.anchor_y = 824 * 256;
                    self.yvel = 0;
                    self.sub = 2;
                }
            }
            2 => {
                self.xvel = -256;
                self.yvel = -64;
                self.anchor_x += self.xvel;
                self.anchor_y += self.yvel;
                if self.anchor_x <= 10752 * 256 {
                    self.anchor_x = 10752 * 256;
                    self.xvel = 0;
                    self.yvel = 0;
                    self.sub = 4;
                    self.sub_timer = 119;
                    self.pend_spawned = true;
                }
            }
            4 => {
                self.sub_timer -= 1;
                if self.sub_timer < 0 {
                    self.sub = 6;
                    if self.anchor_x == 10752 * 256 {
                        self.sub_timer = 127;
                        self.xvel = 64;
                    } else {
                        self.sub_timer = 63;
                        self.xvel = 256;
                    }
                    if !self.facing {
                        self.xvel = -self.xvel;
                    }
                }
            }
            _ => {
                self.sub_timer -= 1;
                if self.sub_timer < 0 {
                    self.facing = !self.facing;
                    self.sub_timer = 63;
                    self.sub = 4;
                    self.xvel = 0;
                } else {
                    self.anchor_x += self.xvel;
                }
            }
        }
        self.x = self.anchor_x;
        let bob = self.bob_offset();
        self.y = self.anchor_y + bob;
        self.update_pendulum();
    }

    /// SYZ $75 (ROM $190EE) + spike child + $76 blocks.
    fn update_syz(&mut self, player_x: i32) {
        match self.sub {
            0 => {
                // Entry vx=-256 until x<11576; bob
                // integrates sin(angle+=2)>>2 into the
                // anchor (unlike GHZ/SLZ display offset).
                self.xvel = -256;
                self.anchor_x += self.xvel;
                self.swing_angle =
                    self.swing_angle.wrapping_add(2);
                self.yvel =
                    crate::player::sin256(self.swing_angle) >> 2;
                self.anchor_y += self.yvel;
                if self.anchor_x < 11576 * 256 {
                    self.sub = 2;
                }
                self.x = self.anchor_x;
                self.y = self.anchor_y;
            }
            2 => {
                // Patrol vx=+-320, flip at 11272/11576
                // (flip clears the attack latch), attack
                // trigger pre-move: (x-11280)&31 in
                // {30,31}, latch 0, Sonic column ==
                // boss column (32px columns from 11264).
                self.xvel = if self.facing { 320 } else { -320 };
                if !self.facing && self.anchor_x <= 11272 * 256 {
                    self.facing = true;
                    self.latch = 0;
                    self.xvel = 320;
                } else if self.facing
                    && self.anchor_x >= 11576 * 256
                {
                    self.facing = false;
                    self.latch = 0;
                    self.xvel = -320;
                }
                let boss_col =
                    ((self.anchor_x >> 8) - 11264) >> 5;
                let sonic_col =
                    ((player_x >> 8) - 11264) >> 5;
                let trig =
                    ((self.anchor_x >> 8) - 11280) & 31;
                if self.latch == 0
                    && (trig == 30 || trig == 31)
                    && sonic_col == boss_col
                    && boss_col >= 0
                    && boss_col < 10
                {
                    self.anchor_x =
                        (boss_col * 32 + 11280) * 256;
                    self.block_col =
                        if self.blocks[boss_col as usize].state
                            == 0
                        {
                            boss_col as i8
                        } else {
                            -1
                        };
                    self.sub = 4;
                    self.sub2 = 0;
                    self.xvel = 0;
                    self.x = self.anchor_x;
                    self.y = self.anchor_y;
                } else {
                    self.anchor_x += self.xvel;
                    self.swing_angle =
                        self.swing_angle.wrapping_add(2);
                    self.yvel = crate::player::sin256(
                        self.swing_angle,
                    ) >> 2;
                    self.anchor_y += self.yvel;
                    self.x = self.anchor_x;
                    self.y = self.anchor_y;
                }
            }
            _ => {
                // Attack sub4, steps $28 = 0/2/4/6.
                match self.sub2 {
                    0 => {
                        // Descend vy=384, 1242->1366.
                        self.yvel = 384;
                        self.anchor_y += self.yvel;
                        if self.anchor_y >= 1366 * 256 {
                            self.anchor_y = 1366 * 256;
                            self.yvel = 0;
                            if self.block_col >= 0 {
                                let c =
                                    self.block_col as usize;
                                self.blocks[c].state = 1;
                                self.spike_off = true;
                                self.sub_timer = 50;
                                self.pending_sfx = 0xCB;
                            } else {
                                self.sub_timer = 0;
                            }
                            self.sub2 = 2;
                        }
                        self.y = self.anchor_y;
                    }
                    2 => {
                        // Bottom wait; wiggle +2 display
                        // once timer<=30 ($3D bit1 is 0
                        // during the attack).
                        self.sub_timer -= 1;
                        if self.sub_timer < 0 {
                            self.sub2 = 4;
                            self.yvel = if self.block_col >= 0 {
                                -2048
                            } else {
                                -1024
                            };
                            self.y = self.anchor_y;
                        } else {
                            self.y = self.anchor_y
                                + if self.sub_timer <= 30 {
                                    2 * 256
                                } else {
                                    0
                                };
                        }
                    }
                    4 => {
                        // Rise vy+=12/f until >=-64, to
                        // 1242 (1218 with block).
                        let target = if self.block_col >= 0 {
                            1218 * 256
                        } else {
                            1242 * 256
                        };
                        if self.anchor_y <= target {
                            self.anchor_y = target;
                            self.yvel = 0;
                            self.sub_timer =
                                if self.block_col >= 0 {
                                    45
                                } else {
                                    8
                                };
                            self.sub2 = 6;
                        } else {
                            self.anchor_y += self.yvel;
                            if self.yvel < -64 {
                                self.yvel += 12;
                            }
                        }
                        self.y = self.anchor_y;
                    }
                    _ => {
                        // Return: anchor walks to 1242 at
                        // 2px/f with block (1 without /
                        // after the block is handed back
                        // at timer 0); wiggle +2 while
                        // the block ptr is held; at
                        // timer -30 spike hazard back on,
                        // patrol resumes, latch $FF.
                        self.sub_timer -= 1;
                        if self.sub_timer == 0
                            && self.block_col >= 0
                        {
                            let c = self.block_col as usize;
                            self.blocks[c].state = 2;
                        }
                        if self.sub_timer == -30 {
                            self.spike_off = false;
                            self.sub = 2;
                            self.latch = 0xFF;
                            self.block_col = -1;
                            self.y = self.anchor_y;
                        } else {
                            let held = self.block_col >= 0
                                && self.sub_timer > 0;
                            let step =
                                if held { 2 * 256 } else { 256 };
                            if self.anchor_y < 1242 * 256 {
                                self.anchor_y += step;
                                if self.anchor_y > 1242 * 256 {
                                    self.anchor_y = 1242 * 256;
                                }
                            } else if self.anchor_y > 1242 * 256 {
                                self.anchor_y -= step;
                                if self.anchor_y < 1242 * 256 {
                                    self.anchor_y = 1242 * 256;
                                }
                            }
                            self.y = self.anchor_y
                                + if held { 2 * 256 } else { 0 };
                        }
                    }
                }
                self.x = self.anchor_x;
            }
        }
        // Spike child $3C: extend +7/f only in attack
        // step 0 while <148 (reaches 154, dy=38); hold
        // in steps 2/4; retract -5/f outside the attack
        // and in step 6 once the boss timer is negative.
        if self.sub == 4 && self.sub2 == 0 {
            if self.spike_c < 148 {
                self.spike_c += 7;
            }
        } else if self.sub != 4
            || (self.sub2 == 6 && self.sub_timer < 0)
        {
            if self.spike_c > 0 {
                self.spike_c -= 5;
            }
        }
        // Carried $76 block follows boss x,
        // y=boss_y+44+(boss vy>>8) while hits remain.
        let mut i = 0;
        while i < 10 {
            if self.blocks[i].state == 2
                && self.hits_left > 0
            {
                self.blocks[i].x = self.x;
                self.blocks[i].y =
                    self.y + (44 + (self.yvel >> 8)) * 256;
            }
            i += 1;
        }
    }

    /// SLZ $7A (ROM $188B8) + $7B spikes ($18CCE).
    fn update_slz(&mut self) {
        match self.sub {
            0 => {
                // Entry vx=-256 to x8480 (patrol starts
                // even so the +-40 alignment x values
                // 8412/8312/8212 are reachable at
                // vx=+-512; report alignment sim).
                if self.anchor_x <= 8480 * 256 {
                    self.sub = 2;
                } else {
                    self.xvel = -256;
                    self.anchor_x += self.xvel;
                }
            }
            2 => {
                // Patrol vx=+-512, flip 8200/8504;
                // align test pre-move: seesaw_x +-
                // 40 == boss_x (sign by vx), skipping
                // a seesaw Sonic stands on.
                self.xvel = if self.facing { 512 } else { -512 };
                if !self.facing && self.anchor_x <= 8200 * 256 {
                    self.facing = true;
                } else if self.facing
                    && self.anchor_x >= 8504 * 256
                {
                    self.facing = false;
                }
                let off = if self.xvel > 0 { 40 } else { -40 };
                let mut aligned = false;
                let mut i = 0;
                while i < 3 {
                    let s = self.seesaws[i];
                    if s.present
                        && !s.standing
                        && s.x + off == (self.anchor_x >> 8)
                    {
                        self.sub = 4;
                        self.sub_timer = 40;
                        self.drop_seesaw = i;
                        aligned = true;
                        break;
                    }
                    i += 1;
                }
                if !aligned {
                    self.anchor_x += self.xvel;
                }
            }
            _ => {
                // Drop-wait 40f stationary; first frame
                // spawns $7B at (boss_x, display_y+32)
                // if that seesaw has no live spike.
                if self.sub_timer == 40 {
                    let idx = self.drop_seesaw;
                    let mut live = false;
                    let mut i = 0;
                    while i < self.spikes.len() {
                        if self.spikes[i].seesaw == idx {
                            live = true;
                        }
                        i += 1;
                    }
                    if !live && self.seesaws[idx].present {
                        let sx = self.anchor_x;
                        let side = if (sx >> 8)
                            <= self.seesaws[idx].x
                        {
                            2
                        } else {
                            0
                        };
                        self.spikes.push(SlzSpike {
                            x: sx,
                            y: self.y + 32 * 256,
                            xvel: 0,
                            yvel: 0,
                            state: 0,
                            side: side,
                            seesaw: idx,
                            timer: 0,
                            fragments: false,
                        });
                    }
                }
                self.sub_timer -= 1;
                if self.sub_timer == 0 {
                    self.sub = 2;
                }
            }
        }
        self.x = self.anchor_x;
        let bob = self.bob_offset();
        self.y = 552 * 256 + bob;
        self.anchor_y = 552 * 256;
        self.update_spikes();
    }

    fn spike_surface(&self, sp: &SlzSpike) -> i32 {
        // Surface table $19018 by seesaw tilt, +2 index
        // when the spike is west of the seesaw centre.
        const REST: [i32; 5] = [-8, -28, -47, -28, -8];
        let s = self.seesaws[sp.seesaw];
        let idx = (s.tilt
            + if (sp.x >> 8) < s.x { 2 } else { 0 })
            .clamp(0, 4) as usize;
        s.y + REST[idx]
    }

    fn update_spikes(&mut self) {
        let mut i = 0;
        while i < self.spikes.len() {
            let mut delete = false;
            // Copy out to avoid borrow conflicts with
            // boss-hit / pending outputs.
            let (mut sx, mut sy, mut svx, mut svy, mut state,
                 mut side, seesaw, mut timer, mut frag) = {
                let sp = &self.spikes[i];
                (sp.x, sp.y, sp.xvel, sp.yvel, sp.state,
                 sp.side, sp.seesaw, sp.timer, sp.fragments)
            };
            let saw = self.seesaws[seesaw];
            if !saw.present {
                delete = true;
            } else if state == 0 {
                // Fall (ObjectFall: move, gravity $38).
                sx += svx;
                sy += svy;
                svy += 0x38;
                let surf = self.spike_surface(&self.spikes[i]);
                if (sy >> 8) >= surf {
                    // Land: side from spawn side, seesaw
                    // target + spike side set; Sonic
                    // launch vy=-spike_vy (halved at
                    // tilt 1) if tilt != side and Sonic
                    // stands on the plank, sfx $CC.
                    side = if (sx >> 8) <= saw.x { 2 } else { 0 };
                    self.seesaws[seesaw].target = side;
                    self.pending_seesaw_target =
                        Some((seesaw, side));
                    if saw.tilt != side && saw.standing {
                        let mut vy = -svy;
                        if saw.tilt == 1 {
                            vy >>= 1;
                        }
                        self.pending_launch_vy = Some(vy);
                        self.pending_sfx = 0xCC;
                    }
                    sy = surf * 256;
                    sx = (saw.x
                        + if side == 2 { -40 } else { 40 })
                        * 256;
                    svx = 0;
                    svy = 0;
                    state = 1;
                    timer = 240;
                }
            } else if state == 1 {
                if side != saw.target {
                    // Plank tilted away: launch. Diff 1:
                    // vy=-$818 vx=-$114; diff 2:
                    // vy=-$960 vx=-$F4; diff 2 with
                    // Sonic vy copy >=$9C0: vy=-$A20
                    // vx=-$80; vx negated if spike west.
                    let diff = (side - saw.target).abs();
                    let (vy, vx) = if diff == 1 {
                        (-0x818, -0x114)
                    } else if saw.sonic_vy >= 0x9C0 {
                        (-0xA20, -0x80)
                    } else {
                        (-0x960, -0xF4)
                    };
                    svy = vy;
                    svx = if (sx >> 8) < saw.x { -vx } else { vx };
                    state = 2;
                    timer = 32;
                    // Flight step runs the same frame.
                    self.spike_flight(
                        &mut sx, &mut sy, &mut svx, &mut svy,
                        &mut state, &mut side, seesaw,
                        &mut timer,
                    );
                } else {
                    let surf =
                        self.spike_surface(&self.spikes[i]);
                    sy = surf * 256;
                    sx = (saw.x
                        + if side == 2 { -40 } else { 40 })
                        * 256;
                    timer -= 1;
                    if timer == 0 {
                        // ROM $1902A routine8 ($28=$20):
                        // parent becomes $3F explosion
                        // (col cleared) at y=seesaw_y and
                        // spawns 4 fragments $7B routine
                        // 10, col $98 (4x4), vel table
                        // $190A0. Modelled as state 4.
                        state = 3;
                        timer = 32;
                        frag = true;
                        let fx = sx;
                        let fy = saw.y * 256;
                        for (vx, vy) in [
                            (-256, -832),
                            (-160, -576),
                            (256, -832),
                            (160, -576),
                        ] {
                            self.spikes.push(SlzSpike {
                                x: fx,
                                y: fy,
                                xvel: vx,
                                yvel: vy,
                                state: 4,
                                side: side,
                                seesaw: seesaw,
                                timer: 0,
                                fragments: true,
                            });
                        }
                    }
                }
            } else if state == 2 {
                self.spike_flight(
                    &mut sx, &mut sy, &mut svx, &mut svy,
                    &mut state, &mut side, seesaw, &mut timer,
                );
            } else if state == 4 {
                // Fragment routine10 $190B0: move,
                // gravity +$18 after; ROM deletes
                // offscreen (render bit7 clear);
                // guest proxy: below arena.
                sx += svx;
                sy += svy;
                svy += 0x18;
                if sy > (saw.y + 256) * 256 {
                    delete = true;
                }
            } else {
                timer -= 1;
                if timer <= 0 {
                    delete = true;
                }
            }
            if delete {
                self.spikes.remove(i);
            } else {
                let sp = &mut self.spikes[i];
                sp.x = sx;
                sp.y = sy;
                sp.xvel = svx;
                sp.yvel = svy;
                sp.state = state;
                sp.side = side;
                sp.timer = timer;
                sp.fragments = frag;
                i += 1;
            }
        }
    }

    fn spike_flight(
        &mut self,
        sx: &mut i32,
        sy: &mut i32,
        svx: &mut i32,
        svy: &mut i32,
        state: &mut u8,
        side: &mut i16,
        seesaw: usize,
        timer: &mut i16,
    ) {
        // Boss-hit test pre-move, asymmetric box
        // (tables $19022/$19026): spike in
        // [boss_x-32, boss_x+64] x [boss_y-32,
        // boss_y+64] => boss col cleared, hits--.
        if self.state == BOSS_FIGHT
            && self.hits_left > 0
            && (*sx >> 8) >= (self.x >> 8) - 32
            && (*sx >> 8) <= (self.x >> 8) + 64
            && (*sy >> 8) >= (self.y >> 8) - 32
            && (*sy >> 8) <= (self.y >> 8) + 64
        {
            self.hits_left -= 1;
            self.invuln_timer = 32;
            self.pending_sfx = 0xAC;
            if self.hits_left == 0 {
                self.state = BOSS_DEFEATED;
                self.timer = 120;
                self.xvel = 0;
                self.score_pending = true;
            }
            *svx = 0;
            *svy = 0;
            *state = 3;
            *timer = 20;
            return;
        }
        // ObjectFall, double-step while rising above
        // seesaw_y-47.
        *sx += *svx;
        *sy += *svy;
        *svy += 0x38;
        let saw = self.seesaws[seesaw];
        if *svy < 0 && (*sy >> 8) <= saw.y - 47 {
            *sx += *svx;
            *sy += *svy;
            *svy += 0x38;
        }
        if *svy >= 0 {
            // Landing surface by current tilt/side.
            const REST: [i32; 5] = [-8, -28, -47, -28, -8];
            let idx = (saw.tilt
                + if (*sx >> 8) < saw.x { 2 } else { 0 })
                .clamp(0, 4) as usize;
            let surf = saw.y + REST[idx];
            if (*sy >> 8) >= surf {
                // Shared land: side by vx sign, Sonic
                // launch as on first land, then the
                // flown spike explodes (never rests).
                *side = if *svx < 0 { 2 } else { 0 };
                self.seesaws[seesaw].target = *side;
                self.pending_seesaw_target =
                    Some((seesaw, *side));
                if saw.tilt != *side && saw.standing {
                    let mut vy = -*svy;
                    if saw.tilt == 1 {
                        vy >>= 1;
                    }
                    self.pending_launch_vy = Some(vy);
                    self.pending_sfx = 0xCC;
                }
                *sy = surf * 256;
                *svx = 0;
                *svy = 0;
                *state = 3;
                *timer = 20;
            }
        }
    }

    /// LZ $77 (ROM $17E36) waypoint flee; SBZ3 uses the
    /// same pattern (never the FZ strafe arm).
    fn update_lz(&mut self, player_x: i32) {
        match self.sub {
            0 => {
                if player_x >= 7584 * 256 {
                    self.xvel = 96;
                    self.yvel = -384;
                    self.sub = 2;
                    self.anchor_x += self.xvel;
                    self.anchor_y += self.yvel;
                }
            }
            2 => {
                self.anchor_x += self.xvel;
                self.anchor_y += self.yvel;
                if self.anchor_x >= 7752 * 256 {
                    self.anchor_x = 7752 * 256;
                    self.xvel = 0;
                }
                if self.anchor_y <= 1280 * 256 {
                    self.anchor_y = 1280 * 256;
                    self.yvel = 0;
                }
                if self.xvel == 0 && self.yvel == 0 {
                    self.xvel = 320;
                    self.yvel = -512;
                    self.sub = 4;
                }
            }
            4 => {
                self.anchor_x += self.xvel;
                self.anchor_y += self.yvel;
                if self.anchor_x >= 7792 * 256 {
                    self.anchor_x = 7792 * 256;
                    self.xvel = 0;
                }
                if self.anchor_y <= 1216 * 256 {
                    self.anchor_y = 1216 * 256;
                    self.yvel = 0;
                }
                if self.xvel == 0 && self.yvel == 0 {
                    self.yvel = -384;
                    self.swing_angle = 0;
                    self.sub = 6;
                }
            }
            6 => {
                // Climb to y256, x sway sin>>4 display;
                // vy scaled by Sonic dy below the boss:
                // >=72 halved, >=112 halved again,
                // >=152 zero (waits for Sonic).
                if self.anchor_y <= 256 * 256 {
                    self.anchor_y = 256 * 256;
                    self.xvel = 320;
                    self.yvel = -128;
                    if self.defeated_flag {
                        self.xvel *= 2;
                        self.yvel *= 2;
                    }
                    self.sub = 8;
                    self.x = self.anchor_x;
                } else {
                    self.swing_angle =
                        self.swing_angle.wrapping_add(2);
                    let sway = (crate::player::sin256(
                        self.swing_angle,
                    ) >> 4)
                        * 256;
                    self.x = self.anchor_x + sway;
                    let dy = (self.player_y_in >> 8)
                        - (self.anchor_y >> 8);
                    let mut vy = self.yvel;
                    if dy >= 72 {
                        vy >>= 1;
                    }
                    if dy >= 112 {
                        vy >>= 1;
                    }
                    if dy >= 152 {
                        vy = 0;
                    }
                    if self.defeated_flag {
                        vy *= 2;
                    }
                    self.anchor_y += vy;
                }
                self.y = self.anchor_y;
                return;
            }
            8 => {
                self.anchor_x += self.xvel;
                self.anchor_y += self.yvel;
                if self.anchor_x >= 8012 * 256 {
                    self.anchor_x = 8012 * 256;
                    self.xvel = 0;
                }
                if self.anchor_y <= 192 * 256 {
                    self.anchor_y = 192 * 256;
                    self.yvel = 0;
                }
                if self.xvel == 0 && self.yvel == 0 {
                    self.sub = 10;
                }
            }
            10 => {
                if self.defeated_flag
                    || (player_x >= 7880 * 256
                        && self.player_y_in <= 240 * 256)
                {
                    self.sub_timer = 50;
                    self.pending_sfx = 0x82;
                    self.sub = 12;
                }
            }
            12 => {
                if self.defeated_flag {
                    self.sub_timer = 0;
                } else {
                    self.sub_timer -= 1;
                }
                if self.sub_timer <= 0 {
                    self.xvel = 1024;
                    self.yvel = -64;
                    self.sub = 14;
                }
            }
            _ => {
                self.anchor_x += self.xvel;
                self.anchor_y += self.yvel;
                if self.anchor_x > 8800 * 256 {
                    self.state = BOSS_DONE;
                }
            }
        }
        self.x = self.anchor_x;
        self.y = self.anchor_y;
    }

    /// FZ subsystem (ROM $82/$83/$85/$84/$86).
    fn update_fz(&mut self, player_x: i32, cam_x: i32) {
        if self.fz.phase == 0 {
            // $82 intro: wait Sonic within 128px west,
            // 180f, y-=4 for 15f (rise; the report's
            // sink y+=4 for 15f (listing $1994a),
            // jump vx=-252 vy=-960 gravity $24,
            // vx=0 at x<=8498, land clamp y1435
            // once vy>=0 and y>=1429, transition
            // when vx and vy both zero, trigger
            // $83 piston floor.
            match self.fz.intro_sub {
                0 => {
                    let dx = (self.x - player_x) >> 8;
                    if dx >= 0 && dx < 128 {
                        self.fz.intro_sub = 2;
                        self.fz.timer = 180;
                    }
                }
                2 => {
                    self.fz.timer -= 1;
                    if self.fz.timer <= 0 {
                        self.fz.intro_sub = 4;
                        self.fz.timer = 15;
                    }
                }
                4 => {
                    self.y += 4 * 256;
                    self.fz.timer -= 1;
                    if self.fz.timer <= 0 {
                        self.xvel = -252;
                        self.yvel = -960;
                        self.fz.intro_sub = 6;
                    }
                }
                6 => {
                    self.x += self.xvel;
                    if self.x <= 8498 * 256 {
                        self.xvel = 0;
                    }
                    self.y += self.yvel;
                    self.yvel += 0x24;
                    if self.yvel > 0
                        && self.y >= 1435 * 256
                    {
                        self.y = 1435 * 256;
                        self.yvel = 0;
                    }
                    if self.xvel == 0 && self.yvel == 0 {
                        self.fz.intro_sub = 8;
                        self.fz.phase = 1;
                        self.fz.piston_active = true;
                        self.fz.piston_frame = 0;
                        self.fz.piston_acc = 0;
                    }
                }
                _ => (),
            }
            self.anchor_x = self.x;
            self.anchor_y = self.y;
        }
        if self.fz.phase == 1 {
            // $83 piston floor: $1E -= $E/f, borrow
            // explodes the next piston child west to
            // east (period 18-19f, first immediate);
            // frame 8 deletes the platform. No
            // collision byte: hazard is floor removal.
            if self.fz.piston_active {
                self.fz.piston_acc -= 14;
                if self.fz.piston_acc < 0 {
                    self.fz.piston_acc += 256;
                    self.fz.piston_frame += 1;
                    self.pending_sfx = 0xCB;
                    if self.fz.piston_frame >= 8 {
                        self.fz.piston_active = false;
                        self.fz.phase = 2;
                        // v176 full concurrency: $85
                        // sub/hits have run since spawn
                        // (camx8960) alongside $82/$83;
                        // piston end resets nothing.
                        // hits_left already mirrors
                        // machine once crush started.
                        self.hits_left =
                            self.fz.machine_hits;
                    }
                }
            }
        }
        // $85 machine (v176): independent object,
        // executes every frame from spawn
        // (camx>=8960 latch) regardless of intro/
        // piston phase: sub0 stir/wait, sub2 crush
        // orbs+hits, sub4 electric, subs6-14 defeat
        // can all run before piston end (ROM
        // $19E6C dispatch, no $82/$83 gate).
        // Piston SFX $CB this frame moves to the
        // second slot so a same-frame machine SFX
        // does not clobber it.
        if !self.machine_active {
            return;
        }
        if self.fz.phase < 2 && self.pending_sfx != 0 {
            self.pending_sfx2 = self.pending_sfx;
            self.pending_sfx = 0;
        }
        if self.fz.crush_invuln > 0 {
            self.fz.crush_invuln -= 1;
        }
        match self.fz.machine_sub {
            0 => {
                // ROM $19E90 sub0 (v176: runs here
                // in every phase from spawn): stir +1
                // ($19EA2) every sub0 frame
                // including the transition frame,
                // then sub2 pair selection runs
                // next frame ($19EA8). Wait is on
                // camera $F700 >= $2450=9296
                // ($19E96), not a player proxy.
                // ROM also gates the transition on
                // the PLC queue $F680 being empty
                // ($19E90); the guest PLC is
                // instant, so no queue is modelled.
                self.rng = self.rng.wrapping_add(1);
                if cam_x >= 9296 {
                    self.fz.machine_sub = 2;
                    self.fz.active_orb = -1;
                    // Crush starts: hits_left mirror
                    // switches intro -> machine.
                    self.hits_left = self.fz.machine_hits;
                }
            }
            2 => {
                if self.fz.active_orb < 0 {
                    // Random orb pair (table $19FD6):
                    // active/inactive adjacent orbs.
                    let r = (self.next_rng() & 12) as usize;
                    const PAIRS: [(i8, i8); 4] =
                        [(0, 1), (1, 2), (2, 3), (3, 0)];
                    let (act, inact) = PAIRS[r / 4];
                    self.fz.active_orb = act;
                    self.fz.orb_state[act as usize] = 1;
                    self.fz.orb_state[inact as usize] = 2;
                    self.fz.crush_invuln = 0;
                    self.pending_sfx = 0xB7;
                }
                self.update_orbs();
                // Cycle ends when the active orb has
                // clamped and the inactive returned.
                let act = self.fz.active_orb as usize;
                if self.fz.orb_state[act] == 0 {
                    let mut busy = false;
                    let mut i = 0;
                    while i < 4 {
                        if self.fz.orb_state[i] == 2
                            && self.fz.orb_off[i] != 0
                        {
                            busy = true;
                        }
                        i += 1;
                    }
                    if !busy {
                        if self.fz.machine_hits == 0 {
                            // Defeat: main to (9664,1340).
                            self.fz.machine_sub = 6;
                            self.fz.main_x = 9664 * 256;
                            self.fz.main_y = 1340 * 256;
                            self.xvel = 0;
                            self.yvel = 0;
                            self.score_pending = true;
                        } else {
                            self.fz.machine_sub = 4;
                            self.fz.elec_spawned = false;
                            self.fz.timer = 0;
                        }
                    }
                }
            }
            4 => {
                // Electric phase: $86 spawns 4 orbs
                // once, sfx $B1 every 16f; when all
                // orbs are gone, back to crush.
                if !self.fz.elec_spawned {
                    self.fz.elec_spawned = true;
                    let mut idx = 0;
                    while idx < 4 {
                        let rand =
                            (self.next_rng() & 31) as i32 - 16;
                        let target =
                            9592 - 79 * idx + rand;
                        self.fz.elec.push(ElecOrb {
                            x: 9624 * 256,
                            y: 1340 * 256,
                            xvel: 0,
                            yvel: 0,
                            state: 0,
                            timer: 180,
                            target_x: target,
                        });
                        idx += 1;
                    }
                }
                self.fz.timer += 1;
                if self.fz.timer % 16 == 0 {
                    self.pending_sfx = 0xB1;
                }
                self.update_elec(player_x);
                if self.fz.elec.is_empty() {
                    self.fz.machine_sub = 2;
                    self.fz.active_orb = -1;
                }
            }
            6 => {
                // Defeat fall to y1436, then flee east.
                self.fz.main_y += self.yvel;
                self.yvel += 16;
                if self.fz.main_y >= 1436 * 256 {
                    self.fz.main_y = 1436 * 256;
                    self.fz.machine_sub = 8;
                    self.xvel = 256;
                    self.yvel = -256;
                }
            }
            8 => {
                // Flee east (ROM $1A074): move first,
                // vy+=$10, bounce vy=-64 at y>=1443,
                // then vx by Sonic distance dx:
                // <0:1280, <112:1024, <120:768,
                // <128:512, <136:384, <144:256,
                // <200:128, else 0. Applies next frame.
                self.fz.main_x += self.xvel;
                self.fz.main_y += self.yvel;
                self.yvel += 16;
                if self.fz.main_y >= 1443 * 256 {
                    self.yvel = -64;
                }
                let dx = (self.fz.main_x - player_x) >> 8;
                self.xvel = if dx < 0 {
                    1280
                } else if dx < 112 {
                    1024
                } else if dx < 120 {
                    768
                } else if dx < 128 {
                    512
                } else if dx < 136 {
                    384
                } else if dx < 144 {
                    256
                } else if dx < 200 {
                    128
                } else {
                    0
                };
                if self.fz.main_x >= 9904 * 256 {
                    self.fz.main_x = 9904 * 256;
                    self.xvel = 576;
                    self.yvel = -1216;
                    self.fz.machine_sub = 10;
                }
            }
            10 => {
                self.fz.main_x += self.xvel;
                if self.fz.main_x >= 9952 * 256 {
                    self.fz.main_x = 9952 * 256;
                    self.xvel = 0;
                }
                self.fz.main_y += self.yvel;
                self.yvel += 52;
                if self.yvel > 0
                    && self.fz.main_y >= 1426 * 256
                {
                    self.fz.main_y = 1426 * 256;
                    self.yvel = -384;
                    self.fz.machine_hits = 1;
                    self.hits_left = 1;
                    self.fz.machine_sub = 12;
                }
            }
            12 => {
                // Eggman emerge: rise, col $0F at
                // y<1348, then final flee.
                self.fz.main_y += self.yvel;
                if self.fz.main_y < 1348 * 256 {
                    self.fz.machine_sub = 14;
                    self.xvel = 384;
                    self.yvel = -24;
                }
            }
            _ => {
                self.fz.main_x += self.xvel;
                self.fz.main_y += self.yvel;
                if self.fz.main_x >= 10496 * 256 {
                    self.state = BOSS_DONE;
                }
            }
        }
        // Boss x/y is the $82 intro body while
        // phase < 2 (touch/render), the machine
        // main once phase 2, and the emerged
        // Eggman (sub >= 12) even if defeat beat
        // the piston. Machine geometry always
        // lives in fz.main_x/main_y.
        if self.fz.phase == 2 || self.fz.machine_sub >= 12 {
            self.x = self.fz.main_x;
            self.y = self.fz.main_y;
            self.anchor_x = self.x;
            self.anchor_y = self.y;
        }
    }

    fn update_orbs(&mut self) {
        // $84 orbs: active moves 2px/f toward centre
        // (extra 1px/f when machine hits == 0), clamp
        // 160px; inactive returns 2.5px/f while
        // |off|>16, then 0.5px/f. Main part follows
        // the active orb (x=orb_x, y=orb_y-10 lower /
        // +14 upper, ROM $1A502).
        let mut i = 0;
        while i < 4 {
            let lower = i < 2;
            let dir: i32 = if lower { -1 } else { 1 };
            match self.fz.orb_state[i] {
                1 => {
                    let step = if self.fz.machine_hits == 0 {
                        3 * 256
                    } else {
                        2 * 256
                    };
                    self.fz.orb_off[i] += dir * step;
                    if self.fz.orb_off[i].abs() >= 160 * 256 {
                        self.fz.orb_off[i] = dir * 160 * 256;
                        self.fz.orb_state[i] = 0;
                    }
                }
                2 => {
                    let off = self.fz.orb_off[i];
                    if off != 0 {
                        let step = if off.abs() > 16 * 256 {
                            640
                        } else {
                            128
                        };
                        if off.abs() <= step {
                            self.fz.orb_off[i] = 0;
                            self.fz.orb_state[i] = 0;
                        } else if off > 0 {
                            self.fz.orb_off[i] -= step;
                        } else {
                            self.fz.orb_off[i] += step;
                        }
                    } else {
                        self.fz.orb_state[i] = 0;
                    }
                }
                _ => (),
            }
            i += 1;
        }
        if self.fz.active_orb >= 0 {
            let act = self.fz.active_orb as usize;
            let (ox, oy) = self.fz.orb_pos(act);
            self.fz.main_x = ox;
            self.fz.main_y =
                oy + if act < 2 { -10 * 256 } else { 14 * 256 };
        }
    }

    fn update_elec(&mut self, player_x: i32) {
        let mut i = 0;
        while i < self.fz.elec.len() {
            let mut delete = false;
            {
                let o = &mut self.fz.elec[i];
                if o.state == 0 {
                    // Move to target: vx=(target-x)<<4.
                    if o.xvel == 0 {
                        o.xvel =
                            (o.target_x - (o.x >> 8)) << 4;
                    }
                    o.x += o.xvel;
                    let reached = (o.xvel > 0
                        && (o.x >> 8) >= o.target_x)
                        || (o.xvel < 0
                            && (o.x >> 8) <= o.target_x)
                        || o.xvel == 0;
                    if reached {
                        o.x = o.target_x * 256;
                        o.xvel = 0;
                        o.state = 1;
                        o.timer = 180;
                    }
                } else {
                    // Homing: vx = Sonic_x - orb_x
                    // (velocity units), vy=$140 down.
                    o.xvel = (player_x >> 8) - (o.x >> 8);
                    o.yvel = 0x140;
                    o.x += o.xvel;
                    o.y += o.yvel;
                    o.timer -= 1;
                    if o.timer <= 0 || o.y >= 1504 * 256 {
                        delete = true;
                    }
                }
            }
            if delete {
                self.fz.elec.remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// FZ crush hit (ROM $19F2E): Sonic standing on
    /// the machine top (d1=43, top=main_y-20) curled
    /// is thrown vx=+-$300 away from centre; if crush
    /// invuln is 0, machine hits--, invuln 100,
    /// sfx $AC. Returns the vx to apply, or None.
    /// Caller verifies standing-on-top geometry.
    pub fn fz_crush_hit(
        &mut self,
        player_x: i32,
        curled: bool,
    ) -> Option<i32> {
        if self.zone != ZONE_FZ
            || !self.machine_active
            || self.fz.machine_sub != 2
        {
            return None;
        }
        // ROM $19F50: addq.w #7,$F636.w (high word)
        // on every standing-on-top frame, curled or
        // not (caller verified standing geometry).
        self.rng = self.rng.wrapping_add(7 << 16);
        if !curled {
            return None;
        }
        let vx = if player_x >= self.fz.main_x {
            0x300
        } else {
            -0x300
        };
        if self.fz.crush_invuln == 0
            && self.fz.machine_hits > 0
        {
            self.fz.machine_hits -= 1;
            self.hits_left = self.fz.machine_hits;
            self.fz.crush_invuln = 100;
            self.pending_sfx = 0xAC;
        }
        Some(vx)
    }

    /// Solid boxes the caller must resolve (x, top, d1,
    /// bottom in px): SYZ idle $76 blocks; FZ piston
    /// platform, $84 orb pillars (d1=43, top=orb_y-97),
    /// $86 base (9624,1340 d1=19 top1323), machine
    /// crush top (d1=43, top=main_y-20) and machine
    /// body (d1=27, top=main_y-113, bottom=main_y+112).
    /// Every SolidObject ($F9D6) call in the $85/$84/
    /// $86/$83 routines, re-decoded v170 batch4:
    /// $85 main sub2 crush only (d1=43 d2=20 d3=20 at
    /// $19F2E, while $32>=0); $85 defeat subs 6/8/10
    /// fall through $1A166 (d1=27 d2=112 d3=113, gated
    /// sub<12 there) -- subs 0 wait, 2 crush and 4
    /// electric have NO tall body box, and subs 12/14
    /// return before it; $84 orbs routine2/4 always
    /// (d1=43 d2=96 d3=97); $86 base routine2/4/6
    /// (d1=19 d2=8 d3=17) until it deletes itself
    /// when the parent sub reaches 6 ($1A838); $83
    /// piston platform (phase 1). $76 routine2
    /// ($19704): idle ($29==$28) solid d1=27 d2=16
    /// d3=17 with no boss-state check -- idle blocks
    /// stay solid through defeat/retreat; exploded/
    /// carried ($29!=$28) are never solid. The caller
    /// must therefore resolve solids in every boss
    /// state, not just BOSS_FIGHT.
    pub fn solids(&self) -> Vec<(i32, i32, i32, i32)> {
        let mut out: Vec<(i32, i32, i32, i32)> = Vec::new();
        // Pre-spawn absence (v173): SYZ blocks exist
        // from camx>=10944, FZ solids from boss
        // activation; neither before.
        if self.zone == ZONE_SYZ && self.blocks_active {
            let mut i = 0;
            while i < 10 {
                if self.blocks[i].state == 0 {
                    out.push((
                        self.blocks[i].x >> 8,
                        1393,
                        27,
                        1426,
                    ));
                }
                i += 1;
            }
        }
        if self.zone == ZONE_FZ && self.activated {
            if self.fz.phase == 1 && self.fz.piston_active {
                // Platform x=8448-(8-frame)*16,
                // d1=11+(8-frame)*16, top 1471.
                let f = self.fz.piston_frame as i32;
                out.push((
                    8448 - (8 - f) * 16,
                    1471,
                    11 + (8 - f) * 16,
                    1504,
                ));
            }
            // $84/$86/crush/tall solids exist from
            // $85 spawn in every phase (v176): $84
            // routine2/4 and $86 routine2 solid
            // always ($1A524/$1A86C), crush top
            // sub2 only, tall box subs6/8/10 only.
            if self.machine_active {
                let mut i = 0;
                while i < 4 {
                    let (ox, oy) = self.fz.orb_pos(i);
                    out.push((
                        ox >> 8,
                        (oy >> 8) - 97,
                        43,
                        (oy >> 8) + 96,
                    ));
                    i += 1;
                }
                // $86 base deletes itself at parent
                // sub 6 ($1A838); solid before that.
                if self.fz.machine_sub < 6 {
                    out.push((9624, 1323, 19, 1348));
                }
                if self.fz.machine_sub == 2 {
                    out.push((
                        self.fz.main_x >> 8,
                        (self.fz.main_y >> 8) - 20,
                        43,
                        (self.fz.main_y >> 8) + 20,
                    ));
                }
                // Tall body box only in the defeat
                // subs 6/8/10 via $1A166; never during
                // wait/crush/electric (0/2/4).
                if self.fz.machine_sub == 6
                    || self.fz.machine_sub == 8
                    || self.fz.machine_sub == 10
                {
                    out.push((
                        self.fz.main_x >> 8,
                        (self.fz.main_y >> 8) - 113,
                        27,
                        (self.fz.main_y >> 8) + 112,
                    ));
                }
            }
        }
        out
    }

    /// `floor` holds a FindFloor distance per live
    /// flame (aligned with `flames`, probed by the
    /// caller at flame x, y+8; negative = embedded /
    /// contact). Empty/short = no floor contact.
    pub fn update_with_floor(
        &mut self,
        player_x: i32,
        cam_x: i32,
        cam_y: i32,
        floor: &[i32],
    ) {
        // ROM DynScrResize $6D6C boss spawn thresholds
        // (camera $F700/$F704; v173 lane C decode):
        // GHZ $6EB0 camx>=10592; MZ $70B0 camx>=6128;
        // SYZ $71D0 camx>=11264 ($76 blocks earlier
        // at camx>=10944, $71B8); LZ $6F2E camx>=7344
        // and camy<1536 (boss sub0 then waits Sonic
        // x>=7584); SLZ $7132 camx>=8192. Boss music
        // ($8C at the DynScr site) coincides: caller
        // keys it to BOSS_FIGHT entry, which is the
        // spawn frame except MZ entry travel. FZ
        // (v174 lane C): $82 intro spawns camx>=8032
        // ($729A, SBZ2; guest FZ load cam8352), $85
        // machine camx>=8960 ($72F6), neither writes
        // music -- FZ keeps $8D throughout.
        // MZ keeps its ROM entry travel in
        // BOSS_ENTER; other zones run sub-state
        // entry inside BOSS_FIGHT (ROM collision is
        // live from init, and caller touch/hazard
        // are BOSS_FIGHT-gated).
        if self.zone == ZONE_SYZ && cam_x >= 10944 {
            self.blocks_active = true;
        }
        if !self.activated {
            let spawned = match self.zone {
                ZONE_GHZ => cam_x >= 10592,
                ZONE_MZ => cam_x >= 6128,
                ZONE_SYZ => cam_x >= 11264,
                ZONE_LZ | ZONE_SBZ => {
                    cam_x >= 7344 && cam_y < 1536
                }
                ZONE_SLZ => cam_x >= 8192,
                ZONE_FZ => cam_x >= 8032,
                _ => player_x >= self.arena_left - 320 * 256,
            };
            if !spawned {
                return;
            }
            self.activated = true;
            if self.zone != ZONE_SYZ {
                self.blocks_active = true;
            }
        }
        // FZ $85 machine spawn latch (camx>=8960).
        if self.zone == ZONE_FZ && cam_x >= 8960 {
            self.machine_active = true;
        }
        // ROM $85 sub0 RNG stir + crush advance
        // run in update_fz (v176 full concurrency:
        // machine executes from spawn in every
        // phase, stir frame = latch frame as the
        // pre-move cam_x lag matches ROM objects-
        // before-Deform; see fz-crush-spec.md).
        if self.invuln_timer > 0 {
            self.invuln_timer = self.invuln_timer - 1;
        }
        match self.state {
            BOSS_ENTER => {
                if self.zone == ZONE_MZ {
                    // ROM $18302: xvel -1px/f, yvel
                    // sin(angle+=2)>>2 (triangle approx,
                    // amplitude ~5px), to x6416.
                    self.swing_angle =
                        self.swing_angle.wrapping_add(2);
                    let a = self.swing_angle as i32;
                    let s = if a < 64 {
                        a * 4
                    } else if a < 192 {
                        512 - a * 4
                    } else {
                        a * 4 - 1024
                    };
                    self.xvel = -256;
                    self.yvel = s >> 2;
                    self.x += self.xvel;
                    self.y += self.yvel;
                    if self.x <= 6416 * 256 {
                        self.x = 6416 * 256;
                        self.xvel = 0;
                        self.yvel = 0;
                        self.phase = 0;
                        self.state = BOSS_FIGHT;
                        self.timer = 0;
                    }
                } else {
                    self.state = BOSS_FIGHT;
                    self.timer = 0;
                    self.update_fight(player_x, cam_x, floor);
                }
            }
            BOSS_FIGHT => {
                self.update_fight(player_x, cam_x, floor);
            }
            BOSS_DEFEATED => {
                // Defeat-wait, then explode-fall
                // (vy += $18/f) into the retreat.
                if self.timer > 0 {
                    self.timer = self.timer - 1;
                    if self.timer == 0 {
                        self.yvel = 0;
                        self.sub_timer = -38;
                    }
                } else {
                    self.sub_timer += 1;
                    if self.sub_timer < 0 {
                        self.yvel += 0x18;
                    } else if self.sub_timer == 0 {
                        self.yvel = 0;
                    } else if self.sub_timer >= 42 {
                        self.state = BOSS_RETREAT;
                        self.xvel = 1024;
                        self.yvel = -64;
                    }
                    self.y += self.yvel;
                    self.anchor_y = self.y;
                }
                if self.zone == ZONE_GHZ {
                    self.update_pendulum();
                }
                if self.zone == ZONE_SLZ {
                    self.update_spikes();
                }
            }
            BOSS_RETREAT => {
                // Flee vx=$400 vy=-$40 (ROM common).
                self.x += 1024;
                self.y -= 64;
                self.anchor_x = self.x;
                self.anchor_y = self.y;
                if self.zone == ZONE_GHZ {
                    self.update_pendulum();
                }
                if self.x > self.arena_right + 512 * 256 {
                    self.state = BOSS_DONE;
                }
            }
            _ => (),
        }
    }

    fn update_fight(
        &mut self,
        player_x: i32,
        cam_x: i32,
        floor: &[i32],
    ) {
        self.timer = self.timer.wrapping_add(1);
        match self.zone {
            ZONE_GHZ => self.update_ghz(),
            ZONE_SYZ => self.update_syz(player_x),
            ZONE_SLZ => self.update_slz(),
            ZONE_LZ | ZONE_SBZ => self.update_lz(player_x),
            ZONE_FZ => self.update_fz(player_x, cam_x),
            ZONE_MZ => {
                self.update_flames(floor);
                self.swing_angle =
                    self.swing_angle.wrapping_add(2);
                // ROM $73 fight $183AA, sub $28
                // cycle phase0..3 = move/wait/
                // move/wait. Move $183CA: settle
                // y556 at +-64, then xvel +-512
                // (phase0 west, phase2 east),
                // yvel256 decaying 4/f, bounds
                // x6192/6416 clamp -> wait with
                // yvel -+384. Wait $1849E: return
                // to y556, 80f timer (flame $74
                // spawn at y+24, hazard_pos),
                // then next move. Lava $14 spawn
                // timer $34 counted in lava_timer
                // (spawn itself residual).
                let home = 556 * 256;
                if self.phase % 2 == 0 {
                    if self.xvel == 0 {
                        if self.y != home {
                            self.yvel = if self.y < home {
                                64
                            } else {
                                -64
                            };
                            self.y += self.yvel;
                            if (self.y - home).abs() < 64 {
                                self.y = home;
                            }
                        } else {
                            self.xvel = if self.phase == 0 {
                                -512
                            } else {
                                512
                            };
                            self.yvel = 256;
                        }
                    } else {
                        // Hit flash freeze (ROM
                        // $183FE): while $3E>=24
                        // no move / yvel decay;
                        // lava timer still counts.
                        if self.invuln_timer < 24 {
                            self.x += self.xvel;
                            self.y += self.yvel;
                            self.yvel -= 4;
                        }
                        self.lava_timer -= 1;
                        if self.lava_timer < 0 {
                            self.lava_timer = 64
                                + (self.timer & 31) as i16;
                        }
                        let bound = if self.xvel < 0 {
                            self.x <= 6192 * 256
                        } else {
                            self.x >= 6416 * 256
                        };
                        if bound {
                            self.x = if self.xvel < 0 {
                                6192 * 256
                            } else {
                                6416 * 256
                            };
                            self.xvel = 0;
                            self.yvel = if self.y < home {
                                384
                            } else {
                                -384
                            };
                            self.phase =
                                (self.phase + 1) % 4;
                            self.wait_timer = 0;
                        }
                    }
                } else {
                    self.x += self.xvel;
                    self.y += self.yvel;
                    if (self.yvel > 0 && self.y >= home)
                        || (self.yvel < 0 && self.y <= home)
                    {
                        self.y = home;
                        if self.yvel != 0 {
                            self.yvel = 0;
                            self.wait_timer = 80;
                            // Flame $74 spawn (ROM
                            // $184C6): boss x,
                            // y+24, subtype1,
                            // sfx $AE (caller).
                            self.flames.push(Flame::new(
                                self.x,
                                self.y + 24 * 256,
                            ));
                            self.flame_spawned = true;
                            self.sync_flame_mirror();
                        }
                    }
                    if self.yvel == 0 && self.wait_timer > 0 {
                        self.wait_timer -= 1;
                        if self.wait_timer == 0 {
                            self.phase =
                                (self.phase + 1) % 4;
                        }
                    }
                }
            }
            _ => (),
        }
    }
}

// ---- Dynamic level events -----------------------------------
//
// As Sonic crosses trigger x positions the original resizes
// level boundaries (boss arenas lock the camera, water level
// changes, bottom boundary drops). Events are data: the
// caller supplies the table (from ROM-derived constants when
// available, synthetic in tests) and applies fired events.

pub struct LevelEvent {
    pub trigger_x: i32, // pixels
    pub new_left: i32,  // -1 = unchanged; pixels
    pub new_right: i32,
    pub new_top: i32,
    pub new_bottom: i32,
    pub new_water: i32, // -1 = unchanged
    pub fired: bool,
}

impl LevelEvent {
    pub fn new(trigger_x: i32) -> LevelEvent {
        LevelEvent {
            trigger_x: trigger_x,
            new_left: -1,
            new_right: -1,
            new_top: -1,
            new_bottom: -1,
            new_water: -1,
            fired: false,
        }
    }
}

// Check events against player x; returns index of first
// newly fired event, or -1. Call repeatedly until -1.
pub fn poll_level_events(events: &mut [LevelEvent], player_x_px: i32) -> i32 {
    let mut i: usize = 0;
    while i < events.len() {
        if !events[i].fired && player_x_px >= events[i].trigger_x {
            events[i].fired = true;
            return i as i32;
        }
        i = i + 1;
    }
    -1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progression_covers_19_levels() {
        let mut count = 0;
        let mut cur = Some((0u8, 0u8));
        while let Some((z, a)) = cur {
            assert_eq!(level_from_index(level_index(z, a)), Some((z, a)));
            count = count + 1;
            cur = next_level(z, a);
        }
        assert_eq!(count, 19);
        assert_eq!(level_index(ZONE_FZ, 0), 18);
        assert_eq!(engine_zone(ZONE_SBZ, 2), ZONE_LZ);
        assert_eq!(engine_zone(ZONE_SBZ, 1), ZONE_SBZ);
    }

    #[test]
    fn boss_dynscr_gating_v173() {
        // ROM DynScrResize thresholds (v173 lane C):
        // GHZ camx>=10592, SYZ blocks>=10944 /
        // boss>=11264, LZ camx>=7344+camy<1536.
        let mut ghz = Boss::new(ZONE_GHZ, 10592, 11264, 800);
        ghz.update_with_floor(11000 * 256, 10591, 0, &[]);
        assert!(!ghz.activated && ghz.state == BOSS_ENTER);
        ghz.update_with_floor(11000 * 256, 10592, 0, &[]);
        assert!(ghz.activated);
        let mut syz = Boss::new(ZONE_SYZ, 11264, 11936, 1400);
        assert!(syz.solids().is_empty());
        syz.update_with_floor(11000 * 256, 10944, 0, &[]);
        assert!(!syz.activated && syz.blocks_active);
        assert_eq!(syz.solids().len(), 10);
        syz.update_with_floor(11400 * 256, 11264, 0, &[]);
        assert!(syz.activated);
        let mut lz = Boss::new(ZONE_LZ, 7344, 8016, 1500);
        lz.update_with_floor(7600 * 256, 7344, 1536, &[]);
        assert!(!lz.activated);
        lz.update_with_floor(7600 * 256, 7344, 1535, &[]);
        assert!(lz.activated);
    }

    #[test]
    fn boss_waits_for_arena() {
        let mut boss = Boss::new(ZONE_SLZ, 8192, 8768, 735);
        let x0 = boss.x;
        for _ in 0..3600 {
            // Pre-spawn: camx below DynScr 8192 (v173).
            boss.update_with_floor(2800 * 256, 2800, 0, &[]);
        }
        assert_eq!(boss.state, BOSS_ENTER);
        assert_eq!(boss.x, x0);
        assert_eq!(boss.hits_left, 8);
        // Approaching the arena activates the entry.
        let mut frames = 0;
        while boss.state == BOSS_ENTER && frames < 600 {
            boss.update_with_floor(8200 * 256, 8192, 0, &[]);
            frames = frames + 1;
        }
        assert_eq!(boss.state, BOSS_FIGHT);
    }

    #[test]
    fn boss_fight_lifecycle() {
        let mut boss = Boss::new(ZONE_GHZ, 0, 640, 512);
        let mut frames = 0;
        while boss.state == BOSS_ENTER && frames < 600 {
            boss.update(320 * 256);
            frames = frames + 1;
        }
        assert_eq!(boss.state, BOSS_FIGHT);
        // 8 counted hits, invulnerability between.
        let mut hits = 0;
        let mut guard = 0;
        while boss.state == BOSS_FIGHT && guard < 10000 {
            if boss.hit() {
                hits = hits + 1;
            }
            boss.update(320 * 256);
            guard = guard + 1;
        }
        assert_eq!(hits, 8);
        assert_eq!(boss.state, BOSS_DEFEATED);
        guard = 0;
        while boss.state != BOSS_DONE && guard < 10000 {
            boss.update(320 * 256);
            guard = guard + 1;
        }
        assert_eq!(boss.state, BOSS_DONE);
    }

    #[test]
    fn boss_mz73_rom_entry_and_bounds() {
        // ROM $18230: spawn 6640,556, entry west
        // 1px/f to 6416, fight bounds 6192..6416.
        let mut boss = Boss::new(ZONE_MZ, 6144, 6720, 668);
        assert_eq!(boss.x, 6640 * 256);
        assert_eq!(boss.y, 556 * 256);
        assert_eq!(boss.hits_left, 8);
        let mut frames = 0;
        while boss.state == BOSS_ENTER && frames < 600 {
            boss.update(6300 * 256);
            frames = frames + 1;
        }
        assert_eq!(boss.state, BOSS_FIGHT);
        assert_eq!(boss.x, 6416 * 256);
        assert!(frames >= 220 && frames <= 230);
        let mut min_x = boss.x;
        let mut max_x = boss.x;
        for _ in 0..3600 {
            boss.update(6300 * 256);
            if boss.x < min_x {
                min_x = boss.x;
            }
            if boss.x > max_x {
                max_x = boss.x;
            }
        }
        assert_eq!(min_x, 6192 * 256);
        assert_eq!(max_x, 6416 * 256);
    }

    #[test]
    fn boss_mz_flame_and_hit_flash_v142() {
        // ROM $1849E/$186A4/$18364: flame spawns at
        // wait start (boss x, y+24), hovers 31f with
        // no collision, falls yvel+=$18/f, deletes
        // y>744; hit invuln 40, move frozen $3E>=24.
        let mut boss = Boss::new(ZONE_MZ, 6144, 6720, 668);
        assert_eq!(boss.flame_timer, -2);
        let mut guard = 0;
        while boss.flame_timer == -2 && guard < 3600 {
            boss.update(6300 * 256);
            guard = guard + 1;
        }
        assert!(guard < 3600);
        assert_eq!(boss.flame_timer, 30);
        assert_eq!(boss.flame_x, boss.x);
        assert_eq!(boss.flame_y, 580 * 256);
        // Hover: no hazard.
        assert_eq!(boss.hazard_pos().0, -10000 * 256);
        for _ in 0..31 {
            boss.update(6300 * 256);
        }
        // Falling now, hazard at flame pos.
        assert_eq!(boss.flame_timer, -1);
        assert!(boss.flame_y > 580 * 256);
        assert_eq!(boss.hazard_pos(), (boss.flame_x, boss.flame_y));
        let yvel0 = boss.flame_yvel;
        boss.update(6300 * 256);
        assert_eq!(boss.flame_yvel, yvel0 + 0x18);
        // Deletes past y744.
        guard = 0;
        while boss.flame_timer != -2 && guard < 300 {
            boss.update(6300 * 256);
            guard = guard + 1;
        }
        assert_eq!(boss.flame_timer, -2);
        // Hit: invuln 40 and move-phase freeze.
        guard = 0;
        while !(boss.phase % 2 == 0 && boss.xvel != 0) && guard < 3600 {
            boss.update(6300 * 256);
            guard = guard + 1;
        }
        assert!(boss.hit());
        assert_eq!(boss.invuln_timer, 40);
        let x0 = boss.x;
        for _ in 0..10 {
            boss.update(6300 * 256);
        }
        assert_eq!(boss.x, x0);
    }

    #[test]
    fn boss_stays_in_arena() {
        // SYZ $75 patrol 11272..11576 (entry from east);
        // Sonic column far west never triggers attack.
        let mut boss = Boss::new(ZONE_SYZ, 11232, 11808, 1340);
        let mut i = 0;
        while i < 3600 {
            boss.update(11000 * 256);
            if boss.state == BOSS_FIGHT && boss.sub == 2 {
                assert!(
                    boss.x >= 11272 * 256 - 320
                        && boss.x <= 11576 * 256 + 320
                );
            }
            i = i + 1;
        }
        assert_eq!(boss.sub, 2);
    }

    #[test]
    fn boss_touch_react_box_v164() {
        // ROM ReactToItem $1ADE6 + React_Sizes $1AE2E:
        // boss col $0F = 24x24, |dx| <= 32,
        // |dy| <= 24+obHeight-3 (35 curled h14,
        // 40 standing h19), inclusive.
        let boss = Boss::new(ZONE_MZ, 6144, 6720, 668);
        assert_eq!((boss.x, boss.y), (6640 * 256, 556 * 256));
        assert!(boss.touches(boss.x + 32 * 256, boss.y, 14));
        assert!(!boss.touches(boss.x + 33 * 256, boss.y, 14));
        assert!(boss.touches(boss.x, boss.y + 35 * 256, 14));
        assert!(!boss.touches(boss.x, boss.y + 36 * 256, 14));
        assert!(boss.touches(boss.x, boss.y + 40 * 256, 19));
        assert!(!boss.touches(boss.x, boss.y + 41 * 256, 19));
        // dy33 curled now touches; old 28 box missed it.
        assert!(boss.touches(boss.x, boss.y + 33 * 256, 14));
    }

    #[test]
    fn boss_bounce_and_hit_condition_v169() {
        // ROM $1AF40: vx,vy = (-v)>>1 both axes.
        assert_eq!(boss_bounce(0, 0x800), (0, -0x400));
        assert_eq!(boss_bounce(0x400, 0x400), (-0x200, -0x200));
        assert_eq!(boss_bounce(-0x680, -0x400), (0x340, 0x200));
        assert_eq!(boss_bounce(0, 0), (0, 0));
        // ROM $1AF30: invincible or curled only; an
        // uncurled jump does not count.
        assert!(boss_hit_counts(true, false));
        assert!(boss_hit_counts(false, true));
        assert!(boss_hit_counts(true, true));
        assert!(!boss_hit_counts(false, false));
    }

    #[test]
    fn boss_hazard_boxes_and_fz_hits_v169() {
        // FZ $21=$10=16; generic bosses 8.
        assert_eq!(Boss::new(ZONE_FZ, 0, 640, 512).hits_left, 16);
        assert_eq!(Boss::new(ZONE_GHZ, 0, 640, 512).hits_left, 8);
        // LZ/SBZ3: no attachment hazard (sprite-only
        // children, ROM $18170/$181BE).
        assert_eq!(Boss::new(ZONE_LZ, 0, 640, 512).hazard(), None);
        assert_eq!(Boss::new(ZONE_SBZ, 0, 640, 512).hazard(), None);
        // Per-attachment React half-extents: GHZ ball
        // 20x20 (|dx|<=28, |dy|<=17+h), SYZ spike
        // 4x16 (12, 13+h), SLZ spike / MZ flame 8x8
        // (16, 5+h).
        // GHZ ball exists only after $48 spawns at the
        // end of the entry leg (v170 lane B s4).
        let mut ghz = Boss::new(ZONE_GHZ, 0, 640, 512);
        assert_eq!(ghz.hazard(), None);
        ghz.pend_spawned = true;
        let (_, _, hw, hh) = ghz.hazard().unwrap();
        assert_eq!((hw, hh), (20, 20));
        let syz = Boss::new(ZONE_SYZ, 11232, 11808, 1340);
        let (_, _, hw, hh) = syz.hazard().unwrap();
        assert_eq!((hw, hh), (4, 16));
        // SLZ: no spike, no hazard (triangle deleted).
        let mut slz = Boss::new(ZONE_SLZ, 8192, 8768, 735);
        assert_eq!(slz.hazard(), None);
        slz.spikes.push(SlzSpike {
            x: 8400 * 256,
            y: 600 * 256,
            xvel: 0,
            yvel: 0,
            state: 0,
            side: 0,
            seesaw: 0,
            timer: 0,
            fragments: false,
        });
        let (_, _, hw, hh) = slz.hazard().unwrap();
        assert_eq!((hw, hh), (8, 8));
        // FZ: no triangle hazard; electric orbs only.
        assert_eq!(
            Boss::new(ZONE_FZ, 8320, 9312, 1471).hazard(),
            None
        );
        let mut mz = Boss::new(ZONE_MZ, 6144, 6720, 668);
        assert_eq!(mz.hazard(), None); // flame inactive
        let mut fl = Flame::new(6300 * 256, 600 * 256);
        fl.timer = -1; // falling: collision $8B set
        mz.flames.push(fl);
        let (_, _, hw, hh) = mz.hazard().unwrap();
        assert_eq!((hw, hh), (8, 8));
    }

    #[test]
    fn boss_ghz_pendulum_v169() {
        // ROM $48: angle $4080, vel -$200 +-8/f,
        // chain 0->32, ball dist ->96, pivot
        // boss_y+chain, period 256f.
        let mut boss = Boss::new(ZONE_GHZ, 0, 640, 512);
        assert_eq!(boss.pend_angle, 0x4080);
        assert_eq!(boss.pend_vel, -0x200);
        let mut guard = 0;
        while boss.state == BOSS_ENTER && guard < 600 {
            boss.update(320 * 256);
            guard = guard + 1;
        }
        assert_eq!(boss.state, BOSS_FIGHT);
        // $48 spawns when the entry leg reaches x10752
        // (descend 64f + west 256f), chain extends
        // during the first 120f wait.
        let mut guard = 0;
        while !boss.pend_spawned && guard < 600 {
            boss.update(320 * 256);
            guard += 1;
        }
        assert!(boss.pend_spawned);
        assert_eq!(boss.anchor_x, 10752 * 256);
        // Spawn frame already stepped the chain once.
        for _ in 0..31 {
            boss.update(320 * 256);
        }
        assert_eq!(boss.chain_len, 32);
        assert_eq!(boss.ball_dist, 32);
        for _ in 0..64 {
            boss.update(320 * 256);
        }
        assert_eq!(boss.ball_dist, 96);
        // Ball stays on the r96 arc below the pivot
        // (angle byte past 128 at the extremes gives
        // a slightly negative sin, as in ROM):
        // |x-boss_x| <= 96 over a full 256f period.
        let mut min_byte = 255;
        let mut max_byte = 0;
        for _ in 0..256 {
            boss.update(320 * 256);
            let (hx, hy, _, _) = boss.hazard().unwrap();
            assert!(hy >= boss.y + 24 * 256);
            assert!(hy <= boss.y + 128 * 256);
            assert!((hx - boss.x).abs() <= 96 * 256);
            let byte = (boss.pend_angle >> 8) & 0xFF;
            if byte < min_byte {
                min_byte = byte;
            }
            if byte > max_byte {
                max_byte = byte;
            }
        }
        // Angle byte sweeps ~1.5..129.5 (ROM sim).
        assert!(min_byte <= 4 && max_byte >= 125);
    }

    #[test]
    fn boss_mz_flame_split_spread_respawn_v169() {
        // ROM $74 (lane B s3.2): floor contact splits
        // +- $A0, stationary $29=103 flames spawn at
        // 16px boundaries, east spreader expires past
        // x6464, west spreader falls/respawns at its
        // last spawn x (split y), $29=3 deletes on the
        // third floor contact.
        let mut boss = Boss::new(ZONE_MZ, 6144, 6720, 668);
        boss.state = BOSS_FIGHT;
        boss.phase = 1;
        boss.y = 556 * 256;
        boss.yvel = 0;
        boss.wait_timer = 10000;
        let mut fl = Flame::new(6416 * 256, 676 * 256);
        fl.timer = -1;
        fl.yvel = 0x100;
        boss.flames.push(fl);
        // Contact (dist<0) -> split next frame.
        boss.update_with_floor(6300 * 256, i32::MAX / 2, 0, &[-1]);
        assert_eq!(boss.flames[0].state, FLAME_SPLIT);
        boss.update_with_floor(6300 * 256, i32::MAX / 2, 0, &[-1, -1]);
        assert_eq!(boss.flames.len(), 2);
        assert_eq!(boss.flames[0].xvel, 0xA0);
        assert_eq!(boss.flames[1].xvel, -0xA0);
        // Split y-=2 from the contact-frame y (676 +
        // 280/256 fall step).
        assert_eq!(boss.flames[0].y, 674 * 256 + 280);
        assert_eq!(boss.flames[0].timer, 3);
        // Spread on a floor: stationary flames appear
        // at 16px boundaries with timer 103.
        let mut saw_stationary = false;
        for _ in 0..200 {
            let probes = vec![-1; boss.flames.len()];
            boss.update_with_floor(6300 * 256, i32::MAX / 2, 0, &probes);
            for f in boss.flames.iter() {
                if f.state == FLAME_STATIONARY && f.timer > 90 {
                    saw_stationary = true;
                    assert!(f.hazardous());
                }
            }
            if saw_stationary {
                break;
            }
        }
        assert!(saw_stationary);
        // East spreader past 6464 expires stationary.
        let mut boss2 = Boss::new(ZONE_MZ, 6144, 6720, 668);
        boss2.state = BOSS_FIGHT;
        boss2.phase = 1;
        boss2.y = 556 * 256;
        boss2.wait_timer = 10000;
        let mut east = Flame::new(6465 * 256, 674 * 256);
        east.state = FLAME_SPREAD;
        east.xvel = 0xA0;
        east.timer = 3;
        boss2.flames.push(east);
        boss2.update_with_floor(6300 * 256, i32::MAX / 2, 0, &[-1]);
        assert_eq!(boss2.flames[0].state, FLAME_STATIONARY);
        // West spreader: fall, respawn at spawn_x,
        // timer 3 -> 2 -> 1 -> delete on 3rd contact.
        let mut west = Flame::new(6200 * 256, 674 * 256);
        west.state = FLAME_SPREAD;
        west.xvel = -0xA0;
        west.timer = 3;
        west.spawn_x = 6256;
        west.spawn_y = 674;
        boss2.flames.clear();
        boss2.flames.push(west);
        for expect_timer in [2, 1] {
            boss2.update_with_floor(6300 * 256, i32::MAX / 2, 0, &[10]); // ran off
            assert_eq!(boss2.flames[0].state, FLAME_FALL);
            boss2.update_with_floor(6300 * 256, i32::MAX / 2, 0, &[-1]); // contact
            assert_eq!(boss2.flames[0].state, FLAME_SPREAD);
            assert_eq!(boss2.flames[0].timer, expect_timer);
            // Respawned at spawn_x (then one spread step).
            assert_eq!(boss2.flames[0].x, 6256 * 256 - 0xA0);
            assert_eq!(boss2.flames[0].y, 674 * 256);
        }
        boss2.update_with_floor(6300 * 256, i32::MAX / 2, 0, &[10]);
        boss2.update_with_floor(6300 * 256, i32::MAX / 2, 0, &[-1]);
        assert!(boss2.flames.is_empty());
        // Stationary life 103 then expire (no hazard).
        let mut st = Flame::new(6300 * 256, 674 * 256);
        st.state = FLAME_STATIONARY;
        st.timer = 103;
        boss2.flames.push(st);
        for _ in 0..103 {
            boss2.update_with_floor(6300 * 256, i32::MAX / 2, 0, &[-1]);
        }
        assert_eq!(boss2.flames[0].state, FLAME_EXPIRE);
        assert!(!boss2.flames[0].hazardous());
        assert_eq!(boss2.flames[0].y, 670 * 256);
    }

    #[test]
    fn boss_ghz_patrol_wait_move_v170() {
        // ROM $17700: descend to 824, west to 10752
        // (anchor y760 with the guest spawn), wait
        // 120f, first move 127f at vx-64, then
        // wait64/move63 at vx+-256: patrol
        // x10720..10784, display bob +-4.
        let mut boss =
            Boss::new(ZONE_GHZ, 10592, 11168, 925);
        let mut guard = 0;
        while boss.sub != 4 && guard < 600 {
            boss.update(10600 * 256);
            guard += 1;
        }
        assert_eq!(boss.anchor_x, 10752 * 256);
        assert_eq!(boss.anchor_y, 800 * 256);
        assert!(boss.pend_spawned);
        let mut min_x = boss.x;
        let mut max_x = boss.x;
        for _ in 0..2000 {
            boss.update(10600 * 256);
            min_x = min_x.min(boss.x);
            max_x = max_x.max(boss.x);
            assert!((boss.y - boss.anchor_y).abs() <= 4 * 256);
        }
        assert!(min_x >= 10719 * 256 && min_x <= 10721 * 256);
        assert!(max_x >= 10783 * 256 && max_x <= 10785 * 256);
    }

    #[test]
    fn boss_syz_column_attack_v170() {
        // ROM $190EE/$195F6/$19692: column trigger,
        // snap, descent to 1366, spike_c to 154
        // (dy38), hazard OFF at bottom with block,
        // timer50, rise to 1218, hazard back on at
        // timer-30, latch $FF; second attack on the
        // same column is the no-block attack (hazard
        // stays ON, rise vy-1024, timer8).
        let mut boss =
            Boss::new(ZONE_SYZ, 11232, 11808, 1340);
        boss.activated = true;
        boss.blocks_active = true;
        boss.state = BOSS_FIGHT;
        boss.sub = 2;
        boss.anchor_x = 11406 * 256;
        boss.anchor_y = 1242 * 256;
        boss.x = boss.anchor_x;
        boss.y = boss.anchor_y;
        boss.facing = true;
        // $76 blocks solid top 1393, no hazard.
        assert_eq!(boss.solids().len(), 10);
        assert_eq!(boss.solids()[4], (11408, 1393, 27, 1426));
        boss.update(11408 * 256);
        assert_eq!(boss.sub, 4);
        assert_eq!(boss.anchor_x, 11408 * 256);
        assert_eq!(boss.block_col, 4);
        let mut guard = 0;
        while boss.sub2 != 2 && guard < 200 {
            boss.update(11408 * 256);
            guard += 1;
        }
        assert_eq!(boss.anchor_y, 1366 * 256);
        assert_eq!(boss.spike_c, 154);
        assert_eq!(
            boss.hazard(),
            None,
            "spike hazard off during block bottom"
        );
        assert_eq!(boss.blocks[4].state, 1);
        assert_eq!(boss.sub_timer, 50);
        guard = 0;
        while boss.sub != 2 && guard < 600 {
            boss.update(11408 * 256);
            guard += 1;
        }
        assert_eq!(boss.sub, 2);
        assert_eq!(boss.latch, 0xFF);
        assert!(!boss.spike_off);
        assert_eq!(boss.blocks[4].state, 2);
        assert_eq!(boss.solids().len(), 9);
        // No-block second attack on column 4.
        boss.latch = 0;
        boss.anchor_x = 11406 * 256;
        boss.anchor_y = 1242 * 256;
        boss.facing = true;
        boss.spike_c = 0;
        boss.update(11408 * 256);
        assert_eq!(boss.sub, 4);
        assert_eq!(boss.block_col, -1);
        guard = 0;
        while boss.sub2 != 2 && guard < 200 {
            boss.update(11408 * 256);
            guard += 1;
        }
        assert!(boss.hazard().is_some());
        assert_eq!(boss.sub_timer, 0);
        boss.update(11408 * 256); // wait underflow
        assert_eq!(boss.sub2, 4);
        assert_eq!(boss.yvel, -1024);
    }

    #[test]
    fn boss_slz_patrol_drop_spike_v170() {
        // ROM $188B8/$18CCE: entry to 8480, patrol
        // 8200..8504 at 2px/f, alignment drop at
        // 8412 (seesaw 8452-40), 40f pause, one spike
        // per seesaw, fall to surface 677, rest 240f,
        // tilt launch diff2 vy-$960 vx+$F4 (west),
        // flight boss-hit box, rest expiry fragments,
        // Sonic launch vy=-spike_vy halved at tilt1.
        let mut boss =
            Boss::new(ZONE_SLZ, 8192, 8768, 735);
        let xs = [8252, 8352, 8452];
        let mut i = 0;
        while i < 3 {
            boss.seesaws[i] = SeesawInfo {
                present: true,
                x: xs[i],
                y: 724,
                tilt: 0,
                target: 0,
                standing: false,
                sonic_vy: 0,
            };
            i += 1;
        }
        let mut guard = 0;
        while boss.spikes.is_empty() && guard < 600 {
            boss.update(8200 * 256);
            guard += 1;
        }
        assert_eq!(
            boss.spikes.len(),
            1,
            "sub {} x {} guard {}",
            boss.sub,
            boss.x >> 8,
            guard
        );
        assert_eq!(boss.spikes[0].seesaw, 2);
        assert_eq!(boss.spikes[0].x, 8412 * 256);
        assert_eq!(boss.sub, 4);
        // Fall to rest on the west surface.
        guard = 0;
        while boss.spikes[0].state != 1 && guard < 200 {
            boss.update(8200 * 256);
            guard += 1;
        }
        assert_eq!(boss.spikes[0].y, 677 * 256);
        assert_eq!(boss.spikes[0].side, 2);
        assert_eq!(boss.spikes[0].timer, 240);
        // Tilt away (target 0, diff 2): launch east.
        boss.seesaws[2].target = 0;
        boss.spikes[0].side = 2;
        boss.update(8200 * 256);
        assert_eq!(boss.spikes[0].state, 2);
        assert!(boss.spikes[0].yvel <= -0x8F0); // -$960 + flight gravity
        assert_eq!(boss.spikes[0].xvel, 0xF4);
        // Flight into the boss box: counted hit.
        boss.spikes[0].x = boss.x;
        boss.spikes[0].y = boss.y;
        boss.update(8200 * 256);
        assert_eq!(boss.hits_left, 7);
        assert_eq!(boss.spikes[0].state, 3);
        // Rest expiry fragments.
        boss.spikes.clear();
        boss.spikes.push(SlzSpike {
            x: 8212 * 256,
            y: 677 * 256,
            xvel: 0,
            yvel: 0,
            state: 1,
            side: 2,
            seesaw: 0,
            timer: 1,
            fragments: false,
        });
        boss.seesaws[0].target = 2;
        boss.update(8200 * 256);
        assert_eq!(boss.spikes[0].state, 3);
        assert!(boss.spikes[0].fragments);
        // Sonic launch halved at tilt 1.
        boss.spikes.clear();
        boss.seesaws[0].tilt = 1;
        boss.seesaws[0].standing = true;
        boss.spikes.push(SlzSpike {
            x: 8212 * 256,
            y: 694 * 256,
            xvel: 0,
            yvel: 1024,
            state: 0,
            side: 2,
            seesaw: 0,
            timer: 0,
            fragments: false,
        });
        boss.update(8200 * 256);
        // vy after gravity 1080, launch -540.
        assert_eq!(boss.pending_launch_vy, Some(-540));
    }

    #[test]
    fn boss_lz_waypoint_flee_v170() {
        // ROM $17E36: wait Sonic>=7584, waypoints
        // (7752,1280) (7792,1216), climb to 256 with
        // vy scaling, (8012,192), wait Sonic, flee
        // vx1024. SBZ maps to the same pattern.
        // 8 hits set the defeat flag, never DEFEATED.
        let mut boss =
            Boss::new(ZONE_LZ, 7888, 8464, 219);
        boss.player_y_in = 1400 * 256;
        boss.update(7500 * 256);
        assert_eq!(boss.sub, 0);
        let mut guard = 0;
        while boss.sub != 6 && guard < 3000 {
            boss.update(8000 * 256);
            guard += 1;
        }
        assert_eq!(boss.anchor_x, 7792 * 256);
        assert_eq!(boss.anchor_y, 1216 * 256);
        // dy>=152: climb waits.
        let y0 = boss.anchor_y;
        boss.player_y_in = boss.anchor_y + 200 * 256;
        boss.update(8000 * 256);
        assert_eq!(boss.anchor_y, y0);
        // Sonic alongside: full climb to 256, then
        // waypoint (8012,192), wait, flee, done.
        guard = 0;
        while boss.state != BOSS_DONE && guard < 6000 {
            boss.player_y_in = boss.anchor_y;
            boss.update(8000 * 256);
            guard += 1;
        }
        assert_eq!(boss.state, BOSS_DONE);
        // Defeat flag path.
        let mut boss2 =
            Boss::new(ZONE_SBZ, 7888, 8464, 219);
        boss2.state = BOSS_FIGHT;
        let mut hits = 0;
        while hits < 8 {
            boss2.invuln_timer = 0;
            assert!(boss2.hit());
            hits += 1;
        }
        assert!(boss2.defeated_flag);
        assert_eq!(boss2.state, BOSS_FIGHT);
        assert_eq!(boss2.hazard(), None);
    }

    #[test]
    fn boss_fz_intro_piston_machine_v170() {
        // ROM $82/$83/$85/$84/$86: intro wait/jump/
        // land 8498,1435; piston floor shrinks
        // west-to-east; machine crush orb cycle,
        // crush hit solid-top+curl invuln100,
        // electric orbs, defeat/flee/emerge/done.
        let mut boss =
            Boss::new(ZONE_FZ, 8320, 9312, 1471);
        assert_eq!(boss.hits_left, 16);
        let mut guard = 0;
        while boss.fz.phase != 1 && guard < 600 {
            boss.update(8512 * 256);
            guard += 1;
        }
        assert!((boss.x >> 8) >= 8497 && (boss.x >> 8) <= 8498);
        assert_eq!(boss.y, 1435 * 256);
        // Piston platform solid shrinks from west;
        // v176 machine solids (4 orbs + $86 base +
        // crush top) already live during piston
        // (update() camera past 9296).
        let s0 = boss.solids();
        assert_eq!(s0.len(), 7);
        assert_eq!(s0[0].1, 1471);
        guard = 0;
        while boss.fz.phase != 2 && guard < 400 {
            boss.update(8512 * 256);
            guard += 1;
        }
        assert_eq!(boss.hits_left, 8);
        // v176: machine ran concurrently through
        // intro/piston (crush/electric cycles
        // already turned); drive to a crush pair.
        guard = 0;
        while !(boss.fz.machine_sub == 2
            && boss.fz.active_orb >= 0)
            && guard < 900
        {
            boss.update(9600 * 256);
            guard += 1;
        }
        assert_eq!(boss.fz.machine_sub, 2);
        assert!(boss.fz.active_orb >= 0);
        let act = boss.fz.active_orb as usize;
        let off0 = boss.fz.orb_off[act];
        boss.update(9600 * 256);
        assert_eq!(
            (boss.fz.orb_off[act] - off0).abs(),
            2 * 256
        );
        assert_eq!(
            boss.fz.main_x,
            boss.fz.orb_pos(act).0
        );
        // Crush hit: curled only, vx away, invuln100.
        assert_eq!(
            boss.fz_crush_hit(boss.fz.main_x, false),
            None
        );
        let vx = boss
            .fz_crush_hit(boss.fz.main_x + 256, true)
            .unwrap();
        assert_eq!(vx, 0x300);
        assert_eq!(boss.fz.machine_hits, 7);
        assert_eq!(boss.fz.crush_invuln, 100);
        boss.fz_crush_hit(boss.fz.main_x + 256, true);
        assert_eq!(boss.fz.machine_hits, 7);
        // Orb cycle ends -> electric phase, 4 orbs,
        // homing hazard 12x12, then back to crush.
        guard = 0;
        while boss.fz.machine_sub != 4 && guard < 400 {
            boss.update(9600 * 256);
            guard += 1;
        }
        boss.update(9600 * 256);
        assert_eq!(boss.fz.elec.len(), 4);
        guard = 0;
        while boss.hazard().is_none() && guard < 200 {
            boss.update(9400 * 256);
            guard += 1;
        }
        let (_, _, hw, hh) = boss.hazard().unwrap();
        assert_eq!((hw, hh), (12, 12));
        guard = 0;
        while boss.fz.machine_sub != 2 && guard < 600 {
            boss.update(9400 * 256);
            guard += 1;
        }
        // Defeat: hits 0 at cycle end -> fall/flee/
        // land/emerge/final flee to DONE.
        boss.fz.machine_hits = 0;
        boss.hits_left = 0;
        guard = 0;
        while boss.state != BOSS_DONE && guard < 4000 {
            let px = boss.fz.main_x - 100 * 256;
            boss.update(px);
            guard += 1;
        }
        assert_eq!(boss.state, BOSS_DONE);
        assert!(boss.fz.main_x >= 10496 * 256);
    }

    #[test]
    fn boss_solids_rom_conditions_v170_batch4() {
        // SYZ $76 routine2 ($19704): idle blocks solid
        // in EVERY boss state (no boss-state check in
        // ROM); exploded/carried never solid. The
        // caller-side BOSS_FIGHT gate that dropped
        // the player on boss defeat is gone.
        let mut syz =
            Boss::new(ZONE_SYZ, 11232, 11808, 1340);
        syz.blocks_active = true; // post DynScr spawn
        for st in [
            BOSS_ENTER,
            BOSS_FIGHT,
            BOSS_DEFEATED,
            BOSS_RETREAT,
            BOSS_DONE,
        ] {
            syz.state = st;
            assert_eq!(syz.solids().len(), 10, "state {st}");
            assert_eq!(
                syz.solids()[0],
                (11280, 1393, 27, 1426)
            );
        }
        syz.blocks[3].state = 1; // exploded
        syz.blocks[4].state = 2; // carried
        assert_eq!(syz.solids().len(), 8);

        // FZ $85 SolidObject calls: crush box only
        // sub2 ($19F2E d1=43 d2=20 d3=20); tall body
        // box only defeat subs 6/8/10 ($1A166 d1=27
        // d2=112 d3=113) -- absent in wait/crush/
        // electric 0/2/4 and emerge/flee 12/14; $84
        // pillars always; $86 base until sub6 deletes
        // it ($1A838).
        let mut fz =
            Boss::new(ZONE_FZ, 8320, 9312, 1471);
        fz.activated = true; // post-spawn
        fz.machine_active = true; // $85 spawned
        fz.fz.phase = 2;
        fz.fz.main_x = 9488 * 256;
        fz.fz.main_y = 1390 * 256;
        let crush = (9488, 1370, 43, 1410);
        let body = (9488, 1277, 27, 1502);
        let base = (9624, 1323, 19, 1348);
        for sub in [0u8, 2, 4, 6, 8, 10, 12, 14] {
            fz.fz.machine_sub = sub;
            let s = fz.solids();
            assert_eq!(
                s.contains(&crush),
                sub == 2,
                "crush sub {sub}: {s:?}"
            );
            assert_eq!(
                s.contains(&body),
                sub == 6 || sub == 8 || sub == 10,
                "body sub {sub}: {s:?}"
            );
            assert_eq!(
                s.contains(&base),
                sub < 6,
                "base sub {sub}: {s:?}"
            );
            // 4 orb pillars in every machine sub.
            let pillars = s
                .iter()
                .filter(|b| b.2 == 43 && b.3 - b.1 == 193)
                .count();
            assert_eq!(pillars, 4, "pillars sub {sub}");
        }
    }

    #[test]
    fn boss_fz_machine_latch_v174() {
        // ROM DynScr: $82 intro camx>=8032 ($729A),
        // $85 machine camx>=8960 ($72F6), no music
        // either; $84/$86 are $85-init children.
        let mut boss =
            Boss::new(ZONE_FZ, 8320, 9312, 1471);
        assert!(!boss.machine_active);
        boss.update_with_floor(8512 * 256, 8031, 0, &[]);
        assert!(!boss.activated);
        boss.update_with_floor(8512 * 256, 8032, 0, &[]);
        assert!(boss.activated);
        assert!(!boss.machine_active);
        boss.update_with_floor(9000 * 256, 8959, 0, &[]);
        assert!(!boss.machine_active);
        // Phase 2 reached before spawn: no machine
        // solids, no sub0 stir/update.
        boss.fz.phase = 2;
        boss.fz.machine_sub = 0;
        assert!(boss.solids().is_empty());
        let rng0 = boss.rng;
        boss.update_with_floor(9000 * 256, 8959, 0, &[]);
        assert_eq!(boss.rng, rng0);
        boss.update_with_floor(9000 * 256, 8960, 0, &[]);
        assert!(boss.machine_active);
        assert!(!boss.solids().is_empty());
        // Latch persists on west retreat; Clone
        // copies it.
        boss.update_with_floor(8512 * 256, 8352, 0, &[]);
        assert!(boss.machine_active);
        #[cfg(feature = "dev-tools")]
        assert!(boss.clone().machine_active);
    }

    #[test]
    fn boss_fz_stir_from_spawn_v175() {
        // ROM $85 sub0 ($19E90): stir +1/f from
        // spawn (camx8960) through the camx9296
        // transition frame inclusive, concurrent
        // with intro/piston; no stir before spawn
        // or after sub0 ends.
        let mut boss =
            Boss::new(ZONE_FZ, 8320, 9312, 1471);
        boss.update_with_floor(9000 * 256, 8959, 0, &[]);
        assert_eq!(boss.rng, 0);
        boss.update_with_floor(9000 * 256, 8960, 0, &[]);
        assert_eq!(boss.rng, 1);
        assert_eq!(boss.fz.machine_sub, 0);
        boss.update_with_floor(9400 * 256, 9295, 0, &[]);
        assert_eq!(boss.rng, 2);
        assert_eq!(boss.fz.machine_sub, 0);
        boss.update_with_floor(9400 * 256, 9296, 0, &[]);
        assert_eq!(boss.rng, 3);
        assert_eq!(boss.fz.machine_sub, 2);
        assert_eq!(boss.fz.active_orb, -1);
        // v176: crush pair selection runs the
        // next frame even while intro/piston runs.
        boss.update_with_floor(9400 * 256, 9400, 0, &[]);
        assert!(boss.fz.active_orb >= 0);
        // Piston end resets no machine state.
        boss.fz.phase = 1;
        boss.fz.piston_active = true;
        boss.fz.piston_frame = 7;
        boss.fz.piston_acc = 0;
        let act = boss.fz.active_orb;
        boss.update_with_floor(9400 * 256, 9400, 0, &[]);
        assert_eq!(boss.fz.phase, 2);
        assert_eq!(boss.fz.machine_sub, 2);
        assert_eq!(boss.fz.active_orb, act);
        // Piston-first path: phase 2 sub0 stirs
        // and advances on camx, pair next frame.
        let mut boss2 =
            Boss::new(ZONE_FZ, 8320, 9312, 1471);
        boss2.activated = true;
        boss2.state = BOSS_FIGHT;
        boss2.fz.phase = 2;
        boss2.update_with_floor(9000 * 256, 9000, 0, &[]);
        assert_eq!(boss2.rng, 1);
        assert_eq!(boss2.fz.machine_sub, 0);
        boss2.update_with_floor(9400 * 256, 9296, 0, &[]);
        assert_eq!(boss2.rng, 2);
        assert_eq!(boss2.fz.machine_sub, 2);
        assert_eq!(boss2.fz.active_orb, -1);
        boss2.update_with_floor(9400 * 256, 9296, 0, &[]);
        assert!(boss2.fz.active_orb >= 0);
    }


    #[test]
    fn boss_fz_crush_concurrent_v176() {
        // ROM $85 executes from spawn alongside
        // $82/$83: crush orbs/solids/hits and
        // electric run during piston phase 1,
        // intro/machine hits stay separate, and
        // defeat subs can precede piston end.
        let mut boss =
            Boss::new(ZONE_FZ, 8320, 9312, 1471);
        boss.activated = true;
        boss.state = BOSS_FIGHT;
        boss.fz.phase = 1;
        boss.fz.piston_active = true;
        boss.fz.piston_acc = 30000;
        boss.update_with_floor(9400 * 256, 9296, 0, &[]);
        assert_eq!(boss.fz.machine_sub, 2);
        assert_eq!(boss.hits_left, 8);
        boss.update_with_floor(9400 * 256, 9400, 0, &[]);
        assert!(boss.fz.active_orb >= 0);
        assert_eq!(boss.fz.phase, 1);
        // Solids: piston + 4 orbs + $86 base +
        // crush top, all during phase 1.
        assert_eq!(boss.solids().len(), 7);
        // Crush hit: machine 8->7, intro stays 16.
        let vx = boss.fz_crush_hit(boss.fz.main_x, true);
        assert!(vx.is_some());
        assert_eq!(boss.fz.machine_hits, 7);
        assert_eq!(boss.fz.intro_hits, 16);
        assert_eq!(boss.hits_left, 7);
        // Intro body hit: intro 16->15, machine
        // and hits_left mirror unchanged.
        assert!(boss.body_hazardous());
        assert!(boss.hit());
        assert_eq!(boss.fz.intro_hits, 15);
        assert_eq!(boss.fz.machine_hits, 7);
        assert_eq!(boss.hits_left, 7);
        // Run through crush cycle into electric
        // while piston still phase 1.
        let mut guard = 0;
        while boss.fz.machine_sub != 4 && guard < 600 {
            boss.update_with_floor(
                9400 * 256, 9400, 0, &[]);
            guard += 1;
        }
        assert_eq!(boss.fz.machine_sub, 4);
        assert_eq!(boss.fz.phase, 1);
        boss.update_with_floor(9400 * 256, 9400, 0, &[]);
        assert_eq!(boss.fz.elec.len(), 4);
        #[cfg(feature = "dev-tools")]
        {
            let c = boss.clone();
            assert_eq!(c.fz.intro_hits, 15);
            assert_eq!(c.fz.machine_hits, 7);
        }
        // Early defeat: last crush hit, cycle
        // ends into sub6 before piston end.
        let mut b2 =
            Boss::new(ZONE_FZ, 8320, 9312, 1471);
        b2.activated = true;
        b2.state = BOSS_FIGHT;
        b2.fz.phase = 1;
        b2.fz.piston_active = true;
        b2.fz.piston_acc = 30000;
        b2.fz.machine_hits = 1;
        b2.update_with_floor(9400 * 256, 9296, 0, &[]);
        b2.update_with_floor(9400 * 256, 9400, 0, &[]);
        assert!(b2.fz_crush_hit(b2.fz.main_x, true)
            .is_some());
        assert_eq!(b2.fz.machine_hits, 0);
        let mut guard = 0;
        while b2.fz.machine_sub != 6 && guard < 900 {
            b2.update_with_floor(
                9400 * 256, 9400, 0, &[]);
            guard += 1;
        }
        assert_eq!(b2.fz.machine_sub, 6);
        assert_eq!(b2.fz.phase, 1);
    }

    #[test]
    fn boss_mz_flame_expire_seven_frames_v170() {
        // ROM $74 expire anim: 7f display incl. $FC
        // frame (v170 lane B s6).
        let mut boss = Boss::new(ZONE_MZ, 6144, 6720, 668);
        boss.state = BOSS_FIGHT;
        boss.phase = 1;
        boss.y = 556 * 256;
        boss.wait_timer = 10000;
        let mut fl = Flame::new(6300 * 256, 676 * 256);
        fl.state = FLAME_STATIONARY;
        fl.timer = 1;
        boss.flames.push(fl);
        boss.update_with_floor(6300 * 256, i32::MAX / 2, 0, &[-1]);
        assert_eq!(boss.flames[0].state, FLAME_EXPIRE);
        for _ in 0..6 {
            boss.update_with_floor(6300 * 256, i32::MAX / 2, 0, &[-1]);
        }
        assert_eq!(boss.flames.len(), 1);
        boss.update_with_floor(6300 * 256, i32::MAX / 2, 0, &[-1]);
        assert_eq!(boss.flames.len(), 0);
    }

    #[test]
    fn level_events_fire_once_in_order() {
        let mut events = [LevelEvent::new(100), LevelEvent::new(500)];
        events[1].new_right = 900;
        assert_eq!(poll_level_events(&mut events, 50), -1);
        assert_eq!(poll_level_events(&mut events, 600), 0);
        assert_eq!(poll_level_events(&mut events, 600), 1);
        assert_eq!(poll_level_events(&mut events, 600), -1);
    }
}

// --- dev-tools Clone impls (Task B planner) ---
// Manual impls (no derive in the guest), cfg-gated:
// the shipped guest build never enables dev-tools,
// so these do not exist in the package. They let the
// dev harness clone engine state for lookahead search.
#[cfg(feature = "dev-tools")]
impl Clone for ZoneInfo {
    fn clone(&self) -> ZoneInfo {
        ZoneInfo {
            name: self.name,
            acts: self.acts.clone(),
            music_index: self.music_index.clone(),
            deformation_style: self.deformation_style.clone(),
            has_water: self.has_water.clone(),
            boss_name: self.boss_name,
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for Boss {
    fn clone(&self) -> Boss {
        Boss {
            zone: self.zone.clone(),
            state: self.state.clone(),
            x: self.x.clone(),
            y: self.y.clone(),
            xvel: self.xvel.clone(),
            yvel: self.yvel.clone(),
            hits_left: self.hits_left.clone(),
            invuln_timer: self.invuln_timer.clone(),
            timer: self.timer.clone(),
            phase: self.phase.clone(),
            swing_angle: self.swing_angle.clone(),
            arena_left: self.arena_left.clone(),
            arena_right: self.arena_right.clone(),
            base_y: self.base_y.clone(),
            activated: self.activated,
            machine_active: self.machine_active,
            blocks_active: self.blocks_active,
            sub: self.sub,
            sub2: self.sub2,
            sub_timer: self.sub_timer,
            anchor_x: self.anchor_x,
            anchor_y: self.anchor_y,
            facing: self.facing,
            spike_c: self.spike_c,
            spike_off: self.spike_off,
            latch: self.latch,
            block_col: self.block_col,
            blocks: self.blocks,
            spikes: {
                let mut v: Vec<SlzSpike> = Vec::new();
                let mut i = 0;
                while i < self.spikes.len() {
                    let sp = &self.spikes[i];
                    v.push(SlzSpike {
                        x: sp.x,
                        y: sp.y,
                        xvel: sp.xvel,
                        yvel: sp.yvel,
                        state: sp.state,
                        side: sp.side,
                        seesaw: sp.seesaw,
                        timer: sp.timer,
                        fragments: sp.fragments,
                    });
                    i += 1;
                }
                v
            },
            seesaws: self.seesaws,
            drop_seesaw: self.drop_seesaw,
            pending_launch_vy: self.pending_launch_vy,
            pending_seesaw_target: self.pending_seesaw_target,
            pending_sfx: self.pending_sfx,
            pending_sfx2: self.pending_sfx2,
            score_pending: self.score_pending,
            player_y_in: self.player_y_in,
            defeated_flag: self.defeated_flag,
            pend_spawned: self.pend_spawned,
            fz: FzState {
                phase: self.fz.phase,
                intro_sub: self.fz.intro_sub,
                timer: self.fz.timer,
                piston_frame: self.fz.piston_frame,
                piston_acc: self.fz.piston_acc,
                piston_active: self.fz.piston_active,
                machine_sub: self.fz.machine_sub,
                machine_hits: self.fz.machine_hits,
            intro_hits: self.fz.intro_hits,
                crush_invuln: self.fz.crush_invuln,
                active_orb: self.fz.active_orb,
                orb_off: self.fz.orb_off,
                orb_state: self.fz.orb_state,
                elec: {
                    let mut v: Vec<ElecOrb> = Vec::new();
                    let mut i = 0;
                    while i < self.fz.elec.len() {
                        let o = &self.fz.elec[i];
                        v.push(ElecOrb {
                            x: o.x,
                            y: o.y,
                            xvel: o.xvel,
                            yvel: o.yvel,
                            state: o.state,
                            timer: o.timer,
                            target_x: o.target_x,
                        });
                        i += 1;
                    }
                    v
                },
                elec_spawned: self.fz.elec_spawned,
                main_x: self.fz.main_x,
                main_y: self.fz.main_y,
            },
            rng: self.rng,
            wait_timer: self.wait_timer.clone(),
            lava_timer: self.lava_timer.clone(),
            flame_x: self.flame_x.clone(),
            flame_y: self.flame_y.clone(),
            flame_yvel: self.flame_yvel.clone(),
            flame_timer: self.flame_timer.clone(),
            flames: {
                let mut v: Vec<Flame> = Vec::new();
                let mut i = 0;
                while i < self.flames.len() {
                    let f = &self.flames[i];
                    v.push(Flame {
                        x: f.x,
                        y: f.y,
                        xvel: f.xvel,
                        yvel: f.yvel,
                        state: f.state,
                        timer: f.timer,
                        prev_x: f.prev_x,
                        spawn_x: f.spawn_x,
                        spawn_y: f.spawn_y,
                        age: f.age,
                    });
                    i += 1;
                }
                v
            },
            flame_spawned: self.flame_spawned.clone(),
            pend_angle: self.pend_angle.clone(),
            pend_vel: self.pend_vel.clone(),
            pend_dir: self.pend_dir.clone(),
            chain_len: self.chain_len.clone(),
            ball_dist: self.ball_dist.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for LevelEvent {
    fn clone(&self) -> LevelEvent {
        LevelEvent {
            trigger_x: self.trigger_x.clone(),
            new_left: self.new_left.clone(),
            new_right: self.new_right.clone(),
            new_top: self.new_top.clone(),
            new_bottom: self.new_bottom.clone(),
            new_water: self.new_water.clone(),
            fired: self.fired.clone(),
        }
    }
}
