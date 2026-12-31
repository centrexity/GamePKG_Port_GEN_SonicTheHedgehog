// Player physics for a Sonic the Hedgehog 1 (Genesis) native Rust port.
//
// Original reimplementation of documented behaviour (Sonic Retro Sonic
// Physics Guide / s1disasm documentation, consulted via web pages only).
// No translated assembly, no emulation, no copyrighted data: constants and
// behaviour only. Self-contained: std only, no crate references, no
// #[derive], no unsafe, no filesystem/network/process/env access.
//
// Conventions
// -----------
// * Positions `x`,`y` are i32 fixed point with 8 fractional bits
//   (256 = 1 pixel), pointing at the player's centre. Screen coordinates:
//   +x right, +y down.
// * Velocities `xvel`,`yvel`,`gsp` are i32 8.8 fixed point
//   (0x600 = 6 px/frame). `gsp` is ground speed along the ground tangent.
// * `angle` is u8, 256 = full circle, and is the direction of the ground
//   tangent in screen coordinates, increasing clockwise (y down):
//     0x00 flat floor, tangent to the right
//     0x20 45-degree slope descending to the right (downhill rightward)
//     0x40 right wall, tangent straight down
//     0x80 ceiling, tangent to the left
//     0xC0 left wall, tangent straight up
//     0xE0 45-degree slope ascending to the right (uphill rightward)
//   Tangent vector = (cos(angle), sin(angle)); outward normal (away from
//   ground) = (sin(angle), -cos(angle)). Running right around a loop the
//   angle therefore runs 0x00 -> 0xC0 -> 0x80 -> 0x40 -> 0x00. The caller
//   switches `layer` at loop crossovers; this module only carries it.
// * `width`/`height` are half-extents (radii) in pixels: standing 9x19,
//   rolling/jumping 9x14 (height radius 19 standing, 14 curled).
// * Sensors (as in the original): two floor sensors at (x-width, y+height)
//   and (x+width, y+height), two ceiling sensors at y-height, and wall
//   sensors at centre height (x-width, y) / (x+width, y). The `Ground`
//   trait abstracts tile collision; distances are whole pixels, negative
//   when the sensor point is embedded in solid, large (0x7FFF) for none.

/// Top running speed on flat ground: 6 px/frame.
pub const TOP_SPEED: i32 = 0x600;
/// Ground acceleration: 12/256 px/frame^2.
pub const ACCEL: i32 = 0x0C;
/// Deceleration when pressing against motion: 0.5 px/frame^2.
pub const DECEL: i32 = 0x80;
/// Friction with no input: same as acceleration.
pub const FRICTION: i32 = 0x0C;
/// Slope factor while running: 0.125 px/frame^2 at sin(angle)=1.
pub const SLOPE_FACTOR: i32 = 0x20;
/// Slope factor while rolling downhill: 0.3125.
pub const SLOPE_FACTOR_ROLL_DOWN: i32 = 0x50;
/// Slope factor while rolling uphill: 0.078125.
pub const SLOPE_FACTOR_ROLL_UP: i32 = 0x14;
/// Jump launch speed along ground normal: 6.5 px/frame.
pub const JUMP_VELOCITY: i32 = 0x680;
/// Jump launch speed underwater: 3.5 px/frame.
pub const JUMP_VELOCITY_WATER: i32 = 0x380;
/// Gravity while airborne: 56/256 px/frame^2.
pub const GRAVITY: i32 = 0x38;
/// Gravity underwater: 0x38 - 0x28 = 0x10 (documented air-mode reduction).
pub const GRAVITY_WATER: i32 = 0x10;
/// Gravity during hurt knockback flight.
pub const GRAVITY_HURT: i32 = 0x30;
/// Air acceleration: double ground acceleration, 24/256.
pub const AIR_ACCEL: i32 = 0x18;
/// Rolling friction: half ground friction, 6/256.
pub const ROLL_FRICTION: i32 = 0x06;
/// Extra rolling deceleration when pressing against the roll: 32/256.
pub const ROLL_DECEL: i32 = 0x20;
/// Variable-jump release cap: rising faster than 4 px/frame is cut to 4.
pub const JUMP_CUT: i32 = 0x400;
/// Variable-jump release cap underwater.
pub const JUMP_CUT_WATER: i32 = 0x200;
/// Ground-speed cap from slopes/rolling. Capture
/// attract GHZ demo RAM reaches gsp 4479 rolling the
/// GHZ1 channel (frame 2916, x7170), so the old
/// 0x1000 cap was wrong; 0x2000 is a provisional
/// bound above every captured value.
pub const MAX_GSP: i32 = 0x2000;
/// No terminal fall cap exists in ROM (v169 lane C
/// exhaustive yvel scan: air gravity $D5B2 adds $38/f
/// with no $1000 cmp anywhere; yvel is a word, so the
/// only guard is the i16 range). The old MAX_FALL
/// $1000 clamp was invented and is removed.
/// Minimum |gsp| to enter a roll with Down held: 0.5 px/frame.
pub const ROLL_MIN_SPEED: i32 = 0x80;
/// A roll ends (uncurls) below this |gsp|, keeping the remaining speed.
pub const UNROLL_SPEED: i32 = 0x80;
/// Below this |gsp| (2.5 px/frame) on a wall/ceiling the player slips off.
pub const SLOPE_FALL_SPEED: i32 = 0x280;
/// Control lock after slipping off a steep slope, in frames.
pub const CONTROL_LOCK_FRAMES: u16 = 30;
/// How far below the floor sensors the ground may drop while staying glued.
pub const GROUND_STICK: i32 = 14;
/// Hurt knockback horizontal speed: 2 px/frame away from the source.
pub const HURT_XVEL: i32 = 0x200;
/// Hurt knockback vertical speed: 4 px/frame up.
pub const HURT_YVEL: i32 = 0x400;
/// Blinking invulnerability after hurt landing: 120 frames.
pub const HURT_INVULN_FRAMES: u16 = 120;
/// Death pop-up speed, 7 px/frame up: KillSonic
/// $1B098 sets yvel $F900 = -$700 (proven-match,
/// v169 lane C).
pub const DEATH_YVEL: i32 = 0x700;
/// Invincibility / speed-shoes duration: 20 seconds at 60 Hz.
pub const POWERUP_FRAMES: u16 = 1200;
/// Underwater air supply: 30 seconds at 60 Hz before drowning.
pub const DROWN_FRAMES: u16 = 1800;
/// Maximum rings scattered on hurt (the rest vanish).
pub const MAX_SCATTER_RINGS: u16 = 32;
/// Standing half-extents.
pub const WIDTH: u8 = 9;
/// Capture RAM width byte: 7 whenever height is 14
/// (rolling/jumping), 9 standing (all three demos).
pub const WIDTH_ROLL: u8 = 7;
/// Wall/push sensor offset from centre, independent of
/// width: capture wall stops centre = face-10.x with
/// push = attempted-(face-11+frac) (GHZ pf791 face2368
/// push-1, MZ pf651 face1344 push-1, SYZ pf783
/// face1056 push-4). Hit only when embedded
/// (dist<0): touching at dist0 lets air accel
/// accumulate against the wall (capture MZ shaft
/// pf659-661 vx24/48/72 at centre1333, face1344).
pub const PUSH_RADIUS: i32 = 11;
pub const HEIGHT_STAND: u8 = 19;
pub const HEIGHT_ROLL: u8 = 14;

// Quarter-wave sine table, sin(i * 90/64 degrees) * 256 for i in 0..=64.
// Original integer table computed from the mathematical sine function.
// Floor(sin * 256), matching the original sine table
// magnitudes (capture: cos($FC) = 254, not rounded 255;
// xvel at gsp 188 is 186, and 188*254>>8 = 186).
const SIN_Q: [i32; 65] = [
    0, 6, 12, 18, 25, 31, 37, 43, 49, 56, 62, 68, 74, 80, 86, 92, 97, 103, 109, 115, 120, 126,
    131, 136, 142, 147, 152, 157, 162, 167, 171, 176, 181, 185, 189, 193, 197, 201, 205, 209,
    212, 216, 219, 222, 225, 228, 231, 234, 236, 238, 241, 243, 244, 246, 248, 249, 251, 252,
    253, 254, 254, 255, 255, 255, 256,
];

/// sin(angle) * 256, angle in 256ths of a circle, clockwise (y down).
pub fn sin256(angle: u8) -> i32 {
    let a = angle as usize;
    match a {
        0..=64 => SIN_Q[a],
        65..=128 => SIN_Q[128 - a],
        129..=192 => -SIN_Q[a - 128],
        _ => -SIN_Q[256 - a],
    }
}

/// cos(angle) * 256, angle in 256ths of a circle, clockwise (y down).
pub fn cos256(angle: u8) -> i32 {
    sin256(angle.wrapping_add(64))
}

fn clamp(v: i32, lo: i32, hi: i32) -> i32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

fn approach_zero(v: i32, step: i32) -> i32 {
    if v > 0 {
        if v > step {
            v - step
        } else {
            0
        }
    } else if v < 0 {
        if v < -step {
            v + step
        } else {
            0
        }
    } else {
        0
    }
}

/// One frame of joypad state.
pub struct PadInput {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub a: bool,
    pub b: bool,
    pub c: bool,
    pub start: bool,
}

impl PadInput {
    pub fn new() -> PadInput {
        PadInput {
            up: false,
            down: false,
            left: false,
            right: false,
            a: false,
            b: false,
            c: false,
            start: false,
        }
    }

    pub fn any_button(&self) -> bool {
        self.a || self.b || self.c
    }
}

