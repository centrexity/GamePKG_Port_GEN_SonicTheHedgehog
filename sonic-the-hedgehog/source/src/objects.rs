// Object system for a Sonic the Hedgehog 1 (Genesis) native Rust port.
//
// Original reimplementation of documented behaviour (s1disasm object
// documentation / Sonic Retro wiki, consulted via web pages only; the
// disassembly was not cloned). No translated assembly, no emulation, no
// copyrighted data/assets: object IDs, constants and behaviour only.
// Self-contained: std only, no crate references, no #[derive], no unsafe,
// no filesystem/network/process/env access, no function pointers or
// closures in dispatch (match on id).
//
// Conventions
// -----------
// * Object `x`,`y` are i32 fixed point, 8 fractional bits (256 = 1 px),
//   centre position. Velocities are 8.8 fixed point.
// * `routine` / `routine2` are state-machine counters stepping by 2, as in
//   the original (0 = init-ish, 2 = main, 4, 6, ... = later states).
//   `spawn` applies per-id defaults and starts objects at routine 2.
// * `width`/`height` are half-extents in pixels for touch tests.
// * `extra[8]` is per-behaviour scratch (documented at each behaviour):
//   commonly extra[0]=timer/cooldown, extra[1]=state/age,
//   extra[2..4]=origin/patrol bounds, extra[4]=hit points, etc.
// * Despawn rule: an object farther than 384 px horizontally or 320 px
//   vertically from the camera is deleted, unless it carries a
//   `respawn_idx >= 0` (placement-streamed objects are the caller's to
//   retire; the RespawnTable remembers collected/destroyed placements so
//   they do not reappear). Projectiles/effects always despawn by range.
// * Solid-object standing: platforms/monitors/bridges set `obj.standing`
//   and emit `ObjEvent::PlatformStand { dx, dy, top_y }` each frame the
//   player stands on them; the caller snaps the player to `top_y`
//   (pixel Y of the surface for the player's feet) and adds dx/dy carry.

pub const ID_SONIC: u8 = 0x01;
pub const ID_SIGNPOST: u8 = 0x0D;
pub const ID_BRIDGE: u8 = 0x11;
pub const ID_LAVA_BALL_MAKER: u8 = 0x13;
pub const ID_SWINGING_PLATFORM: u8 = 0x15;
pub const ID_HARPOON: u8 = 0x16;
pub const ID_HELIX: u8 = 0x17;
pub const ID_PLATFORM: u8 = 0x18;
/// Capture-identified platform/block ids (attract-dense RAM):
/// 0x12 SYZ static block, 0x2F/0x30 MZ vertical platforms,
/// 0x31 MZ large vertical block, 0x54 MZ static platform.
pub const ID_SYZ_BLOCK: u8 = 0x12;
pub const ID_MZ_PLATFORM: u8 = 0x2F;
pub const ID_MZ_PLATFORM2: u8 = 0x30;
pub const ID_MZ_BLOCK: u8 = 0x31;
pub const ID_MZ_STATIC: u8 = 0x54;
/// 0x14: MZ lava ball (leaps from lava, gravity 0x20).
pub const ID_LAVA_BALL: u8 = 0x14;
/// 0x44: GHZ spike log / moving spike platform (hazard).
pub const ID_SPIKE_LOG: u8 = 0x44;
pub const ID_COLLAPSING_LEDGE: u8 = 0x1A;
pub const ID_SCENERY: u8 = 0x1C;
pub const ID_BALL_HOG: u8 = 0x1E;
pub const ID_CRABMEAT: u8 = 0x1F;
pub const ID_CANNONBALL: u8 = 0x20;
pub const ID_BUZZ_BOMBER: u8 = 0x22;
pub const ID_MISSILE: u8 = 0x23;
pub const ID_MISSILE_DISSOLVE: u8 = 0x24;
pub const ID_RING: u8 = 0x25;
pub const ID_MONITOR: u8 = 0x26;
pub const ID_EXPLOSION: u8 = 0x27;
pub const ID_ANIMALS: u8 = 0x28;
pub const ID_POINTS: u8 = 0x29;
pub const ID_CHOPPER: u8 = 0x2B;
pub const ID_JAWS: u8 = 0x2C;
pub const ID_BURROBOT: u8 = 0x2D;
pub const ID_BUTTON: u8 = 0x32;
pub const ID_PUSH_BLOCK: u8 = 0x33;
pub const ID_SPIKES: u8 = 0x36;
/// Scattered (lost) ring. UNVERIFIED: id assignment from memory of the
/// documented object list; behaviour (max 32, 255-frame life) is documented.
pub const ID_RING_LOSS: u8 = 0x37;
pub const ID_SHIELD: u8 = 0x38;
pub const ID_INVINCIBILITY_STARS: u8 = 0x39;
pub const ID_ROCK: u8 = 0x3B;
pub const ID_BREAKABLE_WALL: u8 = 0x3C;
pub const ID_BOSS_GHZ: u8 = 0x3D;
pub const ID_PRISON_CAPSULE: u8 = 0x3E;
pub const ID_MOTOBUG: u8 = 0x40;
pub const ID_SPRING: u8 = 0x41;
pub const ID_NEWTRON: u8 = 0x42;
pub const ID_ROLLER: u8 = 0x43;
pub const ID_BUMPER: u8 = 0x47;
pub const ID_WRECKING_BALL: u8 = 0x48;
pub const ID_GIANT_RING: u8 = 0x4B;
pub const ID_YADRIN: u8 = 0x50;
pub const ID_BATBRAIN: u8 = 0x55;
pub const ID_MOVING_BLOCK: u8 = 0x56;
pub const ID_ELEVATOR: u8 = 0x59;
/// 0x5B: SLZ staircase (ROM code $10E90): four 32px steps
/// at x+0/32/64/96 sharing y-offset state $38..$3B.
pub const ID_STAIRCASE: u8 = 0x5B;
/// 0x46: MZ solid block (ROM $E7D0): subtype 0 static,
/// 1 oscillator-5 vertical, 2/10 wait for player then
/// fall, 4 oscillator-4 vertical. Width param $1B,
/// top y-16 (solid subroutine $F9D6).
pub const ID_MZ_BLOCK46: u8 = 0x46;
/// 0x51: MZ breakable brick (ROM $FC92): solid, breaks
/// when stood on while rolling (points chain $F7D0).
pub const ID_MZ_BRICK: u8 = 0x51;
/// 0x69: SBZ trapdoor (ROM $15730): solid toggling
/// frame; subtype <$80 large (span 75, top y-12, period
/// (subtype&$F)*60), >=$80 small (span 27, top y-7,
/// period (subtype&$F)*6, frame-counter phase).
pub const ID_TRAPDOOR: u8 = 0x69;
/// 0x6C: SBZ disappearing platform (ROM $15FF8): solid
/// span 16, toggles with period ((subtype&$F)+1)*128.
pub const ID_DISAPPEAR_PLATFORM: u8 = 0x6C;
/// 0x70: SBZ girder platform (ROM $1652A): solid span
/// 107 top y-24, velocity cycle table $16608
/// (right 96f, down 48f, left/up 96f, up 24f, 7f pauses).
pub const ID_GIRDER: u8 = 0x70;
pub const ID_CIRCLING_PLATFORM: u8 = 0x5A;
pub const ID_FAN: u8 = 0x5D;
pub const ID_SEESAW: u8 = 0x5E;
pub const ID_BOMB: u8 = 0x5F;
pub const ID_ORBINAUT: u8 = 0x60;
pub const ID_CONVEYOR: u8 = 0x63;
pub const ID_BUBBLES: u8 = 0x64;
pub const ID_WATERFALL: u8 = 0x65;
pub const ID_TELEPORTER: u8 = 0x72;
/// 0x71: invisible solid block (ROM code $1141A: half-width
/// ((subtype&$F0)+$10)>>1, half-height ((subtype&$0F)+1)<<3;
/// capture MZ demo sub$31 32x16, sub$11 16x16, frame 0).
pub const ID_INVISIBLE_BLOCK: u8 = 0x71;
/// 0x52: MZ/LZ/SBZ moving block (ROM code $FDF8; capture MZ
/// demo sub$41 width 48 frame 4 moving left on oscillator 3,
/// LZ sub$04 width 16 frame 0). Subtype high nibble selects
/// size/frame, low nibble the movement type.
pub const ID_MOVING_BLOCK_52: u8 = 0x52;
/// 0x57: LZ/SYZ rotating spoke platforms (ROM code $10782;
/// capture ls-lz2: parent outer platform frame 1, children
/// frame 0 at radii stepping 16 px to a frame 2 centre,
/// angle -= 2/frame, subtype low = platform count).
pub const ID_SPOKE_PLATFORM: u8 = 0x57;
/// 0x53: collapsing floor segment (ROM code $8320,
/// mappings $8746 64x32, top y-8; subtype $81 SLZ / $01
/// MZ/SBZ). Solid until stood on, then falls.
pub const ID_COLLAPSING_FLOOR: u8 = 0x53;
/// 0x61: LZ solid block/door (ROM code $11FD4, mappings
/// $121C2). Solid; button-driven sliding not yet bound.
pub const ID_LZ_BLOCK: u8 = 0x61;
/// 0x4C: MZ lava geyser base/spawner (ROM $ED84):
/// every 120f, if Sonic is above within 368px, spawns
/// the $4D column; subtype 1 in all placements.
/// 0x4D: geyser column head/segment (ROM $EE70).
/// (0x4D was previously mislabelled ID_BOSS_MZ; the MZ
/// boss is zones.rs state, not this object.)
pub const ID_LAVA_GEYSER: u8 = 0x4C;
pub const ID_LAVA_GEYSER_COLUMN: u8 = 0x4D;
/// 0x66: SBZ rotating wheel (ROM $1509A): solid disc
/// frame 0-15 rotating 1 step/8f, grabs a grounded
/// Sonic pushing its side at frame 14/7 (SolidObject
/// pushing bit #5, ROM $1513E) and carries him around the
/// rim (radius 32), releasing at frame 4/7; a button
/// byte (subtype index) reverses the rotation.
/// 0x67: SBZ orbiting disc (ROM $154E2): orbits its
/// origin radius 24, angle += subtype-high*2/frame,
/// clamps Sonic ground speed in a +-72px box.
/// 0x68: SBZ invisible conveyor zone (ROM $1568E):
/// pushes a grounded Sonic +-2/4 px/frame.
/// 0x6A: SBZ electric orb (ROM $1597C).
/// 0x6B: SBZ sliding solid block/door (ROM $15C12).
/// 0x6D: SBZ flame jet (ROM $E4E0), subtype $43.
/// 0x6E: SBZ electric spark (ROM $16146).
/// 0x6F: SBZ waypoint platform chain (ROM $1626A):
/// subtype >= $80 spawns 8 small platforms that loop
/// a rectangular waypoint path at 1px/frame.
pub const ID_SBZ_WHEEL: u8 = 0x66;
pub const ID_SBZ_ORBIT: u8 = 0x67;
pub const ID_SBZ_CONVEYOR_ZONE: u8 = 0x68;
pub const ID_ELECTRIC_ORB: u8 = 0x6A;
pub const ID_SLIDING_BLOCK: u8 = 0x6B;
pub const ID_FLAME_JET: u8 = 0x6D;
pub const ID_ELECTRIC_SPARK: u8 = 0x6E;
pub const ID_WAYPOINT_PLATFORM: u8 = 0x6F;
pub const ID_CATERKILLER: u8 = 0x78;
pub const ID_LAMPPOST: u8 = 0x79;
pub const ID_HIDDEN_BONUS: u8 = 0x7D;
// UNVERIFIED: remaining zone-boss ids (MZ/LZ/SLZ/SYZ Eggman variants) could
// not be confirmed from the pages consulted; the generic boss behaviour is
// keyed to these plus ID_BOSS_GHZ so integration can remap in one place.
pub const ID_BOSS_LZ: u8 = 0x4A;
pub const ID_BOSS_SLZ: u8 = 0x45;
pub const ID_BOSS_SYZ: u8 = 0x4F;
// Extension ids (not Sonic 1): Slicer/Asteron/Basaran are later-game
// badniks; generic patterns are provided under clearly-marked ids so the
// behaviour exists without claiming Sonic 1 placement ids for them.
pub const ID_SLICER_EXT: u8 = 0x8D;
pub const ID_ASTERON_EXT: u8 = 0x8E;
pub const ID_BASARAN_EXT: u8 = 0x8F;
pub const ID_LAVA_BALL_EXT: u8 = 0x90;
pub const ID_AIR_BUBBLE_EXT: u8 = 0x91;

/// Yellow spring launch speed: 10 px/frame. Red: 16 px/frame.
pub const SPRING_YELLOW: i32 = 0xA00;
pub const SPRING_RED: i32 = 0x1000;
/// Points for a badnik / a boss (manual: enemies 100, Eggman 1000).
pub const POINTS_BADNIK: u32 = 100;
pub const POINTS_BOSS: u32 = 1000;
/// Every zone boss takes 8 hits.
pub const BOSS_HITS: i16 = 8;
/// Scattered rings live 255 frames, then vanish.
pub const RING_LOSS_LIFE: i16 = 255;

pub struct Object {
    pub id: u8,
    pub routine: u8,
    pub routine2: u8,
    pub x: i32,
    pub y: i32,
    pub xvel: i32,
    pub yvel: i32,
    pub width: u8,
    pub height: u8,
    pub priority: u8,
    pub frame: u8,
    pub anim: u8,
    pub anim_frame: u8,
    pub anim_time: u8,
    pub status: u8,
    pub angle: u8,
    pub subtype: u8,
    pub respawn_idx: i16,
    pub timer: i16,
    pub extra: [i16; 8],
    pub alive: bool,
    pub render_flip_x: bool,
    pub render_flip_y: bool,
    pub tile_base: u16,
    pub palette: u8,
    /// Per-object mappings/gfx override (0 = use the id's
    /// attribution entry). Animals ($28) need this: map/gfx
    /// depend on the spawned animal type (closeout s.4).
    pub map_off: usize,
    pub gfx_word: u16,
    // --- additions ---
    /// Player is standing on this object this frame.
    pub standing: bool,
    /// Movement applied this frame (fixed point), for carrying the player.
    pub dx: i32,
    pub dy: i32,
}

impl Object {
    pub fn new() -> Object {
        Object {
            id: 0,
            routine: 0,
            routine2: 0,
            x: 0,
            y: 0,
            xvel: 0,
            yvel: 0,
            width: 8,
            height: 8,
            priority: 4,
            frame: 0,
            anim: 0,
            anim_frame: 0,
            anim_time: 0,
            status: 0,
            angle: 0,
            subtype: 0,
            respawn_idx: -1,
            timer: 0,
            extra: [0; 8],
            alive: false,
            render_flip_x: false,
            render_flip_y: false,
            tile_base: 0,
            palette: 0,
            map_off: 0,
            gfx_word: 0,
            standing: false,
            dx: 0,
            dy: 0,
        }
    }

    pub fn x_px(&self) -> i32 {
        self.x >> 8
    }

    pub fn y_px(&self) -> i32 {
        self.y >> 8
    }
}

pub const MAX_OBJECTS: usize = 128;

pub struct ObjectManager {
    slots: Vec<Option<Object>>,
    /// Button byte array $FFF7E0 as a bitmask (bit =
    /// button index), set by ButtonPressed events and
    /// held 180f (ROM: momentary while stood on; the
    /// port button object emits once per press).
    buttons: u16,
    button_timers: [i16; 16],
    /// Sonic position trail (ROM $FFCB00) for the $38
    /// invincibility stars, newest last.
    trail: [(i32, i32); 64],
    trail_len: usize,
}

impl ObjectManager {
    pub fn buttons_mask(&self) -> u16 {
        self.buttons
    }

    pub fn new() -> ObjectManager {
        let mut slots: Vec<Option<Object>> = Vec::new();
        let mut i = 0;
        while i < MAX_OBJECTS {
            slots.push(None);
            i += 1;
        }
        ObjectManager {
            slots,
            buttons: 0,
            button_timers: [0; 16],
            trail: [(0, 0); 64],
            trail_len: 0,
        }
    }

    /// Spawn into the first free slot. Returns the slot index.
    pub fn spawn(&mut self, id: u8, x_px: i32, y_px: i32, subtype: u8) -> Option<usize> {
        let mut idx = 0;
        while idx < MAX_OBJECTS {
            if self.slots[idx].is_none() {
                let mut obj = Object::new();
                obj.id = id;
                obj.alive = true;
                obj.routine = 2;
                obj.x = x_px << 8;
                obj.y = y_px << 8;
                obj.subtype = subtype;
                init_defaults(&mut obj);
                self.slots[idx] = Some(obj);
                return Some(idx);
            }
            idx += 1;
        }
        None
    }

    pub fn delete(&mut self, idx: usize) {
        if idx < MAX_OBJECTS {
            self.slots[idx] = None;
        }
    }

    pub fn clear(&mut self) {
        let mut i = 0;
        while i < MAX_OBJECTS {
            self.slots[i] = None;
            i += 1;
        }
    }

    pub fn active_count(&self) -> usize {
        let mut n = 0;
        let mut i = 0;
        while i < MAX_OBJECTS {
            match self.slots[i] {
                Some(ref o) => {
                    if o.alive {
                        n += 1;
                    }
                }
                None => {}
            }
            i += 1;
        }
        n
    }

    pub fn get(&self, idx: usize) -> Option<&Object> {
        if idx >= MAX_OBJECTS {
            return None;
        }
        match self.slots[idx] {
            Some(ref o) => Some(o),
            None => None,
        }
    }

    pub fn get_mut(&mut self, idx: usize) -> Option<&mut Object> {
        if idx >= MAX_OBJECTS {
            return None;
        }
        match self.slots[idx] {
            Some(ref mut o) => Some(o),
            None => None,
        }
    }
}

