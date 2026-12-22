// Special Stage (rotating maze) for a Sonic the Hedgehog 1
// (Genesis) native Rust port.
//
// Physics, block effects/events and block animation are a
// reimplementation of the original routines as transcribed
// from the ROM and validated against capture RAM
// (sonic-verification/analysis-ss/CONSTANTS-BG.md, 2026-12-22):
// 2x2-cell sensor with axis-separated tentative moves,
// separate inertia (steering) velocity, gravity $2A, steering
// accel $0C / brake $40 / clamp $800, jump $680 replacing
// velocity, UP/DOWN toggling rotation speed $40<->$80 only,
// R negating it, exit spin ramping +$40/frame to $3000 then a
// 60-frame wait. No game data is embedded; the only stage
// constructed in code is the synthetic maze at the bottom.
// The CalcAngle atan table ($2D0E) is read from the ROM at
// runtime and handed in via set_atan_table; the CalcSine
// quarter wave below is the ROM table's values ($29F2, not
// rounded math sine).
//
// Coordinates: player position is 16.16 fixed point in maze
// pixels (original object $08/$0C), velocity and inertia are
// 8.8. Cell (cx, cy) top-left is at original object
// coordinates (736 + 24*cx, 688 + 24*cy), centre
// (748 + 24*cx, 700 + 24*cy). The maze angle is a 16-bit
// accumulator (65536 = one revolution, clockwise on screen);
// angle_byte = angle_fp >> 8.
//
// Block ids:
//     0x00      empty
//     0x01-0x09 blue wall blocks (0x01 static, rest flash)
//     0x0A-0x12 yellow wall blocks
//     0x13-0x1B pink wall blocks
//     0x1C-0x24 green wall blocks
//     0x25      bumper (anim frames 0x32-0x33)
//     0x26      'W' block (unused)
//     0x27      GOAL (touching it starts the exit spin)
//     0x28      extra life (non-solid, collect)
//     0x29      UP block (rotation speed $40->$80, solid)
//     0x2A      DOWN block (rotation speed $80->$40, solid)
//     0x2B      'R' block (reverses rotation, solid)
//     0x2C      mint block (solid; ghost blocks become this)
//     0x2D-0x30 glass blocks (four states, then empty)
//     0x31      'R' anim frame (solid, inert)
//     0x32-0x33 bumper anim frames (solid, inert)
//     0x34-0x39 zone-number blocks (unused, solid)
//     0x3A      ring (non-solid, collect)
//     0x3B-0x40 Chaos Emeralds (collect; exit after sparkle)
//     0x41      ghost block (non-solid until triggered)
//     0x42-0x45 ring sparkle anim frames (non-solid)
//     0x46-0x49 item/emerald sparkle anim frames (non-solid)
//     0x4A      ghost trigger (invisible, non-solid)
//     0x4B-0x4E glass anim frames (solid, inert)
//     >0x4E     filler ($FF in stages 5/6): skipped by the
//               draw code but SOLID to the physics sensor.

pub const SS_GRID: usize = 64;
pub const SS_BLOCK_PX: i32 = 24;
pub const SS_ORIGIN_X: i32 = 736;
pub const SS_ORIGIN_Y: i32 = 688;
/// Highest real block id; the draw code skips ids above
/// this, the physics sensor treats them as solid.
pub const SS_MAX_ID: u8 = 0x4E;

pub const SS_EMPTY: u8 = 0x00;
pub const SS_BUMPER: u8 = 0x25;
pub const SS_W: u8 = 0x26;
pub const SS_GOAL: u8 = 0x27;
pub const SS_EXTRA_LIFE: u8 = 0x28;
pub const SS_UP: u8 = 0x29;
pub const SS_DOWN: u8 = 0x2A;
pub const SS_R: u8 = 0x2B;
pub const SS_MINT: u8 = 0x2C;
pub const SS_GLASS_FIRST: u8 = 0x2D;
pub const SS_GLASS_LAST: u8 = 0x30;
pub const SS_RING: u8 = 0x3A;
pub const SS_EMERALD_FIRST: u8 = 0x3B;
pub const SS_EMERALD_LAST: u8 = 0x40;
pub const SS_GHOST: u8 = 0x41;
pub const SS_GHOST_TRIGGER: u8 = 0x4A;

/// Base rotation speed: $40 per frame in 1/65536-revolution
/// units (RAM $F782 init at $46C4). UP/DOWN toggle the
/// magnitude between $40 and $80; R negates.
pub const SS_BASE_ROTATE: i32 = 0x40;

// Physics constants (instruction operands, $1BA60-$1BC56).
const GRAVITY: i32 = 0x2A;
const JUMP_SPEED: i32 = 0x680;
const STEER_ACCEL: i32 = 0x0C;
const STEER_BRAKE: i32 = 0x40;
const STEER_FRICTION: i32 = 0x0C;
const INERTIA_MAX: i32 = 0x800;
const BUMPER_SPEED: i32 = 0x700;

// ------------------------------------------------------------- trig table

// CalcSine ($29DA) quarter wave, ROM table at $29F2:
// sin(i * 2pi / 256) * 256 for i in 0..=64 as stored (not
// rounded math sine). Angles: 0 = +x, 64 = +y (clockwise in
// screen space, y down), 128 = -x, 192 = -y.
const SIN_QUARTER: [i32; 65] = [
    0, 6, 12, 18, 25, 31, 37, 43, 49, 56, 62, 68, 74, 80, 86, 92,
    97, 103, 109, 115, 120, 126, 131, 136, 142, 147, 152, 157,
    162, 167, 171, 176, 181, 185, 189, 193, 197, 201, 205, 209,
    212, 216, 219, 222, 225, 228, 231, 234, 236, 238, 241, 243,
    244, 246, 248, 249, 251, 252, 253, 254, 254, 255, 255, 255,
    256,
];

/// Sine of a 256-per-revolution angle, scaled by 256
/// (CalcSine d0).
pub fn ss_sin(angle: u8) -> i32 {
    let a = angle as usize;
    match a / 64 {
        0 => SIN_QUARTER[a],
        1 => SIN_QUARTER[128 - a],
        2 => -SIN_QUARTER[a - 128],
        _ => -SIN_QUARTER[256 - a],
    }
}

/// Cosine of a 256-per-revolution angle, scaled by 256
/// (CalcSine d1, table entry angle+64).
pub fn ss_cos(angle: u8) -> i32 {
    ss_sin(angle.wrapping_add(64))
}

/// CalcAngle ($2CA8): angle byte of vector (dx, dy), 0 = +x,
/// 64 = +y, via the ROM atan table at $2D0E (256 bytes,
/// read at runtime and passed in). With no table (synthetic
/// stage) the table entry is approximated from CalcSine.
/// Zero vector returns 64.
pub fn ss_calc_angle(dx: i32, dy: i32, atan_table: &[u8]) -> u8 {
    if dx == 0 && dy == 0 {
        return 64;
    }
    let ax = dx.abs();
    let ay = dy.abs();
    let mut a: i32 = if ay < ax {
        atan_entry((ay << 8) / ax, atan_table) as i32
    } else {
        64 - atan_entry((ax << 8) / ay, atan_table) as i32
    };
    if dx < 0 {
        a = 128 - a;
    }
    if dy < 0 {
        a = 256 - a;
    }
    (a & 0xFF) as u8
}

fn atan_entry(ratio: i32, atan_table: &[u8]) -> u8 {
    // ratio is |minor| * 256 / |major|, 0..=256; the ROM
    // table is indexed by the low byte of the divu result.
    let idx = (ratio & 0xFF) as usize;
    if idx < atan_table.len() {
        return atan_table[idx];
    }
    // Synthetic fallback: angle whose tangent best matches.
    let mut best: i32 = 0;
    let mut best_err: i32 = i32::MAX;
    let mut a: i32 = 0;
    while a < 64 {
        let c = ss_cos(a as u8);
        if c > 0 {
            let err = (ss_sin(a as u8) * 256 / c - ratio).abs();
            if err < best_err {
                best_err = err;
                best = a;
            }
        }
        a += 1;
    }
    best as u8
}

