// Zone / act structure, boss state machines, and dynamic
// level events for Sonic the Hedgehog (Genesis, 1991).
//
// Original Rust reimplementation of documented behavior.
// Zone order and act counts are the game's public structure:
// six zones of three acts, then Final Zone (one act). Scrap
// Brain Act 3 famously reuses the Labyrinth tileset/engine
// with a Scrap Brain palette. Bosses take 8 hits (Final Zone
// Eggman included // UNVERIFIED: some references say the
// final machine's hit count differs; confirm against the
// disassembly when reference access is granted).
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
// applies touch rules: player rolling/jumping into the
// machine body calls hit(); touching the attachment hazard
// hurts the player (caller checks hazard_pos + radius).

pub const BOSS_ENTER: u8 = 0;
pub const BOSS_FIGHT: u8 = 1;
pub const BOSS_DEFEATED: u8 = 2; // explosions, then retreat
pub const BOSS_RETREAT: u8 = 3;
pub const BOSS_DONE: u8 = 4;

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
            hits_left: 8,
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
        // MZ $73 hit flash $3E=40 (ROM $18364);
        // other zones keep generic 32 (unverified).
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

    pub fn hazard_pos(&self) -> (i32, i32) {
        if self.zone == ZONE_MZ {
            // $74 flame: collision only while falling
            // (hover subtype1 has $20=0, ROM $186C0);
            // inactive/hover hazard is off-arena.
            if self.flame_timer == -1 {
                return (self.flame_x, self.flame_y);
            }
            return (-10000 * 256, -10000 * 256);
        }
        // Ball hangs below on a chain, swinging with angle.
        // sin table approximated by triangle wave for the
        // generic machine; zone code may override rendering.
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
        (hx, hy)
    }

    pub fn update(&mut self, player_x: i32) {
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
                // MZ flame $74 step (ROM $1871A): hover
                // timer-- (30..-1), then fall with
                // yvel+=$18/f before the move; delete
                // y>$2E8=744. Runs in move phases too
                // (flame outlives the 80f wait).
                if self.zone == ZONE_MZ && self.flame_timer > -2 {
                    if self.flame_timer >= 0 {
                        self.flame_timer -= 1;
                    }
                    if self.flame_timer < 0 {
                        self.flame_yvel += 0x18;
                        self.flame_y += self.flame_yvel;
                        if self.flame_y > 744 * 256 {
                            self.flame_timer = -2;
                        }
                    }
                }
                self.timer = self.timer.wrapping_add(1);
                self.swing_angle = self.swing_angle.wrapping_add(2);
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
                                    // y+24, subtype1.
                                    self.flame_x = self.x;
                                    self.flame_y =
                                        self.y + 24 * 256;
                                    self.flame_yvel = 0;
                                    self.flame_timer = 30;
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