/// Per-id spawn defaults: size, timers, patrol origin/bounds in extra[].
/// extra[2]=origin x px, extra[3]=origin y px for movers/patrollers.
fn init_defaults(obj: &mut Object) {
    obj.extra[2] = obj.x_px() as i16;
    obj.extra[3] = obj.y_px() as i16;
    match obj.id {
        ID_RING | ID_RING_LOSS => {
            obj.width = 6;
            obj.height = 6;
            if obj.id == ID_RING_LOSS {
                obj.timer = RING_LOSS_LIFE;
            }
        }
        ID_MONITOR | ID_ROCK => {
            obj.width = 16;
            obj.height = 16;
        }
        ID_BUTTON => {
            // ROM $BD2E: y += 3, SolidObject d1=$1B
            // (half-width 16+11), d2=d3=5, so the
            // standing top is placement y-2 (MZ2 gate
            // button 1551,856 -> top 854; capture
            // v9-jump-btnr Sonic stands feet 854.5 and
            // the $30 platform lowers 920 -> 1064).
            // Previously default 8x8 at placement y
            // (top 848, feet 863 walking the floor
            // never triggered standing_on, and no
            // solid interaction at all).
            obj.width = 16;
            obj.height = 5;
            obj.y += 3 << 8;
        }
        ID_PUSH_BLOCK => {
            // ROM $BED2: $16/$17 = 15/15, frame 3;
            // $19 (solid half-width base) from table
            // $BEE6: subtype low bit set -> 16, else 1.
            // SolidObject d2=d3=17 (top y-17).
            obj.width = if obj.subtype & 1 != 0 { 16 } else { 1 };
            obj.height = 17;
            obj.frame = 3;
        }
        ID_SPRING => {
            obj.width = 12;
            obj.height = 8;
        }
        ID_SPIKES => {
            obj.width = 16;
            obj.height = 8;
        }
        ID_LAMPPOST => {
            obj.width = 8;
            obj.height = 32;
        }
        ID_SIGNPOST => {
            obj.width = 8;
            obj.height = 24;
        }
        ID_GIANT_RING => {
            obj.width = 24;
            obj.height = 32;
        }
        ID_PRISON_CAPSULE => {
            obj.width = 24;
            obj.height = 24;
        }
        ID_MZ_BLOCK => {
            // ROM $B67C: multi-piece vertical block.
            // Subtype >= $80: button index / new subtype
            // from table $B694 (s$80 -> button 0, sub 0).
            // Travel by subtype low nibble, table $B6A4
            // (8.8 words): 112/160/80/120/56/88/184/112.
            // Width/frame table $B792 by (subtype>>3)&$E:
            // (56,0)/(48,9)/(16,10). Solid height 12
            // (SolidObject d2=12 at $B7AC), top y-12.
            // Offset $32 (8.8, held in xvel) starts at
            // travel for low 0, else 0; y = origin+offset.
            let mut subtype = obj.subtype;
            let mut button: i16 = 0;
            if subtype >= 0x80 {
                let idx = (subtype & 0x7F) as usize;
                let pairs: [(i16, u8); 3] =
                    [(0, 0), (1, 0), (2, 0)];
                if idx < pairs.len() {
                    button = pairs[idx].0;
                    subtype = pairs[idx].1;
                } else {
                    button = idx as i16;
                    subtype = 0;
                }
                obj.subtype = subtype;
            }
            let low = subtype & 0x0F;
            const TRAVEL: [i16; 8] =
                [112, 160, 80, 120, 56, 88, 184, 112];
            let travel = TRAVEL[(low.min(7)) as usize];
            let (w, f) = match (subtype >> 3) & 0x0E {
                0 => (56u8, 0u8),
                2 => (48, 9),
                _ => (16, 10),
            };
            obj.width = w;
            obj.height = 12;
            obj.frame = f;
            obj.extra[1] = low as i16;
            obj.extra[4] = travel;
            obj.extra[5] = 0;
            obj.extra[6] = 0;
            obj.extra[7] = button;
            obj.xvel = if low == 0 {
                (travel as i32) << 8
            } else {
                0
            };
            obj.y += obj.xvel;
            obj.yvel = 0;
        }
        ID_MZ_PLATFORM2 => {
            // ROM $B39E: multi-piece vertical platform.
            // Subtype < 3: frame 0, SolidObject height
            // 72 ($B494); subtype >= 3: frame 2, height
            // 56 ($B4BA). Solid half-width 32 (d1=43 =
            // width+11). Offset $32 starts $90=144 and
            // y = origin-offset for movement types 3/4.
            obj.width = 32;
            if obj.subtype < 3 {
                obj.height = 72;
                obj.frame = 0;
            } else {
                obj.height = 56;
                obj.frame = 2;
            }
            obj.extra[1] = (obj.subtype & 0x0F) as i16;
            obj.extra[4] = 144;
            obj.extra[5] = 0;
            obj.extra[6] = 0;
            obj.extra[7] = (obj.subtype >> 4) as i16;
            if matches!(obj.subtype & 0x07, 3 | 4)
                && obj.subtype & 0x08 == 0
            {
                obj.y -= 144 << 8;
            }
        }
        ID_PLATFORM | ID_CIRCLING_PLATFORM | ID_MOVING_BLOCK
        | ID_SYZ_BLOCK | ID_MZ_PLATFORM | ID_MZ_STATIC => {
            obj.width = if obj.id == ID_MOVING_BLOCK {
                // Capture SYZ subtype 0: Sonic lands at
                // centre+28, supported to centre+45, leaves
                // at centre+49, so solid half width 48.
                if obj.subtype == 0 { 48 } else { 64 }
            } else if obj.id == ID_MZ_PLATFORM {
                // Frame 0 (subtype 1) mappings 128px wide;
                // frame 2 (subtype 2/9) 64px wide.
                if obj.subtype & 0x07 == 1 && obj.subtype & 0x08 == 0 {
                    64
                } else {
                    32
                }
            } else {
                24
            };
            obj.height = if obj.id == ID_MOVING_BLOCK {
                // Capture SYZ pf422: block y963, height
                // radius 16, top 947, Sonic y928.97.
                16
            } else if obj.id == ID_MZ_PLATFORM {
                // Capture MZ demo pf476: platform y650,
                // Sonic lands feet at 601 (top = y-49).
                49
            } else {
                8
            };
            obj.extra[4] = 64; // travel range px
            obj.extra[5] = 1; // direction
        }
        ID_LAVA_BALL => {
            obj.width = 8;
            obj.height = 8;
        }
        ID_SPIKE_LOG => {
            obj.width = 16;
            obj.height = 16;
        }
        ID_SWINGING_PLATFORM => {
            obj.width = 24;
            obj.height = 8;
            obj.extra[4] = 64; // chain length px
        }
        ID_SEESAW => {
            obj.width = 48;
            obj.height = 20;
            obj.extra[0] = 0; // state timer
            obj.extra[1] = 1; // ball side (+1 right)
            obj.extra[2] = 0; // 0 plank, 1 flying ball
        }
        ID_BRIDGE => {
            obj.width = 64;
            obj.height = 8;
        }
        ID_COLLAPSING_LEDGE => {
            obj.width = 32;
            obj.height = 8;
        }
        ID_BOSS_GHZ | ID_BOSS_LZ | ID_BOSS_SLZ | ID_BOSS_SYZ => {
            obj.width = 24;
            obj.height = 24;
            obj.extra[4] = BOSS_HITS;
        }
        ID_CATERKILLER => {
            obj.width = 8;
            obj.height = 8;
            obj.xvel = -0x80;
        }
        ID_MOTOBUG | ID_YADRIN | ID_ROLLER | ID_BOMB => {
            // React_Sizes half-extents: Motobug/Yadrin
            // 40x32, Roller 28x28, Bomb 24x24.
            obj.width = match obj.id {
                ID_ROLLER => 14,
                ID_BOMB => 12,
                _ => 20,
            };
            obj.height = match obj.id {
                ID_ROLLER => 14,
                ID_BOMB => 12,
                _ => 16,
            };
            obj.xvel = if obj.id == ID_ROLLER || obj.id == ID_YADRIN {
                -0x300
            } else {
                -0x100
            };
            obj.extra[4] = 64; // patrol half-range px (timer/bounds approx)
        }
        ID_CRABMEAT => {
            // React half-extents from capture kill bounds:
            // kill dx23/dy26, no-kill dx26/dy29 (GHZ pf750,
            // pf790, pf830-831; SYZ pf313 dy29 no-kill,
            // pf314 kill) => half 15x16 with Sonic
            // half-width 8 / rolling half-height 11-3.
            obj.width = 15;
            obj.height = 16;
            obj.xvel = -0x80;
            obj.extra[6] = -1;
            obj.extra[1] = 3; // spawn stop, timer 0
        }
        ID_BUZZ_BOMBER | ID_ORBINAUT | ID_BASARAN_EXT => {
            // Buzz React hitbox 48x24.
            obj.width = if obj.id == ID_BUZZ_BOMBER { 24 } else { 8 };
            obj.height = if obj.id == ID_BUZZ_BOMBER { 12 } else { 8 };
            obj.xvel = -0x100;
            obj.extra[4] = 64;
        }
        ID_CHOPPER | ID_JAWS | ID_BURROBOT | ID_NEWTRON | ID_BALL_HOG
        | ID_BATBRAIN | ID_SLICER_EXT | ID_ASTERON_EXT => {
            // React_Sizes: Chopper 24x32, Jaws 32x24,
            // Burrobot/BallHog 24x36, Newtron 40x32,
            // Batbrain 16x16.
            let (w, h) = match obj.id {
                ID_CHOPPER => (12, 16),
                ID_JAWS => (16, 12),
                ID_BURROBOT | ID_BALL_HOG => (12, 18),
                ID_NEWTRON => (20, 16),
                _ => (8, 8),
            };
            obj.width = w;
            obj.height = h;
        }
        ID_MISSILE | ID_CANNONBALL | ID_LAVA_BALL_EXT => {
            obj.width = 6;
            obj.height = 6;
            obj.timer = 240;
        }
        ID_BUBBLES | ID_AIR_BUBBLE_EXT => {
            obj.width = 8;
            obj.height = 8;
        }
        ID_CONVEYOR => {
            // ROM $1233C: subtype >= $80 spawner, $7F
            // belt segment (frame anim only, no solid),
            // else waypoint platform frame 4 (top y-8,
            // solid half-width 16).
            obj.width = 16;
            obj.height = if obj.subtype == 0x7F { 16 } else { 8 };
            obj.frame = if obj.subtype == 0x7F { 0 } else { 4 };
            obj.map_off = 0x1267C;
            obj.gfx_word = if obj.subtype == 0x7F { 0x03F6 } else { 0x43F6 };
            obj.extra[0] = ((obj.subtype & 0x0F) as i16) * 4;
            obj.extra[1] = (obj.subtype >> 3) as i16;
            obj.extra[7] = 0;
        }
        ID_FAN | ID_WATERFALL | ID_TELEPORTER => {
            obj.width = 16;
            obj.height = 16;
        }
        ID_BUMPER => {
            obj.width = 12;
            obj.height = 12;
        }
        ID_INVISIBLE_BLOCK => {
            // ROM $11446-$11462 (see ID comment).
            obj.width = (((obj.subtype & 0xF0) as u16 + 0x10) >> 1) as u8;
            obj.height = ((obj.subtype & 0x0F) + 1) << 3;
            obj.frame = 0;
        }
        ID_MOVING_BLOCK_52 => {
            // Size/frame by subtype high nibble: mapping
            // extents at $1004A (frames 0-4 half-widths
            // 16/32/32/64/48), capture-proven at high 0
            // (16, frame 0) and high 4 (48, frame 4).
            // Top surface is y-8 in every mapping frame.
            let (w, f) = match obj.subtype >> 4 {
                0 => (16, 0),
                1 => (32, 1),
                2 => (32, 2),
                3 => (64, 3),
                _ => (48, 4),
            };
            obj.width = w;
            obj.height = 8;
            obj.frame = f;
            obj.extra[1] = (obj.subtype & 0x0F) as i16;
        }
        ID_SPOKE_PLATFORM => {
            obj.width = 8;
            obj.height = 8;
            obj.frame = 1;
            obj.extra[0] = (obj.subtype & 0xF0) as i16;
        }
        ID_SHIELD => {
            // Subtype 0 = shield; 1-4 = invincibility
            // stars (routine 4, gfx $055C).
            obj.width = 16;
            obj.height = 16;
            obj.frame = 0;
            obj.anim = obj.subtype.min(4);
            if obj.subtype >= 1 {
                obj.routine = 4;
                obj.gfx_word = 0x055C;
                obj.map_off = 0x143B2;
            }
        }
        ID_COLLAPSING_FLOOR => {
            obj.width = 32;
            obj.height = 8;
            obj.frame = 0;
        }
        ID_ELEVATOR => {
            // ROM $10B2A init + table $10B0A: size pair by
            // (subtype>>3)&$F (width, frame); movement pair
            // by subtype&$F shifted one pair: travel =
            // byte<<2, movement subtype = next byte.
            // Subtype >= $80 is a spawner: period
            // (subtype&$7F)*6 frames, spawns subtype $0E.
            const T: [u8; 32] = [
                0x28, 0, 0x10, 1, 0x20, 1, 0x34, 1, 0x10, 3,
                0x20, 3, 0x34, 3, 0x14, 1, 0x24, 1, 0x2C, 1,
                0x14, 3, 0x24, 3, 0x2C, 3, 0x20, 5, 0x20, 7,
                0x30, 9,
            ];
            if obj.subtype >= 0x80 {
                obj.width = 0;
                obj.height = 8;
                obj.map_off = usize::MAX; // spawner: not drawn
                obj.extra[0] = ((obj.subtype & 0x7F) as i16) * 6;
                obj.extra[4] = obj.extra[0];
                obj.extra[5] = 9;
            } else {
                let si = (((obj.subtype >> 3) & 0x0F) as usize) * 2;
                obj.width = T[si];
                obj.frame = T[si + 1];
                obj.height = 8;
                let mi = ((obj.subtype & 0x0F).min(14) as usize) * 2;
                obj.extra[4] = (T[mi + 2] as i16) << 2; // travel
                obj.extra[5] = T[mi + 3] as i16; // movement
                obj.extra[0] = 0; // velocity $38
                obj.extra[1] = 0; // decelerate flag $3A
                obj.xvel = 0; // position accumulator $34
            }
        }
        ID_STAIRCASE => {
            // One solid spanning the four steps (centre
            // shifted +48); per-step top offsets in
            // extra[4..8] ($38 order), phase extra[1],
            // timer extra[0]. Rendering draws the single
            // attribution frame at the centre (visual
            // approximation; collision is stepped).
            obj.x += 48 << 8;
            obj.extra[2] = obj.x_px() as i16;
            obj.width = 64;
            obj.height = 8;
            obj.frame = 0;
            obj.extra[1] = (obj.subtype & 0x07) as i16;
            obj.extra[0] = 0;
        }
        ID_MZ_BLOCK46 | ID_MZ_BRICK => {
            obj.width = 27;
            obj.height = 16;
            obj.frame = 0;
            obj.extra[1] = (obj.subtype & 0x07) as i16;
        }
        ID_TRAPDOOR => {
            if obj.subtype >= 0x80 {
                obj.width = 27;
                obj.height = 7;
                obj.extra[4] = ((obj.subtype & 0x0F) as i16) * 6;
                obj.extra[5] =
                    ((((obj.subtype & 0x70) as i32) + 0x10) << 2) as i16;
            } else {
                obj.width = 75;
                obj.height = 12;
                obj.extra[4] = ((obj.subtype & 0x0F) as i16) * 60;
                obj.extra[5] = 0;
            }
            obj.extra[0] = obj.extra[4]; // countdown
            obj.extra[1] = 0; // open flag
        }
        ID_DISAPPEAR_PLATFORM => {
            obj.width = 16;
            obj.height = 8;
            let period = (((obj.subtype & 0x0F) as i32) + 1) * 128;
            obj.extra[4] = period as i16;
            obj.extra[5] = (((obj.subtype & 0xF0) as i32)
                * (period + 128)
                >> 8) as i16;
            obj.extra[0] = obj.extra[4];
            obj.extra[1] = 0;
        }
        ID_GIRDER => {
            obj.width = 107;
            obj.height = 24;
            obj.extra[0] = 0; // cycle index
            obj.extra[1] = 7; // pause countdown $3A
            obj.extra[4] = 0; // duration $34
        }
        ID_LZ_BLOCK => {
            obj.width = 16;
            obj.height = 16;
            obj.frame = match obj.subtype {
                0x30 => 3,
                0x27 => 2,
                _ => 0,
            };
        }
        ID_LAVA_GEYSER => {
            obj.width = 56;
            obj.height = 16;
            obj.frame = 19;
            obj.anim = 4;
            obj.extra[0] = 0;
            obj.extra[1] = 0;
        }
        ID_LAVA_GEYSER_COLUMN => {
            obj.width = 32;
            obj.height = 64;
            obj.frame = 6;
            obj.anim = 2;
            obj.gfx_word = 0x63A8;
            obj.map_off = 0x0F24A;
        }
        ID_SBZ_WHEEL => {
            obj.width = 48;
            obj.height = 48;
            obj.frame = 0;
            obj.extra[0] = 7;
            obj.extra[4] = 1;
            obj.map_off = 0x15292;
            obj.gfx_word = 0x4348;
        }
        ID_SBZ_ORBIT => {
            obj.width = 8;
            obj.height = 8;
            obj.frame = 0;
            obj.extra[4] = ((obj.subtype & 0xF0) as i16) >> 5;
            if obj.subtype & 0x0F != 0 {
                obj.extra[5] = 16;
                obj.extra[6] = 56;
            } else {
                obj.extra[5] = 24;
                obj.extra[6] = 72;
            }
        }
        ID_SBZ_CONVEYOR_ZONE => {
            obj.width = 8;
            obj.height = 8;
            obj.map_off = usize::MAX;
            obj.extra[4] = ((obj.subtype & 0xF0) as i8 as i16) >> 4;
            obj.extra[5] = if obj.subtype & 0x0F != 0 { 56 } else { 128 };
        }
        ID_ELECTRIC_ORB => {
            obj.width = 16;
            obj.height = 16;
            obj.frame = 0;
            obj.extra[1] = 0;
            obj.extra[0] = 2;
        }
        ID_SLIDING_BLOCK => {
            const T: [(u8, u8, i16, u8); 5] = [
                (64, 12, 128, 1),
                (28, 32, 56, 3),
                (28, 32, 64, 4),
                (28, 32, 96, 4),
                (128, 64, 0, 5),
            ];
            let idx = (((obj.subtype >> 4) & 0x07) as usize).min(4);
            obj.width = T[idx].0;
            obj.height = T[idx].1;
            obj.frame = idx as u8;
            obj.extra[4] = T[idx].2;
            if obj.subtype >= 0x80 {
                obj.extra[7] = (obj.subtype & 0x0F) as i16;
                obj.extra[5] = T[idx].3 as i16;
            } else {
                obj.extra[7] = -1;
                obj.extra[5] = (obj.subtype & 0x0F) as i16;
            }
        }
        ID_FLAME_JET => {
            obj.width = 12;
            obj.height = 40;
            obj.frame = 0;
            obj.extra[4] = ((obj.subtype & 0xF0) as i16) * 2;
            obj.extra[5] = ((obj.subtype & 0x0F) as i16) << 5;
            obj.extra[0] = obj.extra[4];
            obj.extra[1] = 0;
        }
        ID_ELECTRIC_SPARK => {
            obj.width = 40;
            obj.height = 16;
            obj.frame = 0;
        }
        ID_WAYPOINT_PLATFORM => {
            obj.width = 27;
            obj.height = 7;
            obj.frame = 0;
            // Spawner subtypes are $80+group (SBZ1
            // placements $80-$85 for ROM table $164A6
            // groups 0-5); spawned children carry
            // (group<<4)|target. Decoding the spawner
            // as (subtype>>4)&7 made every group 0, so
            // the SBZ1 group-4/5 chains at x7040/7296
            // spawned at the group-0 origin (3604,880)
            // and no platforms existed at the gate.
            obj.extra[1] = if obj.subtype >= 0x80 {
                (obj.subtype & 0x0F) as i16
            } else {
                ((obj.subtype >> 4) & 0x07) as i16
            };
            obj.extra[0] = (obj.subtype & 0x0F) as i16;
            obj.map_off = if obj.subtype >= 0x80 { usize::MAX } else { 0x1593A };
            obj.gfx_word = 0x04DF;
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Sprite mappings (Sonic 1 five-byte pieces) and animation scripts,
// parsed from ROM-format data supplied by the caller.
// ---------------------------------------------------------------------------

pub struct SpritePiece {
    pub y: i8,
    pub width_tiles: u8,
    pub height_tiles: u8,
    /// Raw VDP tile word: priority/palette/flip bits preserved as stored.
    pub tile: u16,
    pub x: i8,
}

pub struct SpriteFrame {
    pub pieces: Vec<SpritePiece>,
}

/// Derive the entry count of a u16 offset table: the count n whose
/// first n offsets are all >= 2n with minimum exactly 2n. When
/// `pieces` is set, each entry must also parse as a mapping frame
/// (piece-count byte, then 5-byte pieces with size byte <= 0x0F);
/// otherwise each entry must start with a plausible animation speed
/// byte (<= 0x20, or a speed-based 0xF0..=0xFF marker as in Sonic's
/// own scripts). Returns None when no count validates.
fn table_count(data: &[u8], pieces: bool) -> Option<usize> {
    let mut n = 1usize;
    while n <= 160 && 2 * n <= data.len() {
        let mut min_off = usize::MAX;
        let mut ok = true;
        let mut i = 0;
        while i < n {
            let off = ((data[i * 2] as usize) << 8) | data[i * 2 + 1] as usize;
            if off < 2 * n || off >= data.len() {
                ok = false;
                break;
            }
            if off < min_off {
                min_off = off;
            }
            i += 1;
        }
        if ok && min_off == 2 * n {
            // Validate entry bodies.
            let mut i = 0;
            while i < n && ok {
                let off = ((data[i * 2] as usize) << 8) | data[i * 2 + 1] as usize;
                if pieces {
                    let pieces_n = data[off] as usize;
                    if pieces_n > 32 || off + 1 + pieces_n * 5 > data.len() {
                        ok = false;
                        break;
                    }
                    let mut q = 0;
                    while q < pieces_n {
                        if data[off + 1 + q * 5 + 1] > 0x0F {
                            ok = false;
                            break;
                        }
                        q += 1;
                    }
                } else {
                    let speed = data[off];
                    // Speeds run 0x00-0x7F (Sonic idle/balance
                    // scripts use 0x3F/0x77) plus 0xF0+ markers.
                    if speed > 0x7F && speed < 0xF0 {
                        ok = false;
                    }
                }
                i += 1;
            }
            if ok {
                return Some(n);
            }
        }
        n += 1;
    }
    None
}

/// Parse a Sonic 1 mapping table: big-endian u16 offset table (offsets
/// relative to the table start), each frame a piece-count byte followed by
/// 5-byte pieces: y(i8), size(0000WWHH, tiles-1), tile(u16 BE), x(i8).
/// Frame count is derived from the offset table: the smallest offset
/// equals twice the frame count (frame data starts right after the
/// table). The first offset alone is NOT reliable in real ROM tables:
/// e.g. the animals mappings' offsets begin [12, 18, 6, ...] for a
/// 3-frame table. Candidate counts are validated against every frame's
/// piece count and size bytes.
pub fn parse_mappings(data: &[u8]) -> Result<Vec<SpriteFrame>, &'static str> {
    if data.len() < 2 {
        return Err("mappings: too short");
    }
    let count = match table_count(data, true) {
        Some(n) => n,
        None => return Err("mappings: bad offset table"),
    };
    let mut frames: Vec<SpriteFrame> = Vec::new();
    let mut f = 0;
    while f < count {
        let off = ((data[f * 2] as usize) << 8) | data[f * 2 + 1] as usize;
        if off >= data.len() {
            return Err("mappings: frame offset out of range");
        }
        let pieces_n = data[off] as usize;
        let mut pos = off + 1;
        if pos + pieces_n * 5 > data.len() {
            return Err("mappings: piece data out of range");
        }
        let mut pieces: Vec<SpritePiece> = Vec::new();
        let mut p = 0;
        while p < pieces_n {
            let y = data[pos] as i8;
            let size = data[pos + 1];
            let tile = ((data[pos + 2] as u16) << 8) | data[pos + 3] as u16;
            let x = data[pos + 4] as i8;
            pieces.push(SpritePiece {
                y,
                width_tiles: ((size >> 2) & 3) + 1,
                height_tiles: (size & 3) + 1,
                tile,
                x,
            });
            pos += 5;
            p += 1;
        }
        frames.push(SpriteFrame { pieces });
        f += 1;
    }
    Ok(frames)
}

pub struct AnimScript {
    /// Frames to wait between animation steps.
    pub speed: u8,
    /// Frame bytes; may include 0xF0.. command bytes (0xFF loop, 0xFE back
    /// +param, 0xFD switch +param, 0xFC routine+=2, 0xFB reset,
    /// 0xFA routine2+=2) anywhere, including mid-script.
    pub frames: Vec<u8>,
}

/// Parse an animation table: big-endian u16 offset table, each script a
/// speed byte followed by frame/command bytes up to the next script.
pub fn parse_anim_scripts(data: &[u8]) -> Result<Vec<AnimScript>, &'static str> {
    if data.len() < 2 {
        return Err("anim: too short");
    }
    let count = match table_count(data, false) {
        Some(n) => n,
        None => return Err("anim: bad offset table"),
    };
    let mut offsets: Vec<usize> = Vec::new();
    let mut i = 0;
    while i < count {
        offsets.push(((data[i * 2] as usize) << 8) | data[i * 2 + 1] as usize);
        i += 1;
    }
    let mut scripts: Vec<AnimScript> = Vec::new();
    let mut s = 0;
    while s < count {
        let start = offsets[s];
        if start >= data.len() {
            return Err("anim: script offset out of range");
        }
        let mut end = data.len();
        let mut j = 0;
        while j < count {
            if offsets[j] > start && offsets[j] < end {
                end = offsets[j];
            }
            j += 1;
        }
        if end <= start {
            return Err("anim: empty script");
        }
        let speed = data[start];
        let mut frames: Vec<u8> = Vec::new();
        let mut p = start + 1;
        while p < end {
            frames.push(data[p]);
            p += 1;
        }
        scripts.push(AnimScript { speed, frames });
        s += 1;
    }
    Ok(scripts)
}

/// Apply one animation frame byte (AnimateSprite $A718,
/// closeout s.6): the low 5 bits are the mapping frame;
/// bits 5-6 xor the status flip bits ($22 bits 0-1) into
/// the render flip flags. Bytes $80-$F9 are not valid
/// frames in real scripts, but mask the same way.
fn apply_anim_frame(obj: &mut Object, byte: u8) {
    obj.frame = byte & 0x1F;
    obj.render_flip_x = ((byte >> 5) & 1) ^ (obj.status & 1) != 0;
    obj.render_flip_y = ((byte >> 6) & 1) ^ ((obj.status >> 1) & 1) != 0;
}

/// Advance an object's animation one frame. Returns the command byte
/// encountered (0 = none, else 0xFA..=0xFF). Commands are also applied:
/// 0xFF restart script, 0xFE jump back param frames, 0xFD switch to anim
/// param, 0xFC routine += 2, 0xFB reset anim frame + routine2,
/// 0xFA routine2 += 2. Frame bytes are masked &0x1F with flip
/// bits applied (see apply_anim_frame); the timer gives each
/// frame speed+1 ticks, as in AnimateSprite.
pub fn animate(obj: &mut Object, scripts: &[AnimScript]) -> u8 {
    if (obj.anim as usize) >= scripts.len() {
        return 0;
    }
    if obj.anim_time > 0 {
        obj.anim_time -= 1;
        return 0;
    }
    let script = &scripts[obj.anim as usize];
    obj.anim_time = script.speed;
    let mut guard = 0;
    while guard < 16 {
        guard += 1;
        let idx = obj.anim_frame as usize;
        if idx >= script.frames.len() {
            obj.anim_frame = 0;
            continue;
        }
        let byte = script.frames[idx];
        if byte < 0xFA {
            apply_anim_frame(obj, byte);
            obj.anim_frame = obj.anim_frame.wrapping_add(1);
            return 0;
        }
        match byte {
            0xFF => {
                obj.anim_frame = 0;
                // Continue: show first frame this step.
                let first = script.frames.first().copied().unwrap_or(0);
                if first < 0xFA {
                    apply_anim_frame(obj, first);
                    obj.anim_frame = 1;
                }
                return 0xFF;
            }
            0xFE => {
                let back = script.frames.get(idx + 1).copied().unwrap_or(0) as usize;
                let new_idx = if idx > back { idx - back } else { 0 };
                obj.anim_frame = new_idx as u8;
                let f = script.frames.get(new_idx).copied().unwrap_or(0);
                if f < 0xFA {
                    apply_anim_frame(obj, f);
                    obj.anim_frame = obj.anim_frame.wrapping_add(1);
                }
                return 0xFE;
            }
            0xFD => {
                let next = script.frames.get(idx + 1).copied().unwrap_or(0);
                obj.anim = next;
                obj.anim_frame = 0;
                obj.anim_time = 0;
                return 0xFD;
            }
            0xFC => {
                obj.routine = obj.routine.wrapping_add(2);
                obj.anim_frame = obj.anim_frame.wrapping_add(1);
                return 0xFC;
            }
            0xFB => {
                obj.anim_frame = 0;
                obj.routine2 = 0;
                return 0xFB;
            }
            0xFA => {
                obj.routine2 = obj.routine2.wrapping_add(2);
                obj.anim_frame = obj.anim_frame.wrapping_add(1);
                return 0xFA;
            }
            other => {
                obj.anim_frame = obj.anim_frame.wrapping_add(1);
                return other;
            }
        }
    }
    0
}

/// Remembered destroyed/collected placement indices, so streamed objects
/// (monitors, rings, badniks) do not reappear when scrolled back to.
pub struct RespawnTable {
    remembered: Vec<i16>,
}

impl RespawnTable {
    pub fn new() -> RespawnTable {
        RespawnTable {
            remembered: Vec::new(),
        }
    }

    pub fn is_remembered(&self, idx: i16) -> bool {
        let mut i = 0;
        while i < self.remembered.len() {
            if self.remembered[i] == idx {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn remember(&mut self, idx: i16) {
        if idx >= 0 && !self.is_remembered(idx) {
            self.remembered.push(idx);
        }
    }

    pub fn clear(&mut self) {
        self.remembered.clear();
    }

    pub fn len(&self) -> usize {
        self.remembered.len()
    }
}

pub enum ObjEvent {
    RingCollected,
    /// Monitor broken; payload is the monitor subtype (powerup kind).
    MonitorBroken(u8),
    /// Damage contact. `spikes` marks spike-object damage: in
    /// REV00 (the supplied ROM) spikes ignore post-hurt
    /// invincibility frames (the famous spike bug), unlike
    /// REV01. The engine applies that rule.
    Hurt { source_x: i32, spikes: bool },
    SpringBounce { vx: i32, vy: i32, push_x: i32, push_y: i32, bumper: bool },
    EnemyDestroyed { points: u32, x: i32, y: i32 },
    Checkpoint { x: i32, y: i32 },
    SignpostPassed,
    GiantRingEntered,
    CapsuleOpened,
    BossDefeated,
    PlayerBounce { vy: i32 },
    PlayerLaunch { vx: i32, vy: i32 },
    ExtraLife,
    ShieldGained,
    InvincibilityGained,
    SpeedShoesGained,
    RingsBonus(u16),
    // --- additions ---
    /// Player standing on a solid object; snap feet to
    /// top_y (8.8 fixed point), add carry.
    PlatformStand { dx: i32, dy: i32, top_y: i32 },
    AirBubble,
    ButtonPressed(u8),
    /// SBZ2 $72 tube trigger: subtype + source pos.
    Teleport { subtype: u8, x: i32, y: i32 },
    /// Wind/fan/stream push velocity for this frame (fixed point).
    Push { vx: i32, vy: i32 },
    BossHit { hits_left: i16 },
    /// Player hit the side of a solid object: push to
    /// push_x (px), zero xvel/gsp (capture GHZ rock
    /// pf1003, MZ platform pillar pf707).
    SideHit { push_x: i32 },
    /// Solid-object side push-out without zeroing
    /// velocity: falling beside the object, moving
    /// away from its centre but still overlapping
    /// (capture GHZ demo pf1066: $3B rock@2976,766
    /// pushes Sonic x2998.789 -> 3003.789, vx395
    /// unchanged; port kept dx-5 for the rest).
    SidePush { push_x: i32 },
    /// Clamp Sonic ground speed into [min, max]
    /// ($67 orbiting disc, ROM $155E2).
    GroundSpeedClamp { min: i32, max: i32 },
}

/// Player/camera snapshot the object update needs. Positions in pixels.
pub struct ObjCtx {
    pub player_x: i32,
    pub player_y: i32,
    pub player_rolling: bool,
    pub player_jumping: bool,
    pub player_yvel: i32,
    /// Player yvel after this frame's player update
    /// (gravity applied). React/standing use this: capture
    /// GHZ pf750 rising kill vy-1272 -> -1016 (=vy+$100),
    /// SYZ pf407 vy-16 -> 240, falling vy856 -> -856.
    /// player_yvel (pre-move) only gates the SYZ pf407
    /// rising/falling branch selection in sonic.rs order.
    pub player_yvel_now: i32,
    pub player_dead: bool,
    pub frame: u64,
    pub camera_x: i32,
    pub camera_y: i32,
    // --- additions ---
    pub player_xvel: i32,
    pub player_rings: u16,
    pub player_invincible: bool,
    /// Shield powerup active; the $38 shield object
    /// deletes itself when this clears (hurt).
    pub player_shield: bool,
    /// Prison capsule switch only works after the boss is
    /// defeated (true when there is no boss).
    pub boss_defeated: bool,
    /// Oscillator offsets (value>>8), $FFFE60 table.
    pub osc: [i32; 8],
    pub player_gsp: i32,
    pub player_airborne: bool,
    /// $72 tube transport in progress ($FFF7C8 lock).
    pub player_teleporting: bool,
    /// ROM internal zone ($FFFE10: 0 GHZ, 1 LZ, 2 MZ,
    /// 3 SLZ, 4 SYZ, 5 SBZ, 6 FZ); 0xFF = unknown.
    /// Selects $52/$57 zone art variants.
    pub zone: u8,
    /// Button bitmask ($FFF7E0); the manager ORs in
    /// its own pressed-button state.
    pub buttons: u16,
    /// Sonic trail, newest last (manager-filled).
    pub trail: [(i32, i32); 64],
    pub trail_len: usize,
}

impl ObjCtx {
    pub fn new() -> ObjCtx {
        ObjCtx {
            player_x: 0,
            player_y: 0,
            player_rolling: false,
            player_jumping: false,
            player_yvel: 0,
            player_yvel_now: 0,
            player_dead: false,
            frame: 0,
            camera_x: 0,
            camera_y: 0,
            player_xvel: 0,
            player_rings: 0,
            player_invincible: false,
            player_shield: false,
            boss_defeated: true,
            osc: [0; 8],
            player_gsp: 0,
            player_airborne: false,
            player_teleporting: false,
            zone: 0xFF,
            buttons: 0,
            trail: [(0, 0); 64],
            trail_len: 0,
        }
    }

    fn copy_ctx(&self) -> ObjCtx {
        ObjCtx {
            player_x: self.player_x,
            player_y: self.player_y,
            player_rolling: self.player_rolling,
            player_jumping: self.player_jumping,
            player_yvel: self.player_yvel,
            player_yvel_now: self.player_yvel_now,
            player_dead: self.player_dead,
            frame: self.frame,
            camera_x: self.camera_x,
            camera_y: self.camera_y,
            player_xvel: self.player_xvel,
            player_rings: self.player_rings,
            player_invincible: self.player_invincible,
            player_shield: self.player_shield,
            boss_defeated: self.boss_defeated,
            osc: self.osc,
            player_gsp: self.player_gsp,
            player_airborne: self.player_airborne,
            player_teleporting: self.player_teleporting,
            zone: self.zone,
            buttons: self.buttons,
            trail: self.trail,
            trail_len: self.trail_len,
        }
    }
}

struct SpawnReq {
    id: u8,
    x: i32,
    y: i32,
    subtype: u8,
    xvel: i32,
    yvel: i32,
    extra0: i16,
    extra1: i16,
    extra2: i16,
    extra3: i16,
    extra4: i16,
    extra5: i16,
    extra6: i16,
    extra7: i16,
    routine: u8,
    anim: u8,
}

fn spawn_req(id: u8, x: i32, y: i32, subtype: u8, xvel: i32, yvel: i32) -> SpawnReq {
    SpawnReq {
        id,
        x,
        y,
        subtype,
        xvel,
        yvel,
        extra0: 0,
        extra1: 0,
        extra2: 0,
        extra3: 0,
        extra4: 0,
        extra5: 0,
        extra6: 0,
        extra7: 0,
        routine: 0,
        anim: 0,
    }
}

fn player_half_height(ctx: &ObjCtx) -> i32 {
    if ctx.player_rolling || ctx.player_jumping {
        14
    } else {
        19
    }
}

fn overlaps(obj: &Object, ctx: &ObjCtx) -> bool {
    // ReactToItem: Sonic react half-width 8, half-height
    // obHeight-2 (12 rolling, 17 standing; capture spring
    // triggers dy25 standing SYZ pf797, dy20 jumping GHZ
    // pf1289, both = spring height 8 + obHeight-2); object
    // half-extents from React_Sizes. Capture SYZ pf407:
    // Sonic (473,896) destroys Buzz (504,880), dx31 dy16.
    let dx = (obj.x_px() - ctx.player_x).abs();
    let dy = (obj.y_px() - ctx.player_y).abs();
    dx <= obj.width as i32 + 8
        && dy <= obj.height as i32 + player_half_height(ctx) - 2
}

/// Top surface y for a solid object at player_x. MZ
/// platform $2F frame 0 (subtype 1, 128px wide) top
/// slopes down toward the edges: capture MZ pf582-593
/// feet 616 at dx-48 rising to 602 at dx-14 with
/// platform y649-650, i.e. top = y-49+max(0,(|dx|-16)/2).
pub fn solid_top_y(obj: &Object, player_x: i32) -> i32 {
    let top = obj.y_px() - obj.height as i32;
    if obj.id == ID_STAIRCASE {
        let step = ((player_x - (obj.x_px() - 64)) / 32).clamp(0, 3);
        let idx = if obj.render_flip_x { 3 - step } else { step };
        return top + obj.extra[4 + idx as usize] as i32;
    }
    if obj.id == ID_MZ_PLATFORM
        && obj.subtype & 0x07 == 1
        && obj.subtype & 0x08 == 0
    {
        let dx = (obj.x_px() - player_x).abs();
        if dx > 16 {
            return top + (dx - 16) / 2;
        }
    }
    top
}

/// Standing half-span (ROM SolidObject d1) for a solid
/// object. For most ids the stored width already is d1
/// (e.g. $66 wheel width 48 = d1 $30, $46/$6F width 27).
/// The $6B large door's d1 is width+11: capture
/// v11-sbz3-off1125 Sonic is still standing on the
/// 2688,192 door (width 128, top 128) at x2818.9
/// (dx131) and jumps from x2822.5 with vy-1664, while
/// the width-only span dropped him at x2819.8 onto the
/// slope below (angle $F0, stale vy-355, jump vy-2019)
/// and produced the capture-disproven ceiling route.
/// $30/$31/$32 likewise pass width+11 in ROM ($30
/// d1=43, $32 d1=$1B=27, $31 at $B7A8): with the
/// width-only span Sonic side-collides with the SBZ3
/// button 2864,120 at x2837 (dx27) and never presses
/// it, so the door never slides; d1=27 stands him on
/// the button top and presses it. Enabling this span
/// invalidates SYZ3/LZ1/LZ2/LZ3/SBZ2 records, which
/// are replanned in phase v11.
pub fn standing_span(obj: &Object) -> i32 {
    // Inclusive max |dx|: ROM d1 is exclusive
    // (|dx| < width+11), i.e. |dx| <= width+10.
    match obj.id {
        ID_MZ_PLATFORM2 | ID_MZ_BLOCK | ID_BUTTON | ID_SLIDING_BLOCK
        | ID_PUSH_BLOCK => {
            obj.width as i32 + 10
        }
        _ => obj.width as i32,
    }
}

/// Player feet are on/near the object's top surface and falling/standing.
fn standing_on(obj: &Object, ctx: &ObjCtx) -> bool {
    let top = solid_top_y(obj, ctx.player_x);
    let feet = ctx.player_y + player_half_height(ctx);
    (obj.x_px() - ctx.player_x).abs() <= standing_span(obj)
        && feet >= top - 4
        && feet <= top + 10
        && ctx.player_yvel_now >= 0
}

fn emit_stand(obj: &Object, ctx: &ObjCtx, events: &mut Vec<ObjEvent>) {
    // top_y is 8.8 fixed point: moving platforms carry
    // a fractional y and the standing player inherits
    // it (capture MZ pf582 feet 616.21 on the rising
    // $2F platform; integer snap gave dy-1.21 after).
    let slope = solid_top_y(obj, ctx.player_x) - (obj.y_px() - obj.height as i32);
    events.push(ObjEvent::PlatformStand {
        dx: obj.dx,
        dy: obj.dy,
        top_y: obj.y - (obj.height as i32) * 256 + slope * 256,
    });
}

/// Side collision for solid objects (SolidObject sides):
/// player beside the object, feet below the top surface,
/// moving into it. Emits SideHit; returns true if hit.
fn side_hit(obj: &Object, ctx: &ObjCtx, events: &mut Vec<ObjEvent>) -> bool {
    side_hit_w(obj, ctx, events, (obj.width as i32).min(32))
}

fn side_hit_w(obj: &Object, ctx: &ObjCtx, events: &mut Vec<ObjEvent>, width: i32) -> bool {
    side_hit_w_incl(obj, ctx, events, width, false)
}

/// Inclusive variant for $33 pushing only: ctx.player_x
/// is pixel-truncated, so a pusher displaced to exactly
/// width+11 with a positive fraction is truly inside
/// the ROM SolidObject overlap (|dx| < d1 in 8.8).
/// Strict < made grounded pushing advance 1 px per
/// ~9 frames (accel creep after each SideHit gsp
/// reset) instead of 1 px/frame, stalling MZ2's pit
/// block (736,1360) at x739 while a lava ball killed
/// the pusher; ROM pushing displaces Sonic and the
/// block 1 px/frame with inertia $40. Inclusive for
/// all solids invalidated prior act records, so the
/// general side hit stays strict.
fn side_hit_w_incl(
    obj: &Object,
    ctx: &ObjCtx,
    events: &mut Vec<ObjEvent>,
    width: i32,
    inclusive: bool,
) -> bool {
    if ctx.player_dead {
        return false;
    }
    let dx = ctx.player_x - obj.x_px();
    let top = solid_top_y(obj, ctx.player_x);
    let feet = ctx.player_y + player_half_height(ctx);
    if dx != 0
        && (dx.abs() < width + 11 || (inclusive && dx.abs() == width + 11))
        && feet > top + 4
        && ctx.player_y < obj.y_px() + obj.height as i32
        && ((dx < 0 && ctx.player_xvel > 0) || (dx > 0 && ctx.player_xvel < 0))
    {
        let push_x = if dx < 0 {
            obj.x_px() - width - 11
        } else {
            obj.x_px() + width + 11
        };
        events.push(ObjEvent::SideHit { push_x });
        return true;
    }
    false
}

/// Side push-out for a player overlapping the object's
/// side but not moving into it (see SidePush). Same
/// geometry window as side_hit_w_incl, no velocity
/// direction requirement.
fn side_push(obj: &Object, ctx: &ObjCtx, events: &mut Vec<ObjEvent>) -> bool {
    if ctx.player_dead {
        return false;
    }
    let dx = ctx.player_x - obj.x_px();
    let top = solid_top_y(obj, ctx.player_x);
    let feet = ctx.player_y + player_half_height(ctx);
    let width = (obj.width as i32).min(32);
    if dx != 0
        && dx.abs() < width + 11
        && feet > top + 4
        && ctx.player_y < obj.y_px() + obj.height as i32
    {
        let push_x = if dx < 0 {
            obj.x_px() - width - 11
        } else {
            obj.x_px() + width + 11
        };
        events.push(ObjEvent::SidePush { push_x });
        return true;
    }
    false
}

/// Triangle wave in -256..=256 with period 256 frames, for hover/swing.
fn tri(frame: u64, phase: i32) -> i32 {
    let t = ((frame as i32 + phase) & 255) as i32;
    if t < 64 {
        t * 4
    } else if t < 192 {
        256 - (t - 64) * 4
    } else {
        -256 + (t - 192) * 4
    }
}

fn is_enemy(id: u8) -> bool {
    match id {
        ID_MOTOBUG | ID_CRABMEAT | ID_BUZZ_BOMBER | ID_CHOPPER | ID_NEWTRON
        | ID_CATERKILLER | ID_JAWS | ID_BURROBOT | ID_ORBINAUT | ID_YADRIN
        | ID_ROLLER | ID_BALL_HOG | ID_BOMB | ID_BATBRAIN | ID_SLICER_EXT
        | ID_ASTERON_EXT | ID_BASARAN_EXT => true,
        _ => false,
    }
}

fn is_boss(id: u8) -> bool {
    match id {
        ID_BOSS_GHZ | ID_BOSS_LZ | ID_BOSS_SLZ | ID_BOSS_SYZ => true,
        _ => false,
    }
}

/// sin(angle)*256, angle in 256ths of a circle (y down).
/// Quarter-wave table from the mathematical sine function.
fn sin256(angle: i32) -> i32 {
    const Q: [i32; 65] = [
        0, 6, 12, 18, 25, 31, 37, 43, 49, 56, 62, 68, 74, 80, 86, 92, 97, 103,
        109, 115, 120, 126, 131, 136, 142, 147, 152, 157, 162, 167, 171, 176,
        181, 185, 189, 193, 197, 201, 205, 209, 212, 216, 219, 222, 225, 228,
        231, 234, 236, 238, 241, 243, 244, 246, 248, 249, 251, 252, 253, 254,
        254, 255, 255, 255, 256,
    ];
    let a = angle.rem_euclid(256) as usize;
    match a {
        0..=64 => Q[a],
        65..=128 => Q[128 - a],
        129..=192 => -Q[a - 128],
        _ => -Q[256 - a],
    }
}

fn cos256(angle: i32) -> i32 {
    sin256(angle + 64)
}

/// Solid-object interaction shared by the block objects:
/// stand on top (with carry), else side-hit at full width.
fn solid_interact(obj: &mut Object, ctx: &ObjCtx, events: &mut Vec<ObjEvent>) {
    if ctx.player_dead {
        return;
    }
    if standing_on(obj, ctx) {
        obj.standing = true;
        emit_stand(obj, ctx, events);
    } else if obj.id == ID_MZ_BLOCK46 || obj.id == ID_MZ_BRICK {
        // $46/$51 stored width 27 is already the ROM
        // SolidObject d1 ($1B, solid subroutine $F9D6),
        // not a half-width to add Sonic's 11 to.
        // Matched pin: MAME MZ2 player pins at x1365
        // against $46@1392,848 (dx27); guest pinned at
        // x1354 (dx38) before this fix.
        side_hit_w(obj, ctx, events, obj.width as i32 - 11);
    } else {
        side_hit_w(obj, ctx, events, obj.width as i32);
    }
}

/// Update all objects one frame; events appended to `events`
/// (caller clears). Player interaction (touch responses) included.
pub fn update_objects(mgr: &mut ObjectManager, ctx_in: &ObjCtx, events: &mut Vec<ObjEvent>) {
    // Record the Sonic trail ($FFCB00) and decay the
    // pressed-button state ($FFF7E0) the manager owns.
    if mgr.trail_len < 64 {
        mgr.trail[mgr.trail_len] = (ctx_in.player_x, ctx_in.player_y);
        mgr.trail_len += 1;
    } else {
        let mut i = 0;
        while i < 63 {
            mgr.trail[i] = mgr.trail[i + 1];
            i += 1;
        }
        mgr.trail[63] = (ctx_in.player_x, ctx_in.player_y);
    }
    let mut b = 0;
    while b < 16 {
        if mgr.button_timers[b] > 0 {
            mgr.button_timers[b] -= 1;
            if mgr.button_timers[b] == 0 {
                mgr.buttons &= !(1u16 << b);
            }
        }
        b += 1;
    }
    let mut ctx_owned = ctx_in.copy_ctx();
    ctx_owned.buttons |= mgr.buttons;
    ctx_owned.trail = mgr.trail;
    ctx_owned.trail_len = mgr.trail_len;
    let ctx = &ctx_owned;
    let mut spawns: Vec<SpawnReq> = Vec::new();
    let mut idx = 0;
    while idx < MAX_OBJECTS {
        let mut delete = false;
        match mgr.slots[idx] {
            Some(ref mut obj) => {
                if obj.alive {
                    obj.dx = 0;
                    obj.dy = 0;
                    obj.standing = false;
                    // Despawn rule (see header).
                    let far = obj.x_px() < ctx.camera_x - 192
                        || obj.x_px() > ctx.camera_x + 640
                        || (obj.y_px() - ctx.camera_y).abs() > 384;
                    if far && obj.respawn_idx < 0 {
                        delete = true;
                    } else {
                        let ev0 = events.len();
                        update_one(obj, ctx, events, &mut spawns);
                        // Button presses feed the shared
                        // $FFF7E0 state other objects read
                        // ($66 wheel, $6B door, $52 low7).
                        let mut ei = ev0;
                        while ei < events.len() {
                            if let ObjEvent::ButtonPressed(v) = events[ei] {
                                let bit = (v & 0x0F) as usize;
                                mgr.buttons |= 1u16 << bit;
                                mgr.button_timers[bit] = 180;
                            }
                            ei += 1;
                        }
                        if !obj.alive {
                            delete = true;
                        }
                    }
                } else {
                    delete = true;
                }
            }
            None => {}
        }
        if delete {
            mgr.slots[idx] = None;
        }
        idx += 1;
    }
    let mut s = 0;
    while s < spawns.len() {
        let req = &spawns[s];
        if let Some(slot) = mgr.spawn(req.id, req.x, req.y, req.subtype) {
            if let Some(obj) = mgr.get_mut(slot) {
                obj.xvel = req.xvel;
                obj.yvel = req.yvel;
                if req.extra0 != 0 {
                    obj.extra[0] = req.extra0;
                }
                if req.extra1 != 0 {
                    obj.extra[1] = req.extra1;
                }
                if req.extra2 != 0 {
                    obj.extra[2] = req.extra2;
                }
                if req.extra3 != 0 {
                    obj.extra[3] = req.extra3;
                }
                if req.extra4 != 0 {
                    obj.extra[4] = req.extra4;
                }
                if req.extra5 != 0 {
                    obj.extra[5] = req.extra5;
                }
                if req.extra6 != 0 {
                    obj.extra[6] = req.extra6;
                }
                if req.extra7 != 0 {
                    obj.extra[7] = req.extra7;
                }
                if req.routine != 0 {
                    obj.routine = req.routine;
                }
                if req.anim != 0 {
                    obj.anim = req.anim;
                }
            }
        }
        s += 1;
    }
}

fn move_obj(obj: &mut Object) {
    obj.x += obj.xvel;
    obj.y += obj.yvel;
    obj.dx = obj.xvel;
    obj.dy = obj.yvel;
}

/// Patrol horizontally between origin +/- extra[4] px; flip at bounds.
/// Approximation of edge/wall turning (no tile access in this module):
/// the caller sizes extra[4] from placement data.
fn ground_snap(obj: &mut Object) {
    if obj.extra[7] != 0 {
        obj.y += (obj.extra[7] as i32) << 8;
        obj.extra[7] = 0;
    }
}

fn patrol(obj: &mut Object) {
    ground_snap(obj);
    // Caller-set edge/wall-ahead flag (extra[5]): turn
    // around instead of walking off the platform. The
    // range bound below remains as a fallback when no
    // level probe is available (synthetic tests).
    if obj.extra[5] != 0 && obj.xvel != 0 {
        obj.xvel = -obj.xvel;
        obj.render_flip_x = obj.xvel > 0;
        obj.extra[5] = 0;
    }
    move_obj(obj);
    let origin = obj.extra[2] as i32;
    let range = if obj.extra[4] > 0 { obj.extra[4] as i32 } else { 64 };
    if obj.x_px() < origin - range {
        obj.xvel = obj.xvel.abs();
        obj.render_flip_x = false;
    } else if obj.x_px() > origin + range {
        obj.xvel = -obj.xvel.abs();
        obj.render_flip_x = true;
    }
}

fn destroy_enemy(obj: &mut Object, ctx: &ObjCtx, events: &mut Vec<ObjEvent>, spawns: &mut Vec<SpawnReq>) {
    events.push(ObjEvent::EnemyDestroyed {
        points: POINTS_BADNIK,
        x: obj.x_px(),
        y: obj.y_px(),
    });
    // React_BadnikHit on post-gravity vy (player_yvel_now):
    // rising vy += $100 (capture GHZ pf750 vy-1272 ->
    // -1016, SYZ pf407 vy-16 -> 240, MZ pf458 -> 240);
    // falling above the badnik vy = -vy (GHZ pf831
    // vy856 -> -856); falling below vy -= $100.
    let vy = if ctx.player_yvel_now < 0 {
        ctx.player_yvel_now + 0x100
    } else if ctx.player_y < obj.y_px() {
        -ctx.player_yvel_now
    } else {
        ctx.player_yvel_now - 0x100
    };
    events.push(ObjEvent::PlayerBounce { vy });
    spawns.push(spawn_req(ID_EXPLOSION, obj.x_px(), obj.y_px(), 0, 0, 0));
    // Badnik animal also spawns points; capsule animals do
    // not (capsule flag $F7A7 in the original, closeout s.4).
    // Animal type/velocity/map/gfx are rebound from the ROM
    // tables by the caller, overriding the placeholder vel.
    spawns.push(spawn_req(ID_POINTS, obj.x_px(), obj.y_px() - 8, 0, 0, -0x100));
    spawns.push(spawn_req(ID_ANIMALS, obj.x_px(), obj.y_px(), 0, 0x100, -0x400));
    obj.alive = false;
}

fn enemy_touch(obj: &mut Object, ctx: &ObjCtx, events: &mut Vec<ObjEvent>, spawns: &mut Vec<SpawnReq>) {
    if ctx.player_dead || !overlaps(obj, ctx) {
        return;
    }
    // Caterkiller body segments hurt/scatter; only the
    // head (subtype 0) is destroyed cleanly.
    if obj.id == ID_CATERKILLER && obj.subtype != 0 && !ctx.player_invincible {
        // Head destroyed this frame: segments scatter
        // harmlessly (capture MZ demo pf548).
        let mut head_dead = false;
        for e in events.iter() {
            if let ObjEvent::EnemyDestroyed { x, y, .. } = e {
                if (x - obj.x_px()).abs() < 48 && (y - obj.y_px()).abs() < 24 {
                    head_dead = true;
                }
            }
        }
        if head_dead {
            obj.alive = false;
            return;
        }
        events.push(ObjEvent::Hurt { source_x: obj.x_px(), spikes: false });
        obj.alive = false;
        return;
    }
    if ctx.player_rolling || ctx.player_jumping || ctx.player_invincible {
        destroy_enemy(obj, ctx, events, spawns);
    } else {
        events.push(ObjEvent::Hurt { source_x: obj.x_px(), spikes: false });
    }
}

fn update_one(obj: &mut Object, ctx: &ObjCtx, events: &mut Vec<ObjEvent>, spawns: &mut Vec<SpawnReq>) {
    match obj.id {
        ID_RING => {
            // extra[0]: sparkle timer after collection (routine 4).
            if obj.routine == 4 {
                obj.frame = 4 + ((obj.extra[0] / 4) % 4) as u8;
                obj.extra[0] += 1;
                if obj.extra[0] > 24 {
                    obj.alive = false;
                }
                return;
            }
            obj.frame = ((ctx.frame / 8) % 4) as u8;
            if !ctx.player_dead && overlaps(obj, ctx) {
                events.push(ObjEvent::RingCollected);
                obj.routine = 4;
                obj.extra[0] = 0;
            }
        }
        ID_RING_LOSS => {
            // extra[0]=age, extra[2]=floor Y px for bounce (0 = none set
            // by spawner via SpawnReq; caller may set after spawn).
            obj.extra[0] += 1;
            obj.timer -= 1;
            if obj.timer <= 0 {
                obj.alive = false;
                return;
            }
            // UNVERIFIED: scattered-ring gravity 0x18, bounce 3/4.
            obj.yvel += 0x18;
            move_obj(obj);
            let floor = obj.extra[2] as i32;
            if floor != 0 && obj.y_px() > floor && obj.yvel > 0 {
                obj.y = floor << 8;
                obj.yvel = -obj.yvel * 3 / 4;
            }
            // Blink in the last second; uncollectible for the first
            // half second so the player cannot instantly re-grab.
            obj.frame = if obj.timer < 60 && (ctx.frame / 4) % 2 == 0 {
                8
            } else {
                ((ctx.frame / 8) % 4) as u8
            };
            if obj.extra[0] > 30 && !ctx.player_dead && overlaps(obj, ctx) {
                events.push(ObjEvent::RingCollected);
                obj.alive = false;
            }
        }
        ID_MONITOR => {
            // Subtypes (documented): 0 static, 1 Eggman, 2 1-up,
            // 3 speed shoes, 4 shield, 5 invincibility, 6 10 rings,
            // 7 'S' (no-op), 8 goggles (unused), 9 broken.
            if obj.routine == 4 {
                obj.timer -= 1;
                if obj.timer <= 0 {
                    obj.alive = false;
                }
                return;
            }
            obj.frame = obj.subtype & 0x0F;
            if ctx.player_dead {
                return;
            }
            if (ctx.player_rolling || ctx.player_jumping) && overlaps(obj, ctx) {
                let kind = obj.subtype & 0x0F;
                events.push(ObjEvent::MonitorBroken(kind));
                match kind {
                    2 => events.push(ObjEvent::ExtraLife),
                    3 => events.push(ObjEvent::SpeedShoesGained),
                    4 => events.push(ObjEvent::ShieldGained),
                    5 => events.push(ObjEvent::InvincibilityGained),
                    6 => events.push(ObjEvent::RingsBonus(10)),
                    // 1 Eggman: dud in Sonic 1 (no powerup, no hurt).
                    // UNVERIFIED: some revisions/games hurt; kept as dud.
                    _ => {}
                }
                // Bounce off the monitor when falling onto it.
                if ctx.player_yvel > 0 {
                    events.push(ObjEvent::PlayerBounce { vy: -0x400 });
                }
                obj.routine = 4;
                obj.frame = 11; // broken-monitor mapping frame
                obj.timer = 30;
            } else if standing_on(obj, ctx) {
                obj.standing = true;
                emit_stand(obj, ctx, events);
            }
        }
        ID_SPRING => {
            // Real subtype (capture): bit 0x02 = red (else
            // yellow), bit 0x10 = horizontal (else vertical);
            // placement flips give direction (flip_x: left,
            // flip_y: down). SYZ demo spring subtype 0x10 at
            // (536,962) launches Sonic horizontally.
            if obj.extra[0] > 0 {
                obj.extra[0] -= 1;
            }
            obj.frame = if obj.extra[0] > 8 { 1 } else { 0 };
            // Vertical spring also triggers when Sonic's
            // feet reach the spring top, outside the
            // react box: capture GHZ pf1288 Sonic
            // (3618,610) jumping h14, spring (3628,632),
            // dy22 > react 20, feet 624 = top 624, and
            // it launches that step (vy-2560, y612.59).
            // SYZ pf797 feet 578 vs top 576 likewise.
            let feet_trigger = obj.subtype & 0x10 == 0
                && ctx.player_yvel_now >= 0
                && (obj.x_px() - ctx.player_x).abs() <= obj.width as i32 + 8
                && ctx.player_y + player_half_height(ctx)
                    >= obj.y_px() - obj.height as i32
                && ctx.player_y + player_half_height(ctx)
                    <= obj.y_px() - obj.height as i32 + 10;
            if ctx.player_dead || obj.extra[0] > 0
                || (!overlaps(obj, ctx) && !feet_trigger)
                || (obj.subtype & 0x10 == 0 && ctx.player_yvel_now < 0)
            {
                // Solid sides (capture GHZ pf1232: Sonic
                // rises beside vertical spring, vx/gsp -> 0
                // at dx27; no bounce while rising into it).
                if obj.subtype & 0x10 == 0 {
                    side_hit_w(obj, ctx, events, 16);
                }
                return;
            }
            // Capture: SYZ pf530 horizontal spring 0x10
            // red 4096, SYZ pf797 vertical 0x00 red 4096,
            // GHZ pf1289 vertical 0x02 yellow 2560.
            // Bit 0x02 = yellow, clear = red.
            let strength = if obj.subtype & 0x02 != 0 {
                SPRING_YELLOW
            } else {
                SPRING_RED
            };
            let (vx, vy) = if obj.subtype & 0x10 != 0 {
                (if obj.render_flip_x { -strength } else { strength }, 0)
            } else {
                (0, if obj.render_flip_y { strength } else { -strength })
            };
            // Push-out (word-move, fraction kept):
            // horizontal to spring_x+-11 (capture SYZ
            // pf530 x547.68, spring536), vertical to
            // spring_y-+20 (GHZ pf1289 y612.59 spring632,
            // SYZ pf797 y564.59 spring584).
            let (push_x, push_y) = if obj.subtype & 0x10 != 0 {
                (obj.x_px() + if vx > 0 { 11 } else { -11 }, i32::MIN)
            } else {
                (i32::MIN, obj.y_px() + if vy > 0 { 20 } else { -20 })
            };
            events.push(ObjEvent::SpringBounce { vx, vy, push_x, push_y, bumper: false });
            obj.extra[0] = 16; // cooldown / extended frame
        }
        ID_SPIKES => {
            // Real subtype: high nibble selects the mapping frame
            // (0 = 3-wide, 1 = 3-tall, 2 = single, 3 = 3-wide
            // spaced, 4 = 6-wide, 5 = single side; verified
            // against the spike mappings at $CFE8). Placement
            // flip bits give ceiling/side orientation. Low bits
            // are direction variants for the hurt test below.
            // REV00 spikes ignore post-hurt invincibility; the
            // engine applies that via the spikes flag on Hurt.
            obj.frame = (obj.subtype >> 4).min(5);
            if obj.extra[0] > 0 {
                obj.extra[0] -= 1;
                return;
            }
            if ctx.player_dead || !overlaps(obj, ctx) {
                return;
            }
            let pointed_side = match obj.subtype & 0x0F {
                1 => ctx.player_y > obj.y_px(),
                2 => ctx.player_x > obj.x_px(),
                3 => ctx.player_x < obj.x_px(),
                _ => ctx.player_y < obj.y_px(),
            };
            if pointed_side {
                events.push(ObjEvent::Hurt {
                    source_x: obj.x_px(),
                    spikes: true,
                });
                obj.extra[0] = 8;
            }
        }
        ID_LAMPPOST => {
            // routine 2 idle, 4 spinning/activated (once only).
            if obj.routine == 4 {
                if obj.timer > 0 {
                    obj.timer -= 1;
                    obj.frame = ((ctx.frame / 4) % 4) as u8;
                } else {
                    obj.frame = 3;
                }
                return;
            }
            obj.frame = 0;
            if !ctx.player_dead && (ctx.player_x - obj.x_px()).abs() < 16 {
                obj.routine = 4;
                obj.timer = 60;
                events.push(ObjEvent::Checkpoint {
                    x: obj.x_px(),
                    y: obj.y_px(),
                });
            }
        }
        ID_SIGNPOST => {
            if obj.routine == 4 {
                if obj.timer > 0 {
                    obj.timer -= 1;
                    obj.frame = ((ctx.frame / 4) % 5) as u8;
                } else {
                    obj.frame = 0;
                }
                return;
            }
            if !ctx.player_dead && ctx.player_x >= obj.x_px() {
                obj.routine = 4;
                obj.timer = 90;
                events.push(ObjEvent::SignpostPassed);
            }
        }
        ID_GIANT_RING => {
            obj.frame = ((ctx.frame / 6) % 4) as u8;
            if obj.routine == 2 && !ctx.player_dead && overlaps(obj, ctx) {
                // Caller enforces the >=50 rings condition for entry.
                obj.routine = 4;
                events.push(ObjEvent::GiantRingEntered);
            }
        }
        ID_PRISON_CAPSULE => {
            // routine 2 closed, 4 opening (animals scatter), 6 open.
            if obj.routine == 4 {
                obj.timer -= 1;
                if obj.timer % 20 == 0 && obj.timer > 0 {
                    let dir = if (obj.timer / 20) % 2 == 0 { 0x100 } else { -0x100 };
                    spawns.push(spawn_req(
                        ID_ANIMALS,
                        obj.x_px(),
                        obj.y_px() - 16,
                        0,
                        dir,
                        -0x400,
                    ));
                }
                if obj.timer <= 0 {
                    obj.routine = 6;
                }
                return;
            }
            if obj.routine == 6 {
                obj.frame = 2;
                return;
            }
            // Switch on top: jump/stand on the capsule top centre.
            let on_switch = (ctx.player_x - obj.x_px()).abs() < 16
                && standing_on(obj, ctx);
            if on_switch && !ctx.player_dead && ctx.boss_defeated {
                obj.routine = 4;
                obj.timer = 120;
                obj.frame = 1;
                events.push(ObjEvent::CapsuleOpened);
                events.push(ObjEvent::PlayerBounce { vy: -0x400 });
            }
        }
        ID_BUTTON => {
            if obj.extra[0] > 0 {
                obj.extra[0] -= 1;
            }
            obj.frame = if obj.extra[0] > 0 { 1 } else { 0 };
            // ROM $BD7C SolidObject every frame; the
            // button byte is set while Sonic stands
            // on it ($25 standing flag at $BDBE).
            let stood = !ctx.player_dead && standing_on(obj, ctx);
            solid_interact(obj, ctx, events);
            if stood && obj.extra[0] == 0 {
                obj.extra[0] = 60;
                events.push(ObjEvent::ButtonPressed(obj.subtype));
            }
        }
        ID_BUMPER => {
            if obj.extra[0] > 0 {
                obj.extra[0] -= 1;
            }
            obj.frame = if obj.extra[0] > 0 { 1 } else { 0 };
            // Touch box is not the generic overlap:
            // capture SYZ pf862 passes dx-14, dy+28
            // below a bumper with no bounce, pf869
            // bounces at dx-17, dy-30 above one.
            let bdx = ctx.player_x - obj.x_px();
            let bdy = ctx.player_y - obj.y_px();
            if !ctx.player_dead && obj.extra[0] == 0
                && bdx.abs() <= 17 && bdy >= -32 && bdy <= 12
            {
                // Bounce away from centre, speed 1792
                // (7px/f), centre 2px below object origin
                // (capture SYZ pf869 dx-11 dy-25 ->
                // vx-721 vy-1638; pf880 dx17 dy-11 ->
                // vx1512 vy-952). Gsp retained.
                let dx = bdx;
                let dy = bdy - 2;
                let mut len = 0;
                while (len + 1) * (len + 1) <= (dx * dx + dy * dy) << 16 {
                    len += 1;
                }
                let (vx, vy) = if len > 0 {
                    (dx * 1792 * 256 / len, dy * 1792 * 256 / len)
                } else {
                    (0, -1792)
                };
                events.push(ObjEvent::SpringBounce { vx, vy, push_x: i32::MIN, push_y: i32::MIN, bumper: true });
                obj.extra[0] = 16;
            }
        }
        ID_HIDDEN_BONUS => {
            if !ctx.player_dead && overlaps(obj, ctx) {
                // UNVERIFIED: subtype points 1=100, 2=1000, 3=10000.
                let points = match obj.subtype {
                    2 => 1000,
                    3 => 10000,
                    _ => 100,
                };
                events.push(ObjEvent::EnemyDestroyed {
                    points,
                    x: obj.x_px(),
                    y: obj.y_px(),
                });
                obj.alive = false;
            }
        }
        _ => {
            update_rest(obj, ctx, events, spawns);
        }
    }
}

fn update_rest(obj: &mut Object, ctx: &ObjCtx, events: &mut Vec<ObjEvent>, spawns: &mut Vec<SpawnReq>) {
    if is_boss(obj.id) {
        update_boss(obj, ctx, events, spawns);
        return;
    }
    if is_enemy(obj.id) {
        update_enemy(obj, ctx, events, spawns);
        return;
    }
    match obj.id {
        ID_SHIELD => {
            if obj.subtype >= 1 {
                // Invincibility stars (ROM routine 4
                // $141DC): delete when invincibility
                // ends; otherwise sit on Sonic's trail
                // delayed (anim-1)*6 + 1 + phase entries,
                // phase cycling 0-5 ($30 += 4 mod 24).
                if !ctx.player_invincible {
                    obj.alive = false;
                    return;
                }
                let phase = obj.extra[0] as usize % 6;
                obj.extra[0] = ((phase + 1) % 6) as i16;
                let delay = (obj.subtype as usize - 1) * 6 + 1 + phase;
                if ctx.trail_len > 0 {
                    let idx = if delay < ctx.trail_len {
                        ctx.trail_len - 1 - delay
                    } else {
                        0
                    };
                    obj.x = ctx.trail[idx].0 << 8;
                    obj.y = ctx.trail[idx].1 << 8;
                }
                // Anim scripts $1434C: anim1 speed5
                // frames 4-7; anim2-4 speed0 patterns
                // with frame0 gaps.
                let f = ctx.frame as usize;
                obj.frame = match obj.subtype {
                    1 => 4 + ((f / 6) % 4) as u8,
                    2 => {
                        const P: [u8; 24] = [
                            4, 4, 0, 4, 4, 0, 5, 5, 0, 5, 5, 0,
                            6, 6, 0, 6, 6, 0, 7, 7, 0, 7, 7, 0,
                        ];
                        P[f % 24]
                    }
                    3 => {
                        const P: [u8; 24] = [
                            4, 4, 0, 4, 0, 0, 5, 5, 0, 5, 0, 0,
                            6, 6, 0, 6, 0, 0, 7, 7, 0, 7, 0, 0,
                        ];
                        P[f % 24]
                    }
                    _ => {
                        const P: [u8; 24] = [
                            4, 0, 0, 4, 0, 0, 5, 0, 0, 5, 0, 0,
                            6, 0, 0, 6, 0, 0, 7, 0, 0, 7, 0, 0,
                        ];
                        P[f % 24]
                    }
                };
                return;
            }
            // $38 routine 2 (ROM $141A4): hidden while
            // invincible ($FE2D), deletes when the
            // shield flag clears, else copies Sonic's
            // position, anim 0 frames 1,0,2,0,3,0.
            if ctx.player_invincible {
                obj.frame = 0;
                return;
            }
            if !ctx.player_shield {
                obj.alive = false;
                return;
            }
            obj.x = ctx.player_x << 8;
            obj.y = ctx.player_y << 8;
            obj.frame = match (ctx.frame / 2) % 6 {
                0 => 1,
                2 => 2,
                4 => 3,
                _ => 0,
            };
        }
        ID_INVISIBLE_BLOCK | ID_LZ_BLOCK => {
            // Static solid (ROM $71 calls the solid-object
            // subroutine every frame; $61 likewise).
            solid_interact(obj, ctx, events);
        }
        ID_COLLAPSING_FLOOR => {
            if obj.routine == 4 {
                obj.yvel += 0x38;
                move_obj(obj);
                obj.timer -= 1;
                if obj.timer <= 0 {
                    obj.alive = false;
                }
                return;
            }
            if !ctx.player_dead && standing_on(obj, ctx) {
                obj.standing = true;
                emit_stand(obj, ctx, events);
                obj.timer += 1;
                obj.frame = ((ctx.frame / 2) % 2) as u8;
                if obj.timer > 30 {
                    obj.routine = 4;
                    obj.timer = 120;
                    obj.yvel = 0;
                    obj.frame = 1;
                }
            } else {
                obj.timer = 0;
                obj.frame = 0;
                side_hit_w(obj, ctx, events, obj.width as i32);
            }
        }
        ID_MOVING_BLOCK_52 => {
            // Zone art (ROM $FE1A): LZ (zone 1) map
            // $100A0/gfx $43BC height 7; SBZ (zone 5)
            // gfx $22C0 for subtype $28 else $4460;
            // default map $1004A/gfx $42B8.
            if ctx.zone == 1 {
                obj.map_off = 0x100A0;
                obj.gfx_word = 0x43BC;
                obj.height = 7;
                obj.frame = 0;
            } else if ctx.zone == 5 {
                obj.map_off = 0x1004A;
                obj.gfx_word = if obj.subtype == 0x28 {
                    0x22C0
                } else {
                    0x4460
                };
            } else if ctx.zone != 0xFF {
                obj.map_off = 0x1004A;
                obj.gfx_word = 0x42B8;
            }
            // Movement dispatch by subtype low nibble
            // (ROM $FEE8 table): 0 static, 1 horizontal
            // oscillator 3 (x = origin-96-/+osc3, $FF12),
            // 2/4/9 wait-for-standing then 3/5/10,
            // 3 move right 2px/f while stood on then
            // static, 5 move right then fall,
            // 6 fall, 7 button-2 wait (-> 4),
            // 8 vertical oscillator 7 (y = origin-128
            // -/+osc7, $FFCE), 10 slide 8px/f to
            // 2*width, wait 300f, return (-> 9).
            let origin_x = obj.extra[2] as i32;
            let origin_y = obj.extra[3] as i32;
            let old_x = obj.x;
            let old_y = obj.y;
            let stood = !ctx.player_dead && standing_on(obj, ctx);
            match obj.extra[1] {
                1 => {
                    let osc = ctx.osc[3];
                    obj.x = (origin_x - 96
                        + if obj.render_flip_x { osc } else { -osc })
                        << 8;
                }
                2 | 4 | 9 => {
                    if stood {
                        obj.extra[1] += 1;
                    }
                }
                3 | 5 => {
                    // ROM $FF40/$FF60: move right 1px/f
                    // regardless of standing once
                    // triggered (wall stop unbound: no
                    // tile access here, travel capped at
                    // 512px from origin as a guard).
                    if obj.x_px() < origin_x + 512 {
                        obj.x += 1 << 8;
                        obj.extra[2] = obj.x_px() as i16;
                    } else if obj.extra[1] == 3 {
                        obj.extra[1] = 0;
                    } else {
                        obj.extra[1] = 6;
                    }
                }
                6 => {
                    obj.yvel += 0x18;
                    obj.y += obj.yvel;
                    if obj.y_px() > origin_y + 256 {
                        obj.alive = false;
                        return;
                    }
                }
                8 => {
                    let osc = ctx.osc[7];
                    obj.y = (origin_y - 128
                        + if obj.render_flip_x { osc } else { -osc })
                        << 8;
                }
                7 => {
                    // ROM $FFA2: button byte 2 pressed
                    // sends it to type 4 (wait-for-stand).
                    if ctx.buttons & (1u16 << 2) != 0 {
                        obj.extra[1] = 4;
                    }
                }
                10 => {
                    // ROM $FFEE: slide 8px/f (flip
                    // reverses) to 2*actwid, wait 300f,
                    // slide back, return to type 9.
                    // extra[6]=phase, extra[7]=timer.
                    let dir = if obj.render_flip_x { -1 } else { 1 };
                    let travel = obj.width as i32 * 2;
                    let off = (obj.x_px() - origin_x) * dir;
                    match obj.extra[6] {
                        0 => {
                            if off < travel {
                                obj.x += dir * 8 << 8;
                                obj.extra[7] = 300;
                            } else {
                                obj.extra[7] -= 1;
                                if obj.extra[7] <= 0 {
                                    obj.extra[6] = 1;
                                }
                            }
                        }
                        _ => {
                            if off > 0 {
                                obj.x -= dir * 8 << 8;
                            } else {
                                obj.extra[6] = 0;
                                obj.extra[1] = 9;
                            }
                        }
                    }
                }
                _ => {}
            }
            obj.dx = obj.x - old_x;
            obj.dy = obj.y - old_y;
            solid_interact(obj, ctx, events);
        }
        ID_MZ_BLOCK46 => {
            let origin_y = obj.extra[3] as i32;
            let old_y = obj.y;
            match obj.extra[1] {
                1 => {
                    let osc = ctx.osc[5];
                    let off = if obj.subtype & 0x08 != 0 {
                        16 - osc
                    } else {
                        osc
                    };
                    obj.y = (origin_y - off) << 8;
                }
                2 => {
                    if (ctx.player_x - obj.x_px()).abs() < 0x90 {
                        obj.extra[1] = 3;
                    }
                }
                3 => {
                    obj.yvel += 0x18;
                    obj.y += obj.yvel;
                    if obj.y_px() > origin_y + 384 {
                        obj.alive = false;
                        return;
                    }
                }
                4 => {
                    obj.y = (origin_y - (ctx.osc[4] >> 3)) << 8;
                }
                _ => {}
            }
            obj.dy = obj.y - old_y;
            solid_interact(obj, ctx, events);
        }
        ID_MZ_BRICK => {
            if !ctx.player_dead
                && ctx.player_rolling
                && standing_on(obj, ctx)
            {
                events.push(ObjEvent::EnemyDestroyed {
                    points: 10,
                    x: obj.x_px(),
                    y: obj.y_px(),
                });
                obj.alive = false;
                return;
            }
            solid_interact(obj, ctx, events);
        }
        ID_TRAPDOOR | ID_DISAPPEAR_PLATFORM => {
            // Toggle solid/open. Trapdoor small variant
            // phase-syncs to the frame counter (ROM
            // $1582E); others count down from spawn.
            let period = obj.extra[4] as i32;
            if period > 0 {
                if obj.id == ID_TRAPDOOR && obj.subtype >= 0x80 {
                    let mask = obj.extra[5] as i32 - 1;
                    let phase = (ctx.frame as i32) & mask.max(0);
                    obj.extra[1] =
                        ((phase / period.max(1)) & 1) as i16;
                } else {
                    obj.extra[0] -= 1;
                    if obj.extra[0] < 0 {
                        obj.extra[0] = period as i16;
                        obj.extra[1] ^= 1;
                    }
                }
            }
            obj.frame = obj.extra[1] as u8;
            if obj.extra[1] == 0 {
                solid_interact(obj, ctx, events);
            }
        }
        ID_GIRDER => {
            const CYCLE: [(i32, i32, i16); 4] = [
                (0x100, 0, 96),
                (0, 0x100, 48),
                (-0x100, -0x40, 96),
                (0, -0x100, 24),
            ];
            let old_x = obj.x;
            let old_y = obj.y;
            if obj.extra[1] > 0 {
                obj.extra[1] -= 1;
                if obj.extra[1] == 0 && obj.extra[4] == 0 {
                    let c = CYCLE[(obj.extra[0] & 3) as usize];
                    obj.xvel = c.0;
                    obj.yvel = c.1;
                    obj.extra[4] = c.2;
                    obj.extra[0] = (obj.extra[0] + 1) & 3;
                }
            } else if obj.extra[4] > 0 {
                obj.x += obj.xvel;
                obj.y += obj.yvel;
                obj.extra[4] -= 1;
                if obj.extra[4] == 0 {
                    obj.extra[1] = 7;
                }
            }
            obj.dx = obj.x - old_x;
            obj.dy = obj.y - old_y;
            solid_interact(obj, ctx, events);
        }
        ID_ELEVATOR => {
            // ROM $10AD2: subtype >= $80 spawner (period
            // (subtype&$7F)*6, spawns subtype $0E at its
            // position). Otherwise movement by extra[5]:
            // 1/3/5/7 wait for standing then ++, 2 up,
            // 4 down, 6 up-right diag, 8 down-left diag,
            // 9 up then delete. Advance ($10CB2): velocity
            // extra[0] += $10/frame to $800, decelerates
            // once accumulator xvel>>16 exceeds travel
            // extra[4]; total travel 2*extra[4] px.
            if obj.subtype >= 0x80 {
                obj.extra[0] -= 1;
                if obj.extra[0] <= 0 {
                    obj.extra[0] = obj.extra[4];
                    spawns.push(spawn_req(
                        ID_ELEVATOR,
                        obj.extra[2] as i32,
                        obj.extra[3] as i32,
                        0x0E,
                        0,
                        0,
                    ));
                }
                return;
            }
            let origin_x = obj.extra[2] as i32;
            let origin_y = obj.extra[3] as i32;
            let old_x = obj.x;
            let old_y = obj.y;
            let stood = !ctx.player_dead && standing_on(obj, ctx);
            match obj.extra[5] {
                1 | 3 | 5 | 7 => {
                    if stood {
                        obj.extra[5] += 1;
                    }
                }
                2 | 4 | 6 | 8 | 9 => {
                    let mut vel = obj.extra[0] as i32;
                    if obj.extra[1] != 0 {
                        if vel > 0 {
                            vel -= 0x10;
                        }
                    } else if vel < 0x800 {
                        vel += 0x10;
                    }
                    obj.extra[0] = vel as i16;
                    obj.xvel += vel << 8;
                    let acc = obj.xvel >> 16;
                    if acc > obj.extra[4] as i32 {
                        obj.extra[1] = 1;
                    }
                    if acc == 2 * obj.extra[4] as i32
                        && obj.extra[5] == 9
                    {
                        obj.alive = false;
                        return;
                    }
                    let (nx, ny) = match obj.extra[5] {
                        2 | 9 => (origin_x, origin_y - acc),
                        4 => (origin_x, origin_y + acc),
                        6 => (origin_x + acc, origin_y - acc / 2),
                        _ => (origin_x - acc, origin_y + acc / 2),
                    };
                    obj.x = nx << 8;
                    obj.y = ny << 8;
                }
                _ => {}
            }
            obj.dx = obj.x - old_x;
            obj.dy = obj.y - old_y;
            solid_interact(obj, ctx, events);
        }
        ID_STAIRCASE => {
            // ROM $10E90: subtype 0 waits for standing,
            // 30f, then offsets ramp (subtype 1); subtype
            // 2 waits for player contact, 60f of alternating
            // 0/1 offsets, then ramp (subtype 3). Ramp
            // ($11010): extra[4] += 1 to $80, other offsets
            // [v/2, v/4, v/2] in $38 order.
            let stood = !ctx.player_dead && standing_on(obj, ctx);
            let near = !ctx.player_dead
                && (ctx.player_x - obj.x_px()).abs() <= 80
                && (ctx.player_y - obj.y_px()).abs() <= 64;
            match obj.extra[1] {
                0 => {
                    if obj.extra[0] == 0 {
                        if stood {
                            obj.extra[0] = 30;
                        }
                    } else {
                        obj.extra[0] -= 1;
                        if obj.extra[0] == 0 {
                            obj.extra[1] = 1;
                        }
                    }
                }
                2 => {
                    if obj.extra[0] == 0 {
                        if near {
                            obj.extra[0] = 60;
                        }
                    } else {
                        obj.extra[0] -= 1;
                        if obj.extra[0] == 0 {
                            obj.extra[1] = 3;
                            obj.extra[4] = 0;
                            obj.extra[5] = 0;
                            obj.extra[6] = 0;
                            obj.extra[7] = 0;
                        } else {
                            let d = ((obj.extra[0] >> 2) & 1) as i16;
                            obj.extra[4] = d;
                            obj.extra[5] = d ^ 1;
                            obj.extra[6] = d;
                            obj.extra[7] = d ^ 1;
                        }
                    }
                }
                1 | 3 => {
                    if obj.extra[4] < 0x80 {
                        obj.extra[4] += 1;
                        let v = obj.extra[4];
                        obj.extra[5] = v / 2;
                        obj.extra[6] = v / 4;
                        obj.extra[7] = v / 2;
                    }
                }
                _ => {}
            }
            solid_interact(obj, ctx, events);
        }
        ID_SPOKE_PLATFORM => {
            // Parent (subtype < $80): outer platform at
            // radius count*16, spawns children inward.
            // Child (subtype >= $80): extra[5] radius,
            // extra[2..3] centre. Both: angle extra[0]
            // -= 2/frame (capture ls-lz2 angle delta
            // -120 units per 60 frames), flip_x reverses.
            let is_child = obj.extra[1] == 2;
            if !is_child && obj.extra[1] == 0 {
                obj.extra[1] = 1;
                let count = (obj.subtype & 0x0F) as i32;
                let mut r = count - 1;
                while r >= 0 {
                    let mut req = spawn_req(
                        ID_SPOKE_PLATFORM,
                        obj.extra[2] as i32,
                        obj.extra[3] as i32,
                        r as u8,
                        0,
                        0,
                    );
                    req.extra1 = 2;
                    req.extra0 = obj.extra[0]
                        + if obj.render_flip_x { 2 } else { -2 };
                    req.extra2 = obj.extra[2];
                    req.extra3 = obj.extra[3];
                    req.extra5 = (r * 16) as i16;
                    spawns.push(req);
                    r -= 1;
                }
            }
            // Zone art (ROM $1079A): LZ (zone 1) map
            // $1095E/gfx $0310 frames parent1/child0/
            // centre2; elsewhere map $10956/gfx $03BA
            // single frame, collision $98 (hurt).
            if ctx.zone == 1 {
                obj.map_off = 0x1095E;
                obj.gfx_word = 0x0310;
            } else if ctx.zone != 0xFF {
                obj.map_off = 0x10956;
                obj.gfx_word = 0x03BA;
            }
            let radius = if is_child {
                obj.extra[5] as i32
            } else {
                (obj.subtype & 0x0F) as i32 * 16
            };
            obj.extra[0] = obj.extra[0].wrapping_add(
                if obj.render_flip_x { 2 } else { -2 },
            );
            let angle = obj.extra[0] as i32;
            let old_x = obj.x;
            let old_y = obj.y;
            obj.x = ((obj.extra[2] as i32) << 8)
                + cos256(angle) * radius;
            obj.y = ((obj.extra[3] as i32) << 8)
                + sin256(angle) * radius;
            obj.dx = obj.x - old_x;
            obj.dy = obj.y - old_y;
            obj.frame = if ctx.zone != 1 && ctx.zone != 0xFF {
                0
            } else if is_child {
                if radius == 0 { 2 } else { 0 }
            } else {
                1
            };
            if ctx.zone != 1
                && ctx.zone != 0xFF
                && radius > 0
                && !ctx.player_dead
                && !standing_on(obj, ctx)
                && overlaps(obj, ctx)
            {
                events.push(ObjEvent::Hurt {
                    source_x: obj.x_px(),
                    spikes: false,
                });
            }
            if radius > 0 && !ctx.player_dead && standing_on(obj, ctx) {
                // Platform-object top only; side collision
                // on the narrow spoke platforms blocked
                // SYZ/SBZ replay routes.
                obj.standing = true;
                emit_stand(obj, ctx, events);
            }
        }
        ID_LAVA_GEYSER => {
            // ROM $ED84: timer check every 120f; trigger
            // when Sonic is above the base within 368px.
            match obj.extra[1] {
                0 => {
                    obj.extra[0] -= 1;
                    if obj.extra[0] < 0 {
                        obj.extra[0] = 120;
                        let dy = obj.y_px() - ctx.player_y;
                        if dy > 0 && dy < 368 {
                            obj.extra[1] = 1;
                        }
                    }
                }
                1 => {
                    obj.extra[1] = 2;
                    let mut req = spawn_req(
                        ID_LAVA_GEYSER_COLUMN,
                        obj.x_px(),
                        obj.y_px(),
                        obj.subtype,
                        0,
                        0,
                    );
                    req.extra1 = 0;
                    req.extra3 = obj.y_px() as i16;
                    spawns.push(req);
                }
                _ => {}
            }
            obj.frame = 19;
        }
        ID_LAVA_GEYSER_COLUMN => {
            // ROM $EE70. extra[1]: 0 head, 1 segment,
            // 2 second head; extra[3]=base y;
            // extra[6]=initialised.
            let origin_y = obj.extra[3] as i32;
            if obj.extra[6] == 0 {
                obj.extra[6] = 1;
                if obj.extra[1] == 0 {
                    if obj.subtype != 0 {
                        obj.y -= 592 << 8;
                    }
                    let mut seg = spawn_req(
                        ID_LAVA_GEYSER_COLUMN,
                        obj.x_px(),
                        obj.y_px() + 96,
                        0,
                        0,
                        0,
                    );
                    seg.extra1 = 1;
                    seg.extra3 = origin_y as i16;
                    spawns.push(seg);
                    if obj.subtype != 0 {
                        let mut head2 = spawn_req(
                            ID_LAVA_GEYSER_COLUMN,
                            obj.x_px(),
                            obj.y_px() + 256,
                            1,
                            0,
                            0,
                        );
                        head2.extra1 = 2;
                        head2.extra3 = origin_y as i16;
                        spawns.push(head2);
                    }
                    obj.yvel = if obj.subtype != 0 {
                        0
                    } else {
                        -0x500
                    };
                }
            }
            obj.yvel += 0x18;
            obj.y += obj.yvel;
            obj.dy = obj.yvel;
            let cycle = ((ctx.frame / 3) % 2) as u8;
            obj.frame = match obj.extra[1] {
                1 => 14 + ((ctx.frame / 8) % 3) as u8,
                2 => 17 + cycle,
                _ => 6 + cycle,
            };
            let top_y = if obj.extra[1] == 1 {
                obj.y_px() - 96
            } else {
                obj.y_px()
            };
            if top_y > origin_y {
                obj.alive = false;
                return;
            }
            // Only the segment carries collision $93.
            if obj.extra[1] == 1
                && !ctx.player_dead
                && overlaps(obj, ctx)
            {
                events.push(ObjEvent::Hurt {
                    source_x: obj.x_px(),
                    spikes: false,
                });
            }
        }
        ID_SBZ_WHEEL => {
            const RIM: [(i32, i32); 16] = [
                (-32, 0), (-30, 14), (-24, 24), (-14, 30),
                (0, 32), (14, 30), (24, 24), (30, 14),
                (32, 0), (30, -14), (24, -24), (14, -30),
                (0, -32), (-14, -30), (-24, -24), (-30, -14),
            ];
            if obj.extra[1] == 2 {
                obj.frame = 16; // static child disc
                return;
            }
            if obj.extra[7] == 0 {
                obj.extra[7] = 1;
                let mut req = spawn_req(
                    ID_SBZ_WHEEL,
                    obj.x_px(),
                    obj.y_px(),
                    obj.subtype,
                    0,
                    0,
                );
                req.extra1 = 2;
                spawns.push(req);
            }
            // Button byte reverses rotation once per
            // press (ROM $15200).
            let pressed =
                ctx.buttons & (1u16 << (obj.subtype & 0x0F)) != 0;
            if pressed && obj.extra[5] == 0 {
                obj.extra[4] = -obj.extra[4];
                obj.extra[5] = 1;
            } else if !pressed {
                obj.extra[5] = 0;
            }
            obj.extra[0] -= 1;
            if obj.extra[0] < 0 {
                obj.extra[0] = 7;
                obj.frame =
                    ((obj.frame as i16 + obj.extra[4]) & 0x0F) as u8;
            }
            if obj.extra[1] == 1 {
                // Carrying: release at frame 4 (drop,
                // vy $800) or 7 (vx+vy $800).
                if (obj.frame == 4 || obj.frame == 7)
                    && obj.frame as i16 != obj.extra[6]
                {
                    obj.extra[1] = 0;
                    events.push(ObjEvent::PlayerLaunch {
                        vx: if obj.frame == 7 { 0x800 } else { 0 },
                        vy: 0x800,
                    });
                    return;
                }
                let (ox, oy) = RIM[obj.frame as usize];
                obj.standing = true;
                events.push(ObjEvent::PlatformStand {
                    dx: (obj.x_px() + ox - ctx.player_x) << 8,
                    dy: 0,
                    top_y: (obj.y_px() + oy + 19) << 8,
                });
                return;
            }
            // ROM $1512C-$1515E: SolidObject d1=d2=$30,
            // d3=$31, then btst #5 (pushing bit, set by
            // SolidObject $FB7C on a grounded side push,
            // NOT the standing-on-top bit #3). Grab at
            // frame 14 (Sonic west) / 7 (east). The side
            // push destination is centre-+48 (d1 already
            // spans to Sonic's centre; cf. $31 passing
            // width+11 explicitly at $B7A8). The generic
            // solid_interact pushed to centre-+59 and
            // required standing on top, so a grounded
            // Sonic at the SBZ1 wheel (1424,1136, floor
            // y1120, ceiling slab y1072) could never
            // mount: best_x pinned at 1365.
            let dx = ctx.player_x - obj.x_px();
            let feet = ctx.player_y + player_half_height(ctx);
            let top = obj.y_px() - obj.height as i32;
            let mut pushing = false;
            if !ctx.player_dead && standing_on(obj, ctx) {
                obj.standing = true;
                emit_stand(obj, ctx, events);
            } else if !ctx.player_dead
                && !ctx.player_airborne
                && dx != 0
                && dx.abs() < obj.width as i32 + 11
                && feet > top + 4
                && ctx.player_y < obj.y_px() + obj.height as i32
            {
                pushing = true;
                events.push(ObjEvent::SideHit {
                    push_x: if dx < 0 {
                        obj.x_px() - obj.width as i32
                    } else {
                        obj.x_px() + obj.width as i32
                    },
                });
            }
            let target = if ctx.player_x < obj.x_px() {
                14
            } else {
                7
            };
            if (pushing || obj.standing) && obj.frame == target {
                obj.extra[1] = 1;
                obj.extra[6] = obj.frame as i16;
            }
        }
        ID_SBZ_ORBIT => {
            if obj.extra[7] == 0 {
                obj.extra[7] = 1;
                obj.extra[0] = if obj.render_flip_y {
                    128
                } else if obj.render_flip_x {
                    64
                } else {
                    0
                };
            }
            obj.extra[0] = obj.extra[0].wrapping_add(obj.extra[4]);
            let angle = obj.extra[0] as i32;
            let radius = obj.extra[5] as i32;
            obj.x = ((obj.extra[2] as i32) << 8)
                + cos256(angle) * radius;
            obj.y = ((obj.extra[3] as i32) << 8)
                + sin256(angle) * radius;
            obj.frame = 0;
            let box_half = obj.extra[6] as i32;
            if !ctx.player_dead
                && !ctx.player_airborne
                && (ctx.player_x - obj.extra[2] as i32).abs()
                    <= box_half
                && (ctx.player_y - obj.extra[3] as i32).abs()
                    <= box_half
            {
                let (min, max) = if obj.extra[4] < 0 {
                    (-0xF00, -0x400)
                } else {
                    (0x400, 0xF00)
                };
                events.push(ObjEvent::GroundSpeedClamp { min, max });
            }
        }
        ID_SBZ_CONVEYOR_ZONE => {
            let dy = ctx.player_y - obj.y_px();
            if !ctx.player_dead
                && !ctx.player_airborne
                && (ctx.player_x - obj.x_px()).abs()
                    <= obj.extra[5] as i32
                && dy >= -48
                && dy < 0
            {
                events.push(ObjEvent::Push {
                    vx: (obj.extra[4] as i32) << 8,
                    vy: 0,
                });
            }
        }
        ID_ELECTRIC_ORB => {
            let origin_x = obj.extra[2] as i32;
            let origin_y = obj.extra[3] as i32;
            let kind = obj.subtype & 0x07;
            let mut hurt = kind < 3;
            match kind {
                1 => {
                    let osc = ctx.osc[3].clamp(0, 96);
                    let off = if obj.render_flip_x {
                        96 - osc
                    } else {
                        osc
                    };
                    obj.x = (origin_x - off) << 8;
                }
                2 => {
                    let osc = ctx.osc[1].clamp(0, 128);
                    let off = if obj.render_flip_x {
                        128 - osc
                    } else {
                        osc
                    };
                    obj.y = (origin_y - off) << 8;
                }
                3 | 4 => {
                    if obj.extra[1] == 0 {
                        let in_y = (ctx.player_y - obj.y_px())
                            .abs()
                            <= 128;
                        let trigger = if kind == 3 {
                            ctx.player_x - 192 >= obj.x_px()
                        } else {
                            ctx.player_x + 224 < obj.x_px()
                        };
                        if in_y && trigger && !ctx.player_dead {
                            obj.extra[1] = 1;
                            obj.xvel =
                                if kind == 3 { 0x600 } else { -0x600 };
                        }
                    } else {
                        hurt = true;
                        obj.x += obj.xvel;
                        obj.dx = obj.xvel;
                    }
                }
                _ => {}
            }
            obj.extra[0] -= 1;
            if obj.extra[0] < 0 {
                obj.extra[0] = 2;
                obj.frame ^= 1;
            }
            if kind >= 3 {
                obj.frame = 2 + (obj.frame & 1);
            } else if kind == 0 {
                obj.frame = 0;
            }
            if hurt && !ctx.player_dead && overlaps(obj, ctx) {
                events.push(ObjEvent::Hurt {
                    source_x: obj.x_px(),
                    spikes: false,
                });
            }
        }
        ID_SLIDING_BLOCK => {
            let origin_x = obj.extra[2] as i32;
            let origin_y = obj.extra[3] as i32;
            let old_x = obj.x;
            let old_y = obj.y;
            let travel = obj.extra[4] as i32;
            let pressed = obj.extra[7] >= 0
                && ctx.buttons & (1u16 << (obj.extra[7] as u16))
                    != 0;
            match obj.extra[5] {
                1 => {
                    if pressed {
                        obj.extra[1] = 1;
                    }
                    if obj.extra[1] != 0 {
                        obj.extra[0] += 2;
                        if obj.extra[0] as i32 >= travel {
                            obj.extra[0] = travel as i16;
                            obj.extra[5] = 2;
                            obj.extra[6] = 180;
                            obj.extra[1] = 0;
                        }
                    }
                    let off = obj.extra[0] as i32;
                    obj.x = (origin_x
                        - if obj.render_flip_x {
                            128 - off
                        } else {
                            off
                        })
                        << 8;
                }
                2 => {
                    if obj.extra[1] == 0 {
                        obj.extra[6] -= 1;
                        if obj.extra[6] <= 0 {
                            obj.extra[1] = 1;
                        }
                    } else {
                        obj.extra[0] -= 2;
                        if obj.extra[0] <= 0 {
                            obj.extra[0] = 0;
                            obj.extra[5] = 1;
                            obj.extra[1] = 0;
                        }
                    }
                    let off = obj.extra[0] as i32;
                    obj.x = (origin_x
                        - if obj.render_flip_x {
                            128 - off
                        } else {
                            off
                        })
                        << 8;
                }
                3 => {
                    if obj.extra[1] == 0 {
                        if obj.extra[0] > 0 {
                            obj.extra[0] -= 1;
                        } else {
                            obj.extra[6] -= 1;
                            if obj.extra[6] < 0 {
                                obj.extra[6] = 60;
                                obj.extra[1] = 1;
                            }
                        }
                    } else {
                        obj.extra[0] += 8;
                        if obj.extra[0] as i32 >= travel {
                            obj.extra[0] = travel as i16;
                            obj.extra[1] = 0;
                        }
                    }
                    let off = obj.extra[0] as i32;
                    obj.y = (origin_y
                        + if obj.render_flip_x {
                            56 - off
                        } else {
                            off
                        })
                        << 8;
                }
                4 => {
                    if obj.extra[1] == 0 {
                        if obj.extra[0] > 0 {
                            obj.extra[0] =
                                (obj.extra[0] - 8).max(0);
                        } else {
                            obj.extra[6] -= 1;
                            if obj.extra[6] < 0 {
                                obj.extra[6] = 60;
                                obj.extra[1] = 1;
                            }
                        }
                    } else if (obj.extra[0] as i32) < travel {
                        obj.extra[0] = (obj.extra[0] + 8)
                            .min(travel as i16);
                    } else {
                        obj.extra[6] -= 1;
                        if obj.extra[6] < 0 {
                            obj.extra[6] = 60;
                            obj.extra[1] = 0;
                        }
                    }
                    let off = obj.extra[0] as i32;
                    obj.y = (origin_y
                        + if obj.render_flip_x {
                            56 - off
                        } else {
                            off
                        })
                        << 8;
                }
                5 => {
                    if pressed {
                        obj.extra[1] = 1;
                    }
                    if obj.extra[1] != 0 {
                        obj.x -= 1 << 8;
                        obj.y += 128;
                        obj.extra[2] = obj.x_px() as i16;
                        obj.extra[3] = obj.y_px() as i16;
                        if obj.x_px() <= 2432 {
                            obj.extra[5] = 0;
                            obj.extra[1] = 0;
                        }
                    }
                }
                _ => {}
            }
            obj.dx = obj.x - old_x;
            obj.dy = obj.y - old_y;
            solid_interact(obj, ctx, events);
        }
        ID_FLAME_JET => {
            obj.extra[0] -= 1;
            obj.extra[6] += 1;
            if obj.extra[0] < 0 {
                obj.extra[1] ^= 1;
                obj.extra[6] = 0;
                // Anim 0 (grow/flicker) lasts the low
                // duration, anim 1 (shrink/off) the high
                // (ROM $E55C; first cycle is high).
                obj.extra[0] = if obj.extra[1] != 0 {
                    obj.extra[4]
                } else {
                    obj.extra[5]
                };
            }
            let age = obj.extra[6] as usize;
            let base = if obj.render_flip_y { 11 } else { 0 };
            obj.frame = if obj.extra[1] == 0 {
                // Grow (speed 3) then flicker at peak.
                let f = age / 4;
                if f < 10 {
                    base + f as u8
                } else {
                    base + 9 + ((f % 2) as u8)
                }
            } else {
                // Shrink script, then base frame.
                const SHRINK: [u8; 6] = [9, 7, 5, 3, 1, 0];
                base + SHRINK[age.min(5)]
            };
            // Collision $A3 only at the peak frame.
            if (obj.frame == 10 || obj.frame == 21)
                && !ctx.player_dead
                && (ctx.player_x - obj.x_px()).abs() <= 20
                && ctx.player_y >= obj.y_px() - 25
                && ctx.player_y <= obj.y_px() + 56
            {
                events.push(ObjEvent::Hurt {
                    source_x: obj.x_px(),
                    spikes: false,
                });
            }
        }
        ID_ELECTRIC_SPARK => {
            let period = ((obj.subtype as u64) << 4).max(16);
            let phase = (ctx.frame % period) as usize;
            const SEQ: [u8; 12] =
                [1, 1, 1, 2, 3, 3, 4, 4, 4, 5, 5, 5];
            obj.frame = if phase < SEQ.len() {
                SEQ[phase]
            } else {
                0
            };
            // Collision $A4 only at frame 4.
            if obj.frame == 4
                && !ctx.player_dead
                && (ctx.player_x - obj.x_px()).abs() <= 64
                && ctx.player_y >= obj.y_px() - 10
                && ctx.player_y <= obj.y_px() + 24
            {
                events.push(ObjEvent::Hurt {
                    source_x: obj.x_px(),
                    spikes: false,
                });
            }
        }
        ID_WAYPOINT_PLATFORM => {
            // Group origins/waypoints (ROM $164A6):
            // corners are origin + [(-108,0),(111,-110),
            // (111,-48),(-108,62)].
            const GROUPS: [(i32, i32); 6] = [
                (3712, 880), (3968, 736), (4224, 624),
                (3968, 1392), (7040, 1648), (7296, 1504),
            ];
            const CORNERS: [(i32, i32); 4] =
                [(-108, 0), (111, -110), (111, -48), (-108, 62)];
            let group = (obj.extra[1] as usize).min(5);
            let (gx, gy) = GROUPS[group];
            if obj.subtype >= 0x80 {
                if obj.extra[7] == 0 {
                    obj.extra[7] = 1;
                    const OFF: [(i32, i32, u8); 8] = [
                        (0, 0, 0), (70, -35, 1), (140, -70, 1),
                        (211, -105, 1), (219, -48, 2),
                        (149, -13, 3), (79, 22, 3), (8, 57, 3),
                    ];
                    let mut i = 0;
                    while i < 8 {
                        let mut req = spawn_req(
                            ID_WAYPOINT_PLATFORM,
                            gx + CORNERS[0].0 + OFF[i].0,
                            gy + CORNERS[0].1 + OFF[i].1,
                            ((group as u8) << 4) | OFF[i].2,
                            0,
                            0,
                        );
                        req.extra1 = group as i16;
                        req.extra0 = OFF[i].2 as i16;
                        spawns.push(req);
                        i += 1;
                    }
                }
                obj.alive = false;
                return;
            }
            let target = (obj.extra[0] as usize) & 3;
            let tx = gx + CORNERS[target].0;
            let ty = gy + CORNERS[target].1;
            let dx = tx - obj.x_px();
            let dy = ty - obj.y_px();
            let old_x = obj.x;
            let old_y = obj.y;
            if dx.abs() <= 1 && dy.abs() <= 1 {
                obj.x = tx << 8;
                obj.y = ty << 8;
                obj.extra[0] = ((target + 1) & 3) as i16;
            } else if dx.abs() >= dy.abs() {
                obj.x += dx.signum() << 8;
                obj.y += dy * 256 / dx.abs().max(1);
            } else {
                obj.y += dy.signum() << 8;
                obj.x += dx * 256 / dy.abs().max(1);
            }
            obj.dx = obj.x - old_x;
            obj.dy = obj.y - old_y;
            obj.frame = 0;
            solid_interact(obj, ctx, events);
        }
        ID_MZ_BLOCK => {
            // ROM $B834 dispatch by subtype low nibble:
            // 0 button-controlled (pressed: rise 0.5px/f
            // to offset 0; else sink with accel $70),
            // 3/5 proximity (|dx|<$90 -> low+1 auto),
            // 1/2/4/6 auto sink to travel, wait 60f,
            // rise 0.5px/f to 0, repeat. Sink: offset
            // += old vy, vy += $70 (ROM $B8B2/$B94C).
            // Previously modelled as a 32x32 vertical
            // oscillator, which put the MZ1 gate blocks
            // (4176,860 s$23 / 4288,828 s$02) ~60px too
            // high with a fraction of the real travel.
            let origin_y = obj.extra[3] as i32;
            let old_y = obj.y;
            let travel = (obj.extra[4] as i32) << 8;
            let sink = |obj: &mut Object| -> bool {
                let v = obj.yvel;
                obj.xvel += v;
                obj.yvel += 0x70;
                if obj.xvel >= travel {
                    obj.xvel = travel;
                    obj.yvel = 0;
                    true
                } else {
                    false
                }
            };
            match obj.extra[1] {
                0 => {
                    let pressed = obj.extra[7] >= 0
                        && ctx.buttons
                            & (1u16 << (obj.extra[7] as u16))
                            != 0;
                    if pressed {
                        obj.xvel = (obj.xvel - 0x80).max(0);
                        obj.yvel = 0;
                    } else {
                        sink(obj);
                    }
                }
                3 | 5 => {
                    if !ctx.player_dead
                        && (ctx.player_x - obj.x_px()).abs()
                            < 0x90
                    {
                        obj.extra[1] += 1;
                    }
                }
                1 | 2 | 4 | 6 => {
                    if obj.extra[5] == 0 {
                        if sink(obj) {
                            obj.extra[5] = 1;
                            obj.extra[6] = 60;
                        }
                    } else if obj.extra[6] > 0 {
                        obj.extra[6] -= 1;
                    } else {
                        obj.xvel = (obj.xvel - 0x80).max(0);
                        if obj.xvel == 0 {
                            obj.extra[5] = 0;
                            obj.yvel = 0;
                        }
                    }
                }
                _ => {}
            }
            obj.y = (origin_y << 8) + obj.xvel;
            obj.dy = obj.y - old_y;
            solid_interact(obj, ctx, events);
        }
        ID_MZ_PLATFORM2 => {
            // ROM $B4DE dispatch by subtype low 3 bits:
            // 0 static; 1/2 oscillator $FE70 (bit3:
            // offset = ((64-off)>>1)+32); 3 standing
            // toggle sink; 4 button (subtype>>4) latch,
            // offset 144 -> 0 at 2px/f, y = origin -
            // offset (platform lowers). Bit3 on 3/4:
            // oscillator offset osc-16. Previously a
            // small vertical oscillator near placement,
            // ~140px below the real MZ2 gate platform
            // (1600,1064 s$14: starts y920 top864,
            // button 1 lowers it to y1064 top1008).
            let origin_y = obj.extra[3] as i32;
            let old_y = obj.y;
            let low = obj.extra[1] & 0x07;
            let bit3 = obj.extra[1] & 0x08 != 0;
            let osc = ctx.osc[4].clamp(0, 64);
            match low {
                1 | 2 => {
                    let mut off = if low == 1 {
                        osc
                    } else {
                        64 - osc
                    };
                    if bit3 {
                        off = ((64 - off) >> 1) + 32;
                    }
                    obj.y = (origin_y - off) << 8;
                }
                3 if bit3 => {
                    obj.y = (origin_y - (osc - 16)) << 8;
                }
                4 if bit3 => {
                    obj.y = (origin_y - (osc - 16)) << 8;
                }
                3 => {
                    // Standing toggle (ROM $B53E): each
                    // fresh stand toggles $35; on the
                    // second, sink 16px (64 if offset
                    // already 64) after a 10f wait.
                    let stood = !ctx.player_dead
                        && standing_on(obj, ctx);
                    if stood && obj.extra[5] & 1 == 0 {
                        obj.extra[5] |= 1;
                        obj.extra[5] ^= 2;
                        if obj.extra[5] & 2 != 0 {
                            obj.extra[6] = 10;
                            obj.extra[0] =
                                if obj.extra[4] == 64 {
                                    64
                                } else {
                                    16
                                };
                        }
                    } else if !stood {
                        obj.extra[5] &= !1;
                    }
                    if obj.extra[0] > 0 {
                        if obj.extra[6] > 0 {
                            obj.extra[6] -= 1;
                        } else if obj.extra[4] > 0 {
                            obj.extra[4] -= 1;
                            obj.extra[0] -= 1;
                        } else {
                            obj.extra[0] = 0;
                        }
                    }
                    obj.y =
                        (origin_y - obj.extra[4] as i32) << 8;
                }
                4 => {
                    if obj.extra[5] == 0
                        && obj.extra[7] >= 0
                        && ctx.buttons
                            & (1u16 << (obj.extra[7] as u16))
                            != 0
                    {
                        obj.extra[5] = 1;
                    }
                    if obj.extra[5] != 0 && obj.extra[4] > 0 {
                        obj.extra[4] =
                            (obj.extra[4] - 2).max(0);
                    }
                    obj.y =
                        (origin_y - obj.extra[4] as i32) << 8;
                }
                _ => {}
            }
            obj.dy = obj.y - old_y;
            solid_interact(obj, ctx, events);
        }
        ID_PLATFORM | ID_MOVING_BLOCK | ID_CIRCLING_PLATFORM
        | ID_SYZ_BLOCK | ID_MZ_PLATFORM | ID_MZ_STATIC => {
            // Subtype low bits path: 0 horizontal, 1 vertical,
            // 2 circular, 3 static. extra[2..3]=origin, extra[4]=range,
            // extra[5]=direction, extra[0]=phase for circular.
            let origin_x = obj.extra[2] as i32;
            let origin_y = obj.extra[3] as i32;
            let range = if obj.extra[4] > 0 { obj.extra[4] as i32 } else { 64 };
            let old_x = obj.x;
            let old_y = obj.y;
            if obj.id == ID_MZ_PLATFORM || obj.id == ID_MOVING_BLOCK
            {
                // Capture (MZ demo): vertical oscillation
                // NOT symmetric about placement: low 1/2/3
                // range placement-2*amp..placement (mean
                // -amp), low 5 range placement..placement+16
                // (mean +8); amp 16/24/32/8, bit 3 anti-phase,
                // subtype 0 static, phase from a shared
                // global oscillator (ctx.frame), period ~256.
                // SYZ moving block subtype 0x13 travels far
                // (~160 px half-range): scaled, mean 0.
                let amp = match obj.subtype & 0x07 {
                    0 => 0,
                    1 => 16,
                    2 => 24,
                    3 => 32,
                    5 => 8,
                    _ => 16,
                };
                let amp = if obj.subtype & 0x10 != 0 { amp * 5 } else { amp };
                if amp > 0 && obj.subtype & 0x10 == 0
                    && matches!(obj.subtype & 0x07, 1 | 2 | 3)
                {
                    // Oscillator consumers (capture-proven MZ
                    // subtype 01: y = placement - (osc0>>8));
                    // low 2/3 osc1/osc2 by amplitude, bit3
                    // anti-phase mirrors about midpoint.
                    let idx = (obj.subtype & 0x07) as usize - 1;
                    let maxv = [31, 48, 63][idx];
                    let mut off = ctx.osc[idx].clamp(0, maxv);
                    if obj.subtype & 0x08 != 0 {
                        off = maxv - off;
                    }
                    obj.y = (origin_y - off) << 8;
                } else if amp > 0 {
                    // Capture MZ pf456: subtype $01 platforms
                    // at placement y680, subtype $29 at
                    // y648 (placement-32): bit3 set is the
                    // unshifted phase, bit3 clear anti-phase.
                    let phase = if obj.subtype & 0x08 != 0 { 0 } else { 128 };
                    let t = tri(ctx.frame, phase);
                    let mean = if obj.subtype & 0x10 != 0 {
                        0
                    } else if (obj.subtype & 0x07) == 5 {
                        amp
                    } else {
                        -amp
                    };
                    obj.y = (origin_y + mean + t * amp / 256) << 8;
                }
            } else if obj.id == ID_CIRCLING_PLATFORM {
                // SLZ circling platforms (ROM $10D5A): four
                // placements share a centre, subtypes 0-3 /
                // 4-7 select quadrant phase and direction;
                // position from global oscillators offset
                // +/-80 px about the centre, width 24.
                // Radius 64 used here (provisional: exact
                // oscillator scaling not capture-verified).
                let dir = if obj.subtype & 0x04 != 0 { -1 } else { 1 };
                let angle = dir * (ctx.frame as i32 * 2)
                    + (obj.subtype & 0x03) as i32 * 64;
                obj.x = (origin_x << 8) + cos256(angle) * 64;
                obj.y = (origin_y << 8) + sin256(angle) * 64;
            } else if obj.id == ID_SYZ_BLOCK || obj.id == ID_MZ_STATIC {
                // Static standable block/platform.
            } else if obj.id == ID_PLATFORM {
                // Capture GHZ: subtype 1 horizontal, 2
                // vertical, 3 static, bit2 anti-phase;
                // offset = (osc6>>8)-64 (range -64..+63),
                // e.g. pf1480 subtype1 x4576 (origin4640),
                // subtype5 x4768 (origin4704), pf1630
                // subtype2 y545 (origin488), subtype6
                // y295 (origin352).
                let mut off = ctx.osc[6].clamp(0, 127) - 64;
                if obj.subtype & 0x04 != 0 {
                    off = -off;
                }
                match obj.subtype & 0x03 {
                    1 => obj.x = (origin_x + off) << 8,
                    2 => obj.y = (origin_y + off) << 8,
                    _ => {}
                }
            } else { match obj.subtype & 0x03 {
                1 => {
                    obj.yvel = obj.extra[5] as i32 * 0x100;
                    obj.y += obj.yvel;
                    if obj.y_px() > origin_y + range {
                        obj.extra[5] = -1;
                    } else if obj.y_px() < origin_y - range {
                        obj.extra[5] = 1;
                    }
                }
                2 => {
                    obj.extra[0] = obj.extra[0].wrapping_add(1);
                    let p = obj.extra[0] as i32;
                    obj.x = (origin_x + tri(p as u64, 0) * range / 256) << 8;
                    obj.y = (origin_y + tri(p as u64, 64) * range / 256) << 8;
                }
                3 => {}
                _ => {
                    obj.xvel = obj.extra[5] as i32 * 0x100;
                    obj.x += obj.xvel;
                    if obj.x_px() > origin_x + range {
                        obj.extra[5] = -1;
                    } else if obj.x_px() < origin_x - range {
                        obj.extra[5] = 1;
                    }
                }
            } }
            obj.dx = obj.x - old_x;
            obj.dy = obj.y - old_y;
            if !ctx.player_dead && standing_on(obj, ctx) {
                obj.standing = true;
                emit_stand(obj, ctx, events);
            } else {
                side_hit(obj, ctx, events);
            }
        }
        ID_LAVA_BALL => {
            // Leaps up from lava (capture yvel -1000, gravity
            // 0x20), falls back, repeats. Hazard on touch.
            if obj.extra[0] == 0 {
                obj.extra[0] = 1;
                obj.yvel = -0x3E8;
            }
            obj.yvel += 0x20;
            move_obj(obj);
            if obj.y_px() >= (obj.extra[3] as i32) && obj.yvel > 0 {
                obj.y = (obj.extra[3] as i32) << 8;
                obj.extra[0] = 0;
                obj.timer += 1;
                if obj.timer < 90 {
                    obj.yvel = 0;
                    return;
                }
                obj.timer = 0;
            }
            enemy_touch(obj, ctx, events, spawns);
        }
        ID_SPIKE_LOG => {
            // Hazard block; subtype 1/2 move vertically
            // (capture GHZ 6152,448..496; 6904 long travel).
            if obj.subtype > 0 {
                obj.extra[0] = obj.extra[0].wrapping_add(1);
                let amp = if obj.subtype >= 2 { 128 } else { 24 };
                obj.y = ((obj.extra[3] as i32)
                    + tri(obj.extra[0] as u64, 0) * amp / 256) << 8;
            }
            if !ctx.player_dead && overlaps(obj, ctx) {
                events.push(ObjEvent::Hurt {
                    source_x: obj.x_px(),
                    spikes: true,
                });
            }
        }
        ID_SWINGING_PLATFORM => {
            // Pendulum about origin (extra[2..3]) with chain extra[4].
            obj.extra[0] = obj.extra[0].wrapping_add(1);
            let swing = tri(obj.extra[0] as u64, 0); // -256..256
            let length = if obj.extra[4] > 0 { obj.extra[4] as i32 } else { 64 };
            let old_x = obj.x;
            let old_y = obj.y;
            obj.x = ((obj.extra[2] as i32) + swing * length / 512) << 8;
            // Lowest at centre: y dips by up to length/8 at extremes.
            obj.y = ((obj.extra[3] as i32) + length - (swing.abs() * length / 2048)) << 8;
            obj.dx = obj.x - old_x;
            obj.dy = obj.y - old_y;
            if !ctx.player_dead && standing_on(obj, ctx) {
                obj.standing = true;
                emit_stand(obj, ctx, events);
            }
        }
        ID_COLLAPSING_LEDGE => {
            // routine 2 solid; standing starts shake (timer), then fall.
            if obj.routine == 4 {
                obj.yvel += 0x38;
                move_obj(obj);
                obj.timer -= 1;
                if obj.timer <= 0 {
                    obj.alive = false;
                }
                return;
            }
            if !ctx.player_dead && standing_on(obj, ctx) {
                obj.standing = true;
                emit_stand(obj, ctx, events);
                obj.timer += 1;
                obj.frame = ((ctx.frame / 2) % 2) as u8; // shake
                if obj.timer > 30 {
                    obj.routine = 4;
                    obj.timer = 120;
                    obj.yvel = 0;
                }
            } else {
                obj.timer = 0;
                obj.frame = 0;
            }
        }
        ID_SEESAW => {
            // SLZ seesaw, capture ls-slz3-seesaw frames
            // 3418-3492: plank centre (2624,1680), ball
            // resting (+40,-8) frame1 routine8. Sonic
            // lands right of centre 3423 (routine4),
            // 3424 plank frame1 and ball launches
            // vx-276 vy-1960 (gravity 56/f, moves
            // vel/128 px/f), Sonic launches 3427
            // vx-512 vy-1024, ball lands left end
            // (-40,-8) ~3490 and plank frame2.
            // extra[0]=state timer, extra[1]=ball side,
            // extra[2]=1 for the flying-ball object.
            if obj.extra[2] == 1 {
                obj.frame = 1;
                obj.yvel += 0x38;
                obj.x += obj.xvel * 2;
                obj.y += obj.yvel * 2;
                obj.extra[0] -= 1;
                if obj.extra[0] <= 0 {
                    obj.alive = false;
                } else if !ctx.player_dead
                    && (ctx.player_x - obj.x_px()).abs() <= 20
                    && (ctx.player_y - obj.y_px()).abs() <= 24
                {
                    events.push(ObjEvent::Hurt {
                        source_x: obj.x_px(),
                        spikes: false,
                    });
                }
            } else if obj.extra[0] > 0 {
                // Triggered: launch Sonic after 3 frames,
                // then wait out the ball flight (~66f)
                // and flip the resting side.
                obj.extra[0] -= 1;
                let side = obj.extra[1] as i32;
                if obj.extra[0] == 63 {
                    events.push(ObjEvent::PlayerLaunch {
                        vx: -0x200 * side,
                        vy: -0x400,
                    });
                    obj.frame = if side > 0 { 0 } else { 2 };
                }
                if obj.extra[0] == 0 {
                    obj.extra[1] = (-side) as i16;
                    obj.frame = if side > 0 { 2 } else { 0 };
                }
            } else {
                let side = obj.extra[1] as i32;
                obj.frame = if side > 0 { 0 } else { 2 };
                if !ctx.player_dead && standing_on(obj, ctx) {
                    obj.standing = true;
                    emit_stand(obj, ctx, events);
                    obj.extra[0] = 66;
                    obj.frame = 1;
                    let mut ball = spawn_req(
                        ID_SEESAW,
                        obj.x_px() + 40 * side,
                        obj.y_px() - 8,
                        0,
                        -276 * side,
                        -2016,
                    );
                    ball.extra2 = 1;
                    ball.extra0 = 66;
                    spawns.push(ball);
                }
            }
        }
        ID_BRIDGE => {
            // Simplified: whole bridge dips under the player by up to
            // 8 px, deepest at centre (segment behaviour approximated).
            let origin_y = obj.extra[3] as i32;
            let mut dip = 0;
            if !ctx.player_dead && standing_on(obj, ctx) {
                let off = (ctx.player_x - obj.x_px()).abs();
                let half = obj.width as i32;
                if off < half {
                    dip = 8 * (half - off) / half;
                }
                obj.standing = true;
            }
            let old_y = obj.y;
            obj.y = (origin_y + dip) << 8;
            obj.dy = obj.y - old_y;
            if obj.standing {
                emit_stand(obj, ctx, events);
            }
        }
        ID_LAVA_BALL_MAKER => {
            // Periodically lob a lava ball (subtype: period in frames,
            // 0 = default 120).
            obj.timer -= 1;
            if obj.timer <= 0 {
                obj.timer = if obj.subtype > 0 {
                    obj.subtype as i16 * 4
                } else {
                    120
                };
                spawns.push(spawn_req(
                    ID_LAVA_BALL_EXT,
                    obj.x_px(),
                    obj.y_px(),
                    0,
                    0,
                    -0x700,
                ));
            }
        }
        ID_BUBBLES => {
            // Vent: subtype high bit = big air bubble source. Spawns a
            // rising bubble periodically; the vent itself is inert.
            obj.timer -= 1;
            if obj.timer <= 0 {
                obj.timer = 90;
                let big = if obj.subtype & 0x80 != 0 { 1 } else { 0 };
                spawns.push(spawn_req(
                    ID_AIR_BUBBLE_EXT,
                    obj.x_px(),
                    obj.y_px(),
                    big,
                    0,
                    -0x80,
                ));
            }
            obj.frame = ((ctx.frame / 8) % 4) as u8;
        }
        ID_AIR_BUBBLE_EXT => {
            obj.yvel = -0x80;
            obj.xvel = tri(ctx.frame, obj.extra[2] as i32) / 4;
            move_obj(obj);
            obj.timer += 1;
            obj.frame = if obj.subtype != 0 { 1 } else { 0 };
            if obj.timer > 600 {
                obj.alive = false;
                return;
            }
            if obj.subtype != 0 && !ctx.player_dead && overlaps(obj, ctx) {
                events.push(ObjEvent::AirBubble);
                obj.alive = false;
            }
        }
        ID_FAN => {
            obj.frame = ((ctx.frame / 2) % 4) as u8;
            // SLZ fan (ROM $114FC): wind is horizontal.
            // Sonic x relative to fan (negated by flip)
            // +$50 compared <$F0; y +$60 compared <$70,
            // i.e. a horizontal band roughly fan-80..
            // fan+160 in facing direction, fan-96..fan+16
            // vertically. Push sign by flip and subtype
            // bit0; magnitude provisional.
            let dx = ctx.player_x - obj.x_px();
            let facing_dx = if obj.render_flip_x { -dx } else { dx };
            let dy = ctx.player_y - obj.y_px();
            let in_wind = (-80..160).contains(&facing_dx)
                && (-96..16).contains(&dy);
            if in_wind && !ctx.player_dead {
                let mut dir = if obj.render_flip_x { -1 } else { 1 };
                if obj.subtype & 1 != 0 {
                    dir = -dir;
                }
                events.push(ObjEvent::Push { vx: dir * 0x80, vy: 0 });
            }
        }
        ID_WATERFALL => {
            obj.frame = ((ctx.frame / 4) % 4) as u8;
            if !ctx.player_dead && overlaps(obj, ctx) {
                // Stream pushes the player down/along (simplified).
                events.push(ObjEvent::Push { vx: 0, vy: 0x200 });
            }
        }
        ID_CONVEYOR => {
            // ROM $1233C LabyrinthConvey, decoded from
            // ROM bytes v12: subtype >= $80 spawns a
            // platform group (data table $6B000, groups
            // $80-$85); $7F is a decorative belt segment
            // (frame anim only); other subtypes are
            // platforms looping waypoint rectangles
            // (table $125E8 by subtype>>3, counter
            // start (subtype&$F)*4, step 4, dominant
            // axis 1px/frame, proportional other axis).
            // f_conveyrev reversal ($F7C0/$F7EE) unbound.
            const PATHS: [&[(i32, i32)]; 6] = [
                &[(4216, 538), (4286, 608), (4286, 915),
                  (4236, 965), (4130, 912), (4130, 580)],
                &[(4734, 640), (4814, 720), (4814, 1134),
                  (4658, 1056), (4658, 716)],
                &[(3362, 1154), (3362, 1502), (3502, 1502),
                  (3502, 1154)],
                &[(3426, 930), (3566, 930), (3566, 1246),
                  (3426, 1246)],
                &[(3244, 578), (3550, 578), (3550, 990),
                  (3154, 990), (3154, 668)],
                &[(4690, 522), (5086, 522), (5086, 702),
                  (4690, 702)],
            ];
            const GROUPS: [&[(i32, i32, u8)]; 6] = [
                &[(4216, 538, 0x00), (4286, 657, 0x02),
                  (4286, 775, 0x02), (4286, 894, 0x02),
                  (4188, 912, 0x04), (4130, 850, 0x05),
                  (4130, 731, 0x05), (4130, 613, 0x05)],
                &[(4734, 640, 0x10), (4814, 773, 0x12),
                  (4814, 906, 0x12), (4814, 1039, 0x12),
                  (4775, 1134, 0x13), (4658, 1039, 0x14),
                  (4658, 906, 0x14), (4658, 773, 0x14)],
                &[(3362, 1155, 0x21), (3484, 1154, 0x20),
                  (3502, 1258, 0x23), (3502, 1380, 0x23),
                  (3502, 1501, 0x23), (3380, 1502, 0x22),
                  (3362, 1398, 0x21), (3362, 1276, 0x21)],
                &[(3426, 930, 0x30), (3540, 930, 0x31),
                  (3566, 1018, 0x32), (3566, 1132, 0x32),
                  (3566, 1245, 0x32), (3452, 1246, 0x33),
                  (3426, 1158, 0x30), (3426, 1044, 0x30)],
                &[(3245, 578, 0x41), (3373, 578, 0x41),
                  (3500, 578, 0x41), (3550, 655, 0x42),
                  (3550, 782, 0x42), (3550, 909, 0x42),
                  (3504, 990, 0x43), (3377, 990, 0x43),
                  (3250, 990, 0x43), (3154, 959, 0x44),
                  (3154, 832, 0x44), (3154, 705, 0x44)],
                &[(4690, 522, 0x50), (4818, 522, 0x51),
                  (4946, 522, 0x51), (5074, 522, 0x51),
                  (5086, 638, 0x52), (5022, 702, 0x53),
                  (4894, 702, 0x53), (4766, 702, 0x53),
                  (4690, 650, 0x50)],
            ];
            if obj.subtype >= 0x80 {
                if obj.extra[7] == 0 {
                    obj.extra[7] = 1;
                    let g = ((obj.subtype & 0x7F) as usize).min(5);
                    for &(x, y, st) in GROUPS[g] {
                        spawns.push(spawn_req(
                            ID_CONVEYOR, x, y, st, 0, 0,
                        ));
                    }
                }
                obj.alive = false;
                return;
            }
            if obj.subtype == 0x7F {
                obj.frame = ((ctx.frame / 4) % 4) as u8;
                return;
            }
            let path = PATHS[(obj.extra[1] as usize).min(5)];
            let idx = ((obj.extra[0] / 4) as usize) % path.len();
            let (tx, ty) = path[idx];
            let dx = tx - obj.x_px();
            let dy = ty - obj.y_px();
            let old_x = obj.x;
            let old_y = obj.y;
            if dx.abs() <= 1 && dy.abs() <= 1 {
                obj.x = tx << 8;
                obj.y = ty << 8;
                obj.extra[0] =
                    (obj.extra[0] + 4) % (path.len() as i16 * 4);
            } else if dx.abs() >= dy.abs() {
                obj.x += dx.signum() << 8;
                obj.y += dy * 256 / dx.abs().max(1);
            } else {
                obj.y += dy.signum() << 8;
                obj.x += dx * 256 / dy.abs().max(1);
            }
            obj.dx = obj.x - old_x;
            obj.dy = obj.y - old_y;
            obj.frame = 4;
            solid_interact(obj, ctx, events);
        }
        ID_TELEPORTER => {
            // ROM $16668: trigger box dx in [0,16)
            // (mirrored when flipped), dy in [-32,32);
            // subtype 7 needs >= 50 rings; no trigger
            // while a tube transport is running.
            obj.frame = ((ctx.frame / 6) % 4) as u8;
            if !ctx.player_dead && !ctx.player_teleporting {
                let mut dx = ctx.player_x - obj.x_px();
                if obj.render_flip_x {
                    dx += 15;
                }
                let dy = ctx.player_y - obj.y_px();
                if (0..16).contains(&dx)
                    && (-32..32).contains(&dy)
                    && (obj.subtype & 0x07 != 7 || ctx.player_rings >= 50)
                {
                    events.push(ObjEvent::Teleport {
                        subtype: obj.subtype,
                        x: obj.x_px(),
                        y: obj.y_px(),
                    });
                }
            }
        }
        ID_MISSILE | ID_CANNONBALL | ID_LAVA_BALL_EXT => {
            if obj.id == ID_MISSILE && obj.extra[0] > 0 {
                // Buzz Bomber missile hangs ~30f before
                // launching (capture demo-dense).
                obj.extra[0] -= 1;
                obj.frame = 0;
                return;
            }
            if obj.id != ID_MISSILE {
                obj.yvel += 0x38; // lobbed projectiles arc
            }
            move_obj(obj);
            obj.frame = ((ctx.frame / 4) % 4) as u8;
            obj.timer -= 1;
            if obj.timer <= 0 {
                obj.alive = false;
                return;
            }
            if !ctx.player_dead && overlaps(obj, ctx) {
                if ctx.player_invincible {
                    spawns.push(spawn_req(ID_EXPLOSION, obj.x_px(), obj.y_px(), 0, 0, 0));
                    obj.alive = false;
                } else {
                    events.push(ObjEvent::Hurt { source_x: obj.x_px(), spikes: false });
                    obj.alive = false;
                }
            }
        }
        ID_EXPLOSION | ID_MISSILE_DISSOLVE => {
            obj.timer += 1;
            obj.frame = (obj.timer / 4) as u8;
            if obj.timer > 24 {
                obj.alive = false;
            }
        }
        ID_POINTS => {
            obj.yvel = -0x100;
            move_obj(obj);
            obj.timer += 1;
            if obj.timer > 60 {
                obj.alive = false;
            }
        }
        ID_ANIMALS => {
            // Hop away with gravity, bounce on spawn floor
            // (extra[3]) at the per-type hop velocity
            // (extra[4], set from the ROM animal tables by
            // the caller; 0 = synthetic fallback). Type,
            // velocity, mappings and gfx are bound in
            // sonic.rs init_new_animals (closeout s.4).
            obj.yvel += 0x38;
            move_obj(obj);
            let floor = obj.extra[3] as i32;
            if obj.y_px() > floor && obj.yvel > 0 {
                obj.y = floor << 8;
                obj.yvel = if obj.extra[4] != 0 {
                    obj.extra[4] as i32
                } else {
                    -0x300
                };
                if obj.xvel == 0 {
                    obj.xvel = 0x100;
                }
            }
            obj.frame = ((ctx.frame / 6) % 2) as u8;
            obj.timer += 1;
            if obj.timer > 600 {
                obj.alive = false;
            }
        }
        ID_PUSH_BLOCK => {
            // ROM $BED2: pushable block. SolidObject
            // d1=$19+11 ($19 from table $BEE6 by
            // (subtype*2)&$E: s$00 -> 1, s$01/$81 -> 16),
            // d2=d3=17, so the standing top is y-17.
            // Routine 4 ($C046): gravity $18/frame to
            // yvel, floor probe $14E18, land; sliding
            // xvel from the push ($30>>3). Routine 6
            // ($C1F2): pushed, x aligns to 16 on release.
            // extra[6] = floor distance below the block
            // bottom, extra[4]/extra[5] = wall distance
            // right/left (sonic.rs probes, clamped).
            // Previously static 8x8 scenery: MZ2's
            // 1296,1168 block could not be pushed at all.
            obj.frame = 3;
            let floor_dist = obj.extra[6] as i32;
            if floor_dist > 0 {
                obj.yvel += 0x18;
                let dy = obj.yvel.min(floor_dist << 8);
                obj.y += dy;
                obj.dy = dy;
                if dy >= floor_dist << 8 {
                    obj.yvel = 0;
                }
            } else {
                obj.yvel = 0;
                if floor_dist < 0 && floor_dist >= -16 {
                    obj.y += floor_dist << 8;
                    obj.dy = floor_dist << 8;
                }
            }
            if obj.xvel != 0 {
                // Sliding after a push/fall (routine 4).
                let wall = if obj.xvel > 0 {
                    obj.extra[4] as i32
                } else {
                    obj.extra[5] as i32
                };
                if wall <= 0 {
                    obj.xvel = 0;
                } else {
                    let dx = obj.xvel.clamp(-(wall << 8), wall << 8);
                    obj.x += dx;
                    obj.dx = dx;
                    obj.xvel -= obj.xvel.signum() * 0x10;
                    if obj.xvel.abs() < 0x10 {
                        obj.xvel = 0;
                    }
                }
            }
            if !ctx.player_dead && standing_on(obj, ctx) {
                obj.standing = true;
                emit_stand(obj, ctx, events);
            } else if !ctx.player_dead {
                let dx = ctx.player_x - obj.x_px();
                let hit = side_hit_w_incl(obj, ctx, events, obj.width as i32, true);
                // Pushing: grounded player moving into the
                // side moves the block 1 px/frame (ROM
                // SolidObject pushing bit; Sonic's push
                // speed cap makes this the steady state),
                // unless a wall is immediately beyond it.
                if hit && !ctx.player_airborne && !ctx.player_rolling {
                    let dir = if dx < 0 { 1 } else { -1 };
                    let wall = if dir > 0 {
                        obj.extra[4] as i32
                    } else {
                        obj.extra[5] as i32
                    };
                    if wall > 1 {
                        obj.x += dir << 8;
                        obj.dx = dir << 8;
                    }
                }
            }
        }
        ID_ROCK | ID_SCENERY | ID_BREAKABLE_WALL | ID_HELIX
        | ID_HARPOON | ID_INVINCIBILITY_STARS | ID_WRECKING_BALL => {
            // Static / caller-driven decoration and solids. Breakable
            // wall breaks when rolled into; others offer standing.
            if obj.id == ID_BREAKABLE_WALL
                && ctx.player_rolling
                && !ctx.player_dead
                && overlaps(obj, ctx)
            {
                spawns.push(spawn_req(ID_EXPLOSION, obj.x_px(), obj.y_px(), 0, 0, 0));
                obj.alive = false;
                return;
            }
            if obj.id == ID_HARPOON {
                // Extends/retracts on a cycle; hurts on the point.
                let phase = (ctx.frame % 120) as i32;
                obj.frame = if phase < 60 { 1 } else { 0 };
                if phase < 60 && !ctx.player_dead && overlaps(obj, ctx) {
                    events.push(ObjEvent::Hurt { source_x: obj.x_px(), spikes: false });
                }
                return;
            }
            obj.frame = ((ctx.frame / 8) % 4) as u8;
            if !ctx.player_dead && standing_on(obj, ctx) {
                obj.standing = true;
                emit_stand(obj, ctx, events);
            } else if obj.id == ID_ROCK {
                if !side_hit(obj, ctx, events) {
                    side_push(obj, ctx, events);
                }
            }
        }
        _ => {
            // Unknown/other ids: inert, animated by frame counter only.
            obj.frame = ((ctx.frame / 8) % 4) as u8;
        }
    }
}

fn update_enemy(obj: &mut Object, ctx: &ObjCtx, events: &mut Vec<ObjEvent>, spawns: &mut Vec<SpawnReq>) {
    // extra[0]=action timer, extra[1]=state, extra[2..3]=origin,
    // extra[4]=patrol half-range.
    match obj.id {
        ID_MOTOBUG => {
            // Crawl; turn at patrol bounds (edge/wall approximation).
            if obj.xvel == 0 {
                obj.xvel = -0x100;
            }
            patrol(obj);
            obj.frame = ((ctx.frame / 6) % 2) as u8;
        }
        ID_CRABMEAT => {
            // ROM-proven state machine (code $94F0):
            // spawn in stop timer 0 (expires first frame);
            // at stop expiry, if on-screen, toggle fire
            // bit and fire only if it was already set
            // (second on-screen cycle ~250-380f); walk
            // 128f at 0.5px/f or to edge, stop 60f.
            // No player-distance check. extra[0]=timer,
            // extra[1]=state (0 stop,1 walk,2 post-fire),
            // extra[5]=edge, extra[6]=dir, extra[7]=fire.
            ground_snap(obj);
            let on_screen = obj.x_px() >= ctx.camera_x - 32
                && obj.x_px() <= ctx.camera_x + 352
                && (obj.y_px() - ctx.camera_y).abs() < 256;
            if obj.extra[1] == 1 {
                obj.xvel = obj.extra[6] as i32 * 0x80;
                obj.render_flip_x = obj.extra[6] > 0;
                move_obj(obj);
                obj.frame = ((ctx.frame / 8) % 2) as u8;
                obj.extra[0] -= 1;
                if obj.extra[5] != 0 || obj.extra[0] < 0 {
                    obj.extra[5] = 0;
                    obj.extra[1] = 0;
                    obj.extra[0] = 59;
                    obj.xvel = 0;
                    obj.frame = 0;
                }
            } else {
                obj.xvel = 0;
                obj.frame = if obj.extra[1] == 2 { 6 } else { 0 };
                obj.extra[0] -= 1;
                if obj.extra[0] < 0 {
                    let was_set = obj.extra[7] != 0;
                    if on_screen {
                        obj.extra[7] = if was_set { 0 } else { 1 };
                    }
                    if on_screen && was_set && obj.extra[1] == 0 {
                        spawns.push(spawn_req(ID_CANNONBALL, obj.x_px() - 16, obj.y_px(), 0, -0x100, -0x400));
                        spawns.push(spawn_req(ID_CANNONBALL, obj.x_px() + 16, obj.y_px(), 0, 0x100, -0x400));
                        obj.extra[1] = 2;
                        obj.extra[0] = 59;
                        obj.frame = 6;
                    } else {
                        // First walk: direction from placement
                        // flip (capture crabs walk left);
                        // later walk setups toggle.
                        if obj.extra[1] == 3 {
                            obj.extra[6] = if obj.render_flip_x { 1 } else { -1 };
                        } else {
                            obj.extra[6] = -obj.extra[6];
                        }
                        obj.extra[1] = 1;
                        obj.extra[0] = 127;
                    }
                }
            }
        }
        ID_BUZZ_BOMBER => {
            // ROM-proven (code $97DE): fly +-4px/f up to
            // 128f; early stop only if flag34==0 and
            // |Sonic_x-x|<96 and on-screen (both
            // directions, Sonic-relative); 30f stop,
            // missile (x+dir*24,y+28) vel (dir*$200,$200)
            // hang 14f, 60f stop, refly same direction
            // ignoring proximity; 128f expiry toggles
            // direction, 60f stop. extra[0]=timer,
            // extra[1]=state, extra[6]=dir, extra[7]=flag.
            if obj.extra[6] == 0 {
                obj.extra[6] = if obj.render_flip_x { 1 } else { -1 };
                obj.extra[1] = 0;
                obj.extra[0] = 127;
                obj.extra[7] = 0;
                return;
            }
            let dir = obj.extra[6] as i32;
            let on_screen = obj.x_px() >= ctx.camera_x - 32
                && obj.x_px() <= ctx.camera_x + 352;
            match obj.extra[1] {
                0 => {
                    obj.frame = ((ctx.frame / 4) % 2) as u8;
                    // Move first, then proximity check
                    // (capture SYZ buzz stops at x504 after
                    // moving from 508 with Sonic dx95; MZ
                    // buzz stops x896; check-before-move
                    // stopped 4px short both ways).
                    obj.xvel = dir * 0x400;
                    move_obj(obj);
                    obj.extra[0] -= 1;
                    if obj.extra[7] == 0
                        && (ctx.player_x - obj.x_px()).abs() < 96
                        && on_screen
                    {
                        obj.extra[7] = 2;
                        obj.extra[1] = 1;
                        obj.extra[0] = 29;
                        obj.xvel = 0;
                    } else if obj.extra[0] < 0 {
                        obj.extra[6] = -obj.extra[6];
                        obj.render_flip_x = obj.extra[6] > 0;
                        obj.extra[7] = 0;
                        obj.extra[1] = 3;
                        obj.extra[0] = 59;
                        obj.xvel = 0;
                    }
                }
                1 => {
                    obj.xvel = 0;
                    obj.frame = 2;
                    obj.extra[0] -= 1;
                    if obj.extra[0] < 0 {
                        let mut req = spawn_req(
                            ID_MISSILE,
                            obj.x_px() + dir * 24,
                            obj.y_px() + 28,
                            0,
                            dir * 0x200,
                            0x200,
                        );
                        req.extra0 = 14;
                        spawns.push(req);
                        obj.extra[7] = 1;
                        obj.extra[1] = 2;
                        obj.extra[0] = 59;
                    }
                }
                _ => {
                    obj.xvel = 0;
                    obj.frame = 2;
                    obj.extra[0] -= 1;
                    if obj.extra[0] < 0 {
                        obj.extra[1] = 0;
                        obj.extra[0] = 127;
                    }
                }
            }
        }
        ID_CHOPPER => {
            // Wait below, leap in an arc, fall back (extra[1]: 0 wait,
            // 1 airborne). Gravity 0x38.
            if obj.extra[1] == 0 {
                // Capture: leaps immediately, gravity
                // 0x18, launch -0x700, ~150f cycle.
                obj.extra[1] = 1;
                obj.yvel = -0x700;
                obj.frame = 0;
            } else {
                obj.yvel += 0x18;
                move_obj(obj);
                obj.frame = 1;
                if obj.y_px() >= obj.extra[3] as i32 && obj.yvel > 0 {
                    obj.y = (obj.extra[3] as i32) << 8;
                    obj.yvel = 0;
                    obj.extra[1] = 0;
                }
            }
        }
        ID_NEWTRON => {
            // Hidden until the player is near, then appears and shoots
            // (subtype 1: drops from a tree / falls first, simplified).
            let near = (ctx.player_x - obj.x_px()).abs() < 96;
            if obj.extra[1] == 0 {
                obj.frame = 0; // camouflaged
                if near {
                    obj.extra[1] = 1;
                    obj.extra[0] = 0;
                }
            } else {
                obj.frame = 1;
                obj.render_flip_x = ctx.player_x > obj.x_px();
                obj.extra[0] += 1;
                if obj.extra[0] >= 90 {
                    obj.extra[0] = 0;
                    let dir = if ctx.player_x >= obj.x_px() { 1 } else { -1 };
                    spawns.push(spawn_req(ID_MISSILE, obj.x_px() + dir * 12, obj.y_px(), 0, dir * 0x300, 0));
                }
                if !near {
                    obj.extra[1] = 0;
                }
            }
        }
        ID_CATERKILLER => {
            // Capture MZ demo: placement (1056,616) spawns
            // head + 3 segments spaced ~11px behind, inchworm
            // left (move ~12px, pause, repeat), y snaps to
            // ground 628/629. Head subtype 0, segments 1-3.
            ground_snap(obj);
            if obj.subtype == 0 && obj.extra[1] == 0 {
                obj.extra[1] = 1;
                let dir = if obj.render_flip_x { -1 } else { 1 };
                let mut i = 1;
                while i <= 3 {
                    spawns.push(spawn_req(
                        ID_CATERKILLER,
                        obj.x_px() + dir * 11 * i,
                        obj.y_px(),
                        i as u8,
                        0,
                        0,
                    ));
                    i += 1;
                }
            }
            obj.extra[0] += 1;
            let dir = if obj.render_flip_x { 1 } else { -1 };
            // Inchworm: 16f moving at 0.75px/f, 48f paused
            // (capture head 1056 at pf406 -> 1032 at pf540,
            // 24px in 134f).
            let phase = (obj.extra[0] + 32) % 64;
            obj.xvel = if phase < 16 { dir * 0xC0 } else { 0 };
            move_obj(obj);
            obj.frame = ((ctx.frame / 8) % 4) as u8;
        }
        ID_JAWS => {
            // Swim horizontally toward the player's x, bobbing.
            let dir = if ctx.player_x >= obj.x_px() { 1 } else { -1 };
            obj.xvel = dir * 0x100;
            obj.render_flip_x = dir > 0;
            move_obj(obj);
            obj.y = ((obj.extra[3] as i32) + tri(ctx.frame, 0) * 6 / 256) << 8;
            obj.frame = ((ctx.frame / 8) % 2) as u8;
        }
        ID_BURROBOT => {
            // Buried until near, pops up and drives at the player.
            let near = (ctx.player_x - obj.x_px()).abs() < 80;
            if obj.extra[1] == 0 {
                obj.frame = 0;
                if near {
                    obj.extra[1] = 1;
                    obj.yvel = -0x400;
                }
            } else {
                if obj.yvel < 0 {
                    obj.yvel += 0x38;
                    obj.y += obj.yvel;
                } else {
                    let dir = if ctx.player_x >= obj.x_px() { 1 } else { -1 };
                    obj.xvel = dir * 0x180;
                    obj.x += obj.xvel;
                }
                obj.frame = 1;
            }
        }
        ID_ORBINAUT => {
            // Hover in place; orbiting spike balls shown via frame.
            obj.y = ((obj.extra[3] as i32) + tri(ctx.frame, obj.extra[2] as i32) * 10 / 256) << 8;
            obj.frame = ((ctx.frame / 6) % 4) as u8;
        }
        ID_YADRIN | ID_ROLLER => {
            if obj.xvel == 0 {
                obj.xvel = -0x300;
            }
            patrol(obj);
            obj.frame = ((ctx.frame / 4) % 4) as u8;
        }
        ID_BALL_HOG => {
            // Stationary; lobs a cannonball periodically.
            obj.extra[0] += 1;
            obj.frame = if obj.extra[0] > 100 { 1 } else { 0 };
            if obj.extra[0] >= 120 {
                obj.extra[0] = 0;
                let dir = if ctx.player_x >= obj.x_px() { 1 } else { -1 };
                spawns.push(spawn_req(ID_CANNONBALL, obj.x_px(), obj.y_px() - 12, 0, dir * 0x200, -0x500));
            }
        }
        ID_BOMB => {
            // Walks; explodes when the player is close (hurt radius).
            if obj.xvel == 0 {
                obj.xvel = -0x80;
            }
            patrol(obj);
            let near = (ctx.player_x - obj.x_px()).abs() < 40
                && (ctx.player_y - obj.y_px()).abs() < 40;
            if near {
                obj.extra[0] += 1;
                obj.frame = ((ctx.frame / 2) % 2) as u8;
                if obj.extra[0] > 45 {
                    spawns.push(spawn_req(ID_EXPLOSION, obj.x_px(), obj.y_px(), 0, 0, 0));
                    if overlaps(obj, ctx) && !ctx.player_invincible {
                        events.push(ObjEvent::Hurt { source_x: obj.x_px(), spikes: false });
                    }
                    obj.alive = false;
                    return;
                }
            } else {
                obj.extra[0] = 0;
                obj.frame = ((ctx.frame / 8) % 2) as u8;
            }
        }
        ID_BATBRAIN => {
            // Hangs, then swoops toward the player when near.
            let near = (ctx.player_x - obj.x_px()).abs() < 96;
            if obj.extra[1] == 0 {
                obj.frame = 0;
                if near {
                    obj.extra[1] = 1;
                }
            } else {
                let dir = if ctx.player_x >= obj.x_px() { 1 } else { -1 };
                obj.xvel = dir * 0x180;
                obj.yvel = if obj.y_px() < ctx.player_y { 0x100 } else { -0x80 };
                move_obj(obj);
                obj.frame = ((ctx.frame / 4) % 2) as u8;
            }
        }
        ID_SLICER_EXT | ID_ASTERON_EXT | ID_BASARAN_EXT => {
            // Generic later-game patterns: hover/patrol and throw a
            // projectile at the player on a timer.
            patrol(obj);
            obj.y = ((obj.extra[3] as i32) + tri(ctx.frame, 0) * 6 / 256) << 8;
            obj.frame = ((ctx.frame / 6) % 2) as u8;
            obj.extra[0] += 1;
            if obj.extra[0] >= 120 {
                obj.extra[0] = 0;
                let dir = if ctx.player_x >= obj.x_px() { 1 } else { -1 };
                spawns.push(spawn_req(ID_MISSILE, obj.x_px() + dir * 12, obj.y_px(), 0, dir * 0x300, 0x100));
            }
        }
        _ => {}
    }
    if obj.alive {
        enemy_touch(obj, ctx, events, spawns);
    }
}

fn update_boss(obj: &mut Object, ctx: &ObjCtx, events: &mut Vec<ObjEvent>, spawns: &mut Vec<SpawnReq>) {
    // Generic Eggman boss: hover side to side (extra[2..3]=origin,
    // extra[4]=hits left, extra[0]=flash/invulnerability timer,
    // routine 4 = defeated retreat). Zone attachments (wrecking ball,
    // etc.) are separate objects the caller spawns/moves.
    if obj.routine == 4 {
        obj.xvel = 0x200;
        obj.yvel = -0x100;
        move_obj(obj);
        obj.timer -= 1;
        if obj.timer % 12 == 0 {
            spawns.push(spawn_req(ID_EXPLOSION, obj.x_px(), obj.y_px(), 0, 0, 0));
        }
        if obj.timer <= 0 {
            obj.alive = false;
        }
        return;
    }
    if obj.extra[4] <= 0 {
        obj.extra[4] = BOSS_HITS;
    }
    let origin_x = obj.extra[2] as i32;
    let origin_y = obj.extra[3] as i32;
    obj.extra[1] = obj.extra[1].wrapping_add(1);
    let old_x = obj.x;
    obj.x = (origin_x + tri(obj.extra[1] as u64, 0) * 96 / 256) << 8;
    obj.y = (origin_y + tri(obj.extra[1] as u64, 64) * 16 / 256) << 8;
    obj.dx = obj.x - old_x;
    obj.render_flip_x = obj.dx > 0;
    if obj.extra[0] > 0 {
        obj.extra[0] -= 1;
        obj.frame = ((ctx.frame / 2) % 2) as u8; // hit flash
    } else {
        obj.frame = 0;
    }
    if ctx.player_dead || !overlaps(obj, ctx) {
        return;
    }
    if ctx.player_rolling || ctx.player_jumping || ctx.player_invincible {
        if obj.extra[0] == 0 {
            obj.extra[4] -= 1;
            obj.extra[0] = 60; // invulnerability between hits
            let vy = if ctx.player_yvel > 0 { -0x400 } else { ctx.player_yvel };
            events.push(ObjEvent::PlayerBounce { vy });
            if obj.extra[4] <= 0 {
                events.push(ObjEvent::EnemyDestroyed {
                    points: POINTS_BOSS,
                    x: obj.x_px(),
                    y: obj.y_px(),
                });
                events.push(ObjEvent::BossDefeated);
                obj.routine = 4;
                obj.timer = 180;
            } else {
                events.push(ObjEvent::BossHit {
                    hits_left: obj.extra[4],
                });
            }
        }
    } else {
        events.push(ObjEvent::Hurt { source_x: obj.x_px(), spikes: false });
    }
}

pub fn object_name(id: u8) -> &'static str {
    match id {
        ID_SONIC => "Sonic",
        ID_SIGNPOST => "Signpost",
        ID_BRIDGE => "Bridge",
        ID_LAVA_BALL_MAKER => "LavaBallMaker",
        ID_SWINGING_PLATFORM => "SwingingPlatform",
        ID_HARPOON => "Harpoon",
        ID_HELIX => "Helix",
        ID_PLATFORM => "Platform",
        ID_COLLAPSING_LEDGE => "CollapsingLedge",
        ID_SCENERY => "Scenery",
        ID_BALL_HOG => "BallHog",
        ID_CRABMEAT => "Crabmeat",
        ID_CANNONBALL => "Cannonball",
        ID_BUZZ_BOMBER => "BuzzBomber",
        ID_MISSILE => "Missile",
        ID_MISSILE_DISSOLVE => "MissileDissolve",
        ID_RING => "Ring",
        ID_MONITOR => "Monitor",
        ID_EXPLOSION => "Explosion",
        ID_ANIMALS => "Animals",
        ID_POINTS => "Points",
        ID_CHOPPER => "Chopper",
        ID_JAWS => "Jaws",
        ID_BURROBOT => "Burrobot",
        ID_BUTTON => "Button",
        ID_PUSH_BLOCK => "PushBlock",
        ID_SPIKES => "Spikes",
        ID_RING_LOSS => "RingLoss",
        ID_SHIELD => "Shield",
        ID_INVINCIBILITY_STARS => "InvincibilityStars",
        ID_ROCK => "Rock",
        ID_BREAKABLE_WALL => "BreakableWall",
        ID_BOSS_GHZ => "BossGHZ",
        ID_PRISON_CAPSULE => "PrisonCapsule",
        ID_MOTOBUG => "Motobug",
        ID_SPRING => "Spring",
        ID_NEWTRON => "Newtron",
        ID_ROLLER => "Roller",
        ID_BUMPER => "Bumper",
        ID_WRECKING_BALL => "WreckingBall",
        ID_GIANT_RING => "GiantRing",
        ID_YADRIN => "Yadrin",
        ID_BATBRAIN => "Batbrain",
        ID_MOVING_BLOCK => "MovingBlock",
        ID_ELEVATOR => "Elevator",
        ID_CIRCLING_PLATFORM => "CirclingPlatform",
        ID_FAN => "Fan",
        ID_SEESAW => "Seesaw",
        ID_BOMB => "Bomb",
        ID_ORBINAUT => "Orbinaut",
        ID_CONVEYOR => "Conveyor",
        ID_BUBBLES => "Bubbles",
        ID_WATERFALL => "Waterfall",
        ID_TELEPORTER => "Teleporter",
        ID_INVISIBLE_BLOCK => "InvisibleBlock",
        ID_MOVING_BLOCK_52 => "MovingBlock52",
        ID_SPOKE_PLATFORM => "SpokePlatform",
        ID_COLLAPSING_FLOOR => "CollapsingFloor",
        ID_LZ_BLOCK => "LZBlock",
        ID_CATERKILLER => "Caterkiller",
        ID_LAMPPOST => "Lamppost",
        ID_HIDDEN_BONUS => "HiddenBonus",
        ID_LAVA_GEYSER => "LavaGeyser",
        ID_LAVA_GEYSER_COLUMN => "LavaGeyserColumn",
        ID_SBZ_WHEEL => "SbzWheel",
        ID_SBZ_ORBIT => "SbzOrbit",
        ID_SBZ_CONVEYOR_ZONE => "SbzConveyorZone",
        ID_ELECTRIC_ORB => "ElectricOrb",
        ID_SLIDING_BLOCK => "SlidingBlock",
        ID_FLAME_JET => "FlameJet",
        ID_ELECTRIC_SPARK => "ElectricSpark",
        ID_WAYPOINT_PLATFORM => "WaypointPlatform",
        ID_BOSS_LZ => "BossLZ",
        ID_BOSS_SLZ => "BossSLZ",
        ID_BOSS_SYZ => "BossSYZ",
        ID_SLICER_EXT => "SlicerExt",
        ID_ASTERON_EXT => "AsteronExt",
        ID_BASARAN_EXT => "BasaranExt",
        ID_LAVA_BALL_EXT => "LavaBall",
        ID_AIR_BUBBLE_EXT => "AirBubble",
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx_at(x: i32, y: i32) -> ObjCtx {
        let mut c = ObjCtx::new();
        c.player_x = x;
        c.player_y = y;
        c.camera_x = x;
        c.camera_y = y;
        c
    }

    fn count_ring(events: &Vec<ObjEvent>) -> usize {
        let mut n = 0;
        for e in events.iter() {
            match e {
                ObjEvent::RingCollected => n += 1,
                _ => {}
            }
        }
        n
    }

    #[test]
    fn spawn_clear_count() {
        let mut mgr = ObjectManager::new();
        assert_eq!(mgr.active_count(), 0);
        let a = mgr.spawn(ID_RING, 100, 100, 0);
        let b = mgr.spawn(ID_MONITOR, 200, 100, 6);
        assert!(a.is_some() && b.is_some() && a != b);
        assert_eq!(mgr.active_count(), 2);
        assert_eq!(mgr.get(a.unwrap()).unwrap().x_px(), 100);
        mgr.clear();
        assert_eq!(mgr.active_count(), 0);
        assert!(mgr.get(9999).is_none());
    }

    #[test]
    fn mappings_parse_two_frames_flips_preserved() {
        // Offset table: frame0 at 4, frame1 at 4+1+5=10.
        // Frame0: 1 piece y=-16 size 0x0F (4x4 tiles) tile 0xE123
        // (priority+palette+flips set) x=-16. Frame1: 0 pieces... use
        // 1 piece y=0 size 0x00 tile 0x0001 x=0.
        let data: [u8; 16] = [
            0x00, 0x04, 0x00, 0x0A, // offsets
            0x01, 0xF0, 0x0F, 0xE1, 0x23, 0xF0, // frame 0
            0x01, 0x00, 0x00, 0x00, 0x01, 0x00, // frame 1
        ];
        let frames = parse_mappings(&data).unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].pieces.len(), 1);
        let p = &frames[0].pieces[0];
        assert_eq!(p.y, -16);
        assert_eq!(p.x, -16);
        assert_eq!(p.width_tiles, 4);
        assert_eq!(p.height_tiles, 4);
        assert_eq!(p.tile, 0xE123);
        assert_eq!(frames[1].pieces[0].tile, 1);
        assert!(parse_mappings(&[0x00]).is_err());
        assert!(parse_mappings(&[0x00, 0x03, 0x00]).is_err());
    }

    #[test]
    fn anim_scripts_parse_and_commands() {
        // Two scripts: [speed0, 0,1,2,FF] [speed0, 5,6,FE,2] plus a
        // switch script tested separately below.
        let data: [u8; 14] = [
            0x00, 0x04, 0x00, 0x09, // offsets
            0x00, 0, 1, 2, 0xFF, // script 0
            0x00, 5, 6, 0xFE, 2, // script 1
        ];
        let scripts = parse_anim_scripts(&data).unwrap();
        assert_eq!(scripts.len(), 2);
        assert_eq!(scripts[0].speed, 0);
        assert_eq!(scripts[0].frames.len(), 4);

        let mut obj = Object::new();
        obj.anim = 0;
        assert_eq!(animate(&mut obj, &scripts), 0);
        assert_eq!(obj.frame, 0);
        animate(&mut obj, &scripts);
        assert_eq!(obj.frame, 1);
        animate(&mut obj, &scripts);
        assert_eq!(obj.frame, 2);
        assert_eq!(animate(&mut obj, &scripts), 0xFF); // loop
        assert_eq!(obj.frame, 0);

        // Back command: frames 5,6 then FE 2 returns to frame 5's index+1
        // position in sequence (shows 6 next cycle via index arithmetic).
        obj.anim = 1;
        obj.anim_frame = 0;
        obj.anim_time = 0;
        animate(&mut obj, &scripts);
        assert_eq!(obj.frame, 5);
        animate(&mut obj, &scripts);
        assert_eq!(obj.frame, 6);
        assert_eq!(animate(&mut obj, &scripts), 0xFE);

        // Switch + routine commands.
        let data2: [u8; 11] = [
            0x00, 0x04, 0x00, 0x08,
            0x00, 3, 0xFD, 1, // script0: frame3, switch to 1
            0x00, 7, 0xFC, // script1: frame7, routine+=2
        ];
        let scripts2 = parse_anim_scripts(&data2).unwrap();
        obj.anim = 0;
        obj.anim_frame = 0;
        obj.anim_time = 0;
        obj.routine = 2;
        animate(&mut obj, &scripts2);
        assert_eq!(obj.frame, 3);
        assert_eq!(animate(&mut obj, &scripts2), 0xFD);
        assert_eq!(obj.anim, 1);
        animate(&mut obj, &scripts2);
        assert_eq!(obj.frame, 7);
        assert_eq!(animate(&mut obj, &scripts2), 0xFC);
        assert_eq!(obj.routine, 4);

        // Frame byte masking/flips (AnimateSprite, closeout
        // s.6): frame = byte & 0x1F, bits 5-6 xor status
        // flip bits into the render flags.
        let data3: [u8; 7] = [
            0x00, 0x02, // one script
            0x00, 0x20 | 3, 0x40 | 5, 0x9F, // speed, frames
            0xFF,
        ];
        let scripts3 = parse_anim_scripts(&data3).unwrap();
        obj.anim = 0;
        obj.anim_frame = 0;
        obj.anim_time = 0;
        obj.status = 0;
        animate(&mut obj, &scripts3);
        assert_eq!(obj.frame, 3);
        assert!(obj.render_flip_x);
        assert!(!obj.render_flip_y);
        obj.status = 0x02; // status flip-Y set: xor cancels bit 6
        animate(&mut obj, &scripts3);
        assert_eq!(obj.frame, 5);
        assert!(!obj.render_flip_x);
        assert!(!obj.render_flip_y);
        obj.status = 0x01;
        animate(&mut obj, &scripts3);
        assert_eq!(obj.frame, 0x1F); // 0x9F & 0x1F
        assert!(obj.render_flip_x); // bit5 clear xor status bit0
        assert!(!obj.render_flip_y);
    }

    #[test]
    fn ring_collect_on_overlap_not_when_far() {
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_RING, 100, 100, 0);
        let mut events: Vec<ObjEvent> = Vec::new();
        let mut far_ctx = ctx_at(300, 100);
        far_ctx.camera_x = 100;
        far_ctx.camera_y = 100;
        update_objects(&mut mgr, &far_ctx, &mut events);
        assert_eq!(count_ring(&events), 0);
        events.clear();
        update_objects(&mut mgr, &ctx_at(100, 100), &mut events);
        assert_eq!(count_ring(&events), 1);
        // Sparkle state: no second collect.
        events.clear();
        update_objects(&mut mgr, &ctx_at(100, 100), &mut events);
        assert_eq!(count_ring(&events), 0);
    }

    #[test]
    fn monitor_powerup_per_subtype() {
        let cases: [(u8, i32); 6] = [
            (2, 1), // extra life
            (3, 2), // speed shoes
            (4, 3), // shield
            (5, 4), // invincibility
            (6, 5), // rings
            (1, 0), // Eggman dud
        ];
        for (subtype, expect) in cases.iter() {
            let mut mgr = ObjectManager::new();
            mgr.spawn(ID_MONITOR, 100, 100, *subtype);
            let mut ctx = ctx_at(100, 100);
            ctx.player_rolling = true;
            let mut events: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut events);
            let mut got = -1;
            let mut broken = false;
            for e in events.iter() {
                match e {
                    ObjEvent::MonitorBroken(k) => {
                        broken = true;
                        assert_eq!(*k, *subtype);
                    }
                    ObjEvent::ExtraLife => got = 1,
                    ObjEvent::SpeedShoesGained => got = 2,
                    ObjEvent::ShieldGained => got = 3,
                    ObjEvent::InvincibilityGained => got = 4,
                    ObjEvent::RingsBonus(n) => {
                        assert_eq!(*n, 10);
                        got = 5;
                    }
                    _ => {}
                }
            }
            assert!(broken);
            if *expect == 0 {
                assert_eq!(got, -1);
            } else {
                assert_eq!(got, *expect);
            }
        }
        // Not rolling/jumping: monitor does not break.
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_MONITOR, 100, 100, 6);
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx_at(100, 100), &mut events);
        for e in events.iter() {
            match e {
                ObjEvent::MonitorBroken(_) => panic!("broke without roll/jump"),
                _ => {}
            }
        }
    }

    #[test]
    fn spring_red_vs_yellow() {
        for (subtype, expect_vy) in [(0x00u8, -SPRING_RED), (0x02u8, -SPRING_YELLOW)].iter() {
            let mut mgr = ObjectManager::new();
            mgr.spawn(ID_SPRING, 100, 100, *subtype);
            let mut events: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx_at(100, 100), &mut events);
            let mut found = false;
            for e in events.iter() {
                match e {
                    ObjEvent::SpringBounce { vx, vy, .. } => {
                        assert_eq!(*vx, 0);
                        assert_eq!(*vy, *expect_vy);
                        found = true;
                    }
                    _ => {}
                }
            }
            assert!(found);
        }
        assert_eq!(SPRING_YELLOW, 0xA00);
        assert_eq!(SPRING_RED, 0x1000);
    }

    #[test]
    fn spikes_hurt_from_above() {
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_SPIKES, 100, 100, 0);
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx_at(100, 84), &mut events);
        let mut hurt = false;
        for e in events.iter() {
            match e {
                ObjEvent::Hurt { .. } => hurt = true,
                _ => {}
            }
        }
        assert!(hurt);
    }

    #[test]
    fn enemy_destroyed_when_rolling_hurt_when_not() {
        // Rolling: destroyed, 100 points, bounce.
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_MOTOBUG, 100, 100, 0);
        // Player above the badnik, falling: React bounce
        // vy = -vy (floored -$400 in process_events).
        let mut ctx = ctx_at(100, 90);
        ctx.player_rolling = true;
        ctx.player_yvel = 0x200;
        ctx.player_yvel_now = 0x200;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        let mut destroyed = false;
        let mut bounce = false;
        for e in events.iter() {
            match e {
                ObjEvent::EnemyDestroyed { points, .. } => {
                    assert_eq!(*points, 100);
                    destroyed = true;
                }
                ObjEvent::PlayerBounce { vy } => {
                    assert_eq!(*vy, -0x200);
                    bounce = true;
                }
                _ => {}
            }
        }
        assert!(destroyed && bounce);
        // Explosion/points/animal were spawned.
        assert!(mgr.active_count() >= 2);
        // Not rolling: hurt.
        let mut mgr2 = ObjectManager::new();
        mgr2.spawn(ID_MOTOBUG, 100, 100, 0);
        let mut events2: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr2, &ctx_at(100, 100), &mut events2);
        let mut hurt = false;
        for e in events2.iter() {
            match e {
                ObjEvent::Hurt { .. } => hurt = true,
                _ => {}
            }
        }
        assert!(hurt);
    }

    #[test]
    fn respawn_table_remember_check() {
        let mut t = RespawnTable::new();
        assert!(!t.is_remembered(5));
        t.remember(5);
        t.remember(5);
        assert!(t.is_remembered(5));
        assert_eq!(t.len(), 1);
        t.clear();
        assert!(!t.is_remembered(5));
    }

    #[test]
    fn checkpoint_once_only() {
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_LAMPPOST, 100, 100, 0);
        let mut total = 0;
        for _ in 0..10 {
            let mut events: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx_at(100, 100), &mut events);
            for e in events.iter() {
                match e {
                    ObjEvent::Checkpoint { .. } => total += 1,
                    _ => {}
                }
            }
        }
        assert_eq!(total, 1);
    }

    #[test]
    fn platform_moves_and_reverses() {
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_PLATFORM, 100, 100, 1).unwrap();
        if let Some(o) = mgr.get_mut(idx) {
            o.extra[4] = 10; // small range
        }
        let ctx = ctx_at(100, 300); // player away, camera near platform
        let mut ctx = ctx;
        ctx.camera_x = 100;
        ctx.camera_y = 100;
        let mut max_x = 0;
        let mut saw_reverse = false;
        let mut prev_x = 100;
        let mut rising = true;
        for i in 0..60 {
            let mut events: Vec<ObjEvent> = Vec::new();
            ctx.osc[6] = if i < 30 { i * 4 } else { 120 - (i - 30) * 4 };
            update_objects(&mut mgr, &ctx, &mut events);
            let x = mgr.get(idx).unwrap().x_px();
            if x > max_x {
                max_x = x;
            }
            if rising && x < prev_x {
                saw_reverse = true;
            }
            if x > prev_x {
                rising = true;
            }
            prev_x = x;
        }
        assert!(max_x >= 110, "max_x {}", max_x);
        assert!(saw_reverse);
    }

    #[test]
    fn boss_takes_eight_hits() {
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_BOSS_GHZ, 100, 100, 0).unwrap();
        let mut defeated = 0;
        let mut hits = 0;
        for _ in 0..700 {
            // Keep the player on the boss, jumping (60-frame hit
            // invulnerability between the 8 hits).
            let (bx, by) = {
                let o = mgr.get(idx).unwrap();
                (o.x_px(), o.y_px())
            };
            let mut ctx = ctx_at(bx, by);
            ctx.player_jumping = true;
            ctx.player_yvel = 0x200;
            let mut events: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut events);
            for e in events.iter() {
                match e {
                    ObjEvent::BossHit { .. } => hits += 1,
                    ObjEvent::BossDefeated => defeated += 1,
                    _ => {}
                }
            }
            if defeated > 0 {
                break;
            }
        }
        assert_eq!(hits, 7);
        assert_eq!(defeated, 1);
    }

    #[test]
    fn signpost_giant_ring_capsule_events() {
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_SIGNPOST, 100, 100, 0);
        mgr.spawn(ID_GIANT_RING, 200, 100, 0);
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx_at(200, 100), &mut events);
        let mut sign = false;
        let mut giant = false;
        for e in events.iter() {
            match e {
                ObjEvent::SignpostPassed => sign = true,
                ObjEvent::GiantRingEntered => giant = true,
                _ => {}
            }
        }
        assert!(sign && giant);

        let mut mgr2 = ObjectManager::new();
        mgr2.spawn(ID_PRISON_CAPSULE, 100, 100, 0);
        // Player feet on capsule top: centre y = 100-24-19 = 57.
        let mut ctx = ctx_at(100, 57);
        ctx.player_yvel = 0x100;
        let mut events2: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr2, &ctx, &mut events2);
        let mut opened = false;
        for e in events2.iter() {
            match e {
                ObjEvent::CapsuleOpened => opened = true,
                _ => {}
            }
        }
        assert!(opened);
    }

    #[test]
    fn scattered_ring_expires_and_blinks() {
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_RING_LOSS, 100, 100, 0).unwrap();
        let ctx = ctx_at(1000, 100);
        let mut ctx = ctx;
        ctx.camera_x = 100;
        ctx.camera_y = 100;
        for _ in 0..300 {
            let mut events: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut events);
            if mgr.get(idx).is_none() {
                break;
            }
        }
        assert!(mgr.get(idx).is_none());
    }


    #[test]
    fn seesaw_tilts_stands_and_launches() {
        // Capture ls-slz3-seesaw: standing triggers ball
        // launch, Sonic launches vx-512 vy-1024 after
        // 3f, ball side flips after ~66f.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_SEESAW, 200, 200, 0).unwrap();
        let mut launched = false;
        let mut stood = false;
        for f in 0..80u64 {
            let mut ctx = ctx_at(224, 161);
            ctx.camera_x = 100;
            ctx.camera_y = 100;
            ctx.player_yvel = 0x100;
            ctx.frame = f;
            let mut events: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut events);
            for e in events.iter() {
                match e {
                    ObjEvent::PlatformStand { .. } => stood = true,
                    ObjEvent::PlayerLaunch { vx, vy }
                        if *vx == -0x200 && *vy == -0x400 =>
                    {
                        launched = true
                    }
                    _ => {}
                }
            }
        }
        assert!(stood);
        assert!(launched);
        assert_eq!(mgr.get(idx).unwrap().extra[1], -1);
        assert_eq!(mgr.get(idx).unwrap().frame, 2);
    }


    #[test]
    fn invisible_block_dimensions_and_standing() {
        // ROM $11446: sub$31 -> 32x16, sub$11 -> 16x16
        // (capture MZ demo RAM width/height radii).
        let mut mgr = ObjectManager::new();
        let a = mgr.spawn(ID_INVISIBLE_BLOCK, 200, 200, 0x31).unwrap();
        let b = mgr.spawn(ID_INVISIBLE_BLOCK, 400, 200, 0x11).unwrap();
        assert_eq!((mgr.get(a).unwrap().width, mgr.get(a).unwrap().height), (32, 16));
        assert_eq!((mgr.get(b).unwrap().width, mgr.get(b).unwrap().height), (16, 16));
        // Feet on top of the $31 block: top y=184, centre
        // y = 184-19 = 165.
        let mut ctx = ctx_at(200, 165);
        ctx.camera_x = 100;
        ctx.camera_y = 100;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        let mut stood = false;
        for e in events.iter() {
            match e {
                ObjEvent::PlatformStand { top_y, .. } if *top_y == 184 << 8 => {
                    stood = true
                }
                _ => {}
            }
        }
        assert!(stood);
    }

    #[test]
    fn moving_block_52_oscillator_and_wait_move() {
        // Sub$41: width 48 frame 4 (capture MZ demo);
        // x = origin-96-osc3.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_MOVING_BLOCK_52, 1000, 500, 0x41).unwrap();
        assert_eq!(mgr.get(idx).unwrap().width, 48);
        assert_eq!(mgr.get(idx).unwrap().frame, 4);
        let mut ctx = ctx_at(0, 0);
        ctx.camera_x = 900;
        ctx.camera_y = 400;
        ctx.osc[3] = -95;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        assert_eq!(mgr.get(idx).unwrap().x_px(), 999);
        ctx.osc[3] = 90;
        update_objects(&mut mgr, &ctx, &mut events);
        assert_eq!(mgr.get(idx).unwrap().x_px(), 814);
        // Sub$02: waits for standing, then moves right
        // 1px/f (ROM $FF40) until a wall.
        let mut mgr2 = ObjectManager::new();
        let idx2 = mgr2.spawn(ID_MOVING_BLOCK_52, 200, 200, 0x02).unwrap();
        let mut ctx2 = ctx_at(200, 173);
        ctx2.camera_x = 100;
        ctx2.camera_y = 100;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr2, &ctx2, &mut ev);
        assert_eq!(mgr2.get(idx2).unwrap().extra[1], 3);
        update_objects(&mut mgr2, &ctx2, &mut ev);
        assert_eq!(mgr2.get(idx2).unwrap().x_px(), 201);
        ctx2.player_x = 600;
        update_objects(&mut mgr2, &ctx2, &mut ev);
        // Keeps moving without Sonic (ROM: no standing
        // check in type 3).
        assert_eq!(mgr2.get(idx2).unwrap().extra[1], 3);
        assert_eq!(mgr2.get(idx2).unwrap().x_px(), 202);
    }

    #[test]
    fn spoke_platform_spawns_children_and_rotates() {
        // Sub$C4 (capture ls-lz2 centre 528,1216): parent
        // radius 64 frame 1, children radii 48/32/16/0,
        // angle -= 2/frame from $C0.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_SPOKE_PLATFORM, 528, 1216, 0xC4).unwrap();
        let mut ctx = ctx_at(0, 0);
        ctx.camera_x = 400;
        ctx.camera_y = 1100;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        assert_eq!(mgr.active_count(), 5);
        let parent = mgr.get(idx).unwrap();
        assert_eq!(parent.frame, 1);
        // Angle $BE: cos=-181,sin=-181 (approx -135 deg),
        // outer platform up-left of centre.
        assert!(parent.x_px() < 528 && parent.y_px() < 1216);
        let a0 = parent.extra[0];
        update_objects(&mut mgr, &ctx, &mut events);
        assert_eq!(mgr.get(idx).unwrap().extra[0], a0 - 2);
        // Children share the parent angle.
        let mut child_angles = 0;
        let mut i = 0;
        while i < MAX_OBJECTS {
            if let Some(o) = mgr.get(i) {
                if o.id == ID_SPOKE_PLATFORM && o.extra[1] == 2 {
                    assert_eq!(o.extra[0], mgr.get(idx).unwrap().extra[0]);
                    child_angles += 1;
                }
            }
            i += 1;
        }
        assert_eq!(child_angles, 4);
    }

    #[test]
    fn shield_follows_player_and_despawns_on_hurt() {
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_SHIELD, 300, 250, 0).unwrap();
        let mut ctx = ctx_at(300, 250);
        ctx.camera_x = 200;
        ctx.camera_y = 150;
        ctx.player_shield = true;
        ctx.frame = 4;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        let o = mgr.get(idx).unwrap();
        assert_eq!((o.x_px(), o.y_px()), (300, 250));
        assert_eq!(o.frame, 2);
        // Hurt clears the shield flag: object deletes.
        ctx.player_shield = false;
        update_objects(&mut mgr, &ctx, &mut events);
        assert!(mgr.get(idx).is_none());
    }


    #[test]
    fn elevator_stand_trigger_travel_and_spawner() {
        // ROM $10AD2/$10B0A: sub$00 travel 64 move 1
        // (wait, then up 2*64); sub$03 travel 64 move 3
        // (wait, then down 128); sub$8A spawner period 60
        // spawning sub$0E (travel 192, move 9 up).
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_ELEVATOR, 1000, 500, 0x00).unwrap();
        let o = mgr.get(idx).unwrap();
        assert_eq!((o.width, o.extra[4], o.extra[5]), (40, 64, 1));
        let mut ctx = ctx_at(1000, 473);
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(idx).unwrap().extra[5], 2);
        ctx.player_x = 0;
        ctx.player_y = 0;
        for _ in 0..240 {
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        let o = mgr.get(idx).unwrap();
        assert!((368..=376).contains(&o.y_px()), "y {}", o.y_px());
        assert_eq!(o.extra[0], 0);
        // Down elevator.
        let mut mgr2 = ObjectManager::new();
        let idx2 = mgr2.spawn(ID_ELEVATOR, 1000, 500, 0x03).unwrap();
        assert_eq!(mgr2.get(idx2).unwrap().extra[5], 3);
        let mut ctx2 = ctx_at(1000, 473);
        update_objects(&mut mgr2, &ctx2, &mut ev);
        assert_eq!(mgr2.get(idx2).unwrap().extra[5], 4);
        ctx2.player_x = 0;
        ctx2.player_y = 0;
        for _ in 0..240 {
            update_objects(&mut mgr2, &ctx2, &mut ev);
        }
        let y2 = mgr2.get(idx2).unwrap().y_px();
        assert!((624..=632).contains(&y2), "y {y2}");
        // Spawner.
        let mut mgr3 = ObjectManager::new();
        mgr3.spawn(ID_ELEVATOR, 1000, 500, 0x8A).unwrap();
        let ctx3 = ctx_at(1000, 400);
        for _ in 0..60 {
            update_objects(&mut mgr3, &ctx3, &mut ev);
        }
        assert_eq!(mgr3.active_count(), 2);
        for _ in 0..120 {
            update_objects(&mut mgr3, &ctx3, &mut ev);
        }
        let mut rising = false;
        let mut i = 0;
        while i < MAX_OBJECTS {
            if let Some(o) = mgr3.get(i) {
                if o.subtype == 0x0E && o.y_px() < 460 {
                    rising = true;
                }
            }
            i += 1;
        }
        assert!(rising);
    }

    #[test]
    fn staircase_offsets_ramp_after_standing() {
        // ROM $10E90: sub$00, stand 30f, offsets ramp
        // [v, v/2, v/4, v/2] to v=$80.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_STAIRCASE, 1000, 500, 0x00).unwrap();
        assert_eq!(mgr.get(idx).unwrap().x_px(), 1048);
        let mut ctx = ctx_at(1000, 473);
        let mut ev: Vec<ObjEvent> = Vec::new();
        for _ in 0..31 {
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.get(idx).unwrap().extra[1], 1);
        ctx.player_x = 0;
        ctx.player_y = 0;
        for _ in 0..140 {
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        let o = mgr.get(idx).unwrap();
        assert_eq!(
            (o.extra[4], o.extra[5], o.extra[6], o.extra[7]),
            (128, 64, 32, 64)
        );
        assert_eq!(solid_top_y(o, 1000), 620);
        assert_eq!(solid_top_y(o, 1032), 556);
        assert_eq!(solid_top_y(o, 1064), 524);
        assert_eq!(solid_top_y(o, 1096), 556);
    }

    #[test]
    fn mz_block46_static_solid_and_falls() {
        // ROM $E7D0: sub$00 static solid top y-16;
        // sub$02 falls when player within $90 px.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_MZ_BLOCK46, 1000, 500, 0x00).unwrap();
        assert_eq!(solid_top_y(mgr.get(idx).unwrap(), 1000), 484);
        let mut ctx = ctx_at(1000, 465);
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert!(mgr.get(idx).unwrap().standing);
        // Side pin is dx27 (d1=$1B total), not dx38:
        // MAME MZ2 pins at 1365 vs $46@1392,848.
        let mut mgr_side = ObjectManager::new();
        mgr_side.spawn(ID_MZ_BLOCK46, 1392, 848, 0x00);
        let mut ctx_side = ctx_at(1366, 850);
        ctx_side.player_xvel = 0x100;
        let mut ev_side: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr_side, &ctx_side, &mut ev_side);
        assert!(ev_side.iter().any(|e| matches!(
            e,
            ObjEvent::SideHit { push_x: 1365 }
        )));
        let mut mgr2 = ObjectManager::new();
        let idx2 = mgr2.spawn(ID_MZ_BLOCK46, 1000, 500, 0x02).unwrap();
        ctx.player_x = 1100;
        update_objects(&mut mgr2, &ctx, &mut ev);
        assert_eq!(mgr2.get(idx2).unwrap().extra[1], 3);
        for _ in 0..30 {
            update_objects(&mut mgr2, &ctx, &mut ev);
        }
        assert!(mgr2.get(idx2).unwrap().y_px() > 520);
        // Brick breaks when rolled on.
        let mut mgr3 = ObjectManager::new();
        let idx3 = mgr3.spawn(ID_MZ_BRICK, 1000, 500, 0x00).unwrap();
        let mut ctx3 = ctx_at(1000, 470);
        ctx3.player_rolling = true;
        update_objects(&mut mgr3, &ctx3, &mut ev);
        assert!(mgr3.get(idx3).is_none());
    }

    #[test]
    fn sbz_trapdoor_girder_disappear_platform() {
        // Trapdoor sub$01: solid 60f, open 60f.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_TRAPDOOR, 1000, 500, 0x01).unwrap();
        assert_eq!(mgr.get(idx).unwrap().width, 75);
        let ctx = ctx_at(1000, 469);
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert!(mgr.get(idx).unwrap().standing);
        for _ in 0..70 {
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.get(idx).unwrap().extra[1], 1);
        assert!(!mgr.get(idx).unwrap().standing);
        // Girder cycle returns to origin.
        let mut mgr2 = ObjectManager::new();
        let idx2 = mgr2.spawn(ID_GIRDER, 1000, 500, 0).unwrap();
        let ctx2 = ctx_at(1000, 400);
        for _ in 0..292 {
            update_objects(&mut mgr2, &ctx2, &mut ev);
        }
        let o = mgr2.get(idx2).unwrap();
        assert!(
            (o.x_px() - 1000).abs() <= 2 && (o.y_px() - 500).abs() <= 2,
            "girder at {},{}",
            o.x_px(),
            o.y_px()
        );
        // Disappearing platform sub$00 period 128.
        let mut mgr3 = ObjectManager::new();
        let idx3 = mgr3
            .spawn(ID_DISAPPEAR_PLATFORM, 1000, 500, 0x00)
            .unwrap();
        assert_eq!(mgr3.get(idx3).unwrap().extra[4], 128);
        let ctx3 = ctx_at(1000, 473);
        update_objects(&mut mgr3, &ctx3, &mut ev);
        assert!(mgr3.get(idx3).unwrap().standing);
        for _ in 0..140 {
            update_objects(&mut mgr3, &ctx3, &mut ev);
        }
        assert_eq!(mgr3.get(idx3).unwrap().extra[1], 1);
    }

    #[test]
    fn fan_blows_horizontally_and_circling_phases() {
        let mut mgr = ObjectManager::new();
        let fan = mgr.spawn(ID_FAN, 1000, 500, 0).unwrap();
        mgr.get_mut(fan).unwrap().render_flip_x = true;
        let mut ctx = ctx_at(900, 450);
        ctx.camera_x = 850;
        ctx.camera_y = 400;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        let mut pushed_left = false;
        for e in events.iter() {
            match e {
                ObjEvent::Push { vx, vy } if *vx < 0 && *vy == 0 => {
                    pushed_left = true
                }
                _ => {}
            }
        }
        assert!(pushed_left);
        // Four circling platforms at one centre occupy
        // four quadrant phases at frame 0.
        let mut mgr2 = ObjectManager::new();
        let mut idxs = [0usize; 4];
        for i in 0..4 {
            idxs[i] = mgr2
                .spawn(ID_CIRCLING_PLATFORM, 1000, 500, i as u8)
                .unwrap();
        }
        let mut ctx2 = ctx_at(0, 0);
        ctx2.camera_x = 900;
        ctx2.camera_y = 400;
        ctx2.frame = 0;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr2, &ctx2, &mut ev);
        assert_eq!(mgr2.get(idxs[0]).unwrap().x_px(), 1064);
        assert_eq!(mgr2.get(idxs[1]).unwrap().y_px(), 564);
        assert_eq!(mgr2.get(idxs[2]).unwrap().x_px(), 936);
        assert_eq!(mgr2.get(idxs[3]).unwrap().y_px(), 436);
    }

    #[test]
    fn lava_geyser_spawns_column_when_sonic_above() {
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_LAVA_GEYSER, 1000, 1000, 1);
        // Sonic below: no spawn.
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx_at(1000, 1100), &mut events);
        assert_eq!(mgr.active_count(), 1);
        // Sonic above within 368: trigger, then spawn.
        let mut ctx = ctx_at(1000, 800);
        ctx.camera_x = 900;
        ctx.camera_y = 700;
        for _ in 0..125 {
            events.clear();
            update_objects(&mut mgr, &ctx, &mut events);
        }
        // Base + head + segment + second head.
        assert_eq!(mgr.active_count(), 4);
        let mut kinds: Vec<i16> = Vec::new();
        for i in 0..MAX_OBJECTS {
            if let Some(o) = mgr.get(i) {
                if o.id == ID_LAVA_GEYSER_COLUMN {
                    kinds.push(o.extra[1]);
                    if o.extra[1] == 0 {
                        // Head started 592 above base.
                        assert!(o.y_px() < 1000 - 500);
                    }
                }
            }
        }
        kinds.sort();
        assert_eq!(kinds, vec![0, 1, 2]);
    }

    #[test]
    fn sbz_wheel_rotates_grabs_and_releases() {
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_SBZ_WHEEL, 1000, 1000, 0).unwrap();
        // Sonic standing on top (top y-48, feet 952).
        let mut ctx = ctx_at(990, 933);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        let mut events: Vec<ObjEvent> = Vec::new();
        // Frame steps every 8f: 14 reached at f=112.
        let mut grabbed = false;
        for f in 0..200u64 {
            ctx.frame = f;
            events.clear();
            update_objects(&mut mgr, &ctx, &mut events);
            if mgr.get(idx).unwrap().extra[1] == 1 {
                grabbed = true;
                break;
            }
        }
        assert!(grabbed);
        assert_eq!(mgr.get(idx).unwrap().frame, 14);
        // Carried around to frame 4, then released down.
        let mut launched = None;
        for f in 200..400u64 {
            ctx.frame = f;
            events.clear();
            update_objects(&mut mgr, &ctx, &mut events);
            for e in events.iter() {
                if let ObjEvent::PlayerLaunch { vx, vy } = e {
                    launched = Some((*vx, *vy));
                }
            }
            if launched.is_some() {
                break;
            }
        }
        assert_eq!(launched, Some((0, 0x800)));
        // Static child disc spawned.
        assert!(mgr.active_count() >= 2);
    }

    #[test]
    fn sbz_wheel_grabs_grounded_pushing_sonic() {
        // ROM $1512C: grab needs the SolidObject pushing
        // bit (grounded side contact), not standing on
        // top. SBZ1 geometry: wheel (1424,1136), Sonic
        // grounded west at floor y1120 (centre y1101),
        // pushed to centre x1376 = wheel x-48.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_SBZ_WHEEL, 1424, 1136, 0).unwrap();
        mgr.get_mut(idx).unwrap().frame = 14;
        mgr.get_mut(idx).unwrap().extra[0] = 7;
        let mut ctx = ctx_at(1366, 1101);
        ctx.camera_x = 1200;
        ctx.camera_y = 1000;
        ctx.player_airborne = false;
        ctx.player_xvel = 0x100;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        assert_eq!(mgr.get(idx).unwrap().extra[1], 1);
        let mut push = None;
        for e in events.iter() {
            if let ObjEvent::SideHit { push_x } = e {
                push = Some(*push_x);
            }
        }
        assert_eq!(push, Some(1376));
        // Airborne side contact does not grab (ROM
        // $FB74: pushing bit only when not airborne).
        let mut mgr2 = ObjectManager::new();
        let idx2 = mgr2.spawn(ID_SBZ_WHEEL, 1424, 1136, 0).unwrap();
        mgr2.get_mut(idx2).unwrap().frame = 14;
        mgr2.get_mut(idx2).unwrap().extra[0] = 7;
        let mut ctx2 = ctx_at(1366, 1101);
        ctx2.camera_x = 1200;
        ctx2.camera_y = 1000;
        ctx2.player_airborne = true;
        let mut ev2: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr2, &ctx2, &mut ev2);
        assert_eq!(mgr2.get(idx2).unwrap().extra[1], 0);
    }

    #[test]
    fn mz_block_31_travel_and_proximity() {
        // ROM $B67C: 4176,860 s$23 -> width 16,
        // height 12, travel 120, proximity low3 -> 4
        // auto sink; 4288,828 s$02 -> width 56,
        // travel 80 auto; s$80 -> button 0 low0,
        // offset starts at travel 112, button rises.
        let mut mgr = ObjectManager::new();
        let a = mgr.spawn(ID_MZ_BLOCK, 4176, 860, 0x23).unwrap();
        let o = mgr.get(a).unwrap();
        assert_eq!((o.width, o.height, o.y_px()), (16, 12, 860));
        assert_eq!(o.extra[4], 120);
        let mut ctx = ctx_at(4085, 688);
        ctx.camera_x = 4000;
        ctx.camera_y = 700;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(a).unwrap().extra[1], 4);
        for _ in 0..40 {
            ev.clear();
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.get(a).unwrap().y_px(), 980);
        let mut mgr2 = ObjectManager::new();
        let b = mgr2.spawn(ID_MZ_BLOCK, 4288, 828, 0x02).unwrap();
        assert_eq!(mgr2.get(b).unwrap().width, 56);
        assert_eq!(mgr2.get(b).unwrap().extra[4], 80);
        let mut mgr3 = ObjectManager::new();
        let c = mgr3.spawn(ID_MZ_BLOCK, 2656, 892, 0x80).unwrap();
        assert_eq!(mgr3.get(c).unwrap().y_px(), 892 + 112);
        let mut ctx3 = ctx_at(2000, 800);
        ctx3.camera_x = 2400;
        ctx3.camera_y = 800;
        ctx3.buttons = 1;
        let mut ev3: Vec<ObjEvent> = Vec::new();
        for _ in 0..300 {
            ev3.clear();
            update_objects(&mut mgr3, &ctx3, &mut ev3);
        }
        assert_eq!(mgr3.get(c).unwrap().y_px(), 892);
    }

    #[test]
    fn mz_platform_30_button_lowers() {
        // ROM $B39E: 1600,1064 s$14 -> width 32,
        // height 56, starts y920 (offset 144);
        // button 1 latch lowers 2px/f to y1064.
        let mut mgr = ObjectManager::new();
        let a = mgr
            .spawn(ID_MZ_PLATFORM2, 1600, 1064, 0x14)
            .unwrap();
        let o = mgr.get(a).unwrap();
        assert_eq!((o.width, o.height, o.y_px()), (32, 56, 920));
        let mut ctx = ctx_at(1551, 856);
        ctx.camera_x = 1400;
        ctx.camera_y = 900;
        ctx.buttons = 1 << 1;
        let mut ev: Vec<ObjEvent> = Vec::new();
        for _ in 0..100 {
            ev.clear();
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.get(a).unwrap().y_px(), 1064);
    }

    #[test]
    fn mz_button_32_solid_top_presses() {
        // ROM $BD2E: button 1551,856 s$01 -> y859,
        // width 16, height 5, top 854. Standing
        // there presses button 1 (capture
        // v9-jump-btnr); walking into its side at
        // floor level pushes Sonic back to x1524
        // (d1=27). At dx21 with feet near the top he
        // now stands on the d1 span and presses it
        // (SBZ3 button, phase v11), so the side case
        // uses feet below the standing band.
        let mut mgr = ObjectManager::new();
        let a = mgr.spawn(ID_BUTTON, 1551, 856, 0x01).unwrap();
        let o = mgr.get(a).unwrap();
        assert_eq!((o.width, o.height, o.y_px()), (16, 5, 859));
        let mut ctx = ctx_at(1551, 835);
        ctx.camera_x = 1400;
        ctx.camera_y = 900;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert!(ev
            .iter()
            .any(|e| matches!(e, ObjEvent::ButtonPressed(1))));
        assert!(ev
            .iter()
            .any(|e| matches!(e, ObjEvent::PlatformStand { .. })));
        let mut mgr2 = ObjectManager::new();
        mgr2.spawn(ID_BUTTON, 1551, 856, 0x01).unwrap();
        let mut ctx2 = ctx_at(1530, 850);
        ctx2.camera_x = 1400;
        ctx2.camera_y = 900;
        ctx2.player_xvel = 512;
        let mut ev2: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr2, &ctx2, &mut ev2);
        assert!(ev2.iter().any(|e| matches!(
            e,
            ObjEvent::SideHit { push_x: 1524 }
        )));
        assert!(!ev2
            .iter()
            .any(|e| matches!(e, ObjEvent::ButtonPressed(_))));
    }

    #[test]
    fn sliding_block_6b_standing_span_width_plus_11() {
        // Capture v11-sbz3-off1125: Sonic stands on the
        // SBZ3 door 2688,192 s$CB (width 128, top 128)
        // at x2818.9 and jumps from x2822.5, vy-1664.
        // Span is width+11=139, not width: dx134 stands,
        // dx142 does not.
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_SLIDING_BLOCK, 2688, 192, 0xCB).unwrap();
        let mut ctx = ctx_at(2822, 109);
        ctx.camera_x = 2700;
        ctx.camera_y = 128;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert!(ev
            .iter()
            .any(|e| matches!(e, ObjEvent::PlatformStand { .. })));
        let mut mgr2 = ObjectManager::new();
        mgr2.spawn(ID_SLIDING_BLOCK, 2688, 192, 0xCB).unwrap();
        let mut ctx2 = ctx_at(2830, 109);
        ctx2.camera_x = 2700;
        ctx2.camera_y = 128;
        let mut ev2: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr2, &ctx2, &mut ev2);
        assert!(!ev2
            .iter()
            .any(|e| matches!(e, ObjEvent::PlatformStand { .. })));
    }

    #[test]
    fn sbz_orbit_clamps_ground_speed_and_zone_pushes() {
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_SBZ_ORBIT, 1000, 1000, 0x40).unwrap();
        let mut ctx = ctx_at(1000, 1000);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        let mut clamp = None;
        for e in events.iter() {
            if let ObjEvent::GroundSpeedClamp { min, max } = e {
                clamp = Some((*min, *max));
            }
        }
        assert_eq!(clamp, Some((0x400, 0xF00)));
        // Angle stepped by 2, disc offset from origin.
        let o = mgr.get(idx).unwrap();
        assert_eq!(o.extra[0], 2);
        assert!(o.x_px() > 1000);
        // Conveyor zone subtype $20 pushes +2px/f,
        // $E0 pushes -2, only grounded in the band.
        for (subtype, expect) in [(0x20u8, 0x200), (0xE0, -0x200)] {
            let mut mgr2 = ObjectManager::new();
            mgr2.spawn(ID_SBZ_CONVEYOR_ZONE, 1000, 1000, subtype);
            let mut ctx2 = ctx_at(1000, 980);
            ctx2.camera_x = 900;
            ctx2.camera_y = 900;
            let mut ev2: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr2, &ctx2, &mut ev2);
            let mut push = None;
            for e in ev2.iter() {
                if let ObjEvent::Push { vx, .. } = e {
                    push = Some(*vx);
                }
            }
            assert_eq!(push, Some(expect));
            // Airborne: no push.
            ctx2.player_airborne = true;
            ev2.clear();
            update_objects(&mut mgr2, &ctx2, &mut ev2);
            assert!(ev2.is_empty());
        }
    }

    #[test]
    fn electric_orb_oscillates_and_launches() {
        // Subtype 1 horizontal oscillator (osc3).
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_ELECTRIC_ORB, 1000, 1000, 1).unwrap();
        let mut ctx = ctx_at(2000, 1000);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        ctx.osc[3] = 48;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        assert_eq!(mgr.get(idx).unwrap().x_px(), 952);
        // Subtype 3 launches right at $600 when Sonic
        // is 192+ px to its right in the y band.
        let mut mgr2 = ObjectManager::new();
        let idx2 = mgr2.spawn(ID_ELECTRIC_ORB, 1000, 1000, 3).unwrap();
        let mut ctx2 = ctx_at(1300, 1000);
        ctx2.camera_x = 900;
        ctx2.camera_y = 900;
        let mut ev2: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr2, &ctx2, &mut ev2);
        update_objects(&mut mgr2, &ctx2, &mut ev2);
        let o2 = mgr2.get(idx2).unwrap();
        assert_eq!(o2.xvel, 0x600);
        assert!(o2.x_px() > 1000);
    }

    #[test]
    fn sliding_block_button_and_vertical_cycle() {
        // Subtype $88: frame0, button 8, type 1 slide.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_SLIDING_BLOCK, 1000, 1000, 0x88).unwrap();
        let o = mgr.get(idx).unwrap();
        assert_eq!((o.width, o.height, o.extra[4]), (64, 12, 128));
        let mut ctx = ctx_at(2000, 1000);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        assert_eq!(mgr.get(idx).unwrap().x_px(), 1000);
        ctx.buttons = 1u16 << 8;
        for _ in 0..10 {
            update_objects(&mut mgr, &ctx, &mut events);
        }
        assert_eq!(mgr.get(idx).unwrap().x_px(), 980);
        // Subtype $13: type 3 vertical, travel 56.
        let mut mgr2 = ObjectManager::new();
        let idx2 = mgr2.spawn(ID_SLIDING_BLOCK, 1000, 1000, 0x13).unwrap();
        let mut ctx2 = ctx_at(2000, 1000);
        ctx2.camera_x = 900;
        ctx2.camera_y = 900;
        let mut ev2: Vec<ObjEvent> = Vec::new();
        for _ in 0..20 {
            update_objects(&mut mgr2, &ctx2, &mut ev2);
        }
        assert!(mgr2.get(idx2).unwrap().y_px() > 1000);
    }

    #[test]
    fn flame_jet_and_spark_hurt_only_at_peak() {
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_FLAME_JET, 1000, 1000, 0x43).unwrap();
        let mut ctx = ctx_at(1000, 1010);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        let mut events: Vec<ObjEvent> = Vec::new();
        let mut hurt_frames = 0;
        let mut total = 0;
        for f in 0..400u64 {
            ctx.frame = f;
            events.clear();
            update_objects(&mut mgr, &ctx, &mut events);
            total += 1;
            for e in events.iter() {
                if let ObjEvent::Hurt { .. } = e {
                    hurt_frames += 1;
                    assert_eq!(mgr.get(idx).unwrap().frame, 10);
                }
            }
        }
        assert!(hurt_frames > 0 && hurt_frames < total / 2);
        // Spark subtype 8: period 128, hurt frame 4
        // at phases 6-8 only.
        let mut mgr2 = ObjectManager::new();
        mgr2.spawn(ID_ELECTRIC_SPARK, 1000, 1000, 8);
        let mut ctx2 = ctx_at(1000, 1005);
        ctx2.camera_x = 900;
        ctx2.camera_y = 900;
        let mut ev2: Vec<ObjEvent> = Vec::new();
        let mut hurt_at: Vec<u64> = Vec::new();
        for f in 0..128u64 {
            ctx2.frame = f;
            ev2.clear();
            update_objects(&mut mgr2, &ctx2, &mut ev2);
            for e in ev2.iter() {
                if let ObjEvent::Hurt { .. } = e {
                    hurt_at.push(f);
                }
            }
        }
        assert_eq!(hurt_at, vec![6, 7, 8]);
    }

    #[test]
    fn waypoint_platform_chain_spawns_and_moves() {
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_WAYPOINT_PLATFORM, 3712, 896, 0x80);
        let mut ctx = ctx_at(3604, 800);
        ctx.camera_x = 3400;
        ctx.camera_y = 700;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        // Spawner deleted, 8 platforms remain.
        assert_eq!(mgr.active_count(), 8);
        let mut first = None;
        for i in 0..MAX_OBJECTS {
            if let Some(o) = mgr.get(i) {
                if o.subtype == 0 {
                    first = Some((o.x_px(), o.y_px()));
                }
            }
        }
        assert_eq!(first, Some((3604, 880)));
        // Platforms move along the path.
        for _ in 0..30 {
            update_objects(&mut mgr, &ctx, &mut events);
        }
        let mut moved = false;
        for i in 0..MAX_OBJECTS {
            if let Some(o) = mgr.get(i) {
                if o.subtype == 0 && o.x_px() > 3604 {
                    moved = true;
                }
            }
        }
        assert!(moved);
        // Spawner subtype $80+group: SBZ1 group 4
        // (7040,1536 s$84) and group 5 (7296,1408
        // s$85) chains start at their ROM table
        // corners, not group 0's (3604,880).
        for (subtype, child, corner) in [
            (0x84u8, 0x40u8, (6932, 1648)),
            (0x85, 0x50, (7188, 1504)),
        ] {
            let mut mgr = ObjectManager::new();
            mgr.spawn(ID_WAYPOINT_PLATFORM, 7040, 1536, subtype);
            let mut ctx = ctx_at(corner.0, corner.1 - 32);
            ctx.camera_x = corner.0 - 160;
            ctx.camera_y = corner.1 - 96;
            let mut events: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut events);
            assert_eq!(mgr.active_count(), 8);
            let mut first = None;
            for i in 0..MAX_OBJECTS {
                if let Some(o) = mgr.get(i) {
                    if o.subtype == child {
                        first = Some((o.x_px(), o.y_px()));
                    }
                }
            }
            assert_eq!(first, Some(corner));
        }
    }

    #[test]
    fn push_block_pushes_and_falls() {
        // ROM $BED2: s$00 solid half-width base 1,
        // s$81 base 16, top y-17; grounded player
        // pushing the side moves it 1 px/frame;
        // unsupported it falls with gravity $18.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_PUSH_BLOCK, 1296, 1168, 0).unwrap();
        let o = mgr.get(idx).unwrap();
        assert_eq!((o.width, o.height), (1, 17));
        if let Some(o) = mgr.get_mut(idx) {
            o.extra[4] = 512;
            o.extra[5] = 512;
            o.extra[6] = 0;
        }
        // Player west of the block, grounded, moving east.
        let mut ctx = ctx_at(1296 - 11, 1168);
        ctx.player_xvel = 0x100;
        let mut events: Vec<ObjEvent> = Vec::new();
        for _ in 0..10 {
            ctx.player_x += 1;
            update_objects(&mut mgr, &ctx, &mut events);
        }
        assert_eq!(mgr.get(idx).unwrap().x_px(), 1306);
        // At the exact pin distance (dx = -(width+11))
        // pushing still advances 1 px/frame: the
        // pixel-truncated player_x hides the fraction
        // that keeps ROM overlap true. Before the
        // inclusive side-hit fix this stalled (MZ2 pit
        // block 736->739 in ~240 frames, then death).
        for _ in 0..10 {
            ctx.player_x = mgr.get(idx).unwrap().x_px() - 12;
            update_objects(&mut mgr, &ctx, &mut events);
        }
        assert_eq!(mgr.get(idx).unwrap().x_px(), 1316);
        // Unsupported: falls and lands on the floor probe.
        if let Some(o) = mgr.get_mut(idx) {
            o.extra[6] = 8;
        }
        ctx.player_x = 1000;
        ctx.player_xvel = 0;
        for _ in 0..30 {
            update_objects(&mut mgr, &ctx, &mut events);
            if let Some(o) = mgr.get_mut(idx) {
                o.extra[6] = (1176 - o.y_px()).max(0) as i16;
            }
        }
        assert_eq!(mgr.get(idx).unwrap().y_px(), 1176);
        // Wide subtype.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_PUSH_BLOCK, 736, 1360, 0x81).unwrap();
        assert_eq!(mgr.get(idx).unwrap().width, 16);
    }

    #[test]
    fn lz_conveyor_spawner_and_platform_loop() {
        // ROM $1233C: LZ2 group $82 spawns 8 platforms
        // looping (3362,1154)-(3502,1502).
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_CONVEYOR, 3432, 1152, 0x82);
        let mut ctx = ctx_at(3362, 1100);
        ctx.camera_x = 3200;
        ctx.camera_y = 1000;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        assert_eq!(mgr.active_count(), 8);
        let mut west = None;
        for i in 0..MAX_OBJECTS {
            if let Some(o) = mgr.get(i) {
                if o.subtype == 0x21 && o.y_px() == 1155 {
                    west = Some((o.x_px(), o.y_px()));
                }
            }
        }
        assert_eq!(west, Some((3362, 1155)));
        for _ in 0..60 {
            update_objects(&mut mgr, &ctx, &mut events);
        }
        let mut moved = false;
        for i in 0..MAX_OBJECTS {
            if let Some(o) = mgr.get(i) {
                if o.subtype == 0x21 && o.y_px() > 1200 {
                    moved = true;
                }
            }
        }
        assert!(moved);
    }

    #[test]
    fn shield_stars_follow_trail_and_zone_art_variants() {
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_SHIELD, 1000, 1000, 2).unwrap();
        let mut ctx = ctx_at(1000, 1000);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        ctx.player_invincible = true;
        let mut events: Vec<ObjEvent> = Vec::new();
        // Walk right, building the trail.
        for f in 0..40i32 {
            ctx.player_x = 1000 + f * 4;
            ctx.frame = f as u64;
            update_objects(&mut mgr, &ctx, &mut events);
        }
        let o = mgr.get(idx).unwrap();
        // Star 2 trails Sonic by ~7-12 entries.
        assert!(o.x_px() < ctx.player_x - 20);
        assert!(o.x_px() > ctx.player_x - 60);
        ctx.player_invincible = false;
        update_objects(&mut mgr, &ctx, &mut events);
        assert!(mgr.get(idx).is_none());
        // $52/$57 zone art selection.
        let mut mgr2 = ObjectManager::new();
        let b = mgr2.spawn(ID_MOVING_BLOCK_52, 1000, 1000, 0x28).unwrap();
        let sp = mgr2.spawn(ID_SPOKE_PLATFORM, 1200, 1000, 0x54).unwrap();
        let mut ctx2 = ctx_at(2000, 1000);
        ctx2.camera_x = 900;
        ctx2.camera_y = 900;
        ctx2.zone = 5; // SBZ
        let mut ev2: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr2, &ctx2, &mut ev2);
        assert_eq!(mgr2.get(b).unwrap().gfx_word, 0x22C0);
        assert_eq!(mgr2.get(sp).unwrap().map_off, 0x10956);
        ctx2.zone = 1; // LZ
        update_objects(&mut mgr2, &ctx2, &mut ev2);
        assert_eq!(mgr2.get(b).unwrap().map_off, 0x100A0);
        assert_eq!(mgr2.get(b).unwrap().gfx_word, 0x43BC);
        assert_eq!(mgr2.get(sp).unwrap().map_off, 0x1095E);
        assert_eq!(mgr2.get(sp).unwrap().gfx_word, 0x0310);
    }

    #[test]
    fn object_names() {
        assert_eq!(object_name(ID_RING), "Ring");
        assert_eq!(object_name(ID_MONITOR), "Monitor");
        assert_eq!(object_name(ID_SPRING), "Spring");
        assert_eq!(object_name(ID_LAMPPOST), "Lamppost");
        assert_eq!(object_name(0xFF), "unknown");
    }

    #[test]
    fn despawn_far_from_camera() {
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_MOTOBUG, 100, 100, 0);
        let mut ctx = ctx_at(5000, 100);
        ctx.camera_x = 5000;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        assert_eq!(mgr.active_count(), 0);
    }
}