/// Map a screen pixel to maze coordinates given the rotation
/// angle and camera centre (maze pixels). (sx, sy) is the
/// screen offset from the screen centre; the maze is drawn
/// rotated clockwise by `angle`, so a screen offset is
/// rotated counter-clockwise by `angle`. Angle 0 is the
/// identity; angle 64 maps (sx, sy) -> (sy, -sx). Used by
/// the synthetic (no-ROM) flat-colour renderer.
pub fn ss_map_pixel(sx: i32, sy: i32, angle: u8, cam_x: i32, cam_y: i32) -> (i32, i32) {
    let s = ss_sin(angle);
    let c = ss_cos(angle);
    let mx = cam_x + (sx * c + sy * s) / 256;
    let my = cam_y + (-sx * s + sy * c) / 256;
    (mx, my)
}

// ------------------------------------------------------------ block names

pub fn ss_block_name(id: u8) -> &'static str {
    match id {
        0x00 => "empty",
        0x01..=0x09 => "blue block",
        0x0A..=0x12 => "yellow block",
        0x13..=0x1B => "pink block",
        0x1C..=0x24 => "green block",
        0x25 => "bumper",
        0x26 => "W block (unused)",
        0x27 => "GOAL",
        0x28 => "extra life",
        0x29 => "UP block",
        0x2A => "DOWN block",
        0x2B => "R block",
        0x2C => "mint block",
        0x2D..=0x30 => "glass block",
        0x31 => "R block (anim)",
        0x32..=0x33 => "bumper (anim)",
        0x34..=0x39 => "zone block (unused)",
        0x3A => "ring",
        0x3B..=0x40 => "chaos emerald",
        0x41 => "ghost block",
        0x42..=0x45 => "ring sparkle (anim)",
        0x46..=0x49 => "item sparkle (anim)",
        0x4A => "ghost trigger",
        0x4B..=0x4E => "glass block (anim)",
        _ => "unknown",
    }
}

/// Sensor solidity ($1BCE8): solid unless empty, extra life,
/// or $3A <= id < $4B (ring/emerald/ghost/sparkles/trigger).
/// Glass anim $4B-$4E and ids above $4E are solid.
pub fn ss_is_solid(id: u8) -> bool {
    !(id == SS_EMPTY || id == SS_EXTRA_LIFE || (0x3A..0x4B).contains(&id))
}

/// Maze-pixel centre of cell (cx, cy) in original object
/// coordinates.
pub fn ss_cell_centre(cx: i32, cy: i32) -> (i32, i32) {
    (
        SS_ORIGIN_X + cx * SS_BLOCK_PX + SS_BLOCK_PX / 2,
        SS_ORIGIN_Y + cy * SS_BLOCK_PX + SS_BLOCK_PX / 2,
    )
}

/// Pre-rotated wall art frame for a maze angle byte:
/// (angle >> 2) & 15 (capture-proven: angle $14 -> frame 5,
/// $05 -> 1, $F6 -> 13).
pub fn ss_wall_frame(angle: u8) -> usize {
    ((angle >> 2) & 15) as usize
}

// ------------------------------------------------------------ block events

// Event queue ($FF4400): 32 slots. Each handler writes its
// cell sequence one value per period; the terminating 0
// clears the slot and runs the restore action. The first
// process tick (same frame as the hit, in the draw phase)
// writes seq[0] immediately.
struct SsEvent {
    kind: u8, // 0 = free slot
    timer: i32,
    frame: usize,
    idx: i32, // grid index of the cell
    param: u8, // glass: next glass id or 0
}

fn event_period(kind: u8) -> i32 {
    match kind {
        1 | 3 | 5 => 6, // ring / extra life / emerald
        2 | 4 => 8,     // bumper / R
        _ => 2,         // 6 glass
    }
}

fn event_seq(kind: u8, frame: usize) -> u8 {
    // Sequences include the terminating 0.
    let seq: &[u8] = match kind {
        1 => &[0x42, 0x43, 0x44, 0x45, 0x00],
        2 => &[0x32, 0x33, 0x32, 0x33, 0x00],
        3 => &[0x46, 0x47, 0x48, 0x49, 0x00],
        4 => &[0x2B, 0x31, 0x2B, 0x31, 0x00],
        5 => &[0x46, 0x47, 0x48, 0x49, 0x00],
        _ => &[0x4B, 0x4C, 0x4D, 0x4E, 0x4B, 0x4C, 0x4D, 0x4E, 0x00],
    };
    if frame < seq.len() {
        seq[frame]
    } else {
        0
    }
}

// ------------------------------------------------------------ the stage

pub struct SpecialStage {
    grid: Vec<u8>,
    angle_fp: i32,    // 0..65536 = one revolution ($F780)
    angle_speed: i32, // angle_fp units per frame ($F782)
    player_x: i32,    // 16.16 maze pixels
    player_y: i32,
    vel_x: i32, // 8.8 px/frame
    vel_y: i32,
    inertia: i32, // 8.8 steering speed, signed
    facing_left: bool,
    airborne: bool,
    routine: u8, // 2 main, 4 exit spin, 6 exit wait
    exit_timer: i32,
    results_started: bool, // exit speed reached $1800
    rings: u16,
    lives: u16, // lives gained inside the stage
    continue_got: bool,
    emerald_got: bool,
    emerald_index: u8,
    finished: bool, // exit wait expired (or fell out)
    result: u8,     // 0 running, 1 emerald, 2 goal, 3 fell out
    cd_updown: u8,  // $36 cooldown, ticks on no-contact frames
    cd_r: u8,       // $37 cooldown
    ghost_state: u8, // 0/1/2 ($3A)
    last_solid_id: u8,
    last_solid_idx: i32, // grid index, -1 = outside the grid
    events: Vec<SsEvent>,
    atan_table: Vec<u8>,
    sfx_queue: Vec<u8>, // ROM sound ids queued this frame
    // Block animation timers/counters ($FEC0-$FEC7), advanced
    // in the draw phase; first draw already advances each.
    anim_flash_timer: i32,
    anim_flash_phase: i32, // $FEC1, decrements mod 8
    anim_ring_timer: i32,
    anim_ring_frame: i32, // $FEC3, 0-3 every 8 frames
    anim_toggle_timer: i32,
    anim_toggle_frame: i32, // $FEC5, 0/1 every 8 frames
    anim_glass_timer: i32,
    anim_glass_frame: i32, // $FEC7, 0-3 every 5 frames
    // Sonic roll animation (anim 2, mapping frames
    // 46-50): index into the roll script and frames
    // remaining for the current frame. Duration is
    // inertia-scaled (see ss_roll_duration).
    sonic_anim_idx: usize,
    sonic_anim_timer: i32,
    frame: u64,
}

/// Frames each Sonic roll mapping frame (46-50) is shown
/// in the special stage, as a function of |inertia|
/// (8.8 steering speed, object $14). Capture-derived
/// (attract-dense SS, RAM 9861-11279, 423 frame
/// segments): duration = max(1, (1280 - |inertia|) >> 8)
/// -- 5 frames at rest, 4 once moving, 3 above ~256,
/// 2 above ~512, 1 above ~768. A stateful timer using
/// this duration reproduces the capture mapping-frame
/// sequence exactly on 90.7% of frames (97.6% within
/// the +-1 snapshot-lag window; the residual is the
/// capture repeat/double-step artefact), including
/// frame 46 at RAM 9958 and frame 50 at RAM 10438,
/// the two pinned pixel pairs. Fixed period 5 matched
/// only 23.0%.
pub fn ss_roll_duration(inertia: i32) -> i32 {
    let d = (1280 - inertia.abs()) >> 8;
    if d < 1 {
        1
    } else {
        d
    }
}