/// Collision source the level implements. Coordinates in whole pixels.
/// `floor_dist`: distance from (x, y) down to the floor; negative if the
/// point is embedded. Returns (distance, floor_angle). A large distance
/// (e.g. 0x7FFF) means no floor. `ceil_dist` is the upward analogue.
/// `wall_dist_left/right`: distance from the point to a wall on that side,
/// negative if embedded, large if none. `layer` selects the collision
/// layer (loop foreground/background path).
pub trait Ground {
    fn floor_dist(&self, x: i32, y: i32, layer: u8) -> (i32, u8);
    fn ceil_dist(&self, x: i32, y: i32, layer: u8) -> (i32, u8);
    fn wall_dist_left(&self, x: i32, y: i32, layer: u8) -> i32;
    fn wall_dist_right(&self, x: i32, y: i32, layer: u8) -> i32;
    fn solid_at(&self, x: i32, y: i32, layer: u8) -> bool;
    /// Surface angle at a wall-sensor hit point.
    fn wall_angle(&self, _x: i32, _y: i32, _layer: u8) -> u8 {
        0
    }
    /// Ground wall-quadrant sensor (ROM FindWall): distance
    /// to the wall surface and its angle, examining only the
    /// sensor block and one adjacent block. `x` is the ROM
    /// sensor coordinate (low nibble mirrored for the left
    /// wall). Default falls back to the push-sensor scan.
    /// Ground floor/ceiling-quadrant sensor (ROM
    /// FindFloor): `y` is the ROM sensor coordinate
    /// (low nibble mirrored for the ceiling).
    fn floor_sensor(&self, x: i32, y: i32, up: bool, layer: u8) -> (i32, u8) {
        if up {
            self.ceil_dist(x, y ^ 15, layer)
        } else {
            self.floor_dist(x, y, layer)
        }
    }
    /// Air wall sensor (ROM $15042/$14EB4, d5=14).
    fn air_wall_sensor(&self, x: i32, y: i32, left: bool, layer: u8) -> (i32, u8) {
        self.wall_sensor(x, y, left, layer)
    }
    /// Air ceiling-pair sensor (ROM $14F08, FindFloor
    /// d5=14): `y` is the ROM sensor coordinate (low
    /// nibble mirrored). Default falls back to ceil_dist.
    fn ceil_sensor(&self, x: i32, y: i32, layer: u8) -> (i32, u8) {
        self.ceil_dist(x, y ^ 15, layer)
    }
    fn wall_sensor(&self, x: i32, y: i32, left: bool, layer: u8) -> (i32, u8) {
        if left {
            let d = self.wall_dist_left(x ^ 15, y, layer);
            (d, self.wall_angle(x ^ 15 - d, y, layer))
        } else {
            let d = self.wall_dist_right(x, y, layer);
            (d, self.wall_angle(x + d, y, layer))
        }
    }
}

pub struct Player {
    pub x: i32,
    pub y: i32,
    pub xvel: i32,
    pub yvel: i32,
    pub gsp: i32,
    pub angle: u8,
    pub facing_left: bool,
    pub airborne: bool,
    pub rolling: bool,
    pub jumping: bool,
    pub pushing: bool,
    pub underwater: bool,
    pub dead: bool,
    /// Caller sets this when standing on a solid object (platform/monitor);
    /// ground physics still runs, tile floor snapping is skipped.
    pub on_object: bool,
    /// One ground step with AnglePos floor check
    /// skipped after leaving a $56 block onto a
    /// lower $56 top (caller sets; see sonic.rs
    /// SYZ pf1259-1261). ROM standing bit clears in
    /// the object phase after Sonic's move, so the
    /// next ground step still runs before airborne
    /// can set; guest floor check set airborne a
    /// tick early and lost ground friction on the
    /// landing tick.
    pub leave_grace: u8,
    pub rings: u16,
    pub lives: i16,
    pub score: u32,
    pub invincible_timer: u16,
    pub speed_shoes_timer: u16,
    /// ROM speed words $F760/$F762/$F764 (v137 decode):
    /// written by shoes monitor $A3A2 ($C00/$18/$80),
    /// water enter/exit $12D78 ($300/6/$40, $600/$C/$80)
    /// and shoes expiry $12D3A ($600/$C/$80) -- explicit
    /// state, not derived from timer/underwater.
    pub speed_top: i32,
    pub speed_accel: i32,
    pub speed_decel: i32,
    /// Event flags: powerup timer hit zero this update
    /// (ROM $12CE2); caller handles music restore /
    /// $E3 slowdown, then clears.
    pub invincible_expired: bool,
    pub speed_shoes_expired: bool,
    pub shield: bool,
    /// Blinking post-hurt invulnerability countdown (frames).
    pub hurt_timer: u16,
    /// Frames of air left underwater; 0 = drowning.
    pub drown_timer: u16,
    /// Camera look offset in pixels (negative = look up). Ramps while the
    /// player stands still holding Up/Down; caller adds it to camera Y.
    pub look_offset: i32,
    pub width: u8,
    pub height: u8,
    pub layer: u8,
    // --- additions beyond the core API ---
    /// Directional control lock countdown (slope slip / horizontal spring).
    pub control_lock: u16,
    pub skidding: bool,
    pub crouching: bool,
    pub looking_up: bool,
    /// One floor sensor over a ledge while standing still (edge balance).
    pub balancing: bool,
    /// True between a hurt knockback and landing from it.
    pub hurt_state: bool,
    /// True if the current jump started from a roll (air steering locked,
    /// as in the original).
    pub roll_jump: bool,
    /// Event field: rings the caller should scatter (set by `hurt`).
    pub pending_scatter: u16,
    /// Event field: set on the frame the player lands; caller may clear.
    pub just_landed: bool,
    /// $0B grab pole lock (ROM $F7C8/$F7C9 = 1): control
    /// and physics suspended while grabbed; timers still
    /// run. Set/cleared by ObjEvent::PoleGrab/PoleRelease.
    pub pole_grabbed: bool,
    look_delay: u16,
}

impl Player {
    /// `x`, `y` in whole pixels (centre). Starts grounded; the first
    /// update makes the player airborne if there is no floor below.
    pub fn new(x: i32, y: i32) -> Player {
        Player {
            x: x << 8,
            y: y << 8,
            xvel: 0,
            yvel: 0,
            gsp: 0,
            angle: 0,
            facing_left: false,
            airborne: false,
            rolling: false,
            jumping: false,
            pushing: false,
            underwater: false,
            dead: false,
            on_object: false,
            leave_grace: 0,
            rings: 0,
            lives: 3,
            score: 0,
            invincible_timer: 0,
            speed_shoes_timer: 0,
            speed_top: TOP_SPEED,
            speed_accel: ACCEL,
            speed_decel: DECEL,
            invincible_expired: false,
            speed_shoes_expired: false,
            shield: false,
            hurt_timer: 0,
            drown_timer: DROWN_FRAMES,
            look_offset: 0,
            width: WIDTH,
            height: HEIGHT_STAND,
            layer: 0,
            control_lock: 0,
            skidding: false,
            crouching: false,
            looking_up: false,
            balancing: false,
            hurt_state: false,
            roll_jump: false,
            pending_scatter: 0,
            just_landed: false,
            pole_grabbed: false,
            look_delay: 0,
        }
    }

    pub fn x_px(&self) -> i32 {
        self.x >> 8
    }

    pub fn y_px(&self) -> i32 {
        self.y >> 8
    }

    /// ROM $F760 top speed word (v137).
    pub fn top_speed(&self) -> i32 {
        self.speed_top
    }

    /// ROM $F762 acceleration word (v137).
    pub fn accel(&self) -> i32 {
        self.speed_accel
    }

    pub fn friction(&self) -> i32 {
        // Friction tracks acceleration in the original value set.
        self.accel()
    }

    /// ROM $F764 deceleration word (v137).
    pub fn decel(&self) -> i32 {
        self.speed_decel
    }

    fn set_speeds(&mut self, top: i32, accel: i32, decel: i32) {
        self.speed_top = top;
        self.speed_accel = accel;
        self.speed_decel = decel;
    }

    pub fn gravity(&self) -> i32 {
        if self.hurt_state {
            if self.underwater {
                GRAVITY_WATER
            } else {
                GRAVITY_HURT
            }
        } else if self.underwater {
            GRAVITY_WATER
        } else {
            GRAVITY
        }
    }

    pub fn jump_velocity(&self) -> i32 {
        if self.underwater {
            JUMP_VELOCITY_WATER
        } else {
            JUMP_VELOCITY
        }
    }

    /// Add rings; crossing 100 or 200 rings grants an extra life.
    /// Returns true if an extra life was granted.
    pub fn add_rings(&mut self, n: u16) -> bool {
        let before = self.rings;
        self.rings = self.rings.saturating_add(n);
        let mut life = false;
        if (before < 100 && self.rings >= 100) || (before < 200 && self.rings >= 200) {
            self.lives += 1;
            life = true;
        }
        life
    }

    pub fn give_invincibility(&mut self) {
        self.invincible_timer = POWERUP_FRAMES;
    }

    pub fn give_speed_shoes(&mut self) {
        // ROM $A3A2: $FE2E=1, timer $4B0, speeds
        // $C00/$18/$80 even underwater; caller queues
        // $E2 music speedup.
        self.speed_shoes_timer = POWERUP_FRAMES;
        self.set_speeds(0xC00, 0x18, 0x80);
    }

    /// Reset the drowning countdown (air bubble / leaving water).
    pub fn reset_air(&mut self) {
        self.drown_timer = DROWN_FRAMES;
    }

    /// Enter/leave water (ROM $12D78, v136 decode):
    /// entering asr xvel/2, asr yvel twice (/4), gsp
    /// untouched, speeds $300/6/$40 (shoes timer/flag
    /// NOT cleared, v137 $12CE2 expiry still pending);
    /// leaving asl yvel*2 unconditional,
    /// capped at -16px/f (ROM $F000), speeds $600/$C/$80. Returns
    /// true when the ROM spawns the splash object +
    /// sfx $AA: both transitions, iff scaled yvel != 0.
    pub fn set_underwater(&mut self, in_water: bool) -> bool {
        if in_water == self.underwater {
            return false;
        }
        self.underwater = in_water;
        if in_water {
            self.xvel >>= 1;
            self.yvel >>= 2;
            self.set_speeds(0x300, 0x06, 0x40);
            self.drown_timer = DROWN_FRAMES;
        } else {
            self.yvel <<= 1;
            if self.yvel < -0x1000 {
                self.yvel = -0x1000;
            }
            self.set_speeds(TOP_SPEED, ACCEL, DECEL);
            self.reset_air();
        }
        self.yvel != 0
    }

    /// Take damage from a source at pixel `source_x`. Returns true if
    /// damage was taken. Shield absorbs the hit; otherwise rings scatter
    /// (caller reads `pending_scatter` and spawns scattered rings);
    /// with no rings and no shield the player dies.
    pub fn hurt(&mut self, source_x: i32) -> bool {
        self.hurt_inner(source_x, false)
    }

    /// REV00 spike damage: spikes ignore post-hurt invincibility
    /// frames (hurt_timer), so landing back on spikes while still
    /// flashing hurts again — the famous REV00 spike bug, fixed
    /// in REV01. The supplied ROM is REV00, so the port
    /// reproduces REV00 behavior. Powerup invincibility still
    /// protects.
    pub fn hurt_spikes_rev00(&mut self, source_x: i32) -> bool {
        self.hurt_inner(source_x, true)
    }