// --- dev-tools Clone impls (Task B planner) ---
// Manual impls (no derive in the guest), cfg-gated:
// the shipped guest build never enables dev-tools,
// so these do not exist in the package. They let the
// dev harness clone engine state for lookahead search.
#[cfg(feature = "dev-tools")]
impl Clone for Object {
    fn clone(&self) -> Object {
        Object {
            id: self.id.clone(),
            routine: self.routine.clone(),
            routine2: self.routine2.clone(),
            x: self.x.clone(),
            y: self.y.clone(),
            xvel: self.xvel.clone(),
            yvel: self.yvel.clone(),
            width: self.width.clone(),
            height: self.height.clone(),
            priority: self.priority.clone(),
            frame: self.frame.clone(),
            anim: self.anim.clone(),
            anim_frame: self.anim_frame.clone(),
            anim_time: self.anim_time.clone(),
            status: self.status.clone(),
            angle: self.angle.clone(),
            subtype: self.subtype.clone(),
            respawn_idx: self.respawn_idx.clone(),
            timer: self.timer.clone(),
            extra: self.extra.clone(),
            alive: self.alive.clone(),
            render_flip_x: self.render_flip_x.clone(),
            render_flip_y: self.render_flip_y.clone(),
            tile_base: self.tile_base.clone(),
            palette: self.palette.clone(),
            map_off: self.map_off.clone(),
            gfx_word: self.gfx_word.clone(),
            standing: self.standing.clone(),
            dx: self.dx.clone(),
            dy: self.dy.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for ObjectManager {
    fn clone(&self) -> ObjectManager {
        ObjectManager {
            slots: self.slots.clone(),
            buttons: self.buttons,
            button_timers: self.button_timers,
            trail: self.trail,
            trail_len: self.trail_len,
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for SpritePiece {
    fn clone(&self) -> SpritePiece {
        SpritePiece {
            y: self.y.clone(),
            width_tiles: self.width_tiles.clone(),
            height_tiles: self.height_tiles.clone(),
            tile: self.tile.clone(),
            x: self.x.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for SpriteFrame {
    fn clone(&self) -> SpriteFrame {
        SpriteFrame {
            pieces: self.pieces.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for AnimScript {
    fn clone(&self) -> AnimScript {
        AnimScript {
            speed: self.speed.clone(),
            frames: self.frames.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for RespawnTable {
    fn clone(&self) -> RespawnTable {
        RespawnTable {
            remembered: self.remembered.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for ObjCtx {
    fn clone(&self) -> ObjCtx {
        ObjCtx {
            player_x: self.player_x.clone(),
            player_y: self.player_y.clone(),
            player_rolling: self.player_rolling.clone(),
            player_jumping: self.player_jumping.clone(),
            player_yvel: self.player_yvel.clone(),
            player_yvel_now: self.player_yvel_now.clone(),
            player_dead: self.player_dead.clone(),
            frame: self.frame.clone(),
            camera_x: self.camera_x.clone(),
            camera_y: self.camera_y.clone(),
            player_xvel: self.player_xvel.clone(),
            player_rings: self.player_rings.clone(),
            player_invincible: self.player_invincible.clone(),
            player_shield: self.player_shield.clone(),
            boss_defeated: self.boss_defeated.clone(),
            osc: self.osc.clone(),
            player_gsp: self.player_gsp,
            player_airborne: self.player_airborne,
            player_teleporting: self.player_teleporting,
            zone: self.zone,
            buttons: self.buttons,
            trail: self.trail,
            trail_len: self.trail_len,
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for SpawnReq {
    fn clone(&self) -> SpawnReq {
        SpawnReq {
            id: self.id.clone(),
            x: self.x.clone(),
            y: self.y.clone(),
            subtype: self.subtype.clone(),
            xvel: self.xvel.clone(),
            yvel: self.yvel.clone(),
            extra0: self.extra0.clone(),
            extra1: self.extra1.clone(),
            extra2: self.extra2.clone(),
            extra3: self.extra3.clone(),
            extra4: self.extra4.clone(),
            extra5: self.extra5.clone(),
            extra6: self.extra6.clone(),
            extra7: self.extra7.clone(),
            routine: self.routine,
            anim: self.anim,
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for ObjEvent {
    fn clone(&self) -> ObjEvent {
        match self {
            ObjEvent::RingCollected => ObjEvent::RingCollected,
            ObjEvent::MonitorBroken(v) => ObjEvent::MonitorBroken(*v),
            ObjEvent::Hurt { source_x, spikes } => ObjEvent::Hurt { source_x: *source_x, spikes: *spikes },
            ObjEvent::SpringBounce { vx, vy, push_x, push_y, bumper } => ObjEvent::SpringBounce { vx: *vx, vy: *vy, push_x: *push_x, push_y: *push_y, bumper: *bumper },
            ObjEvent::EnemyDestroyed { points, x, y } => ObjEvent::EnemyDestroyed { points: *points, x: *x, y: *y },
            ObjEvent::Checkpoint { x, y } => ObjEvent::Checkpoint { x: *x, y: *y },
            ObjEvent::SignpostPassed => ObjEvent::SignpostPassed,
            ObjEvent::GiantRingEntered => ObjEvent::GiantRingEntered,
            ObjEvent::CapsuleOpened => ObjEvent::CapsuleOpened,
            ObjEvent::BossDefeated => ObjEvent::BossDefeated,
            ObjEvent::PlayerBounce { vy } => ObjEvent::PlayerBounce { vy: *vy },
            ObjEvent::PlayerLaunch { vx, vy } => ObjEvent::PlayerLaunch { vx: *vx, vy: *vy },
            ObjEvent::ExtraLife => ObjEvent::ExtraLife,
            ObjEvent::ShieldGained => ObjEvent::ShieldGained,
            ObjEvent::InvincibilityGained => ObjEvent::InvincibilityGained,
            ObjEvent::SpeedShoesGained => ObjEvent::SpeedShoesGained,
            ObjEvent::RingsBonus(v) => ObjEvent::RingsBonus(*v),
            ObjEvent::PlatformStand { dx, dy, top_y } => ObjEvent::PlatformStand { dx: *dx, dy: *dy, top_y: *top_y },
            ObjEvent::AirBubble => ObjEvent::AirBubble,
            ObjEvent::ButtonPressed(v) => ObjEvent::ButtonPressed(*v),
            ObjEvent::Teleport { subtype, x, y } => ObjEvent::Teleport { subtype: *subtype, x: *x, y: *y },
            ObjEvent::Push { vx, vy } => ObjEvent::Push { vx: *vx, vy: *vy },
            ObjEvent::BossHit { hits_left } => ObjEvent::BossHit { hits_left: *hits_left },
            ObjEvent::SideHit { push_x } => ObjEvent::SideHit { push_x: *push_x },
            ObjEvent::SidePush { push_x } => ObjEvent::SidePush { push_x: *push_x },
            ObjEvent::GroundSpeedClamp { min, max } => ObjEvent::GroundSpeedClamp { min: *min, max: *max },
        }
    }
}
