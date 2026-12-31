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
// One generic Eggman machine with per-zone attack patterns.
// Positions are fixed point (256 = 1 px). The caller renders
// the machine + attachment (ball/chain) from these fields and
// applies touch rules (ROM ReactToItem $1ADE6, v169 lane A):
// a counted hit needs invincibility or the curl animation
// ($1C=2) and bounces vx,vy = (-v)>>1 on both axes; the
// attachment hazard (hazard()) hurts regardless of rolling.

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
    // Attachment (wrecking/spike ball) offset angle, 256=turn.
    pub swing_angle: u8,
    pub arena_left: i32,
    pub arena_right: i32,
    pub base_y: i32,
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
        // MZ boss $73 (ROM $18230, v79 decode): DynScr
        // $708A spawns at 6640,556, entry west 1px/f
        // to x6416, fight bounds x6192..6416 y556.
        let (sx, sy) = if zone == ZONE_MZ {
            (6640 * 256, 556 * 256)
        } else {
            ((arena_right_px + 64) * 256, (base_y_px - 96) * 256)
        };
        Boss {
            zone: zone,
            state: BOSS_ENTER,
            x: sx,
            y: sy,
            xvel: 0,
            yvel: 0,
            // $21 hits: 8 generic, FZ $82 init $10=16.
            hits_left: if zone == ZONE_FZ { 16 } else { 8 },
            invuln_timer: 0,
            timer: 0,
            phase: 0,
            swing_angle: 0,
            arena_left: arena_left_px * 256,
            arena_right: arena_right_px * 256,
            base_y: base_y_px * 256,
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

    // ReactToItem body overlap (ROM $1ADE6): every
    // Eggman boss init sets collision $20=$0F (GHZ $3D
    // $1777E, MZ $73 $18260, SYZ $75 $1912A, LZ $77
    // $17E6A, SLZ $7A $188F4, FZ $76/$82 $1985C), and
    // React_Sizes $1AE2E entry ($0F-1) is 24x24
    // half-extents. Overlap is |dx| <= 24+8 and
    // |dy| <= 24+obHeight-3 (obHeight 14 curled, 19
    // standing), inclusive. The previous generic
    // 28x28 box was narrower than the original on
    // both axes (MZ boss y556-588 over arena floors
    // 684/716 is the tightest case).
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

    // Register a player hit. Returns true when the hit
    // counted (not during post-hit invulnerability).
    pub fn hit(&mut self) -> bool {
        if self.state != BOSS_FIGHT || self.invuln_timer > 0 {
            return false;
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
            self.state = BOSS_DEFEATED;
            self.timer = 180;
        }
        true
    }

    // Attachment hazard (ROM type-$80 React objects,
    // v169 lane A): (x, y, halfw, halfh) in fixed
    // point / px, or None when the zone has no
    // attachment hazard. Overlap is the React formula,
    // inclusive: |dx| <= halfw+8, |dy| <= halfh+h-3
    // (h = player obHeight, 14 curled / 19 standing).
    // Half-extents are React_Sizes $1AE2E entries:
    // GHZ ball $48 col $81 -> 20x20; SYZ spike col
    // $84 -> 4x16; SLZ spike $7B / MZ flame $74 col
    // $8B -> 8x8.
    pub fn hazard(&self) -> Option<(i32, i32, i32, i32)> {
        match self.zone {
            ZONE_MZ => {
                // $74 flames: first hazardous flame
                // (caller checks every flame; hover
                // subtype1 has $20=0, ROM $186C0).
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
                // LZ/SBZ3 children are sprite-only (ROM
                // $18170/$181BE, no $20 ever set): there
                // is no attachment hazard. The old
                // swinging ball here was invented.
                None
            }
            ZONE_GHZ => {
                // $48 pendulum (ROM $17C3C): pivot
                // (boss_x, boss_y+chain), ball at
                // dist along angle via CalcSine (the
                // guest sin256 table is that table).
                let a = ((self.pend_angle >> 8) & 0xFF) as u8;
                let hx = self.x
                    + self.ball_dist * crate::player::cos256(a);
                let hy = self.y + self.chain_len * 256
                    + self.ball_dist * crate::player::sin256(a);
                Some((hx, hy, 20, 20))
            }
            _ => {
                // SYZ spike / SLZ seesaw spike / FZ: the
                // evidenced boxes are applied, but the
                // position is still the generic triangle
                // swing. SYZ spike extend/retract values
                // are decoded (x=boss_x, y=boss_y+
                // ($3C>>2), +7/f to 148, -5/f retract)
                // yet their phase mapping vs the guest
                // hover is not proven; the SLZ $7B
                // seesaw subsystem and the FZ hazard
                // are likewise deferred (v169 lane A).
                let a = self.swing_angle as i32;
                let s = if a < 64 {
                    a * 4
                } else if a < 192 {
                    512 - a * 4
                } else {
                    a * 4 - 1024
                }; // -256..256 approx sin
                let chain: i32 = 56 * 256;
                let hx = self.x + (s * chain) / 256 / 2;
                let hy = self.y + chain - (s.abs() * 24);
                let (hw, hh) = if self.zone == ZONE_SYZ {
                    (4, 16)
                } else {
                    (8, 8)
                };
                Some((hx, hy, hw, hh))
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
                        // Expire anim 1 (dur5 frame2,
                        // then $FC delete; timing approx).
                        if f.age > 5 {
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
        self.update_with_floor(player_x, &[]);
    }

    /// `floor` holds a FindFloor distance per live
    /// flame (aligned with `flames`, probed by the
    /// caller at flame x, y+8; negative = embedded /
    /// contact). Empty/short = no floor contact.
    pub fn update_with_floor(&mut self, player_x: i32, floor: &[i32]) {
        // Bosses activate at the arena (dynamic level
        // event), not at level start: before the player
        // approaches, the machine stays parked off-screen
        // right. Without this gate the SLZ boss drifts
        // across the whole act toward the player and can
        // be defeated at x~2800, and the LZ boss flees /
        // times out long before its arena.
        if self.state == BOSS_ENTER
            && player_x < self.arena_left - 320 * 256
        {
            return;
        }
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
                    // Fly in from the right to arena center-right.
                    let target = self.arena_right - 80 * 256;
                    if self.x > target {
                        self.x = self.x - 2 * 256;
                    } else {
                        self.state = BOSS_FIGHT;
                        self.timer = 0;
                    }
                }
            }
            BOSS_FIGHT => {
                // MZ flames $74 step (ROM $1871A main:
                // sub-state, SpeedToPos, delete y>744).
                // Runs in move phases too (flames
                // outlive the 80f wait).
                if self.zone == ZONE_MZ {
                    self.update_flames(floor);
                }
                self.timer = self.timer.wrapping_add(1);
                self.swing_angle = self.swing_angle.wrapping_add(2);
                // GHZ $48 pendulum step (ROM $7B7A):
                // chain 0->32 and ball dist ->96 at
                // 1/f; once the chain is extended the
                // angular velocity steps +-8/f between
                // -$200 and +$200 and the angle word
                // advances by it (period 256f, ball
                // sweeps the half-circle below the
                // pivot). ROM spawns $48 as the boss
                // reaches its arena x; the guest starts
                // the extension at FIGHT.
                if self.zone == ZONE_GHZ {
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
                match self.zone {
                    ZONE_GHZ | ZONE_SYZ => {
                        // Hover side to side across the arena.
                        if self.phase == 0 {
                            self.x = self.x - 256; // 1 px/frame
                            if self.x <= self.arena_left + 64 * 256 {
                                self.phase = 1;
                            }
                        } else {
                            self.x = self.x + 256;
                            if self.x >= self.arena_right - 64 * 256 {
                                self.phase = 0;
                            }
                        }
                        self.y = self.base_y - 96 * 256
                            + (((self.timer / 8) % 16) as i32 - 8) * 128;
                    }
                    ZONE_MZ => {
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
                    ZONE_LZ => {
                        // Chase: Eggman flees upward/right; the
                        // rising water is the real hazard (level
                        // event). Machine keeps ahead of player.
                        let ahead = player_x + 160 * 256;
                        if self.x < ahead {
                            self.x = self.x + 2 * 256;
                        }
                        self.y = self.y - 128;
                        if self.timer > 60 * 45 {
                            self.state = BOSS_DEFEATED;
                            self.timer = 60;
                        }
                    }
                    ZONE_SLZ => {
                        // Hover above seesaws, drift toward player.
                        if self.x < player_x {
                            self.x = self.x + 160;
                        } else if self.x > player_x {
                            self.x = self.x - 160;
                        }
                        self.y = self.base_y - 128 * 256
                            + (((self.timer / 10) % 12) as i32 - 6) * 128;
                    }
                    _ => {
                        // Final Zone: piston machine strafes.
                        if self.phase == 0 {
                            self.x = self.x - 320;
                            if self.x <= self.arena_left + 56 * 256 {
                                self.phase = 1;
                            }
                        } else {
                            self.x = self.x + 320;
                            if self.x >= self.arena_right - 56 * 256 {
                                self.phase = 0;
                            }
                        }
                        self.y = self.base_y - 104 * 256;
                    }
                }
            }
            BOSS_DEFEATED => {
                if self.timer > 0 {
                    self.timer = self.timer - 1;
                    // Sink slightly while exploding.
                    self.y = self.y + 64;
                } else {
                    self.state = BOSS_RETREAT;
                }
            }
            BOSS_RETREAT => {
                self.x = self.x + 3 * 256;
                self.y = self.y - 256;
                if self.x > self.arena_right + 128 * 256 {
                    self.state = BOSS_DONE;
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
    fn boss_waits_for_arena() {
        let mut boss = Boss::new(ZONE_SLZ, 8192, 8768, 735);
        let x0 = boss.x;
        for _ in 0..3600 {
            boss.update(2800 * 256);
        }
        assert_eq!(boss.state, BOSS_ENTER);
        assert_eq!(boss.x, x0);
        assert_eq!(boss.hits_left, 8);
        // Approaching the arena activates the entry.
        let mut frames = 0;
        while boss.state == BOSS_ENTER && frames < 600 {
            boss.update(8200 * 256);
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
        let mut boss = Boss::new(ZONE_SYZ, 0, 640, 512);
        let mut i = 0;
        while i < 3600 {
            boss.update(320 * 256);
            if boss.state == BOSS_FIGHT {
                assert!(boss.x >= 32 * 256 && boss.x <= 608 * 256);
            }
            i = i + 1;
        }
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
        let ghz = Boss::new(ZONE_GHZ, 0, 640, 512);
        let (_, _, hw, hh) = ghz.hazard().unwrap();
        assert_eq!((hw, hh), (20, 20));
        let syz = Boss::new(ZONE_SYZ, 0, 640, 512);
        let (_, _, hw, hh) = syz.hazard().unwrap();
        assert_eq!((hw, hh), (4, 16));
        let slz = Boss::new(ZONE_SLZ, 0, 640, 512);
        let (_, _, hw, hh) = slz.hazard().unwrap();
        assert_eq!((hw, hh), (8, 8));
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
        // Chain/ball extend at 1/f in the fight.
        for _ in 0..32 {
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
        boss.update_with_floor(6300 * 256, &[-1]);
        assert_eq!(boss.flames[0].state, FLAME_SPLIT);
        boss.update_with_floor(6300 * 256, &[-1, -1]);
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
            boss.update_with_floor(6300 * 256, &probes);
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
        boss2.update_with_floor(6300 * 256, &[-1]);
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
            boss2.update_with_floor(6300 * 256, &[10]); // ran off
            assert_eq!(boss2.flames[0].state, FLAME_FALL);
            boss2.update_with_floor(6300 * 256, &[-1]); // contact
            assert_eq!(boss2.flames[0].state, FLAME_SPREAD);
            assert_eq!(boss2.flames[0].timer, expect_timer);
            // Respawned at spawn_x (then one spread step).
            assert_eq!(boss2.flames[0].x, 6256 * 256 - 0xA0);
            assert_eq!(boss2.flames[0].y, 674 * 256);
        }
        boss2.update_with_floor(6300 * 256, &[10]);
        boss2.update_with_floor(6300 * 256, &[-1]);
        assert!(boss2.flames.is_empty());
        // Stationary life 103 then expire (no hazard).
        let mut st = Flame::new(6300 * 256, 674 * 256);
        st.state = FLAME_STATIONARY;
        st.timer = 103;
        boss2.flames.push(st);
        for _ in 0..103 {
            boss2.update_with_floor(6300 * 256, &[-1]);
        }
        assert_eq!(boss2.flames[0].state, FLAME_EXPIRE);
        assert!(!boss2.flames[0].hazardous());
        assert_eq!(boss2.flames[0].y, 670 * 256);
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