    fn hurt_inner(&mut self, source_x: i32, ignore_hurt_timer: bool) -> bool {
        if self.dead
            || self.invincible_timer > 0
            || (self.hurt_timer > 0 && !ignore_hurt_timer)
        {
            return false;
        }
        if self.shield {
            self.shield = false;
            self.pending_scatter = 0;
        } else if self.rings > 0 {
            self.pending_scatter = if self.rings > MAX_SCATTER_RINGS {
                MAX_SCATTER_RINGS
            } else {
                self.rings
            };
            self.rings = 0;
        } else {
            self.die();
            return true;
        }
        let away = if self.x_px() < source_x { -1 } else { 1 };
        let (hx, hy) = if self.underwater {
            (HURT_XVEL / 2, HURT_YVEL / 2)
        } else {
            (HURT_XVEL, HURT_YVEL)
        };
        self.xvel = away * hx;
        self.yvel = -hy;
        self.gsp = 0;
        self.airborne = true;
        self.jumping = false;
        self.rolling = false;
        self.roll_jump = false;
        self.hurt_state = true;
        self.hurt_timer = HURT_INVULN_FRAMES;
        self.facing_left = away > 0;
        // Height restore shifts centre up 5, as landing
        // / spring: capture MZ pf810 hurt at h14
        // y420.336 -> h19 y415.336, vx512 vy-1024.
        if self.height == HEIGHT_ROLL {
            self.y -= 5 << 8;
        }
        self.height = HEIGHT_STAND;
        self.width = WIDTH;
        true
    }

    pub fn die(&mut self) {
        if self.dead {
            return;
        }
        self.dead = true;
        self.pole_grabbed = false;
        self.airborne = true;
        self.jumping = false;
        self.rolling = false;
        self.xvel = 0;
        self.gsp = 0;
        self.yvel = -DEATH_YVEL;
        self.height = HEIGHT_STAND;
        self.width = WIDTH;
    }

    /// Spring / enemy bounce: set vertical velocity (negative = up) and
    /// become airborne. Horizontal velocity is the caller's concern
    /// (vertical springs leave xvel alone in the original).
    pub fn bounce(&mut self, vy: i32) {
        self.yvel = vy;
        self.airborne = true;
        self.jumping = true;
        self.on_object = false;
        self.leave_grace = 0;
    }

    /// Seesaw launch (capture vx-512 vy-1024): not a
    /// jump, so no variable jump-height cut.
    pub fn launch(&mut self, vx: i32, vy: i32) {
        self.xvel = vx;
        self.yvel = vy;
        self.gsp = 0;
        self.airborne = true;
        self.jumping = false;
        self.on_object = false;
    }

    /// Vertical spring launch: not a jump, so variable
    /// jump-height cut must not apply (capture GHZ
    /// pf1289 vy-2560 sustained, port cut to -1024).
    pub fn spring_vertical(&mut self, vy: i32) {
        self.yvel = vy;
        // Capture: gsp takes xvel (GHZ pf1289 gsp308=vx,
        // SYZ pf797 gsp0=vx).
        self.gsp = self.xvel;
        self.airborne = true;
        self.jumping = false;
        self.rolling = false;
        if self.height == HEIGHT_ROLL {
            self.height = HEIGHT_STAND;
            self.width = WIDTH;
            self.y -= 5 << 8;
        }
        self.on_object = false;
    }

    /// Horizontal spring: set xvel and lock directional control for
    /// 16 frames (documented original behaviour).
    pub fn spring_horizontal(&mut self, vx: i32) {
        self.xvel = vx;
        self.gsp = vx;
        self.control_lock = 16;
        self.facing_left = vx < 0;
    }

    /// Advance one frame (1/60 s). Generics, not dynamic dispatch, so the
    /// guest path stays static.
    pub fn update<G: Ground>(&mut self, pad: &PadInput, prev_pad: &PadInput, ground: &G) {
        self.just_landed = false;
        // ROM $12CE2 timer expiry: on reaching zero,
        // invincibility restores zone music (caller,
        // gated boss $F7AA / air $FE14>=$C) and shoes
        // restore speeds $600/$C/$80 unconditional
        // (even underwater) + $E3 slowdown (caller).
        if self.invincible_timer > 0 {
            self.invincible_timer -= 1;
            if self.invincible_timer == 0 {
                self.invincible_expired = true;
            }
        }
        if self.speed_shoes_timer > 0 {
            self.speed_shoes_timer -= 1;
            if self.speed_shoes_timer == 0 {
                self.speed_shoes_expired = true;
                self.set_speeds(TOP_SPEED, ACCEL, DECEL);
            }
        }
        // Post-hurt blink counts down once back in control (after landing);
        // during knockback flight it is held at the full value.
        if self.hurt_timer > 0 && !self.hurt_state {
            self.hurt_timer -= 1;
        }
        if self.pole_grabbed && !self.dead {
            // $0B pole (ROM $F7C8=1): Sonic movement
            // dispatch skipped; the pole object moves
            // Sonic y +-1px/f and releases on A/B/C or
            // timer expiry. Drown timer still counts
            // (LZ poles are underwater).
            if self.underwater && self.drown_timer > 0 {
                self.drown_timer -= 1;
                if self.drown_timer == 0 {
                    self.die();
                }
            }
            return;
        }
        if self.dead {
            self.yvel = clamp(self.yvel + GRAVITY, -0x8000, 0x7FFF);
            self.y += self.yvel;
            return;
        }
        if self.underwater {
            if self.drown_timer > 0 {
                self.drown_timer -= 1;
                if self.drown_timer == 0 {
                    self.die();
                    return;
                }
            }
        }
        if self.airborne {
            self.update_air(pad, ground);
        } else {
            self.update_ground(pad, prev_pad, ground);
        }
        self.update_look(pad);
    }

    fn update_look(&mut self, pad: &PadInput) {
        // ROM $12F78 (v138): lookshift $F73E default $60,
        // up +=2 to $C8, down -=2 to $8, no delay; else
        // approaches $60 at 2/frame ($12FB0 ground,
        // $13292 air). look_offset = 96 - lookshift, so
        // up floor -104, down cap +88 (asymmetric).
        let still = !self.airborne && self.gsp == 0 && !self.rolling;
        if still && pad.up && !pad.left && !pad.right {
            self.looking_up = true;
            self.crouching = false;
            if self.look_offset > -104 {
                self.look_offset -= 2;
            }
        } else if still && pad.down && !pad.left && !pad.right {
            self.crouching = true;
            self.looking_up = false;
            if self.look_offset < 88 {
                self.look_offset += 2;
            }
        } else {
            self.looking_up = false;
            if !pad.down {
                self.crouching = false;
            }
            self.look_delay = 0;
            self.look_offset = approach_zero(self.look_offset, 2);
        }
    }

    fn start_jump(&mut self) {
        let jump = self.jump_velocity();
        let sin = sin256(self.angle);
        let cos = cos256(self.angle);
        // Capture-proven (GHZ demo pf456, angle $FC, gsp
        // 1536): jump impulse ADDS to existing velocity
        // (vx 1536-163=1373, vy 0-1651), it does not
        // recompute from gsp (double-counts slope part).
        self.xvel += (jump * sin) >> 8;
        // Y impulse rounds to nearest: capture MZ
        // pf867 jump angle8 cos251, vy9-1632=-1623
        // (1664*251/256=1631.5); floor gave -1622 and
        // dy+1/256 per air step thereafter.
        self.yvel -= (jump * cos + 128) >> 8;
        self.roll_jump = self.rolling;
        self.airborne = true;
        self.jumping = true;
        self.on_object = false;
        self.pushing = false;
        if self.height == HEIGHT_STAND {
            self.height = HEIGHT_ROLL;
            self.width = WIDTH_ROLL;
            self.y += 5 << 8;
        }
    }