impl SpecialStage {
    /// grid must be exactly 64*64 = 4096 bytes.
    pub fn new(grid: Vec<u8>) -> Result<SpecialStage, &'static str> {
        if grid.len() != SS_GRID * SS_GRID {
            return Err("special stage grid must be 4096 bytes");
        }
        let mut events: Vec<SsEvent> = Vec::new();
        let mut i = 0;
        while i < 32 {
            events.push(SsEvent {
                kind: 0,
                timer: 0,
                frame: 0,
                idx: -1,
                param: 0,
            });
            i += 1;
        }
        Ok(SpecialStage {
            grid,
            angle_fp: 0,
            angle_speed: SS_BASE_ROTATE,
            // Default start: centre of the grid. Call set_start.
            player_x: (SS_ORIGIN_X + SS_GRID as i32 * SS_BLOCK_PX / 2) << 16,
            player_y: (SS_ORIGIN_Y + SS_GRID as i32 * SS_BLOCK_PX / 2) << 16,
            vel_x: 0,
            vel_y: 0,
            inertia: 0,
            facing_left: false,
            airborne: true,
            routine: 2,
            exit_timer: 0,
            results_started: false,
            rings: 0,
            lives: 0,
            continue_got: false,
            emerald_got: false,
            emerald_index: 0,
            finished: false,
            result: 0,
            cd_updown: 0,
            cd_r: 0,
            ghost_state: 0,
            last_solid_id: 0,
            last_solid_idx: -1,
            events,
            atan_table: Vec::new(),
            sfx_queue: Vec::new(),
            anim_flash_timer: 0,
            anim_flash_phase: 0,
            anim_ring_timer: 0,
            anim_ring_frame: 0,
            anim_toggle_timer: 0,
            anim_toggle_frame: 0,
            anim_glass_timer: 0,
            anim_glass_frame: 0,
            sonic_anim_idx: 0,
            sonic_anim_timer: ss_roll_duration(0) - 1,
            frame: 0,
        })
    }

    /// Hand in the ROM CalcAngle atan table ($2D0E, 256
    /// bytes) read at runtime; without it the bumper angle
    /// is approximated from CalcSine (synthetic stage).
    pub fn set_atan_table(&mut self, table: Vec<u8>) {
        self.atan_table = table;
    }

    pub fn set_start(&mut self, x_px: i32, y_px: i32) {
        self.player_x = x_px << 16;
        self.player_y = y_px << 16;
        self.vel_x = 0;
        self.vel_y = 0;
        self.inertia = 0;
        // Init status bits 1+2: airborne, facing right.
        self.airborne = true;
        self.facing_left = false;
    }

    pub fn angle(&self) -> u8 {
        ((self.angle_fp >> 8) & 0xFF) as u8
    }

    pub fn set_angle(&mut self, angle: u8) {
        self.angle_fp = (angle as i32) << 8;
    }

    /// Raw angle accumulator, 65536 = one revolution
    /// (original RAM $F780).
    pub fn angle_fp(&self) -> i32 {
        self.angle_fp
    }

    pub fn angle_speed(&self) -> i32 {
        self.angle_speed
    }

    pub fn set_angle_speed(&mut self, speed: i32) {
        self.angle_speed = speed;
    }

    /// Frames of main/exit update since stage start.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Player position, 16.16 fixed point, maze pixels.
    pub fn player_pos_fp(&self) -> (i32, i32) {
        (self.player_x, self.player_y)
    }

    /// Player position, 8.8 fixed point (256 = 1 px).
    pub fn player_pos(&self) -> (i32, i32) {
        (self.player_x >> 8, self.player_y >> 8)
    }

    /// Player position, integer maze pixels.
    pub fn player_pos_px(&self) -> (i32, i32) {
        (self.player_x >> 16, self.player_y >> 16)
    }

    pub fn player_vel(&self) -> (i32, i32) {
        (self.vel_x, self.vel_y)
    }

    pub fn set_velocity(&mut self, vx: i32, vy: i32) {
        self.vel_x = vx;
        self.vel_y = vy;
    }

    pub fn inertia(&self) -> i32 {
        self.inertia
    }

    /// Index (0-4) into the Sonic roll anim script
    /// (mapping frames 46-50) for the current frame.
    pub fn sonic_roll_idx(&self) -> usize {
        self.sonic_anim_idx
    }

    /// Advance the roll animation one frame. The first
    /// update shows script frame 0 for a full duration
    /// (capture: frame 46 for the first 5 SS frames at
    /// rest), so the timer only ticks from the second
    /// update on; on expiry the next frame's duration is
    /// taken from the current inertia.
    fn tick_sonic_anim(&mut self) {
        if self.frame <= 1 {
            return;
        }
        self.sonic_anim_timer -= 1;
        if self.sonic_anim_timer < 0 {
            self.sonic_anim_idx = (self.sonic_anim_idx + 1) % 5;
            self.sonic_anim_timer = ss_roll_duration(self.inertia) - 1;
        }
    }

    pub fn rings(&self) -> u16 {
        self.rings
    }

    /// Lives gained inside the stage (extra life, 50-ring
    /// continue).
    pub fn lives(&self) -> u16 {
        self.lives
    }

    pub fn continue_got(&self) -> bool {
        self.continue_got
    }

    pub fn emerald_got(&self) -> bool {
        self.emerald_got
    }

    pub fn emerald_index(&self) -> u8 {
        self.emerald_index
    }

    /// True once the exit spin + 60-frame wait have run
    /// (routine 6 expiry), or the player fell out.
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// 0 running, 1 emerald, 2 goal, 3 fell out of the maze.
    pub fn result(&self) -> u8 {
        self.result
    }

    pub fn grounded(&self) -> bool {
        !self.airborne
    }

    pub fn airborne(&self) -> bool {
        self.airborne
    }

    pub fn facing_left(&self) -> bool {
        self.facing_left
    }

    /// Object routine: 2 main, 4 exit spin, 6 exit wait.
    pub fn routine(&self) -> u8 {
        self.routine
    }

    /// Exit spin reached speed $1800, where the original
    /// sets the mode byte to results ($0C). Normal play
    /// keeps spinning to $3000 plus the 60-frame wait; the
    /// attract demo ends here (capture: state freezes at
    /// speed $1800).
    pub fn results_started(&self) -> bool {
        self.results_started
    }

    pub fn angular_velocity(&self) -> i32 {
        self.angle_speed
    }

    /// Drain ROM sound ids queued since the last call
    /// ($A0 jump, $A8 exit, $A9 UP/DOWN/R, $B4 bumper,
    /// $BA glass, $BF continue, $88 extra life, $93 emerald).
    pub fn take_sfx(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.sfx_queue)
    }

    pub fn grid(&self) -> &[u8] {
        &self.grid
    }

    pub fn block_at(&self, cell_x: i32, cell_y: i32) -> u8 {
        if cell_x < 0 || cell_y < 0 || cell_x >= SS_GRID as i32 || cell_y >= SS_GRID as i32 {
            return SS_EMPTY;
        }
        self.grid[cell_y as usize * SS_GRID + cell_x as usize]
    }

    // Block animation frames for the renderer ($1B290).
    pub fn ring_frame(&self) -> usize {
        self.anim_ring_frame as usize
    }

    pub fn toggle_frame(&self) -> usize {
        self.anim_toggle_frame as usize
    }

    pub fn glass_frame(&self) -> usize {
        self.anim_glass_frame as usize
    }

    pub fn flash_phase(&self) -> i32 {
        self.anim_flash_phase
    }

    fn queue_sfx(&mut self, id: u8) {
        self.sfx_queue.push(id);
    }

    /// Queue a block event in the first free slot. Returns
    /// false when the queue is full: the effect's visual /
    /// state change is then skipped (collect/sfx already
    /// happened), as in the original allocator.
    fn queue_event(&mut self, kind: u8, idx: i32, param: u8) -> bool {
        let mut i = 0;
        while i < self.events.len() {
            if self.events[i].kind == 0 {
                self.events[i].kind = kind;
                self.events[i].timer = 0;
                self.events[i].frame = 0;
                self.events[i].idx = idx;
                self.events[i].param = param;
                return true;
            }
            i += 1;
        }
        false
    }

    /// 2x2-cell collision sensor ($1BCE8) at 16.16 position
    /// (x, y): cells (cx0, cy0), (cx0+1, cy0), (cx0, cy0+1),
    /// (cx0+1, cy0+1) with cx0 = floor((x_px - 748) / 24),
    /// cy0 = floor((y_px - 700) / 24), tested TL, TR, BL, BR.
    /// Every solid cell overwrites last_solid, so block
    /// effects act on the last solid cell found this frame.
    /// Cells outside the 64x64 grid read as $FF filler
    /// (solid); the original reads layout-adjacent RAM there.
    fn sensor(&mut self, x: i32, y: i32) -> bool {
        let cx0 = ((x >> 16) - 748).div_euclid(SS_BLOCK_PX);
        let cy0 = ((y >> 16) - 700).div_euclid(SS_BLOCK_PX);
        let mut solid = false;
        let mut n = 0;
        while n < 4 {
            let cx = cx0 + (n & 1);
            let cy = cy0 + (n >> 1);
            let (id, idx) =
                if cx < 0 || cy < 0 || cx >= SS_GRID as i32 || cy >= SS_GRID as i32 {
                    (0xFF, -1)
                } else {
                    let idx = cy * SS_GRID as i32 + cx;
                    (self.grid[idx as usize], idx)
                };
            if ss_is_solid(id) {
                solid = true;
                self.last_solid_id = id;
                self.last_solid_idx = idx;
            }
            n += 1;
        }
        solid
    }

    /// Advance one frame. left/right are held buttons,
    /// jump_pressed is the pressed-buttons edge (in demo
    /// playback pressed == held, so a held button jumps on
    /// the first grounded frame, as in the original).
    pub fn update(&mut self, left: bool, right: bool, jump_pressed: bool) {
        self.frame += 1;
        if self.routine == 4 {
            // Exit spin ($1BBE0): speed always increments by
            // $40 whatever its sign; at $1800 the mode byte
            // becomes results (the demo ends there, normal
            // play spins on); at $3000 the angle snaps to
            // $4000 and the 60-frame wait starts.
            self.angle_speed += 0x40;
            if self.angle_speed == 0x1800 {
                self.results_started = true;
            }
            if self.angle_speed >= 0x3000 {
                self.angle_speed = 0;
                self.angle_fp = 0x4000;
                self.routine = 6;
                self.exit_timer = 60;
            }
            self.angle_fp = (self.angle_fp + self.angle_speed) & 0xFFFF;
            self.tick_sonic_anim();
            self.tick_draw_phase();
            return;
        }
        if self.routine == 6 {
            self.exit_timer -= 1;
            if self.exit_timer <= 0 {
                self.finished = true;
            }
            self.tick_sonic_anim();
            self.tick_draw_phase();
            return;
        }

        self.last_solid_id = 0;
        self.last_solid_idx = -1;
        let angle_byte = self.angle() as i32;

        // Jump ($1BB56), grounded only: velocity is replaced
        // by $680 screen-up (angle masked to a multiple of
        // 4); inertia is kept. Steering and gravity still
        // apply this frame. The variable-jump-height code at
        // $1BB9C is dead in the ROM and not implemented.
        if !self.airborne && jump_pressed {
            let a = ((-(angle_byte & 0xFC)) - 0x40) & 0xFF;
            let s = ss_sin(a as u8);
            let c = ss_cos(a as u8);
            self.vel_x = (c * JUMP_SPEED) >> 8;
            self.vel_y = (s * JUMP_SPEED) >> 8;
            self.airborne = true;
            self.queue_sfx(0xA0);
        }

        // Steering / inertia ($1BA60): a screen-horizontal
        // speed applied as a direct position move along the
        // maze cardinal nearest screen-right, collision
        // tested as a whole.
        if left {
            self.facing_left = true;
            if self.inertia > 0 {
                self.inertia -= STEER_BRAKE;
            } else {
                self.inertia = (self.inertia - STEER_ACCEL).max(-INERTIA_MAX);
            }
        }
        if right {
            self.facing_left = false;
            if self.inertia < 0 {
                self.inertia += STEER_BRAKE;
            } else {
                self.inertia = (self.inertia + STEER_ACCEL).min(INERTIA_MAX);
            }
        }
        if !left && !right {
            if self.inertia > 0 {
                self.inertia = (self.inertia - STEER_FRICTION).max(0);
            } else if self.inertia < 0 {
                self.inertia = (self.inertia + STEER_FRICTION).min(0);
            }
        }
        let q = (-((angle_byte + 0x20) & 0xC0)) & 0xFF;
        let qs = ss_sin(q as u8);
        let qc = ss_cos(q as u8);
        let steer_x = self.player_x + qc * self.inertia;
        let steer_y = self.player_y + qs * self.inertia;
        if self.sensor(steer_x, steer_y) {
            self.inertia = 0;
        } else {
            self.player_x = steer_x;
            self.player_y = steer_y;
        }

        // Gravity + tentative-move collision ($1BC56): the
        // tentative move uses the full gravity fraction, the
        // stored velocity truncates it (d >> 8). Position
        // itself moves later, in SpeedToPos. A blocked axis
        // zeroes that velocity component and clears airborne
        // (either axis: hitting a side wall while falling
        // also enables jump next frame).
        let ga = (angle_byte & 0xFC) as u8;
        let gs = ss_sin(ga);
        let gc = ss_cos(ga);
        let d0 = (self.vel_x << 8) + gs * GRAVITY;
        let d1 = (self.vel_y << 8) + gc * GRAVITY;
        let tx = self.player_x + d0;
        let ty = self.player_y + d1;
        if self.sensor(tx, self.player_y) {
            self.vel_x = 0;
            self.airborne = false;
            if self.sensor(self.player_x, ty) {
                self.vel_y = 0;
            } else {
                self.vel_y = d1 >> 8;
            }
        } else if self.sensor(tx, ty) {
            self.vel_y = 0;
            self.airborne = false;
            self.vel_x = d0 >> 8;
        } else {
            self.vel_x = d0 >> 8;
            self.vel_y = d1 >> 8;
            self.airborne = true;
        }

        // Collect sensor ($1BD52): centre cell at the
        // pre-velocity-move, post-steering position.
        self.collect_centre();

        // Solid-block effects on the last solid cell hit.
        self.solid_effects();

        // SpeedToPos: position moves by vel << 8 exactly.
        self.player_x += self.vel_x << 8;
        self.player_y += self.vel_y << 8;

        // Fell out of the maze entirely (unreachable with
        // the solid out-of-grid sensor; kept as a guard for
        // synthetic spawns).
        let limit_x = (SS_ORIGIN_X + SS_GRID as i32 * SS_BLOCK_PX + 48) << 16;
        let limit_y = (SS_ORIGIN_Y + SS_GRID as i32 * SS_BLOCK_PX + 48) << 16;
        if self.player_x < (SS_ORIGIN_X - 48) << 16
            || self.player_y < (SS_ORIGIN_Y - 48) << 16
            || self.player_x > limit_x
            || self.player_y > limit_y
        {
            self.finished = true;
            self.result = 3;
            return;
        }

        self.angle_fp = (self.angle_fp + self.angle_speed) & 0xFFFF;
        self.tick_sonic_anim();
        self.tick_draw_phase();
    }

    fn collect_centre(&mut self) {
        let (px, py) = self.player_pos_px();
        let cx = (px - SS_ORIGIN_X).div_euclid(SS_BLOCK_PX);
        let cy = (py - SS_ORIGIN_Y).div_euclid(SS_BLOCK_PX);
        let id = self.block_at(cx, cy);
        let idx = cy * SS_GRID as i32 + cx;
        match id {
            SS_RING => {
                self.queue_event(1, idx, 0);
                self.rings += 1;
                if self.rings >= 50 && !self.continue_got {
                    self.continue_got = true;
                    self.lives += 1;
                    self.queue_sfx(0xBF);
                }
            }
            SS_EXTRA_LIFE => {
                self.queue_event(3, idx, 0);
                self.lives += 1;
                self.queue_sfx(0x88);
            }
            SS_EMERALD_FIRST..=SS_EMERALD_LAST => {
                // Exit starts when the sparkle event finishes,
                // 24 frames later, not here.
                self.queue_event(5, idx, 0);
                self.emerald_got = true;
                self.emerald_index = id - SS_EMERALD_FIRST;
                self.queue_sfx(0x93);
            }
            SS_GHOST => {
                self.ghost_state = 1;
            }
            SS_GHOST_TRIGGER => {
                if self.ghost_state == 1 {
                    self.ghost_state = 2;
                }
            }
            SS_EMPTY => {
                if self.ghost_state == 2 {
                    let mut i = 0;
                    while i < self.grid.len() {
                        if self.grid[i] == SS_GHOST {
                            self.grid[i] = SS_MINT;
                        }
                        i += 1;
                    }
                }
                self.ghost_state = 0;
            }
            _ => {}
        }
    }

    fn solid_effects(&mut self) {
        let id = self.last_solid_id;
        if id == 0 {
            // Cooldowns only tick on frames with no solid
            // contact.
            self.cd_updown = self.cd_updown.saturating_sub(1);
            self.cd_r = self.cd_r.saturating_sub(1);
            return;
        }
        let idx = self.last_solid_idx;
        match id {
            SS_BUMPER => {
                if idx >= 0 {
                    let cx = idx % SS_GRID as i32;
                    let cy = idx / SS_GRID as i32;
                    let (ccx, ccy) = ss_cell_centre(cx, cy);
                    let (px, py) = self.player_pos_px();
                    let a = ss_calc_angle(ccx - px, ccy - py, &self.atan_table);
                    let s = ss_sin(a);
                    let c = ss_cos(a);
                    self.vel_x = (c * -BUMPER_SPEED) >> 8;
                    self.vel_y = (s * -BUMPER_SPEED) >> 8;
                    self.airborne = true;
                    self.queue_event(2, idx, 0);
                    self.queue_sfx(0xB4);
                }
            }
            SS_GOAL => {
                self.routine = 4;
                self.result = 2;
                self.queue_sfx(0xA8);
            }
            SS_UP => {
                if self.cd_updown != 0 {
                    return;
                }
                self.cd_updown = 30;
                // Bit 6 of the speed low byte: at magnitude
                // $40 UP doubles to $80 and the cell flips to
                // DOWN immediately; at $80 it does nothing.
                // Sign (R reversal) is preserved by the shift.
                if self.angle_speed & 0x40 != 0 {
                    self.angle_speed <<= 1;
                    if idx >= 0 {
                        self.grid[idx as usize] = SS_DOWN;
                    }
                }
                self.queue_sfx(0xA9);
            }
            SS_DOWN => {
                if self.cd_updown != 0 {
                    return;
                }
                self.cd_updown = 30;
                if self.angle_speed & 0x40 == 0 {
                    self.angle_speed >>= 1;
                    if idx >= 0 {
                        self.grid[idx as usize] = SS_UP;
                    }
                }
                self.queue_sfx(0xA9);
            }
            SS_R => {
                if self.cd_r != 0 {
                    return;
                }
                self.cd_r = 30;
                self.queue_event(4, idx, 0);
                self.angle_speed = -self.angle_speed;
                self.queue_sfx(0xA9);
            }
            SS_GLASS_FIRST..=SS_GLASS_LAST => {
                let param = if id == SS_GLASS_LAST { 0 } else { id + 1 };
                self.queue_event(6, idx, param);
                self.queue_sfx(0xBA);
            }
            _ => {}
        }
    }

    /// Draw phase ($1B290 block animation, then $1B4D0 block
    /// events), run at the end of update so the renderer
    /// sees the same state the original draw composed.
    /// Also called directly for frames where the original
    /// draws without running the object (demo-entry delay).
    pub fn tick_draw_phase(&mut self) {
        // Animation timers decrement; on underflow they reset
        // and advance their counter, so the first draw
        // already advances every counter once.
        self.anim_flash_timer -= 1;
        if self.anim_flash_timer < 0 {
            self.anim_flash_timer = 7;
            self.anim_flash_phase = (self.anim_flash_phase - 1) & 7;
        }
        self.anim_ring_timer -= 1;
        if self.anim_ring_timer < 0 {
            self.anim_ring_timer = 7;
            self.anim_ring_frame = (self.anim_ring_frame + 1) & 3;
        }
        self.anim_toggle_timer -= 1;
        if self.anim_toggle_timer < 0 {
            self.anim_toggle_timer = 7;
            self.anim_toggle_frame ^= 1;
        }
        self.anim_glass_timer -= 1;
        if self.anim_glass_timer < 0 {
            self.anim_glass_timer = 4;
            self.anim_glass_frame = (self.anim_glass_frame + 1) & 3;
        }
        self.process_events();
    }

    fn process_events(&mut self) {
        let mut i = 0;
        while i < self.events.len() {
            let kind = self.events[i].kind;
            if kind != 0 {
                self.events[i].timer -= 1;
                if self.events[i].timer <= 0 {
                    self.events[i].timer = event_period(kind);
                    let value = event_seq(kind, self.events[i].frame);
                    self.events[i].frame += 1;
                    let idx = self.events[i].idx;
                    if value == 0 {
                        let param = self.events[i].param;
                        self.events[i].kind = 0;
                        if idx >= 0 {
                            let cell = match kind {
                                2 => SS_BUMPER,
                                4 => SS_R,
                                6 => param,
                                _ => SS_EMPTY,
                            };
                            self.grid[idx as usize] = cell;
                        }
                        if kind == 5 {
                            self.routine = 4;
                            self.result = 1;
                            self.queue_sfx(0xA8);
                        }
                    } else if idx >= 0 {
                        self.grid[idx as usize] = value;
                    }
                }
            }
            i += 1;
        }
    }
}

