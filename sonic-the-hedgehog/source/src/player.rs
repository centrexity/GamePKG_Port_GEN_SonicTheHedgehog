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
/// UNVERIFIED: terminal fall speed cap, 16 px/frame.
pub const MAX_FALL: i32 = 0x1000;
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
/// UNVERIFIED: death pop-up speed, 7 px/frame up.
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
    pub rings: u16,
    pub lives: i16,
    pub score: u32,
    pub invincible_timer: u16,
    pub speed_shoes_timer: u16,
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
            rings: 0,
            lives: 3,
            score: 0,
            invincible_timer: 0,
            speed_shoes_timer: 0,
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
            look_delay: 0,
        }
    }

    pub fn x_px(&self) -> i32 {
        self.x >> 8
    }

    pub fn y_px(&self) -> i32 {
        self.y >> 8
    }

    /// Top speed accounting for speed shoes (doubled) and water (halved).
    /// Entering water cancels speed shoes in the original; if both flags
    /// are somehow set the effects cancel here.
    pub fn top_speed(&self) -> i32 {
        let mut top = TOP_SPEED;
        if self.speed_shoes_timer > 0 {
            top *= 2;
        }
        if self.underwater {
            top /= 2;
        }
        top
    }

    /// Ground acceleration accounting for speed shoes / water.
    pub fn accel(&self) -> i32 {
        let mut acc = ACCEL;
        if self.speed_shoes_timer > 0 {
            acc *= 2;
        }
        if self.underwater {
            acc /= 2;
        }
        acc
    }

    pub fn friction(&self) -> i32 {
        // Friction tracks acceleration in the original value set.
        self.accel()
    }

    pub fn decel(&self) -> i32 {
        if self.underwater {
            DECEL / 2
        } else {
            DECEL
        }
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
        self.speed_shoes_timer = POWERUP_FRAMES;
    }

    /// Reset the drowning countdown (air bubble / leaving water).
    pub fn reset_air(&mut self) {
        self.drown_timer = DROWN_FRAMES;
    }

    /// Enter/leave water. Entering halves velocities and cancels speed
    /// shoes (original behaviour); leaving restores air.
    pub fn set_underwater(&mut self, in_water: bool) {
        if in_water == self.underwater {
            return;
        }
        self.underwater = in_water;
        if in_water {
            self.xvel /= 2;
            self.yvel /= 2;
            self.gsp /= 2;
            self.speed_shoes_timer = 0;
            self.drown_timer = DROWN_FRAMES;
        } else {
            // UNVERIFIED: leaving water doubles vertical speed in the
            // original only when jumping out; kept simple and documented.
            if self.yvel < 0 {
                self.yvel *= 2;
            }
            self.reset_air();
        }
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
        if self.invincible_timer > 0 {
            self.invincible_timer -= 1;
        }
        if self.speed_shoes_timer > 0 {
            self.speed_shoes_timer -= 1;
        }
        // Post-hurt blink counts down once back in control (after landing);
        // during knockback flight it is held at the full value.
        if self.hurt_timer > 0 && !self.hurt_state {
            self.hurt_timer -= 1;
        }
        if self.dead {
            self.yvel = clamp(self.yvel + GRAVITY, -MAX_FALL, MAX_FALL);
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
        // UNVERIFIED: exact look offset magnitude/rate; 104 px at
        // 2 px/frame after a short delay is the documented ballpark.
        let still = !self.airborne && self.gsp == 0 && !self.rolling;
        if still && pad.up && !pad.left && !pad.right {
            self.looking_up = true;
            self.crouching = false;
            if self.look_delay < 30 {
                self.look_delay += 1;
            } else if self.look_offset > -104 {
                self.look_offset -= 2;
            }
        } else if still && pad.down && !pad.left && !pad.right {
            self.crouching = true;
            self.looking_up = false;
            if self.look_delay < 30 {
                self.look_delay += 1;
            } else if self.look_offset < 104 {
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

        // Slip off walls/ceilings at low ground speed.
        if self.angle >= 0x40 && self.angle <= 0xC0 && self.gsp.abs() < SLOPE_FALL_SPEED {
            let sin = sin256(self.angle);
            let cos = cos256(self.angle);
            self.xvel = (self.gsp * cos) >> 8;
            self.yvel = (self.gsp * sin) >> 8;
            self.gsp = 0;
            self.airborne = true;
            self.control_lock = CONTROL_LOCK_FRAMES;
            self.angle = 0;
            return;
        }

        let locked = self.control_lock > 0;
        if locked {
            self.control_lock -= 1;
        }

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
            let factor = if self.rolling {
                let downhill = sin == 0 || (self.gsp >= 0) == (sin > 0);
                if downhill {
                    SLOPE_FACTOR_ROLL_DOWN
                } else {
                    SLOPE_FACTOR_ROLL_UP
                }
            } else {
                SLOPE_FACTOR
            };
            let delta = (sin * factor) >> 8;
            // Running slope factor cannot push ground
            // speed past top speed (capture GHZ demo:
            // gsp pinned at 1536 down angle-$10 slope;
            // only rolling exceeds top speed).
            if self.rolling
                || self.gsp.abs() < self.top_speed()
                || (delta > 0) != (self.gsp > 0)
            {
                self.gsp += delta;
                // Crossing top speed by slope alone caps
                // at top speed: capture GHZ loop exit
                // gsp1533 angle $4C slope+30 -> 1536,
                // not 1563, and stays 1536 down $44/$3C.
                if !self.rolling
                    && (delta > 0) == (self.gsp > 0)
                    && self.gsp.abs() > self.top_speed()
                {
                    self.gsp = self.top_speed() * self.gsp.signum();
                }
            }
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
        } else if locked && (pad.left ^ pad.right) {
            // Direction held during control lock: input
            // branch is taken but accel/decel is blocked,
            // so no friction either. Capture SYZ spring
            // step529 gsp4096, held Left+Down steps
            // 530-531 gsp stays 4096; friction 12 applies
            // step532 when only Down is held (roll entry).
        } else if !locked && (pad.left ^ pad.right) {
            let dir: i32 = if pad.right { 1 } else { -1 };
            if self.gsp != 0 && (self.gsp > 0) != (dir > 0) {
                // Braking / skid.
                if self.gsp.abs() >= 0x400 {
                    self.skidding = true;
                }
                let was_positive = self.gsp > 0;
                self.gsp += dir * self.decel();
                if self.gsp != 0 && (self.gsp > 0) != was_positive {
                    // Crossed zero this frame: original sets the speed to
                    // the deceleration value in the new direction.
                    self.gsp = dir * self.decel();
                }
                if self.gsp == 0 || (self.gsp > 0) == (dir > 0) {
                    self.facing_left = dir < 0;
                }
            } else {
                self.facing_left = dir < 0;
                let top = self.top_speed();
                if self.gsp.abs() < top {
                    self.gsp += dir * self.accel();
                    if self.gsp.abs() > top {
                        self.gsp = dir * top;
                    }
                }
                // Above top speed (from a slope) holding forward neither
                // accelerates nor brakes on flat ground.
            }
        } else {
            // Friction when no direction is held (also
            // during control lock: SYZ step532 above).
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
            // Walked/rolled off a ledge.
            self.airborne = true;
            self.jumping = false;
            self.xvel = (self.gsp * cos256(self.angle)) >> 8;
            self.yvel = (self.gsp * sin256(self.angle)) >> 8;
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

        // Air control (locked after a roll jump or during control lock).
        let locked = self.control_lock > 0 || self.roll_jump || self.hurt_state;
        if self.control_lock > 0 {
            self.control_lock -= 1;
        }
        if !locked && (pad.left ^ pad.right) {
            let dir: i32 = if pad.right { 1 } else { -1 };
            self.facing_left = dir < 0;
            let air_acc = if self.underwater {
                AIR_ACCEL / 2
            } else if self.speed_shoes_timer > 0 {
                AIR_ACCEL * 2
            } else {
                AIR_ACCEL
            };
            let top = self.top_speed();
            if dir > 0 && self.xvel < top {
                self.xvel += air_acc;
                if self.xvel > top {
                    self.xvel = top;
                }
            } else if dir < 0 && self.xvel > -top {
                self.xvel -= air_acc;
                if self.xvel < -top {
                    self.xvel = -top;
                }
            }
        }

        // Air drag while rising slowly: xvel bleeds by
        // 1/32 per frame, arithmetic shift (capture SYZ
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
        self.yvel = clamp(self.yvel + self.gravity(), -MAX_FALL, MAX_FALL);

        // Angle rotates back toward flat at 2.8125 degrees/frame
        // (2 angle units of 256 per frame, documented approximation).
        if self.angle != 0 {
            if self.angle <= 128 {
                self.angle = self.angle.saturating_sub(2);
            } else {
                self.angle = self.angle.wrapping_add(2);
            }
        }

        let w = self.width as i32;
        let push = PUSH_RADIUS;
        // Wall sensors. Falling (not rolling/jumping)
        // into a wall sets gsp = yvel: capture SYZ
        // pf783 vx924 vy224 -> vx0 gsp224, retained
        // while sliding down the shaft. Rolling wall
        // hits retain gsp (SYZ pf1073 gsp605), as do
        // rising jump hits (GHZ pf791 gsp1146).
        if self.xvel > 0 {
            let d = ground.wall_dist_right(self.x_px() + push, self.y_px(), self.layer);
            if d < 0 {
                self.x += d << 8;
                self.xvel = 0;
                if !self.rolling && !self.jumping && self.yvel > 0 {
                    self.gsp = self.yvel;
                }
            }
        } else if self.xvel < 0 {
            let d = ground.wall_dist_left(self.x_px() - push, self.y_px(), self.layer);
            if d < 0 {
                self.x -= d << 8;
                self.xvel = 0;
                if !self.rolling && !self.jumping && self.yvel > 0 {
                    self.gsp = self.yvel;
                }
            }
        }
        // Ceiling sensors while rising.
        if self.yvel < 0 {
            let head = self.y_px() - self.height as i32;
            let (dl, al) = ground.ceil_dist(self.x_px() - w + 1, head, self.layer);
            let (dr, ar) = ground.ceil_dist(self.x_px() + w - 1, head, self.layer);
            let (d, ang) = if dl < dr { (dl, al) } else { (dr, ar) };
            // Rising into a steep slope underside (wall
            // quadrant angle) lands on it instead of a
            // ceiling bonk: capture SYZ pf827 vy-2408
            // becomes ground angle $50 gsp-2408 and runs
            // up the curve; port zeroed vy and fell back.
            if d <= 0 && d >= -GROUND_STICK
                && ((ang >= 0x20 && ang <= 0x5F) || (ang >= 0xA0 && ang <= 0xDF))
            {
                self.y -= d << 8;
                self.angle = ang;
                self.gsp = if ang < 0x80 { self.yvel } else { -self.yvel };
                self.gsp = clamp(self.gsp, -MAX_GSP, MAX_GSP);
                self.airborne = false;
                self.jumping = false;
                self.roll_jump = false;
                self.just_landed = true;
                return;
            }
            // Genuine ceiling hit penetrates at most jump
            // speed (~7px). Deeper means the head sensor is
            // side-embedded in a cliff face while jumping
            // beside it (capture GHZ demo pf790: Sonic
            // climbs the face, vx zeroed by wall sensor,
            // gsp retained); pushing down there drops him
            // through the floor.
            if d <= 0 && d >= -8 {
                self.y -= d << 8;
                self.yvel = 0;
            }
            return;
        }
        // Floor landing. A sensor embedded deeper than
        // stick range is side-embedded in a wall face,
        // not landing on its top (SYZ demo pf637: right
        // sensor dist-22 inside the wall block while
        // falling beside it, capture keeps falling;
        // port landed and snapped up the wall).
        let feet = self.y_px() + self.height as i32;
        let (dl, al) = ground.floor_dist(self.x_px() - w, feet, self.layer);
        let (dr, ar) = ground.floor_dist(self.x_px() + w, feet, self.layer);
        // Hurt knockback landing requires penetration
        // (dist < 0): capture MZ pf856 hurt feet444
        // left sensor dist0 angle8, Sonic stays air
        // (vy1184) and lands pf858 at x1631.547;
        // dist<=0 landed pf856 at x1629.547. Normal
        // jumping landing at dist0 lands (MZ pf982
        // left sensor1909 dist0 angle8).
        let cand = |d: i32| {
            (d < 0 || (d == 0 && !self.hurt_state))
                && d >= -GROUND_STICK
        };
        let chosen = match (cand(dl), cand(dr)) {
            (true, true) => Some(if dl <= dr { (dl, al) } else { (dr, ar) }),
            (true, false) => Some((dl, al)),
            (false, true) => Some((dr, ar)),
            (false, false) => None,
        };
        if let Some((dist, ang)) = chosen {
            self.land(dist, ang);
        }
    }

    fn land(&mut self, dist: i32, ang: u8) {
        self.y += dist << 8;
        self.angle = ang;
        // Convert air velocity to ground speed. Documented buckets:
        // flat-ish keeps xvel; steep slopes take yvel (signed downhill);
        // shallow slopes use the tangent projection.
        // Quadrant buckets (capture-proven at angle $F0:
        // GHZ demo landing keeps gsp = xvel = 1536, not
        // the tangent projection ~1018). Flat quadrant
        // ($E0-$1F) keeps xvel; downhill quadrants take
        // yvel signed toward downhill.
        if ang <= 0x1F || ang >= 0xE0 {
            self.gsp = self.xvel;
        } else if ang < 0x80 {
            self.gsp = self.yvel;
        } else {
            self.gsp = -self.yvel;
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
        self.yvel = 0;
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
        assert_eq!(s.speed_shoes_timer, 0); // cancelled by water
        assert_eq!(s.top_speed(), 0x300);
        assert_eq!(s.accel(), 0x06);
        assert_eq!(s.jump_velocity(), 0x380);
        assert_eq!(s.gravity(), 0x10);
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
    fn look_offset_ramps() {
        let g = Flat { floor_y: 200 };
        let mut s = Player::new(100, 181);
        let mut pad = PadInput::new();
        pad.up = true;
        for _ in 0..100 {
            s.update(&pad, &pad, &g);
        }
        assert!(s.look_offset < -50);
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
            rings: self.rings.clone(),
            lives: self.lives.clone(),
            score: self.score.clone(),
            invincible_timer: self.invincible_timer.clone(),
            speed_shoes_timer: self.speed_shoes_timer.clone(),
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
            look_delay: self.look_delay.clone(),
        }
    }
}