    fn update_ground<G: Ground>(&mut self, pad: &PadInput, prev_pad: &PadInput, ground: &G) {
        self.skidding = false;
        self.pushing = false;

        // ROM ground order $12E18: jump $133EA, slope
        // $134D4, input/friction/projection $12EB0,
        // roll-enter $13384, $13304, SpeedToPos $D5DE,
        // AnglePos $145EE, slip/lock $13546 last.
        // $12EC4 tests $3E lock before $13546
        // decrements it at the end of the tick.
        // Capture/MAME tap MZ pf1060-73: Left braking
        // step g737->631 moves vx446, slip sets
        // airborne/gsp0/lock30 at its end ($13570);
        // idle steps then run air,air,ground568..668
        // (13 idle routines, pair63 rawDur12+1) before
        // Right g690. Guest slip-at-start consumed the
        // first idle tick as a no-move slip tick and
        // reached Right at g658 (dg-10, pf1073).
        let locked = self.control_lock > 0;

        // Jump (button edge) BEFORE slope factor /
        // acceleration / friction / roll entry: capture
        // demo jumps use pre-update ground speed (GHZ demo
        // pf372: capture gsp/vx 980, port was 992 after
        // adding accel first; MZ pf348-349, SYZ first jump
        // same pattern).
        if pad.any_button() && !prev_pad.any_button() && !self.hurt_state {
            let ceil = ground
                .ceil_dist(self.x_px(), self.y_px() - self.height as i32, self.layer)
                .0;
            if ceil > 0 {
                self.start_jump();
                return;
            }
        }

        // Slope factor. Arithmetic-shift (floor) division:
        // capture GHZ1 start slope angle $FC gives dgsp
        // +8/frame holding Right (accel 12 + slope -4);
        // truncating division gives -3 and runs ~1/frame
        // fast uphill. Same asr semantics for all velocity
        // projections below.
        // Standing still (not rolling) on a slope does not
        // slide in Sonic 1; slope resistance applies once moving.
        let sin = sin256(self.angle);
        // Slope resistance is skipped in the ceiling
        // quadrant $60-$9F, running and rolling:
        // capture SYZ ceiling run angle $88 dgsp+12/step
        // (friction only, slope would give -11), GHZ
        // loop angle $94 dgsp+12 (accel only), GHZ
        // channel roll angle $60 dgsp-6/step (roll
        // friction only, slope would give +50); angle
        // $A0 still applies (GHZ pf1687 dgsp-11 =
        // slope-23 + accel12), as does $5A (SYZ
        // dgsp+41 = slope29+friction12).
        let ceiling_quadrant = self.angle >= 0x60 && self.angle < 0xA0;
        if (self.gsp != 0 || self.rolling) && !ceiling_quadrant {
            // ROM $134D4 running / $1350A rolling: no
            // top-speed cap in the slope routine itself
            // (GHZ gsp pinned 1536 downhill is the
            // ground accel clamp-down below, $130EA).
            // Rolling delta = sin*$50>>8, uphill >>2.
            let delta = if self.rolling {
                let d = (sin * SLOPE_FACTOR_ROLL_DOWN) >> 8;
                if (self.gsp >= 0) == (d >= 0) { d } else { d >> 2 }
            } else {
                (sin * SLOPE_FACTOR) >> 8
            };
            self.gsp += delta;
        }

        if self.rolling {
            // Steering locked: only friction and opposite-press braking.
            let against = (!locked)
                && ((pad.left && self.gsp > 0) || (pad.right && self.gsp < 0));
            let step = ROLL_FRICTION + if against { ROLL_DECEL } else { 0 };
            self.gsp = approach_zero(self.gsp, step);
            if self.gsp.abs() < UNROLL_SPEED {
                self.rolling = false;
                self.height = HEIGHT_STAND;
                self.width = WIDTH;
                self.y -= 5 << 8;
            }
        } else if locked {
            // ROM $12EC4: lock skips Left/Right accel
            // routines; friction at $12FC2 only when
            // neither direction held. Capture SYZ
            // spring step529 gsp4096, Left+Down steps
            // 530-531 gsp stays, friction step532.
            if !pad.left && !pad.right {
                self.gsp = approach_zero(self.gsp, self.friction());
            }
        } else if pad.left || pad.right {
            // ROM $12ECC/$12ED8: Left routine $1307E
            // then Right $130EA, sequentially (both
            // held: both run). Accel branch adds then
            // clamps to +-top if beyond -- holding
            // forward above top clamps down to top.
            // Braking branch decel, crossing zero sets
            // +-decel ($FF80/$0080).
            if pad.left {
                if self.gsp > 0 {
                    if self.gsp >= 0x400 {
                        self.skidding = true;
                    }
                    self.gsp -= self.decel();
                    if self.gsp < 0 {
                        self.gsp = -self.decel();
                    }
                    if self.gsp == 0 {
                        self.facing_left = true;
                    }
                } else {
                    self.facing_left = true;
                    self.gsp -= self.accel();
                    if self.gsp <= -self.top_speed() {
                        self.gsp = -self.top_speed();
                    }
                }
            }
            if pad.right {
                if self.gsp < 0 {
                    if self.gsp <= -0x400 {
                        self.skidding = true;
                    }
                    self.gsp += self.decel();
                    if self.gsp > 0 {
                        self.gsp = self.decel();
                    }
                    if self.gsp == 0 {
                        self.facing_left = false;
                    }
                } else {
                    self.facing_left = false;
                    self.gsp += self.accel();
                    if self.gsp >= self.top_speed() {
                        self.gsp = self.top_speed();
                    }
                }
            }
        } else {
            self.gsp = approach_zero(self.gsp, self.friction());
        }

        // Enter a roll: Down while moving fast enough,
        // Left/Right not held (capture SYZ pf528
        // Down+Left at gsp-685 no roll, pf533 Down
        // only at gsp4084 rolls).
        // Control lock does not block roll entry
        // (capture SYZ pf533 rolls 3 frames after the
        // horizontal spring, lock still active).
        if !self.rolling
            && pad.down
            && !pad.left
            && !pad.right
            && self.gsp.abs() >= ROLL_MIN_SPEED
        {
            self.rolling = true;
            self.height = HEIGHT_ROLL;
            self.width = WIDTH_ROLL;
            self.y += 5 << 8;
        }

        self.gsp = clamp(self.gsp, -MAX_GSP, MAX_GSP);
        let cos = cos256(self.angle);
        // Ground xvel caps at +-4096 (16 px/frame) even
        // when rolling gsp exceeds it: GHZ demo pf1942+
        // capture vx4096 flat with gsp4360, and vx4096
        // at angle $10 with gsp4452 (projection 4384).
        self.xvel = clamp((self.gsp * cos) >> 8, -4096, 4096);
        self.yvel = (self.gsp * sin) >> 8;
        self.x += self.xvel;
        self.y += self.yvel;
        // Wall sensor at centre height. Skipped on slopes:
        // the original gates wall checks by angle quadrant,
        // and a centre-height point legitimately sits inside
        // a rising slope block's heightmap.
        let w = self.width as i32;
        let push = PUSH_RADIUS;
        let on_slope = self.angle > 0x10 && self.angle < 0xF0;
        if on_slope {
            // no wall pushback while on a slope
        } else if self.xvel > 0 {
            let d = ground.wall_dist_right(self.x_px() + push, self.y_px() - 8, self.layer);
            if d < 0 {
                self.x += d << 8;
                self.pushing = pad.right;
                if self.angle == 0 {
                    self.gsp = 0;
                }
                // Push reflected in xvel, not zeroed
                // (capture MZ pf650: vx957, push-1px,
                // stored vx701, gsp0).
                self.xvel += d << 8;
            }
        } else if self.xvel < 0 {
            let d = ground.wall_dist_left(self.x_px() - push, self.y_px() - 8, self.layer);
            if d < 0 {
                self.x -= d << 8;
                self.pushing = pad.left;
                if self.angle == 0 {
                    self.gsp = 0;
                }
                self.xvel -= d << 8;
            }
        } else if pad.right || pad.left {
            // Pushing against a wall from standstill.
            let d = if pad.right {
                ground.wall_dist_right(self.x_px() + push, self.y_px(), self.layer)
            } else {
                ground.wall_dist_left(self.x_px() - push, self.y_px(), self.layer)
            };
            self.pushing = d < 0;
        }

        if self.on_object {
            self.balancing = false;
            self.slope_slip_lock();
            return;
        }
        if self.leave_grace > 0 {
            self.leave_grace -= 1;
            self.balancing = false;
            self.slope_slip_lock();
            return;
        }

        // Ground sensors rotate by angle quadrant (loop
        // traversal). ROM AnglePos ($1460C) quadrant
        // boundaries are inclusive at the low end of
        // each range: floor E0-20 searches down, left
        // wall 21-5F left, ceiling 60-A0 up, right wall
        // A1-DF right (angle+0x1F for E0-5F, angle+0x20
        // for 60-7F, angle-1+0x20 for 80-DF, then &0xC0).
        // Capture GHZ pf1855: angle $20 rolling into the
        // channel uses floor sensors (dist1 angle $2C);
        // the old (angle+0x20)>>6 left-wall sensors gave
        // angle $16 and lost 30 gsp the next step.
        // Stick within GROUND_STICK.
        let h = self.height as i32;
        let quadrant = match self.angle {
            0x21..=0x5F => 1,
            0x60..=0xA0 => 2,
            0xA1..=0xDF => 3,
            _ => 0,
        };
        let (dist, ang, axis) = match quadrant {
            3 => {
                // Right wall (angle ~C0): FindWall sensors
                // at x+h, y-+w; min distance, tie to the
                // second sensor (ROM $14750).
                let sx = self.x_px() + h;
                let (d1, a1) = ground.wall_sensor(sx, self.y_px() - w, false, self.layer);
                let (d2, a2) = ground.wall_sensor(sx, self.y_px() + w, false, self.layer);
                if d1 < d2 { (d1, a1, 1) } else { (d2, a2, 1) }
            }
            2 => {
                // Ceiling (angle ~80): FindFloor sensors
                // at x-+w, (y-h) low nibble mirrored;
                // tie to the second (left) sensor.
                let sy = (self.y_px() - h) ^ 15;
                let (dr, ar) = ground.floor_sensor(self.x_px() + w, sy, true, self.layer);
                let (dl, al) = ground.floor_sensor(self.x_px() - w, sy, true, self.layer);
                if dl <= dr { (dl, al, 2) } else { (dr, ar, 2) }
            }
            1 => {
                // Left wall (angle ~40): FindWall sensors
                // at (x-h) with the low nibble mirrored
                // (ROM eori #$F), y-+w; tie to second.
                let sx = (self.x_px() - h) ^ 15;
                let (d1, a1) = ground.wall_sensor(sx, self.y_px() - w, true, self.layer);
                let (d2, a2) = ground.wall_sensor(sx, self.y_px() + w, true, self.layer);
                if d1 < d2 { (d1, a1, 3) } else { (d2, a2, 3) }
            }
            _ => {
                let feet = self.y_px() + h;
                let (dr, ar) = ground.floor_dist(self.x_px() + w, feet, self.layer);
                let (dl, al) = ground.floor_dist(self.x_px() - w, feet, self.layer);
                self.balancing = self.gsp == 0
                    && !self.rolling
                    && ((dl > GROUND_STICK) ^ (dr > GROUND_STICK));
                if dl <= dr { (dl, al, 0) } else { (dr, ar, 0) }
            }
        };
        // Full-solid blocks report angle 0; on a wall/
        // ceiling quadrant that means the quadrant centre
        // (capture SYZ pf545-546: running up vertical wall
        // angle stays $C0, port reset to 0 and stopped).
        let ang = if ang == 0 && quadrant != 0 {
            (quadrant * 64) as u8
        } else {
            ang
        };
        if dist > GROUND_STICK {
            // Walked/rolled off a ledge. ROM AnglePos
            // $14750 sets angle from the chosen sensor
            // (odd/sentinel angle -> old quadrant
            // centre (ang+$20)&$C0) before the dist>14
            // airborne check, so the leave tick already
            // carries the new angle: capture GHZ pf674
            // angle $CC->$C0 airborne, SYZ pf858-59
            // $88->$80 then air-rotate $82; guest
            // retained $CC/$88 and air angle stayed
            // +12/+8 ahead for the whole arc (pos/v/g
            // exact). vx/vy keep the old-angle
            // projection from $12EB0.
            self.airborne = true;
            self.jumping = false;
            self.xvel = (self.gsp * cos256(self.angle)) >> 8;
            self.yvel = (self.gsp * sin256(self.angle)) >> 8;
            self.angle = ang;
            self.slope_slip_lock();
            return;
        }
        // ROM AnglePos snaps only within -14..=+14; a
        // deeper embed keeps position (angle still
        // updates) instead of snapping out.
        if dist >= -GROUND_STICK {
            match axis {
                1 => self.x += dist << 8,
                2 => self.y -= dist << 8,
                3 => self.x -= dist << 8,
                _ => self.y += dist << 8,
            }
        }
        self.angle = ang;
        self.slope_slip_lock();
    }