// -------------------------------------------------------- synthetic maze

/// A small constructed maze with walls, rings, an emerald
/// behind glass, a goal, bumper, R / UP / DOWN blocks, ghost
/// blocks with trigger, and an extra life — for harness
/// gameplay and tests without ROM data. Play area is cells
/// x=2..=21, y=2..=21; the player starts at cell (4,4).
pub fn synthetic_special_stage() -> SpecialStage {
    let mut grid = vec![SS_EMPTY; SS_GRID * SS_GRID];
    let mut y = 2;
    while y <= 21 {
        grid[y * SS_GRID + 2] = 0x0A;
        grid[y * SS_GRID + 21] = 0x0A;
        y += 1;
    }
    let mut x = 2;
    while x <= 21 {
        grid[2 * SS_GRID + x] = 0x01;
        grid[21 * SS_GRID + x] = 0x01;
        x += 1;
    }
    let mut x = 4;
    while x <= 10 {
        grid[16 * SS_GRID + x] = 0x13;
        x += 1;
    }
    let mut x = 12;
    while x <= 18 {
        grid[12 * SS_GRID + x] = 0x1C;
        x += 1;
    }
    let mut x = 5;
    while x <= 8 {
        grid[8 * SS_GRID + x] = 0x01;
        grid[15 * SS_GRID + x] = SS_RING;
        x += 1;
    }
    let mut x = 15;
    while x <= 18 {
        grid[20 * SS_GRID + x] = SS_RING;
        x += 1;
    }
    // Emerald at (18,5) ringed by glass.
    grid[5 * SS_GRID + 18] = SS_EMERALD_FIRST;
    let glass: [(usize, usize); 8] = [
        (17, 4), (18, 4), (19, 4), (17, 5),
        (19, 5), (17, 6), (18, 6), (19, 6),
    ];
    let mut i = 0;
    while i < glass.len() {
        grid[glass[i].1 * SS_GRID + glass[i].0] = SS_GLASS_FIRST;
        i += 1;
    }
    // Floor-row interactables (row 20 sits on the bottom wall).
    grid[20 * SS_GRID + 4] = SS_GOAL;
    grid[20 * SS_GRID + 6] = SS_UP;
    grid[20 * SS_GRID + 8] = SS_DOWN;
    grid[20 * SS_GRID + 10] = SS_BUMPER;
    grid[20 * SS_GRID + 14] = SS_R;
    grid[19 * SS_GRID + 19] = SS_EXTRA_LIFE;
    // Ghost gate: column of ghost blocks with a trigger beside it.
    let mut y = 17;
    while y <= 20 {
        grid[y * SS_GRID + 11] = SS_GHOST;
        y += 1;
    }
    grid[20 * SS_GRID + 12] = SS_GHOST_TRIGGER;

    let mut stage = SpecialStage::new(grid).unwrap();
    let (sx, sy) = ss_cell_centre(4, 4);
    stage.set_start(sx, sy);
    stage
}