    /// ROM $13546, last in ground/roll routines
    /// ($12E36/$12E80), after AnglePos: lock
    /// decrements here, not at tick start; with no
    /// lock, a steep angle (flat quadrant $E0-$1F
    /// excluded, (ang+$20)&$C0) below $280 gsp slips:
    /// gsp=0, airborne, lock30, vx/vy retained from
    /// this tick's projection (tap MZ pf1060 vx446).
    /// ROM also returns early if $38(a0) is set;
    /// guest has no proven $38 equivalent, so that
    /// gate is not modelled here.
    fn slope_slip_lock(&mut self) {
        if self.control_lock > 0 {
            self.control_lock -= 1;
            return;
        }
        if self.angle >= 0x20
            && self.angle < 0xE0
            && self.gsp.abs() < SLOPE_FALL_SPEED
        {
            self.gsp = 0;
            self.airborne = true;
            self.jumping = false;
            self.control_lock = CONTROL_LOCK_FRAMES;
        }
    }

    fn update_air<G: Ground>(&mut self, pad: &PadInput, ground: &G) {
        // Variable jump height: releasing the button while rising faster
        // than the cap cuts upward speed to the cap.
        if self.jumping && !pad.any_button() {
            let cut = if self.underwater {
                JUMP_CUT_WATER
            } else {
                JUMP_CUT
            };
            if self.yvel < -cut {
                self.yvel = -cut;
            }
        }

        // Air control, ROM $13248: only status bit4
        // (roll jump, set $13490, cleared on land
        // $137BA) blocks air accel; the $3E control
        // lock is checked by ground/roll routines
        // ($12EC4/$1316A) but not here, and does not
        // decrement in air (capture MZ slip pf1061
        // lock30 through pf1092, expires pf1093).
        // Hurt state is capture-proven port state.
        // Bumper $47 (ROM $E9E0/$EA52) clears status
        // bit4/bit5 and $3C and sets no air lock:
        // capture SYZ pf873 Right accelerates on the
        // first held step after the pf869 bounce.
        let locked = self.roll_jump || self.hurt_state;
        if !locked && (pad.left || pad.right) {
            // ROM $13248: air accel = $F762 << 1.
            let air_acc = self.speed_accel * 2;
            let top = self.top_speed();
            // ROM order: Left first, then Right, each
            // add/sub then clamp to +-top if beyond
            // ($1325E-$1328E) -- holding toward motion
            // above top speed clamps down to top, and
            // both held nets Right facing/accel last.
            if pad.left {
                self.facing_left = true;
                self.xvel -= air_acc;
                if self.xvel <= -top {
                    self.xvel = -top;
                }
            }
            if pad.right {
                self.facing_left = false;
                self.xvel += air_acc;
                if self.xvel >= top {
                    self.xvel = top;
                }
            }
        }

        // Air drag AFTER accel, ROM $132A4: only
        // -1024 <= yvel < 0 (unsigned cmp $FC00),
        // xvel -= xvel>>5 arithmetic. Capture SYZ
        // step vx1211 vy-56 -> accel1235 -> drag
        // 1197 proves accel-before-drag order.
        // xvel bleeds by 1/32 per frame (capture SYZ
        // pf480 vx-272 -> -263; truncating division
        // gives -264 and vx drifts -11 by pf493).
        // Hurt knockback flight takes no air drag
        // (capture MZ pf810-831: vx512 constant while
        // vy rises -1024..-16; port decayed to 262).
        if !self.hurt_state && self.yvel < 0 && self.yvel >= -JUMP_CUT {
            self.xvel -= self.xvel >> 5;
        }

        // Upward velocity caps at -4032 for integration:
        // capture GHZ pf1970 vy-4156, next two steps
        // integrate -4032/-3976 (stored -3920); SYZ red
        // spring vy-4096 likewise integrates -4032.
        if self.yvel < -4032 {
            self.yvel = -4032;
        }
        // Y integrates with pre-gravity velocity; gravity
        // applies to stored vy afterwards (capture GHZ demo
        // pf373: dy=-1664/256 while stored vy=-1608).
        self.x += self.xvel;
        self.y += self.yvel;
        self.yvel = clamp(self.yvel + self.gravity(), -0x8000, 0x7FFF);

        // Angle rotates back toward flat at 2.8125 degrees/frame
        // (2 angle units of 256 per frame, documented approximation).
        if self.angle != 0 {
            // ROM $13588: signed angle rotates toward 0
            // by 2, clamping a sign crossing to 0.
            let a = self.angle as i8 as i32;
            let a = if a > 0 { a - 2 } else { a + 2 };
            self.angle = if (a > 0) == (self.angle < 0x80) && a != 0 {
                a as u8
            } else {
                0
            };
        }

        // Wall sensors. ROM $135A4 CalcAngle(vx, vy)
        // quadrant (angle-$20)&$C0 selects the sensor
        // order: $C0 (vx>0 dominant, $1373E) and $40
        // (vx<0 dominant, $13680) test the wall in the
        // vx direction first and on hit set vx=0,
        // gsp=yvel ($13750/$13692) and return. Floor
        // quadrant $00 (vy>0
        // dominant, $135DE) and ceiling $80 (vy<0
        // dominant, $136E2) zero vx on a wall hit but
        // write no gsp. MAME tap MZ pf1551 roll-jump
        // vx1018 vy73 angle03 quad$C0: gsp2054->73 at
        // $13750. Capture SYZ pf783 vx924 vy224 ->
        // gsp224; SYZ pf1073 vx339 vy1000 floor quad
        // retains gsp605; GHZ pf791 vx1146 vy-1440
        // ceiling quad retains gsp1146. Quadrant
        // boundary is CalcAngle entry 32 at
        // |minor|*256/|major| >= 250 (table $2D0E),
        // with the (angle-$20) asymmetry allowing
        // |vy| < |vx| when vx and vy signs differ.
        let vx_abs = self.xvel.abs();
        let vy_abs = self.yvel.abs();
        let wall_quad = vx_abs > 0
            && if (self.xvel > 0) == (self.yvel < 0) {
                vy_abs < vx_abs
            } else {
                vy_abs * 256 < 250 * vx_abs
            };
        // ROM Sonic_Floor $135A4 quadrant dispatch,
        // complete sensor pairing (v158): wall quads
        // $40/$C0 ($13680/$1373E) test only the vx-side
        // wall, return on hit with gsp=yvel, else the
        // ceiling pair $14F08, else (vy>=0) the floor
        // pair $14D70 with flat landing conversion.
        // Ceiling quad $80 ($136E2) and floor quad $00
        // ($135DE) test left wall then right wall
        // ($15042/$14EB4, FindWall d5=14, sensors x-+10),
        // then the ceiling/floor pair respectively:
        // sensors x-+width, y-+height, FindFloor d5=14
        // (ceiling) / d5=13 (floor), min distance with
        // tie to the left sensor, odd angle -> quadrant
        // centre ($14DD0). The old single-sided wall
        // occupancy scan (cap 32) ejected +32 east at
        // LZ1 f4828 where ROM left -1 / right -20 net -19
        // (v157 audit); pairing the wall test with the
        // ROM ceiling/floor push-out is what stops the
        // repeated -16 wall pushes inside ceiling mass
        // the unpaired candidate produced.
        if wall_quad {
            if self.air_wall_hit(ground, self.xvel < 0) {
                self.gsp = self.yvel;
                return;
            }
            // $1369A/$13758: ceiling pair; a hit pushes
            // down out of the mass at any depth and
            // zeroes vy only while rising.
            let (d, _ang, _other) = self.ceil_pair(ground);
            if d < 0 {
                self.y -= d << 8;
                if self.yvel < 0 {
                    self.yvel = 0;
                }
                return;
            }
            if self.yvel < 0 {
                return;
            }
            // $136BA/$13778: floor pair, flat conversion
            // (vy=0, gsp=xvel) whatever the angle.
            let (d, ang, _other) = self.floor_pair(ground);
            if d < 0 || (d == 0 && self.jumping) {
                self.land_flat(d, ang);
            }
            return;
        }
        if self.yvel < 0 {
            // Ceiling quadrant $136E2: left wall, right
            // wall, then ceiling pair.
            self.air_wall_hit(ground, true);
            self.air_wall_hit(ground, false);
            let (d, ang, _other) = self.ceil_pair(ground);
            if d < 0 {
                // Steep underside ((ang+$20)&$40, $13712)
                // lands on it: angle=ang, gsp=yvel negated
                // when ang<0. Capture SYZ pf827 vy-2408
                // becomes ground angle $50 gsp-2408.
                if (ang.wrapping_add(0x20) & 0x40) != 0 {
                    self.y -= d << 8;
                    self.angle = ang;
                    self.gsp = if ang < 0x80 { self.yvel } else { -self.yvel };
                    self.gsp = clamp(self.gsp, -MAX_GSP, MAX_GSP);
                    self.airborne = false;
                    self.jumping = false;
                    self.roll_jump = false;
                    self.just_landed = true;
                    if self.height == HEIGHT_ROLL {
                        self.height = HEIGHT_STAND;
                        self.width = WIDTH;
                        self.y -= 5 << 8;
                    }
                    if self.hurt_state {
                        self.hurt_state = false;
                        self.hurt_timer = HURT_INVULN_FRAMES;
                        self.gsp = 0;
                        self.xvel = 0;
                    }
                } else {
                    // Ceiling bonk at any depth ($1371E):
                    // push down out, vy=0. Dist0 is contact,
                    // not penetration (tst/bpl; capture SYZ
                    // pf1974 dist0 vy-72 keeps rising).
                    self.y -= d << 8;
                    self.yvel = 0;
                }
            }
            return;
        }
        // Floor quadrant $135DE: left wall, right wall,
        // then floor pair. Landing guard $1360E: land
        // unless both sensors are deeper than
        // -((yvel>>8)+8) (high byte of vy, addq #8,
        // neg); the snap uses the min sensor.
        self.air_wall_hit(ground, true);
        self.air_wall_hit(ground, false);
        let (d, ang, other) = self.floor_pair(ground);
        let threshold = -((self.yvel >> 8) + 8);
        if (d < 0 && other >= threshold) || (d == 0 && self.jumping) {
            self.land(d, ang);
        }
    }

    /// One ROM air wall test ($15042 left / $14EB4
    /// right): sensor x-+10 at centre height, FindWall
    /// d5=14. On embed push out and zero xvel.
    fn air_wall_hit<G: Ground>(&mut self, ground: &G, left: bool) -> bool {
        let (d, _) = if left {
            ground.air_wall_sensor((self.x_px() - 10) ^ 15, self.y_px(), true, self.layer)
        } else {
            ground.air_wall_sensor(self.x_px() + 10, self.y_px(), false, self.layer)
        };
        if d < 0 {
            if left {
                self.x -= d << 8;
            } else {
                self.x += d << 8;
            }
            self.xvel = 0;
            true
        } else {
            false
        }
    }

    /// ROM floor pair $14D70: FindFloor d5=13 sensors
    /// (x+width, y+height) then (x-width, y+height);
    /// returns (min dist, its angle, max dist), tie to
    /// the left sensor, odd angle -> $00.
    fn floor_pair<G: Ground>(&self, ground: &G) -> (i32, u8, i32) {
        let w = self.width as i32;
        let feet = self.y_px() + self.height as i32;
        let (dr, ar) = ground.floor_sensor(self.x_px() + w, feet, false, self.layer);
        let (dl, al) = ground.floor_sensor(self.x_px() - w, feet, false, self.layer);
        let (d, ang, other) = if dl <= dr { (dl, al, dr) } else { (dr, ar, dl) };
        (d, if ang & 1 != 0 { 0 } else { ang }, other)
    }

    /// ROM ceiling pair $14F08: FindFloor d5=14 sensors
    /// (x+width, (y-height)^15) then (x-width, ...);
    /// returns (min dist, its angle, max dist), tie to
    /// the left sensor, odd angle -> $80.
    fn ceil_pair<G: Ground>(&self, ground: &G) -> (i32, u8, i32) {
        let w = self.width as i32;
        let sy = (self.y_px() - self.height as i32) ^ 15;
        let (dr, ar) = ground.ceil_sensor(self.x_px() + w, sy, self.layer);
        let (dl, al) = ground.ceil_sensor(self.x_px() - w, sy, self.layer);
        let (d, ang, other) = if dl <= dr { (dl, al, dr) } else { (dr, ar, dl) };
        (d, if ang & 1 != 0 { 0x80 } else { ang }, other)
    }

    fn land(&mut self, dist: i32, ang: u8) {
        self.land_inner(dist, ang, false);
    }

    /// Wall-quadrant floor landing ($136D4/$13792):
    /// vy=0, gsp=xvel whatever the surface angle.
    fn land_flat(&mut self, dist: i32, ang: u8) {
        self.land_inner(dist, ang, true);
    }