// ----------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    fn stage_with(cells: &[(usize, usize, u8)]) -> SpecialStage {
        let mut grid = vec![SS_EMPTY; SS_GRID * SS_GRID];
        let mut i = 0;
        while i < cells.len() {
            grid[cells[i].1 * SS_GRID + cells[i].0] = cells[i].2;
            i += 1;
        }
        let mut stage = SpecialStage::new(grid).unwrap();
        // Freeze rotation for precise physics tests.
        stage.angle_speed = 0;
        stage
    }

    fn run(stage: &mut SpecialStage, frames: u32) {
        let mut i = 0;
        while i < frames {
            stage.update(false, false, false);
            i += 1;
        }
    }

    #[test]
    fn grid_size_validated_and_names() {
        assert!(SpecialStage::new(vec![0; 4095]).is_err());
        assert!(SpecialStage::new(vec![0; 4096]).is_ok());
        assert_eq!(ss_block_name(SS_GOAL), "GOAL");
        assert_eq!(ss_block_name(SS_RING), "ring");
        assert_eq!(ss_block_name(0x3B), "chaos emerald");
        assert_eq!(ss_block_name(SS_GHOST), "ghost block");
        assert_eq!(ss_block_name(SS_R), "R block");
    }

    #[test]
    fn rom_trig_and_map_pixel() {
        // ROM CalcSine table values, not rounded math sine.
        assert_eq!(ss_sin(0), 0);
        assert_eq!(ss_sin(1), 6);
        assert_eq!(ss_sin(2), 12);
        assert_eq!(ss_sin(32), 181);
        assert_eq!(ss_sin(64), 256);
        assert_eq!(ss_cos(0), 256);
        assert_eq!(ss_cos(64), 0);
        assert_eq!(ss_sin(192), -256);
        // Angle 0: identity offset from camera.
        assert_eq!(ss_map_pixel(10, 20, 0, 100, 200), (110, 220));
        // Angle 64 (90 degrees): (sx, sy) -> (sy, -sx).
        assert_eq!(ss_map_pixel(10, 20, 64, 100, 200), (120, 190));
        assert_eq!(ss_map_pixel(10, 20, 128, 100, 200), (90, 180));
        assert_eq!(ss_map_pixel(10, 20, 192, 100, 200), (80, 210));
        // CalcAngle cardinals and zero vector.
        assert_eq!(ss_calc_angle(1, 0, &[]), 0);
        assert_eq!(ss_calc_angle(0, 1, &[]), 64);
        assert_eq!(ss_calc_angle(-1, 0, &[]), 128);
        assert_eq!(ss_calc_angle(0, -1, &[]), 192);
        assert_eq!(ss_calc_angle(0, 0, &[]), 64);
        assert_eq!(ss_calc_angle(1, 1, &[]), 32);
    }

    #[test]
    fn gravity_increments_42_per_frame() {
        let mut stage = stage_with(&[]);
        let (x, y) = ss_cell_centre(10, 10);
        stage.set_start(x, y);
        run(&mut stage, 30);
        // vel_y += $2A exactly each frame, no terminal clamp.
        assert_eq!(stage.player_vel(), (0, 42 * 30));
        assert_eq!(stage.player_pos_px().0, x);
        assert!(stage.player_pos_px().1 > y + 50);
        assert!(stage.airborne());
    }

    #[test]
    fn steering_inertia_brake_and_friction() {
        let mut stage = stage_with(&[]);
        let (x, y) = ss_cell_centre(10, 10);
        stage.set_start(x, y);
        let mut i = 0;
        while i < 10 {
            stage.update(false, true, false);
            i += 1;
        }
        // Inertia accel $0C/frame; x move is the direct
        // steering move sum 12+24+...+120 = 660 (8.8 px).
        assert_eq!(stage.inertia(), 120);
        assert_eq!(stage.player_pos().0, x * 256 + 660);
        assert!(!stage.facing_left());
        // Brake $40 against motion, then friction $0C.
        stage.update(true, false, false);
        assert_eq!(stage.inertia(), 120 - 0x40);
        assert!(stage.facing_left());
        stage.update(false, false, false);
        assert_eq!(stage.inertia(), 120 - 0x40 - 0x0C);
        // Clamp at $800 (steering along a floor so the
        // sensor stays clear).
        let mut cells: Vec<(usize, usize, u8)> = Vec::new();
        let mut cx = 0;
        while cx < 64 {
            cells.push((cx, 20, 0x01));
            cx += 1;
        }
        let mut stage = stage_with(&cells);
        let (x, y) = ss_cell_centre(5, 18);
        stage.set_start(x, y);
        run(&mut stage, 60);
        assert!(stage.grounded());
        let mut i = 0;
        while i < 200 {
            stage.update(false, true, false);
            i += 1;
        }
        assert_eq!(stage.inertia(), 0x800);
    }

    #[test]
    fn sensor_solid_set_and_last_solid_order() {
        // Solid unless 0, $28, or $3A <= id < $4B.
        assert!(!ss_is_solid(0x00));
        assert!(!ss_is_solid(0x28));
        assert!(!ss_is_solid(0x3A));
        assert!(!ss_is_solid(0x41));
        assert!(!ss_is_solid(0x4A));
        assert!(ss_is_solid(0x01));
        assert!(ss_is_solid(0x2C));
        assert!(ss_is_solid(0x4B));
        assert!(ss_is_solid(0xFF));
        // Last solid in TL,TR,BL,BR order wins.
        let mut stage = stage_with(&[(10, 10, 0x01), (11, 11, SS_UP)]);
        let (x, y) = ss_cell_centre(10, 10);
        stage.set_start(x, y);
        assert!(stage.sensor(stage.player_x, stage.player_y));
        assert_eq!(stage.last_solid_id, SS_UP);
    }

    #[test]
    fn wall_stops_player_and_grounds() {
        // Floor row at cy=12, top edge y=688+12*24=976.
        let mut cells: Vec<(usize, usize, u8)> = Vec::new();
        let mut x = 5;
        while x <= 15 {
            cells.push((x, 12, 0x01));
            x += 1;
        }
        let mut stage = stage_with(&cells);
        let (x, y) = ss_cell_centre(10, 8);
        stage.set_start(x, y);
        run(&mut stage, 120);
        // Sensor rests just clear of the floor: centre
        // 13..21 px above the floor top, vel zeroed.
        let py = stage.player_pos_px().1;
        assert!(py >= 976 - 21 && py <= 976 - 13, "resting y={}", py);
        assert!(stage.grounded());
        assert_eq!(stage.player_vel().1, 0);
        // Jump replaces velocity with $680 screen-up, then
        // gravity applies the same frame: -$680 + $2A.
        stage.update(false, false, true);
        assert_eq!(stage.player_vel(), (0, -0x680 + 0x2A));
        assert!(stage.airborne());
    }

    #[test]
    fn ring_collect_event_and_continue() {
        let mut stage = stage_with(&[(10, 10, SS_RING)]);
        let (x, y) = ss_cell_centre(10, 10);
        stage.set_start(x, y);
        stage.rings = 49;
        stage.update(false, false, false);
        assert_eq!(stage.rings(), 50);
        // 50th ring: continue + life, once.
        assert!(stage.continue_got());
        assert_eq!(stage.lives(), 1);
        // Sparkle sequence starts the same frame (draw phase),
        // advances every 6 frames, clears after 24.
        assert_eq!(stage.block_at(10, 10), 0x42);
        let (ax, ay) = ss_cell_centre(20, 20);
        stage.set_start(ax, ay);
        run(&mut stage, 6);
        assert_eq!(stage.block_at(10, 10), 0x43);
        run(&mut stage, 18);
        assert_eq!(stage.block_at(10, 10), SS_EMPTY);
    }

    #[test]
    fn emerald_exit_after_sparkle_and_spin() {
        let mut stage = stage_with(&[(10, 10, SS_EMERALD_FIRST)]);
        stage.angle_speed = SS_BASE_ROTATE;
        let (x, y) = ss_cell_centre(10, 10);
        stage.set_start(x, y);
        stage.update(false, false, false);
        assert!(stage.emerald_got());
        assert_eq!(stage.routine(), 2);
        assert!(!stage.is_finished());
        // Sparkle event finishes 24 frames later: routine 4.
        run(&mut stage, 24);
        assert_eq!(stage.routine(), 4);
        assert_eq!(stage.result(), 1);
        assert_eq!(stage.block_at(10, 10), SS_EMPTY);
        // Exit spin ramps +$40/frame to $3000, snaps angle
        // to $4000, waits 60 frames, then finished.
        let mut frames = 0;
        while !stage.is_finished() && frames < 400 {
            stage.update(false, false, false);
            frames += 1;
        }
        assert!(stage.is_finished());
        assert_eq!(stage.angle_fp(), 0x4000);
        assert_eq!(stage.angle_speed(), 0);
    }

    #[test]
    fn goal_starts_exit_spin() {
        let mut stage = stage_with(&[(10, 10, SS_GOAL)]);
        stage.angle_speed = SS_BASE_ROTATE;
        // Centre of the cell above: sensor box overlaps GOAL.
        let (x, y) = ss_cell_centre(10, 9);
        stage.set_start(x, y);
        stage.update(false, false, false);
        assert_eq!(stage.routine(), 4);
        assert_eq!(stage.result(), 2);
        assert!(!stage.emerald_got());
        assert!(!stage.is_finished());
    }

    #[test]
    fn bumper_bounces_at_7px_per_frame() {
        let mut stage = stage_with(&[(10, 10, SS_BUMPER)]);
        let (x, y) = ss_cell_centre(10, 9);
        stage.set_start(x, y);
        stage.update(false, false, false);
        // Directly above the bumper centre: velocity is
        // exactly -$700 in y, inertia untouched.
        assert_eq!(stage.player_vel(), (0, -0x700));
        assert!(stage.airborne());
        assert_eq!(stage.block_at(10, 10), 0x32);
        // Anim sequence restores the bumper after 32 frames.
        let (ax, ay) = ss_cell_centre(20, 20);
        stage.set_start(ax, ay);
        run(&mut stage, 32);
        assert_eq!(stage.block_at(10, 10), SS_BUMPER);
    }

    #[test]
    fn r_block_reverses_rotation() {
        let mut stage = stage_with(&[(10, 10, SS_R)]);
        stage.angle_speed = SS_BASE_ROTATE;
        let (x, y) = ss_cell_centre(10, 9);
        stage.set_start(x, y);
        stage.update(false, false, false);
        assert_eq!(stage.angle_speed(), -SS_BASE_ROTATE);
        // Event sequence $2B $31 $2B $31, period 8: the
        // first write is R itself, anim frame at +8,
        // restored at +32.
        assert_eq!(stage.block_at(10, 10), SS_R);
        let (ax, ay) = ss_cell_centre(20, 20);
        stage.set_start(ax, ay);
        run(&mut stage, 8);
        assert_eq!(stage.block_at(10, 10), 0x31);
        run(&mut stage, 24);
        assert_eq!(stage.block_at(10, 10), SS_R);
    }

    #[test]
    fn up_down_toggle_speed_40_80_only() {
        // UP at $40: doubles to $80, cell flips to DOWN now.
        let mut stage = stage_with(&[(10, 10, SS_UP)]);
        stage.angle_speed = SS_BASE_ROTATE;
        let (x, y) = ss_cell_centre(10, 9);
        stage.set_start(x, y);
        stage.update(false, false, false);
        assert_eq!(stage.angle_speed(), 0x80);
        assert_eq!(stage.block_at(10, 10), SS_DOWN);
        // UP at $80 does nothing and stays UP.
        let mut stage = stage_with(&[(10, 10, SS_UP)]);
        stage.angle_speed = 0x80;
        stage.set_start(x, y);
        stage.update(false, false, false);
        assert_eq!(stage.angle_speed(), 0x80);
        assert_eq!(stage.block_at(10, 10), SS_UP);
        // DOWN at $80 (reversed): halves to -$40, flips UP.
        let mut stage = stage_with(&[(10, 10, SS_DOWN)]);
        stage.angle_speed = -0x80;
        stage.set_start(x, y);
        stage.update(false, false, false);
        assert_eq!(stage.angle_speed(), -0x40);
        assert_eq!(stage.block_at(10, 10), SS_UP);
        // DOWN at $40 does nothing.
        let mut stage = stage_with(&[(10, 10, SS_DOWN)]);
        stage.angle_speed = SS_BASE_ROTATE;
        stage.set_start(x, y);
        stage.update(false, false, false);
        assert_eq!(stage.angle_speed(), SS_BASE_ROTATE);
        assert_eq!(stage.block_at(10, 10), SS_DOWN);
    }

    #[test]
    fn glass_advances_and_breaks() {
        let mut stage = stage_with(&[(10, 10, SS_GLASS_FIRST), (12, 10, SS_GLASS_LAST)]);
        let (x, y) = ss_cell_centre(10, 9);
        stage.set_start(x, y);
        stage.update(false, false, false);
        assert_eq!(stage.block_at(10, 10), 0x4B);
        let (ax, ay) = ss_cell_centre(20, 20);
        stage.set_start(ax, ay);
        run(&mut stage, 16);
        assert_eq!(stage.block_at(10, 10), SS_GLASS_FIRST + 1);
        // Last glass state breaks to empty after 16 frames.
        let (x2, y2) = ss_cell_centre(12, 9);
        stage.set_start(x2, y2);
        stage.update(false, false, false);
        assert_eq!(stage.block_at(12, 10), 0x4B);
        stage.set_start(ax, ay);
        run(&mut stage, 16);
        assert_eq!(stage.block_at(12, 10), SS_EMPTY);
    }

    #[test]
    fn ghost_sequence_and_extra_life() {
        let mut stage = stage_with(&[
            (10, 10, SS_GHOST),
            (11, 10, SS_GHOST),
            (10, 12, SS_GHOST_TRIGGER),
            (14, 10, SS_EXTRA_LIFE),
        ]);
        // Ghost cell, then trigger cell, then empty cell:
        // ghosts solidify to mint only on the empty visit.
        let (x, y) = ss_cell_centre(10, 10);
        stage.set_start(x, y);
        stage.update(false, false, false);
        assert_eq!(stage.block_at(10, 10), SS_GHOST);
        let (x, y) = ss_cell_centre(10, 12);
        stage.set_start(x, y);
        stage.update(false, false, false);
        assert_eq!(stage.block_at(10, 10), SS_GHOST);
        let (x, y) = ss_cell_centre(20, 20);
        stage.set_start(x, y);
        stage.update(false, false, false);
        assert_eq!(stage.block_at(10, 10), SS_MINT);
        assert_eq!(stage.block_at(11, 10), SS_MINT);
        // Trigger cell itself is not cleared.
        assert_eq!(stage.block_at(10, 12), SS_GHOST_TRIGGER);
        // Extra life collect.
        let (x, y) = ss_cell_centre(14, 10);
        stage.set_start(x, y);
        stage.update(false, false, false);
        assert_eq!(stage.lives(), 1);
        assert_eq!(stage.block_at(14, 10), 0x46);
    }

    #[test]
    fn ghost_reset_by_empty_cell() {
        let mut stage = stage_with(&[(10, 10, SS_GHOST), (10, 12, SS_GHOST_TRIGGER)]);
        let (x, y) = ss_cell_centre(10, 10);
        stage.set_start(x, y);
        stage.update(false, false, false);
        // Empty cell between ghost and trigger resets.
        let (x, y) = ss_cell_centre(20, 20);
        stage.set_start(x, y);
        stage.update(false, false, false);
        let (x, y) = ss_cell_centre(10, 12);
        stage.set_start(x, y);
        stage.update(false, false, false);
        let (x, y) = ss_cell_centre(20, 20);
        stage.set_start(x, y);
        stage.update(false, false, false);
        assert_eq!(stage.block_at(10, 10), SS_GHOST);
    }

    #[test]
    fn roll_anim_duration_scales_with_inertia() {
        // Capture-derived durations (attract SS timeline).
        assert_eq!(ss_roll_duration(0), 5);
        assert_eq!(ss_roll_duration(12), 4);
        assert_eq!(ss_roll_duration(252), 4);
        assert_eq!(ss_roll_duration(300), 3);
        assert_eq!(ss_roll_duration(-504), 3);
        assert_eq!(ss_roll_duration(528), 2);
        assert_eq!(ss_roll_duration(-768), 2);
        assert_eq!(ss_roll_duration(804), 1);
        assert_eq!(ss_roll_duration(2048), 1);
        // At rest the first roll frame shows for 5 updates
        // (capture frame 46 at SS frames 1-5, 47 at 6).
        let mut stage = stage_with(&[]);
        let mut i = 0;
        while i < 5 {
            stage.update(false, false, false);
            assert_eq!(stage.sonic_roll_idx(), 0);
            i += 1;
        }
        stage.update(false, false, false);
        assert_eq!(stage.sonic_roll_idx(), 1);
    }

    #[test]
    fn block_anim_phases() {
        let mut stage = stage_with(&[]);
        // First draw advances every counter once.
        stage.tick_draw_phase();
        assert_eq!(stage.ring_frame(), 1);
        assert_eq!(stage.toggle_frame(), 1);
        assert_eq!(stage.glass_frame(), 1);
        assert_eq!(stage.flash_phase(), 7);
        // Ring/toggle/flash advance every 8 draws, glass 5.
        let mut i = 0;
        while i < 7 {
            stage.tick_draw_phase();
            i += 1;
        }
        assert_eq!(stage.ring_frame(), 1);
        assert_eq!(stage.glass_frame(), 2);
        stage.tick_draw_phase();
        assert_eq!(stage.ring_frame(), 2);
        assert_eq!(stage.toggle_frame(), 0);
        assert_eq!(stage.flash_phase(), 6);
    }

    #[test]
    fn rotation_advances_at_base_speed() {
        let mut stage = SpecialStage::new(vec![SS_EMPTY; 4096]).unwrap();
        assert_eq!(stage.angle(), 0);
        let mut i = 0;
        while i < 256 {
            let (cx, cy) = ss_cell_centre(32, 32);
            stage.set_start(cx, cy);
            stage.update(false, false, false);
            i += 1;
        }
        // 256 frames * $40 = $4000 angle_fp = quarter rev.
        assert_eq!(stage.angle(), 64);
    }

    #[test]
    fn determinism_600_frames() {
        let run = || {
            let mut stage = synthetic_special_stage();
            let mut frame = 0u32;
            while frame < 600 {
                let left = frame % 90 < 30;
                let right = frame % 90 >= 60;
                let jump = frame % 120 == 0;
                stage.update(left, right, jump);
                frame += 1;
            }
            (stage.player_pos(), stage.angle(), stage.rings(), stage.result())
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn origin_maps_starts_to_cells() {
        // SS1 start (976, 736) is cell (10, 2) at 24px pitch
        // with origin (736, 688); centre of (10, 2) is
        // (988, 748).
        assert_eq!(SS_BLOCK_PX, 24);
        assert_eq!((976 - SS_ORIGIN_X) / SS_BLOCK_PX, 10);
        assert_eq!((736 - SS_ORIGIN_Y) / SS_BLOCK_PX, 2);
        assert_eq!(ss_cell_centre(10, 2), (988, 748));
        assert_eq!(ss_wall_frame(0x14), 5);
        assert_eq!(ss_wall_frame(0x05), 1);
        assert_eq!(ss_wall_frame(0xF6), 13);
    }

    #[test]
    fn ids_above_max_are_solid_to_sensor() {
        // $FF filler cells (stages 5/6) are skipped by the
        // draw code but solid to physics: the player rests
        // on them.
        let mut cells: Vec<(usize, usize, u8)> = Vec::new();
        let mut x = 5;
        while x <= 15 {
            cells.push((x, 12, 0xFF));
            x += 1;
        }
        let mut stage = stage_with(&cells);
        let (x, y) = ss_cell_centre(10, 8);
        stage.set_start(x, y);
        run(&mut stage, 120);
        assert!(stage.player_pos_px().1 < ss_cell_centre(10, 12).1);
        assert!(stage.grounded());
    }

    #[test]
    fn synthetic_stage_shape() {
        let stage = synthetic_special_stage();
        assert_eq!(stage.grid().len(), 4096);
        assert_eq!(stage.block_at(18, 5), SS_EMERALD_FIRST);
        assert_eq!(stage.block_at(4, 20), SS_GOAL);
        assert_eq!(stage.block_at(10, 20), SS_BUMPER);
        assert_eq!(stage.block_at(2, 2), 0x01);
        assert!(!stage.is_finished());
    }
}

// --- dev-tools Clone impls (Task B planner) ---
// Manual impls (no derive in the guest), cfg-gated:
// the shipped guest build never enables dev-tools,
// so these do not exist in the package. They let the
// dev harness clone engine state for lookahead search.
#[cfg(feature = "dev-tools")]
impl Clone for SsEvent {
    fn clone(&self) -> SsEvent {
        SsEvent {
            kind: self.kind.clone(),
            timer: self.timer.clone(),
            frame: self.frame.clone(),
            idx: self.idx.clone(),
            param: self.param.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for SpecialStage {
    fn clone(&self) -> SpecialStage {
        SpecialStage {
            grid: self.grid.clone(),
            angle_fp: self.angle_fp.clone(),
            angle_speed: self.angle_speed.clone(),
            player_x: self.player_x.clone(),
            player_y: self.player_y.clone(),
            vel_x: self.vel_x.clone(),
            vel_y: self.vel_y.clone(),
            inertia: self.inertia.clone(),
            facing_left: self.facing_left.clone(),
            airborne: self.airborne.clone(),
            routine: self.routine.clone(),
            exit_timer: self.exit_timer.clone(),
            results_started: self.results_started.clone(),
            rings: self.rings.clone(),
            lives: self.lives.clone(),
            continue_got: self.continue_got.clone(),
            emerald_got: self.emerald_got.clone(),
            emerald_index: self.emerald_index.clone(),
            finished: self.finished.clone(),
            result: self.result.clone(),
            cd_updown: self.cd_updown.clone(),
            cd_r: self.cd_r.clone(),
            ghost_state: self.ghost_state.clone(),
            last_solid_id: self.last_solid_id.clone(),
            last_solid_idx: self.last_solid_idx.clone(),
            events: self.events.clone(),
            atan_table: self.atan_table.clone(),
            sfx_queue: self.sfx_queue.clone(),
            anim_flash_timer: self.anim_flash_timer.clone(),
            anim_flash_phase: self.anim_flash_phase.clone(),
            anim_ring_timer: self.anim_ring_timer.clone(),
            anim_ring_frame: self.anim_ring_frame.clone(),
            anim_toggle_timer: self.anim_toggle_timer.clone(),
            anim_toggle_frame: self.anim_toggle_frame.clone(),
            anim_glass_timer: self.anim_glass_timer.clone(),
            anim_glass_frame: self.anim_glass_frame.clone(),
            sonic_anim_idx: self.sonic_anim_idx.clone(),
            sonic_anim_timer: self.sonic_anim_timer.clone(),
            frame: self.frame.clone(),
        }
    }
}