    fn land_inner(&mut self, dist: i32, ang: u8, flat: bool) {
        // Steep-slope dist-1 landing does not snap y:
        // capture MZ pf1063 land x2178.945 y502.371
        // gsp558, ground step to x2180.512 y503.938
        // gsp568; snapping y-1 gave dy-1 thereafter
        // and re-slip at gsp558<640 (control lock
        // from the pf1061 slip blocks re-slip).
        if !(dist == -1 && ang >= 0x20 && ang <= 0xE0) {
            self.y += dist << 8;
        }
        self.angle = ang;
        // ROM $13630 landing conversion (floor
        // quadrant path): (ang+$20)&$40 steep
        // ($20-$5F/$A0-$DF): xvel=0, yvel capped
        // $FC0, gsp=yvel negated if ang<0;
        // else (ang+$10)&$20 shallow
        // ($10-$1F/$E0-$EF): yvel asr (kept),
        // gsp=yvel negated if ang<0; else flat
        // ($00-$0F/$60-$9F/$F0-$FF): yvel=0,
        // gsp=xvel. Capture SYZ pf1839 angle$10
        // vy2352 lands gsp1176 vy1176 vx384;
        // guest flat bucket gave gsp384 vy0 and
        // lost the slope run (dg-792). GHZ $F0
        // landing gsp=xvel=1536 is the flat case.
        if flat {
            self.yvel = 0;
            self.gsp = self.xvel;
        } else if (ang.wrapping_add(0x20) & 0x40) != 0 {
            self.xvel = 0;
            if self.yvel > 0xFC0 {
                self.yvel = 0xFC0;
            }
            self.gsp = self.yvel;
            if ang >= 0x80 {
                self.gsp = -self.gsp;
            }
        } else if (ang.wrapping_add(0x10) & 0x20) != 0 {
            self.yvel >>= 1;
            self.gsp = self.yvel;
            if ang >= 0x80 {
                self.gsp = -self.gsp;
            }
        } else {
            self.yvel = 0;
            self.gsp = self.xvel;
        }
        self.gsp = clamp(self.gsp, -MAX_GSP, MAX_GSP);
        self.airborne = false;
        self.jumping = false;
        self.roll_jump = false;
        self.just_landed = true;
        if self.rolling {
            self.rolling = false;
        }
        if self.height == HEIGHT_ROLL {
            self.height = HEIGHT_STAND;
            self.width = WIDTH;
            self.y -= 5 << 8;
        }
        if self.hurt_state {
            self.hurt_state = false;
            self.hurt_timer = HURT_INVULN_FRAMES;
            self.gsp = 0;
            self.xvel = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Flat {
        floor_y: i32,
    }
    impl Ground for Flat {
        fn floor_dist(&self, _x: i32, y: i32, _l: u8) -> (i32, u8) {
            (self.floor_y - y, 0)
        }
        fn ceil_dist(&self, _x: i32, _y: i32, _l: u8) -> (i32, u8) {
            (0x7FFF, 0)
        }
        fn wall_dist_left(&self, _x: i32, _y: i32, _l: u8) -> i32 {
            0x7FFF
        }
        fn wall_dist_right(&self, _x: i32, _y: i32, _l: u8) -> i32 {
            0x7FFF
        }
        fn solid_at(&self, _x: i32, y: i32, _l: u8) -> bool {
            y >= self.floor_y
        }
    }

    struct Slope {
        angle: u8,
    }
    impl Ground for Slope {
        fn floor_dist(&self, _x: i32, _y: i32, _l: u8) -> (i32, u8) {
            (0, self.angle)
        }
        fn ceil_dist(&self, _x: i32, _y: i32, _l: u8) -> (i32, u8) {
            (0x7FFF, 0)
        }
        fn wall_dist_left(&self, _x: i32, _y: i32, _l: u8) -> i32 {
            0x7FFF
        }
        fn wall_dist_right(&self, _x: i32, _y: i32, _l: u8) -> i32 {
            0x7FFF
        }
        fn solid_at(&self, _x: i32, _y: i32, _l: u8) -> bool {
            false
        }
    }

    struct Pit;
    impl Ground for Pit {
        fn floor_dist(&self, _x: i32, _y: i32, _l: u8) -> (i32, u8) {
            (0x7FFF, 0)
        }
        fn ceil_dist(&self, _x: i32, _y: i32, _l: u8) -> (i32, u8) {
            (0x7FFF, 0)
        }
        fn wall_dist_left(&self, _x: i32, _y: i32, _l: u8) -> i32 {
            0x7FFF
        }
        fn wall_dist_right(&self, _x: i32, _y: i32, _l: u8) -> i32 {
            0x7FFF
        }
        fn solid_at(&self, _x: i32, _y: i32, _l: u8) -> bool {
            false
        }
    }

    struct WallCeil {
        floor_y: i32,
        ceil_y: i32,
        wall_x: i32,
    }
    impl Ground for WallCeil {
        fn floor_dist(&self, _x: i32, y: i32, _l: u8) -> (i32, u8) {
            (self.floor_y - y, 0)
        }
        fn ceil_dist(&self, _x: i32, y: i32, _l: u8) -> (i32, u8) {
            (y - self.ceil_y, 0x80)
        }
        fn wall_dist_left(&self, _x: i32, _y: i32, _l: u8) -> i32 {
            0x7FFF
        }
        fn wall_dist_right(&self, x: i32, _y: i32, _l: u8) -> i32 {
            self.wall_x - x
        }
        fn solid_at(&self, x: i32, y: i32, _l: u8) -> bool {
            y >= self.floor_y || y <= self.ceil_y || x >= self.wall_x
        }
    }

    fn pad_right() -> PadInput {
        let mut p = PadInput::new();
        p.right = true;
        p
    }

    #[test]
    fn accel_reaches_top_speed_and_not_beyond() {
        let g = Flat { floor_y: 200 };
        let mut s = Player::new(100, 181);
        let pad = pad_right();
        let prev = pad_right();
        for _ in 0..600 {
            s.update(&pad, &prev, &g);
            assert!(s.gsp <= TOP_SPEED);
        }
        assert_eq!(s.gsp, 0x600);
        assert!(s.x_px() > 100);
        assert!(!s.airborne);
    }

    #[test]
    fn air_wall_quadrant_sets_gsp_only_when_horizontal_dominant() {
        // MZ pf1551 roll-jump vx1018 vy17->73 wall
        // quad$C0: gsp2054 -> 73 (ROM $13750).
        // SYZ pf1073 vx339 vy1000->1056 floor quad:
        // gsp605 retained.
        let g = WallCeil {
            floor_y: 10000,
            ceil_y: -10000,
            wall_x: 110,
        };
        let pad = PadInput::new();
        let mut s = Player::new(100, 100);
        s.airborne = true;
        s.rolling = true;
        s.jumping = true;
        s.height = 14;
        s.xvel = 1018;
        s.yvel = 17;
        s.gsp = 2054;
        s.update(&pad, &pad, &g);
        assert_eq!((s.xvel, s.yvel, s.gsp), (0, 73, 73));
        let mut t = Player::new(100, 100);
        t.airborne = true;
        t.rolling = true;
        t.height = 14;
        t.xvel = 339;
        t.yvel = 1000;
        t.gsp = 605;
        t.update(&pad, &pad, &g);
        assert_eq!((t.xvel, t.yvel, t.gsp), (0, 1056, 605));
    }

    #[test]
    fn friction_stops_from_top_speed() {
        // 0x600 / 0xC per frame = 128 frames to stop.
        let g = Flat { floor_y: 200 };
        let mut s = Player::new(0, 181);
        s.gsp = TOP_SPEED;
        let pad = PadInput::new();
        let start_x = s.x;
        let mut frames = 0;
        while s.gsp != 0 && frames < 1000 {
            s.update(&pad, &pad, &g);
            frames += 1;
        }
        assert_eq!(frames, 128);
        // Distance: sum of (1536-12k) for k=1..=127 subpixels ~= 383 px.
        let dist_px = (s.x - start_x) >> 8;
        assert!(dist_px > 370 && dist_px < 400, "dist {}", dist_px);
    }

    fn jump_apex_and_airtime(underwater: bool, hold_frames: i32) -> (i32, i32) {
        let g = Flat { floor_y: 400 };
        let mut s = Player::new(100, 381);
        if underwater {
            s.underwater = true;
        }
        let mut pad = PadInput::new();
        pad.a = true;
        let prev = PadInput::new();
        s.update(&pad, &prev, &g); // jump frame
        assert!(s.airborne);
        let start_y = 381;
        let mut min_y = s.y_px();
        let mut frames = 1;
        while s.airborne && frames < 500 {
            let mut p = PadInput::new();
            if frames < hold_frames {
                p.a = true;
            }
            s.update(&p, &p, &g);
            if s.y_px() < min_y {
                min_y = s.y_px();
            }
            frames += 1;
        }
        (start_y - min_y, frames)
    }

    #[test]
    fn jump_apex_and_airtime_match_constants() {
        // v=0x680, g=0x38: apex ~= v^2/(2g) = 96 px, airtime ~= 2v/g = 59.
        let (apex, airtime) = jump_apex_and_airtime(false, 500);
        assert!(apex > 85 && apex < 110, "apex {}", apex);
        assert!(airtime > 50 && airtime < 72, "airtime {}", airtime);
    }

    #[test]
    fn variable_jump_release_is_lower() {
        let (full, _) = jump_apex_and_airtime(false, 500);
        let (cut, _) = jump_apex_and_airtime(false, 1);
        assert!(cut < full - 20, "cut {} full {}", cut, full);
    }

    #[test]
    fn underwater_jump_is_floatier() {
        let (dry, dry_time) = jump_apex_and_airtime(false, 500);
        let (wet, wet_time) = jump_apex_and_airtime(true, 500);
        // Documented values (jump 0x380, gravity 0x10) give a similar apex
        // to dry (0x680 / 0x38) but a much longer, floatier arc: the
        // launch velocity is lower, the height is not. Asserting a lower
        // apex would contradict the documented constants.
        assert!(wet > dry - 15 && wet < dry + 15, "wet {} dry {}", wet, dry);
        assert!(wet_time > dry_time + 20, "wet {} dry {}", wet_time, dry_time);
    }

    #[test]
    fn rolling_accelerates_downhill() {
        let g = Slope { angle: 0x1F };
        let mut s = Player::new(100, 100);
        s.angle = 0x1F;
        s.rolling = true;
        s.height = HEIGHT_ROLL;
        s.gsp = 0x200;
        let mut pad = PadInput::new();
        pad.down = true;
        for _ in 0..10 {
            s.update(&pad, &pad, &g);
        }
        // Slope gain/frame: sin(0x1F)*0x50>>8 = 39, minus
        // roll friction 6, over 10 frames.
        assert!(s.gsp > 0x200 + 200, "gsp {:#x}", s.gsp);
        assert!(s.rolling);
    }

    #[test]
    fn running_slope_factor_uphill_slows() {
        let g = Slope { angle: 0xE0 };
        let mut s = Player::new(100, 100);
        s.angle = 0xE0;
        s.gsp = 0x600;
        let pad = pad_right();
        for _ in 0..10 {
            s.update(&pad, &pad, &g);
        }
        // Uphill slope factor sin(-45)*0x20/256 ~= -22/frame, partly
        // offset by +12/frame acceleration once below top speed.
        assert!(s.gsp < 0x600 - 80, "gsp {:#x}", s.gsp);
    }

    #[test]
    fn slope_slip_boundary_e0_flat_20_repel() {
        // Capture/tap MZ pf1060: angle $20, Left braking
        // gsp737 -> slope759 -> brake631, move vx446,
        // then ROM $13546 slip at tick end: airborne,
        // angle/vx retained, gsp0, lock30.
        let g = Slope { angle: 0x20 };
        let mut s = Player::new(100, 100);
        s.angle = 0x20;
        s.gsp = 737;
        let mut pad = PadInput::new();
        pad.left = true;
        s.update(&pad, &pad, &g);
        assert!(s.airborne);
        assert_eq!(s.angle, 0x20);
        assert_eq!(s.gsp, 0);
        assert_eq!(s.xvel, 446);
        assert_eq!(s.control_lock, 30);
        let pad = PadInput::new();
        // $E0 is flat-quadrant boundary: no repel.
        let g2 = Slope { angle: 0xE0 };
        let mut t = Player::new(100, 100);
        t.angle = 0xE0;
        t.gsp = 631;
        let pad_r = pad_right();
        t.update(&pad_r, &pad_r, &g2);
        assert!(!t.airborne);
        // Lock blocks re-slip (MZ pf1064 land gsp568).
        let mut u = Player::new(100, 100);
        u.angle = 0x20;
        u.gsp = 568;
        u.control_lock = 30;
        u.update(&pad, &pad, &g);
        assert!(!u.airborne);
    }

    #[test]
    fn steep_slope_lock_idle_net_slope_minus_friction() {
        // Tap MZ pf1072-73: angle $20 gsp648 lock,
        // idle step net +10 (slope22-friction12) to
        // 658, next idle step to 668 before Right.
        let g = Slope { angle: 0x20 };
        let mut s = Player::new(100, 100);
        s.angle = 0x20;
        s.gsp = 648;
        s.control_lock = 20;
        let pad = PadInput::new();
        s.update(&pad, &pad, &g);
        assert_eq!(s.gsp, 658);
        // Lock decrements at tick end (ROM $13582).
        assert_eq!(s.control_lock, 19);
    }

    #[test]
    fn air_upward_vy_capped_for_integration() {
        // Capture GHZ pf1970 vy-4156 integrates -4032.
        let g = Pit;
        let mut s = Player::new(100, 400);
        s.airborne = true;
        s.yvel = -4156;
        let pad = PadInput::new();
        let y0 = s.y;
        s.update(&pad, &pad, &g);
        assert_eq!(s.y - y0, -4032);
    }

    #[test]
    fn ceiling_quadrant_skips_slope_factor() {
        // Capture SYZ angle $88: dgsp friction only.
        let g = Slope { angle: 0x88 };
        let mut s = Player::new(100, 100);
        s.angle = 0x88;
        s.gsp = 1000;
        let pad = PadInput::new();
        s.update(&pad, &pad, &g);
        assert_eq!(s.gsp, 1000 - 12);
    }

    #[test]
    fn bumper_bounce_has_no_air_control_lock() {
        // ROM bumper $47 clears lock state; capture
        // SYZ pf873 first Right step accelerates
        // vx -721 -> -697.
        let g = Pit;
        let mut s = Player::new(100, 400);
        s.airborne = true;
        s.xvel = -721;
        let pad = pad_right();
        s.update(&pad, &pad, &g);
        assert_eq!(s.xvel, -721 + 24);
    }

    #[test]
    fn air_accel_rom_order_clamp_and_lock() {
        // ROM $13248: accel before drag, clamp-down
        // above top, Left-then-Right, $3E control
        // lock does not block air accel.
        let g = Pit;
        let mut s = Player::new(100, 400);
        s.airborne = true;
        s.xvel = 1211;
        s.yvel = -56;
        s.control_lock = 30;
        let pad = pad_right();
        s.update(&pad, &pad, &g);
        assert_eq!(s.xvel, 1197); // (1211+24) - (1235>>5)
        assert_eq!(s.control_lock, 30);
        let mut t = Player::new(100, 400);
        t.airborne = true;
        t.xvel = TOP_SPEED + 500;
        t.yvel = 100; // no drag falling
        t.update(&pad, &pad, &g);
        assert_eq!(t.xvel, TOP_SPEED);
        let mut u = Player::new(100, 400);
        u.airborne = true;
        u.yvel = 100;
        let mut both = PadInput::new();
        both.left = true;
        both.right = true;
        u.update(&both, &both, &g);
        assert_eq!(u.xvel, 0); // -24 then +24
        assert!(!u.facing_left);
    }

    #[test]
    fn ground_accel_rom_clamp_and_both_held() {
        // ROM $1307E/$130EA sequential, clamp-down
        // above top; slope $134D4 has no top cap.
        let g = Flat { floor_y: 200 };
        let mut s = Player::new(100, 181);
        s.gsp = TOP_SPEED + 500;
        let pad = pad_right();
        s.update(&pad, &pad, &g);
        assert_eq!(s.gsp, TOP_SPEED);
        let mut t = Player::new(100, 181);
        let mut both = PadInput::new();
        both.left = true;
        both.right = true;
        t.update(&both, &both, &g);
        // Left accel -12, then Right braking crosses
        // zero to +decel.
        assert_eq!(t.gsp, DECEL);
        assert!(t.facing_left);
    }

    #[test]
    fn skid_decel() {
        let g = Flat { floor_y: 200 };
        let mut s = Player::new(100, 181);
        s.gsp = TOP_SPEED;
        let mut pad = PadInput::new();
        pad.left = true;
        s.update(&pad, &pad, &g);
        assert_eq!(s.gsp, TOP_SPEED - DECEL);
        assert!(s.skidding);
        assert!(!s.facing_left); // still facing motion while skidding
    }

    #[test]
    fn roll_enter_and_unroll() {
        let g = Flat { floor_y: 200 };
        let mut s = Player::new(100, 181);
        s.gsp = 0x400;
        let mut pad = PadInput::new();
        pad.down = true;
        s.update(&pad, &pad, &g);
        assert!(s.rolling);
        assert_eq!(s.height, HEIGHT_ROLL);
        // Roll friction 6/frame on flat ground eventually unrolls.
        let mut frames = 0;
        while s.rolling && frames < 1000 {
            s.update(&pad, &pad, &g);
            frames += 1;
        }
        assert!(!s.rolling);
        assert!(s.gsp.abs() < UNROLL_SPEED);
    }

    #[test]
    fn hurt_knockback_and_invincibility() {
        let mut s = Player::new(100, 181);
        s.rings = 10;
        assert!(s.hurt(120)); // source to the right: knocked left/up
        assert_eq!(s.xvel, -HURT_XVEL);
        assert_eq!(s.yvel, -HURT_YVEL);
        assert_eq!(s.rings, 0);
        assert_eq!(s.pending_scatter, 10);
        assert_eq!(s.hurt_timer, HURT_INVULN_FRAMES);
        assert!(!s.hurt(120)); // invulnerable during blink window
        // Shield absorbs instead of rings; no rings/shield dies.
        let mut t = Player::new(100, 181);
        t.shield = true;
        t.rings = 5;
        assert!(t.hurt(80));
        assert!(!t.shield);
        assert_eq!(t.rings, 5);
        assert_eq!(t.xvel, HURT_XVEL);
        let mut u = Player::new(100, 181);
        assert!(u.hurt(80));
        assert!(u.dead);
    }

    #[test]
    fn rev00_spikes_ignore_hurt_invincibility() {
        // REV00 spike bug: second spike hit during the blink
        // window still hurts (here: kills, rings already gone).
        let mut s = Player::new(100, 181);
        s.rings = 10;
        assert!(s.hurt_spikes_rev00(120));
        assert_eq!(s.rings, 0);
        assert!(s.hurt_timer > 0);
        assert!(!s.hurt(120)); // ordinary damage respects blink
        assert!(s.hurt_spikes_rev00(120)); // spikes do not
        assert!(s.dead);
        // Powerup invincibility still protects from spikes.
        let mut t = Player::new(100, 181);
        t.give_invincibility();
        assert!(!t.hurt_spikes_rev00(120));
    }

    #[test]
    fn landing_converts_yvel_to_gsp_on_slope() {
        let g = Slope { angle: 0x20 };
        let mut s = Player::new(100, 100);
        s.airborne = true;
        s.jumping = true;
        s.height = HEIGHT_ROLL;
        s.xvel = 0;
        s.yvel = 0x800;
        let pad = PadInput::new();
        s.update(&pad, &pad, &g);
        assert!(!s.airborne);
        assert_eq!(s.angle, 0x20);
        // Steep-slope bucket: gsp takes (falling) yvel, signed downhill.
        assert!(s.gsp > 0x700, "gsp {:#x}", s.gsp);
        assert!(s.just_landed);
    }

    #[test]
    fn falling_off_steep_slope_at_low_speed() {
        let g = Slope { angle: 0x40 };
        let mut s = Player::new(100, 100);
        s.angle = 0x40; // right wall
        s.gsp = 0x100; // below 2.5 px/frame
        let pad = PadInput::new();
        s.update(&pad, &pad, &g);
        assert!(s.airborne);
        assert_eq!(s.gsp, 0);
        assert!(s.control_lock > 0);
    }

    #[test]
    fn wall_and_ceiling_and_pit() {
        let g = WallCeil {
            floor_y: 200,
            ceil_y: 100,
            wall_x: 300,
        };
        let mut s = Player::new(290, 181);
        s.gsp = TOP_SPEED;
        let pad = pad_right();
        s.update(&pad, &pad, &g);
        assert!(s.x_px() + s.width as i32 <= 300);
        assert!(s.pushing);
        // Ceiling: rising into it zeroes yvel.
        let mut t = Player::new(100, 130);
        t.airborne = true;
        t.jumping = true;
        t.height = HEIGHT_ROLL;
        t.yvel = -0x600;
        let mut hold = PadInput::new();
        hold.a = true;
        for _ in 0..10 {
            t.update(&hold, &hold, &g);
            if t.yvel == 0 {
                break;
            }
        }
        assert!(t.y_px() - t.height as i32 >= 100);
        // Pit: grounded player becomes airborne.
        let mut u = Player::new(100, 181);
        u.gsp = 0x300;
        u.update(&pad, &pad, &Pit);
        assert!(u.airborne);
    }

    #[test]
    fn speed_shoes_and_water_values() {
        let mut s = Player::new(0, 0);
        assert_eq!(s.top_speed(), 0x600);
        assert_eq!(s.accel(), 0x0C);
        s.give_speed_shoes();
        assert_eq!(s.top_speed(), 0xC00);
        assert_eq!(s.accel(), 0x18);
        s.set_underwater(true);
        // v137: timer NOT cancelled by water (ROM
        // $12D78 writes speeds only); expiry pending.
        assert_eq!(s.speed_shoes_timer, POWERUP_FRAMES);
        assert_eq!(s.top_speed(), 0x300);
        assert_eq!(s.accel(), 0x06);
        assert_eq!(s.decel(), 0x40);
        assert_eq!(s.jump_velocity(), 0x380);
        assert_eq!(s.gravity(), 0x10);
    }

    #[test]
    fn powerup_timers_v137() {
        // ROM $A3A2/$A3EC timers $4B0; $12CE2 expiry.
        let pad = PadInput::new();
        let mut s = Player::new(0, 0);
        s.set_underwater(true);
        s.give_speed_shoes(); // underwater: full speeds
        assert_eq!(s.speed_shoes_timer, 1200);
        assert_eq!(s.top_speed(), 0xC00);
        assert_eq!(s.accel(), 0x18);
        assert_eq!(s.decel(), 0x80);
        s.set_underwater(false); // exit overwrites speeds
        assert_eq!(s.top_speed(), 0x600);
        assert_eq!(s.speed_shoes_timer, 1200);
        s.set_underwater(true);
        s.speed_shoes_timer = 1;
        s.update(&pad, &pad, &Pit);
        assert!(s.speed_shoes_expired);
        // Expiry in water restores $600/$C/$80.
        assert_eq!(s.top_speed(), 0x600);
        assert_eq!(s.accel(), 0x0C);
        assert_eq!(s.decel(), 0x80);
        let mut t = Player::new(0, 0);
        t.give_invincibility();
        assert_eq!(t.invincible_timer, 1200);
        t.invincible_timer = 1;
        t.update(&pad, &pad, &Pit);
        assert!(t.invincible_expired);
    }

    #[test]
    fn water_transition_v136() {
        // ROM $12D78: enter xvel/2, yvel/4, gsp kept;
        // exit yvel*2 unconditional capped -0x1000;
        // splash iff scaled yvel != 0, both ways.
        let mut s = Player::new(0, 0);
        s.xvel = 0x601;
        s.yvel = 0x1000;
        s.gsp = 0x600;
        assert!(s.set_underwater(true));
        assert_eq!(s.xvel, 0x300);
        assert_eq!(s.yvel, 0x400);
        assert_eq!(s.gsp, 0x600);
        assert!(!s.set_underwater(true));
        s.yvel = 0x300;
        assert!(s.set_underwater(false));
        assert_eq!(s.yvel, 0x600);
        s.set_underwater(true);
        s.yvel = -0x900;
        assert!(s.set_underwater(false));
        assert_eq!(s.yvel, -0x1000);
        s.yvel = 0;
        assert!(!s.set_underwater(true));
        assert!(!s.set_underwater(false));
        s.yvel = -3;
        assert!(s.set_underwater(true));
        assert_eq!(s.yvel, -1);
    }

    #[test]
    fn drowning_and_air_reset() {
        let g = Flat { floor_y: 200 };
        let mut s = Player::new(100, 181);
        s.underwater = true;
        s.drown_timer = 3;
        let pad = PadInput::new();
        s.update(&pad, &pad, &g);
        s.reset_air();
        assert_eq!(s.drown_timer, DROWN_FRAMES);
        s.drown_timer = 1;
        s.update(&pad, &pad, &g);
        assert!(s.dead);
    }

    #[test]
    fn sine_table_cardinals() {
        assert_eq!(sin256(0), 0);
        assert_eq!(sin256(0x40), 256);
        assert_eq!(sin256(0x80), 0);
        assert_eq!(sin256(0xC0), -256);
        assert_eq!(cos256(0), 256);
        assert_eq!(sin256(0x20), 181);
        assert_eq!(sin256(0xE0), -181);
    }

    #[test]
    fn no_terminal_fall_cap_v169() {
        // ROM has no $1000 fall cap (lane C): from rest
        // yvel passes $1000 after ~73f of $38 gravity.
        let g = Flat { floor_y: 100000 };
        let mut s = Player::new(100, 100);
        s.airborne = true;
        let pad = PadInput::new();
        for _ in 0..100 {
            s.update(&pad, &pad, &g);
        }
        assert_eq!(s.yvel, 100 * 0x38);
        assert!(s.yvel > 0x1000);
        // Death pop-up is exactly -$700 (KillSonic).
        s.die();
        assert_eq!(s.yvel, -0x700);
        // Pole lock suspends physics, timers run.
        let mut p = Player::new(100, 100);
        p.pole_grabbed = true;
        p.airborne = true;
        p.yvel = 0x400;
        p.update(&pad, &pad, &g);
        assert_eq!((p.x_px(), p.y_px(), p.yvel), (100, 100, 0x400));
    }

    #[test]
    fn look_offset_ramps() {
        let g = Flat { floor_y: 200 };
        let mut s = Player::new(100, 181);
        let mut pad = PadInput::new();
        pad.up = true;
        for _ in 0..100 {
            s.update(&pad, &pad, &g);
        }
        assert_eq!(s.look_offset, -104); // ROM lookshift $C8
        assert!(s.looking_up);
    }
}

// --- dev-tools Clone impls (Task B planner) ---
// Manual impls (no derive in the guest), cfg-gated:
// the shipped guest build never enables dev-tools,
// so these do not exist in the package. They let the
// dev harness clone engine state for lookahead search.
#[cfg(feature = "dev-tools")]
impl Clone for PadInput {
    fn clone(&self) -> PadInput {
        PadInput {
            up: self.up.clone(),
            down: self.down.clone(),
            left: self.left.clone(),
            right: self.right.clone(),
            a: self.a.clone(),
            b: self.b.clone(),
            c: self.c.clone(),
            start: self.start.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for Player {
    fn clone(&self) -> Player {
        Player {
            x: self.x.clone(),
            y: self.y.clone(),
            xvel: self.xvel.clone(),
            yvel: self.yvel.clone(),
            gsp: self.gsp.clone(),
            angle: self.angle.clone(),
            facing_left: self.facing_left.clone(),
            airborne: self.airborne.clone(),
            rolling: self.rolling.clone(),
            jumping: self.jumping.clone(),
            pushing: self.pushing.clone(),
            underwater: self.underwater.clone(),
            dead: self.dead.clone(),
            on_object: self.on_object.clone(),
            leave_grace: self.leave_grace.clone(),
            rings: self.rings.clone(),
            lives: self.lives.clone(),
            score: self.score.clone(),
            invincible_timer: self.invincible_timer.clone(),
            speed_shoes_timer: self.speed_shoes_timer.clone(),
            speed_top: self.speed_top.clone(),
            speed_accel: self.speed_accel.clone(),
            speed_decel: self.speed_decel.clone(),
            invincible_expired: self.invincible_expired.clone(),
            speed_shoes_expired: self.speed_shoes_expired.clone(),
            shield: self.shield.clone(),
            hurt_timer: self.hurt_timer.clone(),
            drown_timer: self.drown_timer.clone(),
            look_offset: self.look_offset.clone(),
            width: self.width.clone(),
            height: self.height.clone(),
            layer: self.layer.clone(),
            control_lock: self.control_lock.clone(),
            skidding: self.skidding.clone(),
            crouching: self.crouching.clone(),
            looking_up: self.looking_up.clone(),
            balancing: self.balancing.clone(),
            hurt_state: self.hurt_state.clone(),
            roll_jump: self.roll_jump.clone(),
            pending_scatter: self.pending_scatter.clone(),
            just_landed: self.just_landed.clone(),
            pole_grabbed: self.pole_grabbed.clone(),
            look_delay: self.look_delay.clone(),
        }
    }
}
