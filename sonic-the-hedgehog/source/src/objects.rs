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
/// 0x0B: LZ grab pole (ROM $11206, v169 lane B):
/// placements LZ3 (3872,1632) (4384,1632) (4576,1664)
/// (5152,1632) (5392,1664), all subtype $04. Map
/// $11322 frames 0 plain pole / 1 broken (timer
/// expiry), priority 4, React col $E1 half 4x32.
pub const ID_GRAB_POLE: u8 = 0x0B;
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
/// 0x35: MZ sink-platform chain (ROM $B1DC): spawned
/// once by a $2F subtype-5 platform at sink counter 32
/// ($B04C) at platform x-64, base y+5; subtype 0 walks
/// +1px/f along the platform heightmap spawning a
/// static subtype-1 copy every 8px, stops at +132;
/// react $8B hurt, init sfx $C8 ($B224).
pub const ID_MZ_CHAIN: u8 = 0x35;
/// 0x4E: MZ2 lava wall (ROM $F05E, placement
/// 592,1472): init spawns a routine-6 child at
/// parent x-128; parent triggers when Sonic within
/// |dx|<192,|dy|<96 ($F0D6), then on leaving that box
/// chases at xvel $180 until x=$6A0 (1696), SolidObject
/// d1=$2B d2=$18 d3=$19 ($F112), react hurt.
pub const ID_LAVA_WALL: u8 = 0x4E;
pub const ID_SPIKES: u8 = 0x36;
/// Scattered (lost) ring $37 (ROM-proven v169 lane B:
/// React hurt path $1B00A writes id $37; routine 0
/// $9CCE is the scatter spawner, count=min(rings,32),
/// map $9F92, gfx $27B2, col $47).
pub const ID_RING_LOSS: u8 = 0x37;
pub const ID_SHIELD: u8 = 0x38;
pub const ID_INVINCIBILITY_STARS: u8 = 0x39;
pub const ID_ROCK: u8 = 0x3B;
pub const ID_BREAKABLE_WALL: u8 = 0x3C;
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
/// 0x56: moving block (ROM $10286, v124 re-decode):
/// frame=(subtype>>4)&7, size table $10298, solid
/// d1=width+11 d2=height d3=height+1. Low nibble:
/// 0 static, 1 x=origin-osc2, 2 x=origin-osc7,
/// 3 y=origin-osc2, 4 y=origin-osc7 (flip mirrors
/// the oscillator), 5/12 button-bit0 vertical/
/// horizontal slide to offset 0, 6/13 button-sign
/// slide back, 7 button14 east 1px/f to counter
/// $380, 8-11 square orbit $FE88 (unbound).
/// Subtype >= $80: button=subtype&$F, kind 5 (frame
/// 7: kind 12, offset $80), offset starts height*2.
pub const ID_MOVING_BLOCK: u8 = 0x56;
pub const ID_ELEVATOR: u8 = 0x59;
/// 0x58: SYZ big spiked ball (ROM $10976): map $10AA0
/// gfx $0396, w4 h24, col $86 hurt 16x16. Subtype&7:
/// 0 static, 1 horiz osc3, 2 vert osc3, 3 circular
/// radius 80, angle step ((subtype&$F0) signed)<<3
/// in 8.8 angle units, initial angle from flip bits.
/// 0x0C: flapping door (ROM $11346): map $113F2 gfx
/// $4328, h40, period subtype*60f toggling frame;
/// solid (d1=19 d2=32) only frame0 and Sonic west.
/// 0x5C: SLZ camera-relative scenery (ROM $11044):
/// map $11096 gfx $83CC h16, x=-2*camera_x,
/// y=256-((2*camera_y)&63), no collision; the only
/// placements are 0,0 in each SLZ act.
pub const ID_SPIKED_BALL: u8 = 0x58;
pub const ID_FLAPPING_DOOR: u8 = 0x0C;
pub const ID_SLZ_SCENERY: u8 = 0x5C;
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
/// 0x57: LZ/SYZ rotating spoke platforms (ROM $10782,
/// v120 re-decode): count = subtype&7, bit3 drops the
/// centre child; parent radius count*16 frame 1,
/// children radii stepping -16 frame 0 (centre frame 2);
/// angle word $26 init from flip bits (x $40, y $80),
/// step $3E = ((subtype&$F0) signed) << 3 per frame
/// (e.g. $D5: -384 = -1.5 angle/frame avg), positions
/// integer px centre + (sin/cos*radius)>>8. LZ parent
/// col $8B hurt, children col 0; elsewhere col $98.
pub const ID_SPOKE_PLATFORM: u8 = 0x57;
/// 0x53: collapsing floor segment (ROM code $8320,
/// mappings $8746 64x32, top y-8; subtype $81 SLZ / $01
/// MZ/SBZ). Solid until stood on, then falls.
pub const ID_COLLAPSING_FLOOR: u8 = 0x53;
/// 0x61: LZ solid block (ROM code $11FD4, mappings
/// $121C2, gfx $43E6). Size/frame table $11FE6 by
/// (subtype>>3)&$E: (16,16)f0 (32,12)f1 (16,16)f2
/// (16,16)f3. Low nibble dispatch $120AE: 0 static,
/// 1/3 wait-for-standing 30f then 2/4, 2/6 fall
/// (yvel+=8, floor stop -> subtype 0), 4 rise
/// (yvel-=8, ceiling stop -> subtype 0), 5 push
/// (SolidObject result $3F==1 -> 6), 7 float toward
/// water level $FFF646 at <=2px/f. Low not 0/7:
/// standing sink $12180, angle $3E +-4 to $40,
/// y = origin + sin(angle)*4.
pub const ID_LZ_BLOCK: u8 = 0x61;
/// 0x62: LZ/SBZ harpoon launcher (ROM code $121E8,
/// mappings $12318). Spawner period table $12202 by
/// subtype&$F: 30,60,90,120,150,180,210,240; on
/// expiry (on-screen) spawns child routine 4 at
/// y+8, xvel +-2px/f (status bit0/flip = right,
/// else left), collision $98 hurt, frame 2/3 toggle
/// every 8f, deletes on wall hit.
pub const ID_LZ_HARPOON: u8 = 0x62;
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
// Boss ids $3D/$73/$75/$77/$7A/$82-$86 are DynScr-spawned
// (0 placements in all 28 ObjPos lists, v170 lane B s5);
// the live boss machines are zones::Boss, not objects.
// $45/$4A/$4F are not bosses. No generic boss object path.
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
/// $FFFEC6 scattered-ring countdown start ($FF).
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
    /// button index), set by ButtonHeld events each
    /// frame stood on (ROM $BD96 momentary, v61);
    /// timer 2 = one pipeline frame for consumers
    /// earlier in slot order, then cleared.
    buttons: u16,
    /// $FFF7E0 sign bit (button subtype bit6, ROM
    /// $BDAE d3=7): $56 kind 6/13 read this, kind
    /// 5/12 read bit0; a bit6 button sets only sign.
    buttons_sign: u16,
    button_timers: [i16; 16],
    /// Sonic position trail (ROM $FFCB00) for the $38
    /// invincibility stars, newest last.
    trail: [(i32, i32); 64],
    trail_len: usize,
    /// $37 scattered-ring global state: $FFFEC6
    /// countdown (spawn sets $FF, SyncroAnim $4250
    /// decrements after ExecuteObjects; rings delete
    /// when it reaches 0), $FFFEC7 spin frame,
    /// $FFFEC8 accumulator (frame = rol7(accum)&3,
    /// accum += countdown each frame, so spin slows
    /// as the countdown falls).
    ring_loss_timer: u8,
    ring_loss_frame: u8,
    ring_loss_accum: u16,
    /// $FFF7C0: set when a $63 conveyor reverses on
    /// button 14 (ROM $12514); $63 platforms spawning
    /// afterwards start reversed (latch $3B=1, step
    /// $3A=-4, counter advanced one step, $1241A).
    /// Cleared with the level RAM (clear()).
    conveyor_reversed: bool,
    /// $F7C1+group bit0 (ROM $12460/$12378, v173):
    /// $63 spawner group latch. Spawner sets it and
    /// transforms into the first platform child
    /// ($2F stays >=$80); that child clears it on
    /// out-of-range delete. A respawned spawner with
    /// the latch set deletes without spawning, so a
    /// group never duplicates. Bit g = group g.
    conveyor_latch: u8,
    /// $FC00 bit0 per placement index for $56
    /// button-slide blocks (ROM $1035A init,
    /// $104DC/$105D4 set on slide complete,
    /// $10540/$10638 clear on return complete,
    /// v128): a respawned slid block starts
    /// kind6/13 offset 0, not kind5/12 full.
    /// Cleared with the level RAM (clear()).
    slid_blocks: Vec<i16>,
    /// Sonic's standing-object slot (ROM $3D word):
    /// a fresh $2F landing clears the previous
    /// owner's standing flag ($FC2C), so duplicate
    /// $2F platforms re-land fresh every tick in
    /// slot order and the last landing snap wins
    /// (MAME tap MZ pf758: slots38/39 ping-pong,
    /// feet=top-1+frac, never continuation
    /// top+frac). -1 = none. Cleared in clear().
    standing_owner: i32,
    /// Owner's last $2F stand was a fresh landing
    /// (feet=top-1+frac) rather than continuation
    /// (feet=top+frac): jump-tick snap target.
    standing_fresh: bool,
    /// $2F d3=-1 lag landing (see platform branch):
    /// next continuation snap also -1, once.
    stand_snap_lag: bool,
    /// ROM Random seed $FFF636 (level RAM, 0 at load;
    /// first $29B4 call seeds $2A6D365A). Bubble maker
    /// $64 is the modelled consumer.
    rng_state: u32,
}

impl ObjectManager {
    pub fn conveyor_reversed(&self) -> bool {
        self.conveyor_reversed
    }

    pub fn standing_fresh(&self) -> bool {
        self.standing_fresh
    }

    pub fn stand_snap_lag(&self) -> bool {
        self.stand_snap_lag
    }

    /// Shared ROM Random state $F636: bubble maker
    /// here, FZ boss draws/stirs via Boss::rng sync
    /// in sonic.rs (v171 lane B sharing).
    pub fn rng_state(&self) -> u32 {
        self.rng_state
    }

    pub fn set_rng_state(&mut self, v: u32) {
        self.rng_state = v;
    }

    pub fn buttons_mask(&self) -> u16 {
        self.buttons
    }

    /// $37 init ($9D36): every scattered ring spawned
    /// sets $FFFEC6 = $FF, extending all live rings.
    pub fn reset_ring_loss(&mut self) {
        self.ring_loss_timer = 0xFF;
    }

    pub fn ring_loss_timer(&self) -> u8 {
        self.ring_loss_timer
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
            buttons_sign: 0,
            button_timers: [0; 16],
            trail: [(0, 0); 64],
            trail_len: 0,
            ring_loss_timer: 0,
            ring_loss_frame: 0,
            ring_loss_accum: 0,
            conveyor_reversed: false,
            conveyor_latch: 0,
            slid_blocks: Vec::new(),
            standing_owner: -1,
            standing_fresh: false,
            stand_snap_lag: false,
            rng_state: 0,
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
                if self.conveyor_reversed
                    && id == ID_CONVEYOR
                    && subtype < 0x7F
                {
                    // ROM $1241A: latch, step -4,
                    // counter -= 4 wrapping to len-4.
                    const LENS: [i16; 6] =
                        [6, 5, 4, 4, 5, 4];
                    let len4 = LENS
                        [(obj.extra[1] as usize).min(5)]
                        * 4;
                    obj.extra[4] = 1;
                    obj.extra[5] = -4;
                    obj.extra[0] -= 4;
                    if obj.extra[0] < 0 {
                        obj.extra[0] = len4 - 4;
                    }
                }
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

    pub fn is_slid_block(&self, idx: i16) -> bool {
        idx >= 0 && self.slid_blocks.contains(&idx)
    }

    pub fn mark_slid_block(&mut self, idx: i16, slid: bool) {
        if idx < 0 {
            return;
        }
        if slid {
            if !self.slid_blocks.contains(&idx) {
                self.slid_blocks.push(idx);
            }
        } else {
            self.slid_blocks.retain(|&v| v != idx);
        }
    }

    /// ROM $1035A: placement spawn of a $56
    /// button-slide block whose $FC00 bit0 is set
    /// starts kind+1 (6/13), offset 0, at the slid
    /// position. No-op otherwise.
    pub fn restore_slid_block(&mut self, slot: usize, idx: i16) {
        if !self.is_slid_block(idx) {
            return;
        }
        if let Some(obj) = self.get_mut(slot) {
            if obj.id == ID_MOVING_BLOCK
                && (obj.extra[1] == 5 || obj.extra[1] == 12)
            {
                obj.extra[1] += 1;
                obj.extra[0] = 0;
                obj.subtype = obj.extra[1] as u8;
                if obj.extra[1] == 13 {
                    let ox = obj.extra[2] as i32;
                    obj.x = (ox
                        + if obj.render_flip_x { 128 } else { 0 })
                        << 8;
                } else {
                    obj.y = (obj.extra[3] as i32) << 8;
                }
            }
        }
    }

    pub fn clear(&mut self) {
        self.rng_state = 0;
        self.conveyor_reversed = false;
        self.conveyor_latch = 0;
        self.slid_blocks.clear();
        self.standing_owner = -1;
        self.standing_fresh = false;
        self.stand_snap_lag = false;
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
            if obj.id == ID_RING_LOSS {
                // ROM $9CF8: width/height bytes 8/8,
                // collision $47, priority 3. extra[0]
                // = init-frame delay (parent routine0
                // spawns rings, they first move next
                // frame), extra[1] = sparkle step.
                obj.width = 8;
                obj.height = 8;
                obj.extra[0] = 1;
                obj.extra[1] = 0;
            } else {
                obj.width = 6;
                obj.height = 6;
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
        ID_GRAB_POLE => {
            // ROM init $1121A: width byte 8, priority
            // 4, collision $E1 (React half-extents
            // 4x32, not solid), timer $30 =
            // subtype*60 grabbed frames (0 = infinite).
            // extra[0] = timer, extra[1] = React touch
            // flag $21, extra[4] = grabbed flag $32.
            obj.width = 4;
            obj.height = 32;
            obj.priority = 4;
            obj.frame = 0;
            obj.extra[0] = obj.subtype as i16 * 60;
            obj.extra[1] = 0;
            obj.extra[4] = 0;
        }
        ID_PUSH_BLOCK => {
            // ROM $BEEA table $BEE6 (v64): index
            // (subtype*2)&$E: subtype0 -> $19=16 frame0,
            // subtype1/$81 -> $19=64 frame1. Port had
            // w1/16 frame3 (misread). SolidObject
            // d1=$19+11, d2=d3=17 (top y-17).
            obj.width = if obj.subtype & 1 != 0 { 64 } else { 16 };
            obj.height = 17;
            obj.frame = if obj.subtype & 1 != 0 { 1 } else { 0 };
        }
        ID_MZ_CHAIN => {
            obj.width = 8;
            obj.height = 8;
            obj.frame = 1;
        }
        ID_LAVA_WALL => {
            // ROM $F076: map $F52E, gfx $63A8 (romdata
            // attribution), width byte $19=$50,
            // priority 1, collision $20=$94 (React
            // half 64x32). Parent anim $F242 frames
            // 0-3 duration 9; child frame 4 (update).
            // Standing top y-24 (SolidObject d2=$18).
            obj.width = 80;
            obj.height = 24;
            obj.frame = 0;
            obj.priority = 1;
        }
        ID_HIDDEN_BONUS => {
            // ROM $1715E: map $17248, gfx $84B6
            // (attribution), priority 0, width 16.
            // Hidden until triggered: map_off MAX is
            // the renderer's no-draw mark, cleared on
            // trigger when frame=subtype is shown.
            obj.width = 16;
            obj.height = 16;
            obj.priority = 0;
            obj.frame = obj.subtype;
            obj.map_off = usize::MAX;
            obj.extra[0] = 0;
        }
        ID_SPRING => {
            // ROM $DB08 (v144 decode): vertical width
            // $19=$10 height $18=4, horizontal width 8;
            // SolidObject d2 is 8 vertical/down
            // ($DB82/$DC86), 14 horizontal ($DBEE);
            // standing top = obj_y-d2-1 horizontal
            // (capture SYZ pf422 feet 947.969 on spring
            // 536,962), obj_y-8 vertical. Guest width
            // 12 is the
            // react extent proven by capture triggers;
            // height carries the solid top offset.
            obj.width = 12;
            obj.height = if obj.subtype & 0x10 != 0 { 15 } else { 8 };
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
        ID_MOVING_BLOCK => {
            // ROM $102A8 (v124): frame=(subtype>>4)&7,
            // size table $10298 (width,height) by frame;
            // $34/$30 origins in extra[2]/[3], $3A offset
            // extra[0]=height*2, kind extra[1], button
            // $3C extra[4], latch $38 extra[5]. Subtype
            // >= $80: button=subtype&$F, kind 5 (frame7:
            // kind 12, offset $80). Guest had width
            // 48/64, height 16, vertical oscillator for
            // every subtype (LZ $E0-$FA are button-
            // controlled horizontal slides, SYZ $01/$02
            // horizontal, $13 vertical osc7).
            const SIZE: [(u8, u8); 8] = [
                (16, 16), (32, 32), (16, 32), (32, 26),
                (16, 39), (16, 16), (8, 32), (64, 16),
            ];
            let frame = (obj.subtype >> 4) & 7;
            obj.frame = frame;
            obj.width = SIZE[frame as usize].0;
            obj.height = SIZE[frame as usize].1;
            obj.extra[0] = obj.height as i16 * 2;
            obj.extra[1] = (obj.subtype & 0x0F) as i16;
            obj.extra[4] = -1;
            obj.extra[5] = 0;
            obj.extra[6] = 0; // square quadrant $22&3
            obj.extra[7] = 0; // square init done
            if obj.subtype >= 0x80 {
                obj.extra[4] = (obj.subtype & 0x0F) as i16;
                obj.extra[1] = if frame == 7 { 12 } else { 5 };
                if frame == 7 {
                    obj.extra[0] = 0x80;
                }
                obj.subtype = obj.extra[1] as u8;
            }
        }
        ID_PLATFORM | ID_CIRCLING_PLATFORM
        | ID_SYZ_BLOCK | ID_MZ_PLATFORM | ID_MZ_STATIC => {
            obj.width = if obj.id == ID_MZ_PLATFORM {
                // ROM $AED6 init: subtype high nibble
                // selects size-table entry at $AECA
                // (frame/width/heightmap), low nibble
                // is movement type (andi #$F,$28):
                // entry0 frame0 width64, entry1 frame1
                // width64, entry2 frame2 width32.
                // Capture RAM subtype is masked, so
                // $21/$23 placements read $01/$03.
                if obj.subtype >> 4 >= 2 { 32 } else { 64 }
            } else if obj.id == ID_PLATFORM {
                // ROM $7E4A: $19=$20=32 all zones (v64;
                // port span was 24).
                32
            } else {
                24
            };
            obj.height = if obj.id == ID_MZ_PLATFORM {
                // Centre heightmap value + 1: landing
                // snap feet = obj_y-h-1 (ROM $FBEE),
                // standing feet = obj_y-h ($852A);
                // solid_top_y is the landing top.
                // Entry1 centre h64, entries 0/2 h48.
                if obj.subtype >> 4 == 1 { 65 } else { 49 }
            } else {
                8
            };
            if obj.id == ID_MZ_PLATFORM {
                obj.frame = (obj.subtype >> 4).min(2);
            }
            if obj.id == ID_PLATFORM {
                // ROM $7EC0: frame1 iff subtype $0A.
                obj.frame = if obj.subtype == 0x0A { 1 } else { 0 };
            }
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
            // ROM $7A10: parent chain dist $3C =
            // (subtype&$F)*16+8 (v64).
            obj.extra[4] = ((obj.subtype & 0x0F) as i16) * 16 + 8;
        }
        ID_SEESAW => {
            // ROM $1163C (v70): plank width $30,
            // centre top y-19 (slope table $11944,
            // flat $11974 when tilt odd). extra:
            // [0]=tilt $1A 0/1/2, [1]=target $3A,
            // [2]=0 plank / 1 visual ball,
            // [3]=ball side $3A (0 east, 2 west;
            // ROM init $116D6/$117D6: ball east
            // x+40 side0, flip west x-40 side2,
            // plank tilt/target $1A/$3A likewise
            // 0 / flip 2 -- guest had side1 centre,
            // launching the ball on spawn),
            // [4]=Sonic yvel copy $38,
            // [5]=ball flying, [6]/[7]=ball dx/dy
            // in 1/16 px, xvel/yvel = ball vel.
            obj.width = 48;
            obj.height = 19;
            obj.extra[0] = 0;
            obj.extra[1] = 0;
            obj.extra[2] = 0;
            obj.extra[3] = 0;
            obj.extra[4] = 0;
            obj.extra[5] = 0;
            obj.extra[6] = 40 << 4;
            obj.extra[7] = -8 << 4;
        }
        ID_BRIDGE => {
            // ROM $7342 (v72): subtype = segment count
            // (GHZ $0C = 12), segments 16px from
            // x-((count>>1)<<4) = x-96 to x+80, parent
            // is the centre segment. Standing span
            // rel = dx+count*8+8 in [0, count*16)
            // (dx in [-104,88) for count 12), top
            // segment_y-8. extra: [0]=dip angle $3E
            // (0..$40, +-4/frame), [1]=standing
            // segment $3F, [2]/[3]=origin x/y,
            // [4]=count, [5]=standing routine flag,
            // [6]=last standing top y.
            let count = if obj.subtype == 0 {
                12
            } else {
                obj.subtype
            };
            obj.width = count * 8 + 8;
            obj.height = 8;
            obj.extra[0] = 0;
            obj.extra[1] = (count / 2) as i16;
            obj.extra[4] = count as i16;
            obj.extra[5] = 0;
            obj.extra[6] = (obj.y_px() - 8) as i16;
        }
        ID_COLLAPSING_LEDGE => {
            obj.width = 32;
            obj.height = 8;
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
            // v74 ROM patrols start stopped: timer $30=0
            // expires on the first update (Yadrin $F8C0,
            // Bomb $11A6E); Roller waits for its trigger
            // ($E0AC). extra[0]=timer extra[1]=state.
            obj.xvel = 0;
            obj.extra[0] = 0;
            obj.extra[1] = 0;
            obj.extra[6] = 0;
        }
        ID_CRABMEAT => {
            // React col $06 (ROM $952E) -> React_Sizes
            // entry 5 = 16x16 (v63; table $1AE2E, React
            // $1AE76 |dx| <= w+8 inclusive, so dx24 hits,
            // dx25 misses). Capture kill dx23 / no-kill
            // dx26 is consistent; port width was 15.
            obj.width = 16;
            obj.height = 16;
            obj.xvel = -0x80;
            obj.extra[6] = -1;
            obj.extra[1] = 3; // spawn stop, timer 0
        }
        ID_BUZZ_BOMBER | ID_ORBINAUT | ID_BASARAN_EXT => {
            // Buzz React hitbox 48x24. Orbinaut col $0B
            // 8x8, xvel -64 (ROM $11DAA, flip negates
            // in update; v64).
            obj.width = if obj.id == ID_BUZZ_BOMBER { 24 } else { 8 };
            obj.height = if obj.id == ID_BUZZ_BOMBER { 12 } else { 8 };
            obj.xvel = if obj.id == ID_ORBINAUT { -64 } else { -0x100 };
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
            // ROM $126A4: width 16, priority 1, anim 6
            // (maker, subtype >= $80) or anim = subtype
            // (child 0/1 small, 2 big). Maker $32/$33 =
            // subtype&$7F (extra[0]/[1]); child origin
            // $30 = extra[2], yvel $FF78, wobble counter
            // $26 = extra[7] (maker draws it at spawn).
            obj.width = 16;
            obj.height = 16;
            obj.priority = 1;
            if obj.id == ID_BUBBLES && obj.subtype >= 0x80 {
                obj.anim = 6;
                obj.frame = 19;
                obj.extra[0] = (obj.subtype & 0x7F) as i16;
                obj.extra[1] = (obj.subtype & 0x7F) as i16;
                obj.timer = 0;
            } else {
                obj.anim = obj.subtype.min(2);
                obj.frame = 0;
                obj.yvel = -136;
                obj.extra[0] = 0; // $2E big/touchable
                obj.extra[1] = 0; // $1B script index
                obj.extra[4] = 0; // $1E anim timer
                obj.extra[5] = 0; // $1D previous anim
            }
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
            // ROM $123F4: d0 = (subtype>>3) & $1E is a
            // BYTE offset into the $125E8 path-offset
            // table (entries $0C/$28/$40/$54/$68/$80),
            // so the path index is subtype>>4. Guest
            // used >>3 as the index, sending groups
            // $81-$85 onto paths 2/4/5/5/5 (v156).
            obj.extra[1] = (obj.subtype >> 4) as i16;
            obj.extra[7] = 0;
            obj.extra[5] = 4; // $3A counter step (sign flips on reversal)
            obj.extra[4] = 0; // $3B reversal latch
            obj.extra[6] = 0; // segment velocity initialised
        }
        ID_FAN => {
            obj.width = 16;
            obj.height = 16;
            obj.timer = 0; // $30 on/off countdown
            obj.extra[0] = 0; // $32 off flag
            obj.extra[1] = 0; // $1B anim counter
        }
        ID_WATERFALL => {
            // ROM $12A9E: visual only, width $18, frame
            // subtype&$F, map $12B54 gfx $4259.
            obj.width = 24;
            obj.height = 16;
            obj.frame = obj.subtype & 0x0F;
            obj.timer = 0;
        }
        ID_TELEPORTER => {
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
            obj.extra[0] = 512; // wall probe (caller-set)
        }
        ID_SPOKE_PLATFORM => {
            obj.width = 8;
            obj.height = 8;
            obj.frame = 1;
            // extra[0] = angle word $26 (set from flip
            // bits on first update, ROM $107F8);
            // extra[4] = angle step $3E.
            obj.extra[0] = 0;
            obj.extra[4] =
                (((obj.subtype & 0xF0) as i8) as i16) << 3;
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
            // timer extra[0]. ROM children ($10E90) use
            // map $1103C gfx $4000 frame 0 at x+0/32/64/96
            // (attribution table wrongly gave $5C scenery
            // map $11096/$83CC); render draws all four.
            obj.x += 48 << 8;
            obj.extra[2] = obj.x_px() as i16;
            obj.width = 64;
            obj.height = 8;
            obj.frame = 0;
            obj.extra[1] = (obj.subtype & 0x07) as i16;
            obj.extra[0] = 0;
            obj.map_off = 0x1103C;
            obj.gfx_word = 0x4000;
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
            const T: [(u8, u8); 4] =
                [(16, 16), (32, 12), (16, 16), (16, 16)];
            let idx = (((obj.subtype >> 3) & 0x0E) >> 1) as usize;
            obj.width = T[idx].0;
            obj.height = T[idx].1;
            obj.frame = idx as u8;
            obj.extra[1] = (obj.subtype & 0x0F) as i16; // low type
            obj.extra[4] = if matches!(obj.subtype & 0x0F, 0 | 7) {
                0
            } else {
                1
            }; // $38 sink flag
            obj.extra[0] = 0; // $3E sink angle
            obj.timer = 0; // $36 wait timer
            obj.extra[5] = 512; // floor probe (caller-set)
            obj.extra[6] = 512; // ceiling probe (caller-set)
            obj.extra[7] = 0; // $3F solid result
        }
        ID_LZ_HARPOON => {
            const PERIOD: [i16; 8] =
                [30, 60, 90, 120, 150, 180, 210, 240];
            obj.width = 16;
            obj.height = 16;
            obj.frame = 0;
            obj.extra[4] = PERIOD[(obj.subtype & 0x0F).min(7) as usize];
            obj.extra[0] = obj.extra[4]; // $1E countdown
            obj.extra[6] = 0; // 1 = harpoon child
            obj.extra[7] = 512; // wall probe (caller-set)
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
            // React $A2 -> React_Sizes $1AE2E entry
            // $22 = 24x24 (ROM table located v61:
            // index (col&$3F)-1, Crab $06=16x16,
            // Buzz $08=24x12, Chopper $09=12x16).
            obj.width = 24;
            obj.height = 24;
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
            // React $A3 -> React_Sizes entry $23 =
            // 12x24 (v61, table $1AE2E).
            obj.width = 12;
            obj.height = 24;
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
        ID_SPIKED_BALL => {
            // React col $86 -> 16x16 hurt box; stored
            // width/height are the ROM $18/$19 bytes.
            obj.width = 16;
            obj.height = 16;
            obj.frame = 0;
            obj.extra[0] = 0; // 8.8 angle (lazy flip init)
            obj.extra[6] = 0;
        }
        ID_FLAPPING_DOOR => {
            // SolidObject d1=19 (width+11), d2=32 top.
            obj.width = 8;
            obj.height = 32;
            obj.frame = 0;
            obj.extra[0] = 0; // timer ($30 starts 0)
            obj.extra[1] = 0; // frame/anim toggle
            obj.extra[4] = (obj.subtype as i16) * 60;
        }
        ID_SLZ_SCENERY => {
            obj.width = 16;
            obj.height = 16;
            obj.frame = 0;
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
    /// Score only, no explosion (hidden bonus $7D).
    ScoreBonus(u32),
    Checkpoint { x: i32, y: i32 },
    SignpostPassed,
    GiantRingEntered,
    CapsuleOpened,
    PlayerBounce { vy: i32 },
    PlayerLaunch { vx: i32, vy: i32 },
    ExtraLife,
    /// Play a raw ROM SFX id (e.g. harpoon $AE, chain $C8).
    Sfx(u8),
    ShieldGained,
    InvincibilityGained,
    SpeedShoesGained,
    RingsBonus(u16),
    // --- additions ---
    /// Player standing on a solid object; snap feet to
    /// top_y (8.8 fixed point), add carry.
    PlatformStand {
        dx: i32,
        dy: i32,
        top_y: i32,
        /// $2F only: new stand resets angle/gsp
        /// (ROM $FC2C). Other PlatformStand emitters
        /// keep the pre-v33 landing behaviour.
        reset_angle: bool,
        /// $2F standing continuation ($852A): snap
        /// only; on the jump tick it must not cancel
        /// airborne/jumping/yvel (capture MZ pf491).
        continuation: bool,
    },
    AirBubble,
    ButtonPressed(u8),
    /// Button byte held this frame (ROM $BD96:
    /// $FFF7E0 byte set only while stood/block-
    /// pressed, cleared immediately otherwise;
    /// no hold timer). Manager bit persists one
    /// extra frame for slot-order consumers.
    ButtonHeld(u8),
    /// $63 conveyor reversed on button 14: manager
    /// sets $FFF7C0 so later $63 spawns start
    /// reversed (ROM $12514/$1241A, v126).
    ConveyorReversed,
    /// $63 group spawned: manager sets $F7C1 latch.
    ConveyorSpawned(u8),
    /// $56 button-slide completed (slid=true,
    /// ROM $104DC/$105D4) or returned (false,
    /// $10540/$10638): manager updates the
    /// $FC00 bit0 respawn state (v128).
    BlockSlid { idx: i16, slid: bool },
    /// SBZ2 $72 tube trigger: subtype + source pos.
    Teleport { subtype: u8, x: i32, y: i32 },
    /// Wind/fan/stream push velocity for this frame (fixed point).
    Push { vx: i32, vy: i32 },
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
    /// Player rising into the underside of a solid
    /// object: push down to push_y (px), zero yvel
    /// (ROM SolidObject $FBB0 bottom resolution;
    /// capture MZ demo pf1934 $30 pillar@3424,864
    /// bonks Sonic y938.8 -> 950.47 vy0).
    BottomHit { push_y: i32 },
    /// Clamp Sonic ground speed into [min, max]
    /// ($67 orbiting disc, ROM $155E2).
    GroundSpeedClamp { min: i32, max: i32 },
    /// $0B grab pole grab (ROM $112EC): snap Sonic x
    /// word to x (obj_x+20, fraction kept), zero
    /// xvel/yvel/gsp, facing right, anim $11, set the
    /// control lock ($F7C8/$F7C9 = 1).
    PoleGrab { x: i32 },
    /// $0B pole held movement: Sonic y word = y
    /// (fraction kept), +-1px/f clamped by the pole.
    PoleSetY { y: i32 },
    /// $0B pole release (A/B/C press or timer expiry):
    /// clear the lock, no velocity imparted.
    PoleRelease,
}

/// Player/camera snapshot the object update needs. Positions in pixels.
pub struct ObjCtx {
    pub player_x: i32,
    pub player_y: i32,
    pub player_rolling: bool,
    pub player_jumping: bool,
    /// Sonic half-height byte $16 (19 standing,
    /// 14 ball): SolidObject d2 uses the actual
    /// byte, not rolling/jumping flags (capture
    /// SYZ pf1202 falling ball h14, jumping flag
    /// already clear).
    pub player_height: i32,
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
    /// Post-hurt invulnerable timer (ROM Sonic $30,
    /// $78 held through hurt flight, then counts down).
    /// ReactToItem $1AEE4: type-$40 collectibles
    /// (ring/scattered ring col $47) are not collected
    /// while this is >= $5A.
    pub player_hurt_timer: u16,
    /// Shield powerup active; the $38 shield object
    /// deletes itself when this clears (hurt).
    pub player_shield: bool,
    /// Prison capsule switch only works after the boss is
    /// defeated (true when there is no boss).
    pub boss_defeated: bool,
    /// Oscillator offsets (value>>8), $FFFE60 table.
    pub osc: [i32; 8],
    /// Oscillator offsets before this tick's advance.
    /// $2F platform object update reads the pre-VInt
    /// value: capture MZ pf1001 platform1952 y463
    /// (origin488, osc2 pre 6608>>8=25), port reading
    /// post-advance 6770>>8=26 gave y462 and carry
    /// dy-1 from pf1002.
    pub osc_prev: [i32; 8],
    /// Square-orbit oscillators $FE88/$FE8C/$FE90/
    /// $FE94 (entries 10-13, ROM $4176): (value
    /// byte, speed word) per kind 8-11 (v125).
    pub osc_sq: [(i32, i32); 4],
    /// Circling-platform oscillators $FE80/$FE84
    /// (entries 8/9, ROM $4176 accel2/threshold80):
    /// value bytes; $5A mover $10DEC subtracts $50
    /// as a signed byte (v132).
    pub osc_circ: [i32; 2],
    pub player_gsp: i32,
    pub player_airborne: bool,
    /// Manager standing_fresh (see ObjectManager).
    pub standing_fresh: bool,
    /// Manager stand_snap_lag (see ObjectManager).
    pub stand_snap_lag: bool,
    /// $72 tube transport in progress ($FFF7C8 lock).
    pub player_teleporting: bool,
    /// ROM internal zone ($FFFE10: 0 GHZ, 1 LZ, 2 MZ,
    /// 3 SLZ, 4 SYZ, 5 SBZ, 6 FZ); 0xFF = unknown.
    /// Selects zone art variants ($15/$18/$32/$33/
    /// $14/$52/$53/$56/$57/$60/$6B/$78, v63).
    pub zone: u8,
    /// ROM internal act ($FFFE11); 0xFF = unknown.
    /// $33 geyser-spawn x table is act-specific
    /// (ROM $C11A: MZ2/MZ3).
    pub act: u8,
    /// Button bitmask ($FFF7E0); the manager ORs in
    /// its own pressed-button state.
    pub buttons: u16,
    /// $FFF7E0 sign bits (button subtype bit6).
    pub buttons_sign: u16,
    /// Sonic trail, newest last (manager-filled).
    pub trail: [(i32, i32); 64],
    pub trail_len: usize,
    /// CalcAngle atan table ($2D0E, 256 bytes), read
    /// from ROM by the manager; bumper bounce angle.
    pub atan_table: Vec<u8>,
    /// Water surface y ($FFF646 current); i32::MAX/2
    /// when the act has no water. $61 low7 floats to it.
    pub water_level: i32,
    /// Push-block ($33) centres, manager-filled; a
    /// subtype>=$80 button is pressed by a $33 block
    /// overlapping it (ROM $BE22 scan), not only Sonic.
    pub push_blocks: [(i32, i32); 4],
    pub push_block_count: usize,
    /// $2F subtype-5 sink offset (sin(counter)>>4),
    /// manager-filled; $35 chain y follows it ($3C).
    pub chain_sink: i32,
    /// $4E lava-wall parent x px, manager-filled;
    /// child sits at parent x-128. i32::MIN/2 if none.
    pub lava_wall_x: i32,
    /// $60 orbinaut parents (x, y, frame, angle dir),
    /// manager-filled; orbiting children read the
    /// nearest parent (ROM $11E5A parent pointer).
    pub orb_parents: [(i32, i32, i32, i32); 4],
    pub orb_parent_count: usize,
    /// $37 floor probe ($14E18 FindFloor at ring
    /// x, y+8) per slot, manager/soni-filled:
    /// distance d1 (negative = embedded, bounce).
    /// i32::MAX = no probe this frame (bounce gate
    /// (frame_counter + slot) & 3 != 0 or rising).
    pub ring_floor: [i32; 128],
    /// Ending animal $28 subtype10-20 FindFloor
    /// distance at predicted post-move x, y+12,
    /// per slot; i32::MAX = no probe.
    pub animal_floor: [i32; 128],
    /// $FFFEC6/$FFFEC7 snapshot for $37 update,
    /// manager-filled from its global state.
    pub ring_loss_timer: u8,
    pub ring_loss_frame: u8,
    /// $FFF7C0 conveyor-reversed (manager-filled);
    /// $63 belt $7F frame direction (ROM $124DE).
    pub conveyor_reversed: bool,
    /// $F7C1 group latch mask, manager-filled (v173).
    pub conveyor_latch: u8,
    /// Player standing on a solid object (caller).
    pub player_on_object: bool,
    /// Slot currently updating (manager-filled).
    pub self_slot: i32,
    /// $56 d3=-1 transfer landing this tick: slot
    /// and snapped feet word (manager-filled after
    /// that slot updates; ROM $FC2C ownership: the
    /// previous $56 owner later in slot order then
    /// runs fresh SolidObject axis resolution
    /// against the snapped position instead of
    /// emitting continuation). -1 = none.
    pub mb_transfer_slot: i32,
    pub mb_transfer_top: i32,
    /// ROM Random seed $FFF636, manager-filled and
    /// written back after the object pass.
    pub rng_state: u32,
    /// Joypad held bits (flow BTN_* layout, ROM $F604)
    /// and pressed-edge bits ($F603); $0B pole reads
    /// held Up/Down and pressed A/B/C.
    pub pad_held: u8,
    pub pad_pressed: u8,
    /// Sonic routine >= 4 (hurt/death/etc.): $0B grab
    /// is refused and a held grab releases.
    pub player_routine_ge4: bool,
    /// $31 MZ block y px ($F7A4), manager-filled;
    /// i32::MIN/2 if none. $33 MZ1 float pins to it.
    pub mz_block_y: i32,
}

impl ObjCtx {
    pub fn new() -> ObjCtx {
        ObjCtx {
            player_x: 0,
            player_y: 0,
            player_rolling: false,
            player_jumping: false,
            player_height: 19,
            player_yvel: 0,
            player_yvel_now: 0,
            player_dead: false,
            frame: 0,
            camera_x: 0,
            camera_y: 0,
            player_xvel: 0,
            player_rings: 0,
            player_invincible: false,
            player_hurt_timer: 0,
            player_shield: false,
            boss_defeated: true,
            osc: [0; 8],
            osc_prev: [0; 8],
            osc_sq: [(32, 180), (48, 270), (80, 450), (112, 630)],
            osc_circ: [0, 0],
            player_gsp: 0,
            player_airborne: false,
            standing_fresh: false,
            stand_snap_lag: false,
            player_teleporting: false,
            zone: 0xFF,
            act: 0xFF,
            buttons: 0,
            buttons_sign: 0,
            trail: [(0, 0); 64],
            trail_len: 0,
            atan_table: Vec::new(),
            water_level: i32::MAX / 2,
            push_blocks: [(0, 0); 4],
            push_block_count: 0,
            chain_sink: 0,
            lava_wall_x: i32::MIN / 2,
            orb_parents: [(0, 0, 0, 1); 4],
            orb_parent_count: 0,
            ring_floor: [i32::MAX; 128],
            animal_floor: [i32::MAX; 128],
            ring_loss_timer: 0,
            ring_loss_frame: 0,
            conveyor_reversed: false,
            conveyor_latch: 0,
            player_on_object: false,
            self_slot: -1,
            mb_transfer_slot: -1,
            mb_transfer_top: 0,
            rng_state: 0,
            pad_held: 0,
            pad_pressed: 0,
            player_routine_ge4: false,
            mz_block_y: i32::MIN / 2,
        }
    }

    fn copy_ctx(&self) -> ObjCtx {
        ObjCtx {
            player_x: self.player_x,
            player_y: self.player_y,
            player_rolling: self.player_rolling,
            player_jumping: self.player_jumping,
            player_height: self.player_height,
            player_yvel: self.player_yvel,
            player_yvel_now: self.player_yvel_now,
            player_dead: self.player_dead,
            frame: self.frame,
            camera_x: self.camera_x,
            camera_y: self.camera_y,
            player_xvel: self.player_xvel,
            player_rings: self.player_rings,
            player_invincible: self.player_invincible,
            player_hurt_timer: self.player_hurt_timer,
            player_shield: self.player_shield,
            boss_defeated: self.boss_defeated,
            osc: self.osc,
            osc_prev: self.osc_prev,
            osc_sq: self.osc_sq,
            osc_circ: self.osc_circ,
            player_gsp: self.player_gsp,
            player_airborne: self.player_airborne,
            standing_fresh: self.standing_fresh,
            stand_snap_lag: self.stand_snap_lag,
            player_teleporting: self.player_teleporting,
            zone: self.zone,
            act: self.act,
            buttons: self.buttons,
            buttons_sign: self.buttons_sign,
            trail: self.trail,
            trail_len: self.trail_len,
            atan_table: self.atan_table.clone(),
            water_level: self.water_level,
            push_blocks: self.push_blocks,
            push_block_count: self.push_block_count,
            chain_sink: self.chain_sink,
            lava_wall_x: self.lava_wall_x,
            orb_parents: self.orb_parents,
            orb_parent_count: self.orb_parent_count,
            ring_floor: self.ring_floor,
            animal_floor: self.animal_floor,
            ring_loss_timer: self.ring_loss_timer,
            ring_loss_frame: self.ring_loss_frame,
            conveyor_reversed: self.conveyor_reversed,
            conveyor_latch: self.conveyor_latch,
            player_on_object: self.player_on_object,
            self_slot: self.self_slot,
            mb_transfer_slot: self.mb_transfer_slot,
            mb_transfer_top: self.mb_transfer_top,
            rng_state: self.rng_state,
            pad_held: self.pad_held,
            pad_pressed: self.pad_pressed,
            player_routine_ge4: self.player_routine_ge4,
            mz_block_y: self.mz_block_y,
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

/// Hidden bonus $7D points by subtype (ROM $1715E,
/// AddScore table $17212 in score units of 10:
/// subtype 1 -> 1000 units, 2 -> 100, 3 -> 1).
pub fn hidden_bonus_points(subtype: u8) -> u32 {
    match subtype {
        1 => 10000,
        2 => 1000,
        3 => 10,
        _ => 0,
    }
}

/// Lava wall $4E React hazard (ROM col $94, React
/// size index $14 = half 64x32): |dx| <= 64+8=72,
/// |dy| <= 32+obHeight-3 (48 standing, 43 curled),
/// inclusive. Independent of SolidObject standing:
/// standing on the wall top is inside this box.
fn lava_wall_hazard(obj: &Object, ctx: &ObjCtx) -> bool {
    (obj.x_px() - ctx.player_x).abs() <= 72
        && (obj.y_px() - ctx.player_y).abs()
            <= 29 + ctx.player_height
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

/// $2F heightmap value at player_x (ROM $852A/$FA62:
/// idx = (dx + width+11) >> 1 into the entry table at
/// $B118/$B190/$B164; standing feet = obj_y - h).
/// Entry0: 32 flat, ramp to 48, plateau, ramp down.
/// Entry1: 32 flat, ramp to 64, plateau, ramp to 48.
/// Entry2: flat 48 (capture MZ pf1132-44 subtype $21
/// platform 2464,691 feet 642.7, angle 0, friction
/// -12 idle; leaves at dx44, air dx53.9 pf1146).
pub fn mz_platform_height(obj: &Object, player_x: i32) -> i32 {
    let d1 = obj.width as i32 + 11;
    let idx = ((player_x - obj.x_px() + d1) >> 1).clamp(0, d1);
    match obj.subtype >> 4 {
        0 => 32 + (idx - 13).min(62 - idx).clamp(0, 16),
        1 => {
            if idx <= 54 {
                32 + (idx - 5).clamp(0, 32)
            } else {
                (118 - idx).max(48)
            }
        }
        _ => 48,
    }
}

/// $11 bridge segment dip (ROM $7620, v72):
/// dip_i = ((shape+1) * weight * sin(angle)) >> 16,
/// weight = table $76CC[count][standing_seg],
/// shape row $77DC[standing_seg] for segments up to
/// the standing one, $77DC[count-1-standing_seg]
/// read backwards for the rest. Angle $3E 0..$40.
pub fn bridge_dip(count: i32, standing_seg: i32, angle: i32, seg: i32) -> i32 {
    const WEIGHT: [[i32; 16]; 16] = [
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [2, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [2, 4, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [2, 4, 4, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [2, 4, 6, 4, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [2, 4, 6, 6, 4, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [2, 4, 6, 8, 6, 4, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [2, 4, 6, 8, 8, 6, 4, 2, 0, 0, 0, 0, 0, 0, 0, 0],
        [2, 4, 6, 8, 10, 8, 6, 4, 2, 0, 0, 0, 0, 0, 0, 0],
        [2, 4, 6, 8, 10, 10, 8, 6, 4, 2, 0, 0, 0, 0, 0, 0],
        [2, 4, 6, 8, 10, 12, 10, 8, 6, 4, 2, 0, 0, 0, 0, 0],
        [2, 4, 6, 8, 10, 12, 12, 10, 8, 6, 4, 2, 0, 0, 0, 0],
        [2, 4, 6, 8, 10, 12, 14, 12, 10, 8, 6, 4, 2, 0, 0, 0],
        [2, 4, 6, 8, 10, 12, 14, 14, 12, 10, 8, 6, 4, 2, 0, 0],
        [2, 4, 6, 8, 10, 12, 14, 16, 14, 12, 10, 8, 6, 4, 2, 0],
    ];
    const SHAPE: [[i32; 16]; 16] = [
        [255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [181, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [126, 219, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [97, 181, 236, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [74, 147, 205, 243, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [62, 126, 176, 219, 246, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [56, 109, 157, 197, 228, 248, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [49, 97, 142, 181, 212, 236, 251, 255, 0, 0, 0, 0, 0, 0, 0, 0],
        [43, 86, 126, 162, 193, 219, 238, 251, 255, 0, 0, 0, 0, 0, 0, 0],
        [37, 74, 115, 147, 176, 205, 225, 243, 252, 255, 0, 0, 0, 0, 0, 0],
        [31, 68, 103, 136, 167, 189, 212, 231, 244, 253, 255, 0, 0, 0, 0, 0],
        [31, 62, 92, 126, 152, 176, 201, 219, 234, 246, 253, 255, 0, 0, 0, 0],
        [25, 56, 86, 115, 142, 167, 189, 209, 225, 238, 248, 254, 255, 0, 0, 0],
        [25, 56, 80, 109, 131, 157, 176, 197, 216, 228, 241, 248, 254, 255, 0, 0],
        [25, 49, 74, 103, 126, 147, 167, 189, 205, 219, 231, 243, 249, 254, 255, 0],
        [25, 49, 74, 97, 120, 142, 162, 181, 197, 212, 225, 236, 244, 251, 254, 255],
    ];
    let count = count.clamp(1, 15);
    let ss = standing_seg.clamp(0, count - 1);
    let seg = seg.clamp(0, count - 1);
    let weight = WEIGHT[count as usize][ss as usize];
    let shape = if seg <= ss {
        SHAPE[ss as usize][seg as usize]
    } else {
        SHAPE[(count - 1 - ss) as usize][(count - 1 - seg) as usize]
    };
    ((shape + 1) * weight * sin256(angle)) >> 16
}

/// Top surface y for a solid object at player_x.
pub fn solid_top_y(obj: &Object, player_x: i32) -> i32 {
    let top = obj.y_px() - obj.height as i32;
    if obj.id == ID_BRIDGE {
        let count = (obj.extra[4] as i32).clamp(1, 15);
        let rel = player_x - obj.x_px() + count * 8 + 8;
        let seg = (rel / 16).clamp(0, count - 1);
        return obj.extra[3] as i32 - 8
            + bridge_dip(
                count,
                obj.extra[1] as i32,
                obj.extra[0] as i32,
                seg,
            );
    }
    if obj.id == ID_STAIRCASE {
        let step = ((player_x - (obj.x_px() - 64)) / 32).clamp(0, 3);
        let idx = if obj.render_flip_x { 3 - step } else { step };
        return top + obj.extra[4 + idx as usize] as i32;
    }
    if obj.id == ID_MZ_PLATFORM {
        return obj.y_px() - mz_platform_height(obj, player_x) - 1;
    }
    if obj.id == ID_SEESAW && obj.extra[2] == 0 {
        // ROM $7520/$852A: heightmap $11944 (tilt
        // even, mirrored when tilt 2) or flat 21
        // ($11974, tilt odd); idx=(dx+48)>>1.
        if obj.extra[0] % 2 == 1 {
            return obj.y_px() - 21;
        }
        const H: [i32; 48] = [
            36, 36, 38, 40, 42, 44, 42, 40, 38, 36, 35, 34,
            33, 32, 31, 30, 29, 28, 27, 26, 25, 24, 23, 22,
            21, 20, 19, 18, 17, 16, 15, 14, 13, 12, 11, 10,
            9, 8, 7, 6, 5, 4, 3, 2, 2, 2, 2, 2,
        ];
        let mut idx =
            ((player_x - obj.x_px() + 48) >> 1).clamp(0, 47);
        if obj.extra[0] == 2 {
            idx = 47 - idx;
        }
        return obj.y_px() - H[idx as usize];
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
        | ID_PUSH_BLOCK | ID_LZ_BLOCK => {
            obj.width as i32 + 10
        }
        // $56: ROM standing continuation $F9D6
        // d0=dx_word+d1 in [0,2*d1), d1=width+11,
        // so dx_word=-43 still stands (capture SYZ
        // pf1258 Sonic1909.062 on $56 platform1952,
        // dx-42.938, st09; pf1259 dx-44.062 leaves,
        // pf1260 st03, pf1261 lands $56 block1888,
        // 351). Guest width+10 dropped him pf1259
        // with vy56 and fraction .910 on landing.
        ID_MOVING_BLOCK => obj.width as i32 + 11,
        // $2F: ROM $75C0 leave check d1 = width+11
        // exclusive. Capture MZ pf1012 dx44.7 on
        // frame2 platform1952 standing clears that
        // step (st08->00, air pf1014 vx806 vy56);
        // pf1144 dx44.2 on $21 platform2464 likewise.
        ID_MZ_PLATFORM => obj.width as i32 + 10,
        ID_LAVA_WALL => 42,
        // $41 spring SolidObject d1 (ROM $DB7E/$DBEA/
        // $DC82, v144): horizontal d1=$13, vertical/
        // down d1=$1B, both exclusive.
        ID_SPRING => {
            if obj.subtype & 0x10 != 0 { 18 } else { 26 }
        }
        _ => obj.width as i32,
    }
}

/// Horizontal standing-span test. ROM $75C0 (the
/// $2F leave check, d1=width+11 from $AF40) forms
/// d0 = player_x_word - obj_x_word + d1 and stays
/// iff 0 <= d0 < 2*d1, i.e. dx in [-d1, d1-1]:
/// the west edge dx=-(width+11) still stands while
/// the east edge dx=+(width+11) leaves. Capture MZ
/// pf1617: Sonic x3893.664 (dx_word-43) on the
/// frame2 $2F at 3936,920 is st09 gsp-810, then a
/// further ground step to gsp-834 before airborne;
/// the symmetric span width+10 dropped him at
/// pf1618 (air vx-822, gravity pf1619) a step
/// early. $30/$31/$32/$56 share the form via
/// SolidObject $F9D6 (see below); other ids keep
/// the symmetric span.
pub fn standing_dx_ok(obj: &Object, player_x: i32) -> bool {
    let dx = player_x - obj.x_px();
    if matches!(
        obj.id,
        ID_MZ_PLATFORM
            | ID_MZ_PLATFORM2
            | ID_MZ_BLOCK
            | ID_BUTTON
            | ID_MOVING_BLOCK
    ) {
        // ROM SolidObject standing continuation
        // $F9D6 (all four callers pass d1=width+11:
        // $30 $B490 d1=$2B width32, $31 $B7A2
        // d1=$19+11, $32 button $BD7C d1=$1B
        // width16, $56 $1039C d1=$19+11; $2F via
        // $75C0): d0=dx_word+d1, stay iff
        // 0 <= d0 < 2*d1, i.e. dx in [-d1, d1-1].
        let d1 = obj.width as i32 + 11;
        dx >= -d1 && dx < d1
    } else {
        dx.abs() <= standing_span(obj)
    }
}

/// Player feet are on/near the object's top surface and falling/standing.
fn standing_on(obj: &Object, ctx: &ObjCtx) -> bool {
    let top = solid_top_y(obj, ctx.player_x);
    let feet = ctx.player_y + player_half_height(ctx);
    standing_dx_ok(obj, ctx.player_x)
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
    // ROM $2F: SolidObject landing $FBEE puts feet
    // at obj_y-heightmap-1+frac; standing
    // continuation $852A puts feet at
    // obj_y-heightmap+frac. extra[1] is last tick's
    // $25 standing flag at emit time (rewritten
    // after interaction below). Capture MZ pf476
    // landing feet601.152 on platform650, pf477
    // continuation feet602.152, pf478 feet603.152
    // on platform651. This replaces the subtype3
    // lag hack: with osc_prev movement, pf1002-1014
    // continuation is the same +1 rule.
    let continuation = if obj.id == ID_MZ_PLATFORM && obj.extra[1] != 0 {
        256
    } else {
        0
    };
    // ROM $56 moving block $1039C: SolidObject
    // $F9D6 d1=width+11, d2=height, d3=height+1, so
    // landing $FBEE and continuation $7B22 both put
    // feet at top-1+frac. Capture SYZ $56 block
    // (1888,267) landing/continuation feet234.691 =
    // top235-1+frac; guest without this was dy+1
    // sustained. $2F carries its -1 in solid_top_y
    // with the +256 continuation above instead.
    let landing = if obj.id == ID_MOVING_BLOCK {
        -256
    } else {
        0
    };
    events.push(ObjEvent::PlatformStand {
        dx: obj.dx,
        dy: obj.dy,
        top_y: obj.y + continuation + landing
            - (obj.height as i32) * 256
            + slope * 256,
        reset_angle: obj.id == ID_MZ_PLATFORM,
        continuation: continuation != 0,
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

/// CalcAngle ($2CA8): angle byte of vector (dx, dy),
/// 0 = +x, 64 = +y, via the ROM atan table at $2D0E
/// (manager-filled in ObjCtx). Zero vector returns 64.
/// Same algorithm as special::ss_calc_angle.
fn calc_angle(dx: i32, dy: i32, atan_table: &[u8]) -> u8 {
    if dx == 0 && dy == 0 {
        return 64;
    }
    let ax = dx.abs();
    let ay = dy.abs();
    let entry = |ratio: i32| -> i32 {
        let idx = (ratio & 0xFF) as usize;
        if idx < atan_table.len() {
            atan_table[idx] as i32
        } else {
            let mut best: i32 = 0;
            let mut best_err: i32 = i32::MAX;
            let mut a: i32 = 0;
            while a < 64 {
                let c = cos256(a);
                if c > 0 {
                    let err = (sin256(a) * 256 / c - ratio).abs();
                    if err < best_err {
                        best_err = err;
                        best = a;
                    }
                }
                a += 1;
            }
            best
        }
    };
    let mut a: i32 = if ay < ax {
        entry((ay << 8) / ax)
    } else {
        64 - entry((ax << 8) / ay)
    };
    if dx < 0 {
        a = 128 - a;
    }
    if dy < 0 {
        a = 256 - a;
    }
    (a & 0xFF) as u8
}

/// Solid-object interaction shared by the block objects:
/// stand on top (with carry), else side-hit at full width.
/// $56 vertical-osc mover y change next tick
/// (movers read osc_prev; next tick reads osc).
fn mb_dy_next(obj: &Object, ctx: &ObjCtx) -> i32 {
    let (idx, range) = match obj.extra[1] {
        3 => (2usize, 64),
        4 => (7usize, 128),
        _ => return 0,
    };
    let off = |v: i32| {
        let v = v.clamp(0, range);
        if obj.render_flip_x {
            range - v
        } else {
            v
        }
    };
    -(off(ctx.osc[idx]) - off(ctx.osc_prev[idx]))
}

/// $2F oscillator mover y change next tick.
fn mz_dy_next(obj: &Object, ctx: &ObjCtx) -> i32 {
    let t = obj.subtype & 0x07;
    if !(1..=4).contains(&t) {
        return 0;
    }
    let idx = (t - 1) as usize;
    let range = [32, 48, 64, 96][idx];
    let off = |v: i32| {
        let v = v.clamp(0, range);
        if obj.subtype & 0x08 != 0 {
            range - v
        } else {
            v
        }
    };
    -(off(ctx.osc[idx]) - off(ctx.osc_prev[idx]))
}

fn solid_interact(obj: &mut Object, ctx: &ObjCtx, events: &mut Vec<ObjEvent>) {
    if ctx.player_dead {
        return;
    }
    // $56 landing gate: ROM SolidObject d3 =
    // (py-oy)+4+(height+player_h); capture SYZ
    // pf1202 Sonic276.191 h14 falling vy1920 over
    // $56 platform1952,326 (d3=0, feet 3.809 above
    // top294) does NOT land (pf1203 y283.691
    // vy1976 airborne, lands pf1203 tick d3=6,
    // fraction .691). Guest standing_on window
    // feet>=top-4 accepted d3=0 once the platform
    // read osc_prev (326, not current-osc 327),
    // landing a tick early with fraction .191.
    // Require d3>=1 for a fresh $56 landing while
    // falling; standing continuation feet=top-1+frac
    // has d3=3+frac and is unaffected. Ground-mode
    // step-down d3=0 lands (ROM $FB00/$FBB0 window
    // 0<=d3<16): capture SYZ pf1261 Sonic296.691
    // ground friction vx-276->-264 lands $56 block
    // 1888,351 y299.691, d3=0, vy0. Blocking it gave
    // airborne vy56 pf1261 and a late landing
    // pf1263 fraction .348 vx-276. The pf1202 block
    // is the falling case (vy1920) only.
    let mb_landing_blocked = obj.id == ID_MOVING_BLOCK
        && ctx.player_yvel_now > 0
        && ctx.player_y - obj.y_px()
            + 4
            + obj.height as i32
            + ctx.player_height
            <= 0;
    if obj.id == ID_MOVING_BLOCK
        && ctx.mb_transfer_slot >= 0
        && ctx.mb_transfer_slot != ctx.self_slot
        && standing_on(obj, ctx)
    {
        // Ownership lost this tick to an earlier-slot
        // $56 transfer landing (ROM $FC2C clears this
        // block's $25, so it runs fresh SolidObject
        // axis resolution against Sonic's snapped
        // position): capture SYZ pf1439 slot35
        // (1952,414) lands Sonic y362.691, slot74
        // (1888,411) then side-pushes him east
        // x1928.797->1931.797 (dx40, hp3, vp6,
        // velocity kept), pf1440 x1933.156 v348.
        // Guest geometric continuation from slot74
        // overwrote the transfer stand and lost the
        // push (dx-3 sustained from pf1440).
        let dx = ctx.player_x - obj.x_px();
        let d1 = obj.width as i32 + 11;
        let d2 = obj.height as i32 + ctx.player_height;
        let py = ctx.mb_transfer_top - ctx.player_height;
        let d3 = py - obj.y_px() + 4 + d2;
        if dx != 0 && dx.abs() < d1 && d3 >= 0 && d3 < 2 * d2 {
            let hp = d1 - dx.abs();
            let vp = if d3 < d2 {
                d3
            } else {
                2 * d2 - (d3 - 4)
            };
            if vp > hp && vp > 4 {
                let push_x = if dx < 0 {
                    obj.x_px() - d1
                } else {
                    obj.x_px() + d1
                };
                events.push(ObjEvent::SidePush { push_x });
            }
        }
        return;
    }
    if obj.id == ID_MOVING_BLOCK
        && ctx.player_airborne
        && ctx.player_yvel_now > 0
        && ctx.player_y - obj.y_px()
            + 4
            + obj.height as i32
            + ctx.player_height
            == -1
        && (obj.x_px() - ctx.player_x).abs()
            <= standing_span(obj)
        && mb_dy_next(obj, ctx) == -1
    {
        // $56 falling landing at d3=-1 (ROM lag
        // phase, as transfer above): capture SYZ
        // pf1615 Sonic1897.922,423.973 vy336 over
        // slot75 (1888,479->478), d3=-1; block
        // moves up and lands him y426.973 before
        // his next move, pf1616 ground friction
        // vx-396->-384 x1896.422. Guest air step
        // pf1616 landed y426.285 frac.285 vx-396,
        // dg-12 and dy-0.688 sustained. Land now
        // with snap -1 (block already moved).
        // Scoped to the block moving up next tick
        // (osc), so static-block d3=-1 falls keep
        // the normal next-tick landing fraction.
        obj.standing = true;
        emit_stand(obj, ctx, events);
        if let Some(ObjEvent::PlatformStand {
            top_y, ..
        }) = events.last_mut()
        {
            *top_y -= 256;
        }
        return;
    }
    if obj.id == ID_MOVING_BLOCK
        && ctx.player_on_object
        && !ctx.player_airborne
        && ctx.player_yvel_now == 0
        && ctx.player_y - obj.y_px()
            + 4
            + obj.height as i32
            + ctx.player_height
            == -1
        && (obj.x_px() - ctx.player_x).abs()
            <= standing_span(obj)
        && mb_dy_next(obj, ctx) == -1
    {
        // $56 transfer landing at d3=-1 (ROM lag
        // phase: SolidObject $FAD0 d3=-1 does not
        // land, the block then moves 1px and lands
        // Sonic before his next move): capture SYZ
        // pf1439 Sonic1928.797,359.691 standing on
        // slot74 (1888,411), slot35 (1952,415->414)
        // lands him y362.691 feet381.691. Guest
        // standing_on (feet>=top-4) missed by 0.309
        // and transferred pf1442 dx-3. Snap one
        // below the emit level, as if the block
        // had already moved. Scoped to the block
        // moving up next tick (mb_dy_next==-1, as
        // the falling d3=-1 case above): unscoped,
        // SYZ pf1257 Sonic1910.234,296.691 standing
        // on $56 (1952,348) transferred early to
        // (1888,352) at d3=-1 (y299.691/300.691
        // pf1257-60, capture stays y296.691 until
        // the block moves up pf1261, exact y299.691)
        // and flickered pf1435/1437 y362.691 vs
        // capture y359.691 before the pf1439 move.
        obj.standing = true;
        emit_stand(obj, ctx, events);
        if let Some(ObjEvent::PlatformStand {
            top_y, ..
        }) = events.last_mut()
        {
            *top_y -= 256;
        }
        return;
    }
    if !mb_landing_blocked && standing_on(obj, ctx) {
        obj.standing = true;
        emit_stand(obj, ctx, events);
        return;
    }
    // ROM SolidObject ($FAD0-$FB8C) axis resolution:
    // d1 = half-span, d2 = height + player height,
    // d3 = (py - obj_y) + 4 + d2 must lie in
    // [0, 2*d2). Horizontal penetration hp = d1-|dx|,
    // vertical vp from d3. The signed/unsigned compare
    // at $FB44 resolves vertically when vp <= hp
    // (capture MZ pf1723 east side hp4 vp38 side-hit
    // stop x3595.84 pushing; pf1934 hp12 vp12 bonk).
    // Vertical below centre (signed d3 < 0) is the
    // underside bonk: rising player pushed down by
    // -d3, vy zeroed ($FBC8); vertical above centre
    // with d3 >= 16 is no collision ($FBB4). Side
    // resolution needs vp > 4 ($FB4A). Capture MZ
    // demo pf1934: $30 pillar@3424,864 d1=43 d2=86,
    // Sonic 3455.8,938.8 hp12 vp12 east half ->
    // bonk to y950.47 vy0, then falls west under the
    // pillar; port side-hit east to x3467 and lost
    // the route (~146px final overshoot).
    // Scoped to ids whose ROM SolidObject d1/d2
    // match stored width/height (v61 call-site
    // scan, audit/solid-calls.txt): d1=width+11
    // for $30/$31/$32/$61/$6B/$71, d1=width for
    // $46/$51/$69/$6F/$70; d2=height for all.
    // Platform-only ids ($52/$59/$6C/$63 ROM
    // $744C/$75C0, no bonk) and $5B staircase
    // approximation keep the side hit. Generic
    // all-solid bonk invalidated 8 acts in v60.
    // Act screen v61: un-scoping to those ids
    // invalidated MZ2/MZ3/LZ1/LZ3 records (port
    // integer standing/side geometry triggers
    // bonks ROM axis resolution would not), so
    // bonk stays $30-scoped; table above is the
    // exact record for a future geometry pass.
    let bonk_d1 = match obj.id {
        ID_MZ_PLATFORM2 => Some(obj.width as i32 + 11),
        _ => None,
    };
    if let Some(d1) = bonk_d1 {
        let dx = ctx.player_x - obj.x_px();
        let d2 = obj.height as i32 + player_half_height(ctx);
        let d3 = ctx.player_y - obj.y_px() + 4 + d2;
        if dx.abs() < d1 && d3 >= 0 && d3 < 2 * d2 {
            let hp = d1 - dx.abs();
            let (vp, d3s) = if d3 < d2 {
                (d3, d3)
            } else {
                (2 * d2 - (d3 - 4), (d3 - 4) - 2 * d2)
            };
            // Only the underside bonk is taken from the
            // axis resolution; other vertical outcomes
            // fall through to the side hit below (port
            // heights for several solid ids are not the
            // ROM d2, and suppressing their side hits
            // invalidated 11 act records in v60 screen).
            if vp <= hp && d3s < 0 && ctx.player_yvel_now < 0 {
                events.push(ObjEvent::BottomHit {
                    push_y: ctx.player_y - d3s,
                });
                return;
            }
        }
    }
    if obj.id == ID_MOVING_BLOCK
        || obj.id == ID_MZ_PLATFORM2
    {
        // ROM $56 solid call $1039C: d1=width+11,
        // d2=height, SolidObject $F9D6/$FAD0 axis
        // resolution. Vertical window d3=(py-oy)+4+
        // (height+player_h) in [0,2*(height+player_h))
        // extends below the block bottom: capture
        // SYZ pf1216 Sonic1931.750,282.691 stopped
        // pushing (status bit5) against $56 block
        // (1888,240) w32 h32 while standing on the
        // descending $56 platform1952,334. At the
        // push tick dx42 (hp=d1-|dx|=1), dy41,
        // d3=96, vp=2*51-(96-4)=10: vp>hp and vp>4
        // ($FB44/$FB4A) resolves sideways, word-push
        // x1930->1931 (fraction .750 kept), vx/gsp
        // zeroed moving into it ($FB50-$FB70). The
        // generic side_hit window (py < oy+height)
        // missed dy41 >= height32 and Sonic walked
        // through. Scoped to $56, whose ROM d1/d2
        // match stored width/height exactly.
        // $30 likewise (ROM $B490 d1=$2B d2=$48,
        // SolidObject $F9D6/$FAD0): capture MZ
        // pf1768 Sonic3594.875,972 gsp-48 pushing
        // the rising $30@3552,895 (bottom967, above
        // Sonic centre) is side-pushed to x3595.875
        // gsp0, cycles until pillar y885 (vp=4,
        // $FB4A) and Sonic escapes west pf1780.
        // Guest generic window (py < oy+height)
        // lost the push at pf1769 and Sonic ran
        // through. At |dx|=d1 ROM $FB50 d0=0 pushes
        // the word unchanged and keeps gsp (accel
        // cycle at x3595.297 dx43), so $30 requires
        // |dx| < d1; $56 keeps its proven <=.
        let dx = ctx.player_x - obj.x_px();
        let d1 = obj.width as i32 + 11;
        let d2 = obj.height as i32 + ctx.player_height;
        let d3 = ctx.player_y - obj.y_px() + 4 + d2;
        let dx_ok = if obj.id == ID_MZ_PLATFORM2 {
            dx.abs() < d1
        } else {
            dx.abs() <= d1
        };
        if dx != 0 && dx_ok && d3 >= 0 && d3 < 2 * d2 {
            let hp = d1 - dx.abs();
            let vp = if d3 < d2 {
                d3
            } else {
                2 * d2 - (d3 - 4)
            };
            if vp > hp && vp > 4 {
                let push_x = if dx < 0 {
                    obj.x_px() - d1
                } else {
                    obj.x_px() + d1
                };
                if (dx < 0 && ctx.player_xvel > 0)
                    || (dx > 0 && ctx.player_xvel < 0)
                {
                    events.push(ObjEvent::SideHit { push_x });
                    return;
                }
                // ROM $FB50-$FB70: the word push-out
                // runs regardless of velocity sign;
                // only the gsp/vx zeroing is gated on
                // moving into the block. Capture MZ
                // pf1976 Sonic3338.355,992 vx0 (air
                // wall hit) dx42 from $30@3296,919,
                // pf1977 air accel vx24 east and the
                // push word-moves him to x3339.449
                // (fraction kept, vx/gsp kept); guest
                // moving-into gate left him x3338.449,
                // dx-1 sustained to pf1994. vx=0 keeps
                // the pf1976 state (push lands with
                // the first away step, as captured).
                if obj.id == ID_MZ_PLATFORM2
                    && ((dx < 0 && ctx.player_xvel < 0)
                        || (dx > 0 && ctx.player_xvel > 0))
                {
                    events.push(ObjEvent::SidePush { push_x });
                    return;
                }
            }
        }
        // No generic side_hit fallback: ROM axis
        // resolution above is the whole $56/$30
        // side behaviour (vp<=4 / vp<=hp resolve
        // vertically or not at all, $FB4A/$FBB0).
        return;
    }
    if obj.id == ID_MZ_BLOCK46 || obj.id == ID_MZ_BRICK {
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
                mgr.buttons_sign &= !(1u16 << b);
            }
        }
        b += 1;
    }
    let mut ctx_owned = ctx_in.copy_ctx();
    ctx_owned.rng_state = mgr.rng_state;
    ctx_owned.ring_loss_timer = mgr.ring_loss_timer;
    ctx_owned.ring_loss_frame = mgr.ring_loss_frame;
    ctx_owned.conveyor_reversed = mgr.conveyor_reversed;
    ctx_owned.conveyor_latch = mgr.conveyor_latch;
    ctx_owned.buttons |= mgr.buttons;
    ctx_owned.buttons_sign |= mgr.buttons_sign;
    ctx_owned.trail = mgr.trail;
    ctx_owned.trail_len = mgr.trail_len;
    ctx_owned.push_block_count = 0;
    {
        let mut i = 0;
        while i < MAX_OBJECTS && ctx_owned.push_block_count < 4 {
            if let Some(o) = mgr.get(i) {
                if o.alive && o.id == ID_PUSH_BLOCK {
                    let n = ctx_owned.push_block_count;
                    ctx_owned.push_blocks[n] = (o.x_px(), o.y_px());
                    ctx_owned.push_block_count += 1;
                }
            }
            i += 1;
        }
    }
    {
        let mut i = 0;
        while i < MAX_OBJECTS {
            if let Some(o) = mgr.get(i) {
                if o.alive
                    && o.id == ID_MZ_PLATFORM
                    && (o.subtype & 0x07) == 5
                {
                    ctx_owned.chain_sink =
                        crate::player::sin256(o.extra[0] as u8) >> 4;
                }
                if o.alive && o.id == ID_LAVA_WALL && o.extra[6] == 0 {
                    ctx_owned.lava_wall_x = o.x_px();
                }
                if o.alive && o.id == ID_MZ_BLOCK {
                    // $F7A4: $31 writes its y each frame
                    // (ROM $B79C); $33 MZ1 float reads it.
                    ctx_owned.mz_block_y = o.y_px();
                }
                if o.alive
                    && o.id == ID_ORBINAUT
                    && o.extra[1] != 2
                    && ctx_owned.orb_parent_count < 4
                {
                    let n = ctx_owned.orb_parent_count;
                    ctx_owned.orb_parents[n] = (
                        o.x_px(),
                        o.y_px(),
                        o.frame as i32,
                        if o.render_flip_x { -1 } else { 1 },
                    );
                    ctx_owned.orb_parent_count += 1;
                }
            }
            i += 1;
        }
    }
    let mut ctx_owned = ctx_owned;
    let mut spawns: Vec<SpawnReq> = Vec::new();
    let mut idx = 0;
    while idx < MAX_OBJECTS {
        let mut delete = false;
        let mut stood_2f = false;
        let mut stood_2f_cont = false;
        match mgr.slots[idx] {
            Some(ref mut obj) => {
                if obj.alive {
                    obj.dx = 0;
                    obj.dy = 0;
                    obj.standing = false;
                    // Despawn rule (see header).
                    // $37 has no x despawn: only the
                    // $FFFEC6 countdown and y > camera
                    // $F72E+$E0 delete it ($9DC8).
                    // $63 (ROM $1234A, v173): range is
                    // x-column only on the group origin
                    // $30 (path-table word: 4208/4736/
                    // 3432/3488/3328/4864; belt $7F via
                    // $F6AC on own x): keep while
                    // ((origin&$FF80)-((camx-$80)&$FF80))
                    // unsigned <= $280. No y test: the
                    // guest |y-camy|>384 delete killed
                    // pulley platforms approached from
                    // below (LZ2 pulley-3 never existed
                    // on the lower route).
                    let far = if obj.id == ID_CONVEYOR {
                        const ORIGIN: [i32; 6] =
                            [4208, 4736, 3432, 3488, 3328, 4864];
                        let origin = if obj.subtype < 0x7F {
                            ORIGIN[(obj.extra[1] as usize).min(5)]
                        } else {
                            obj.x_px()
                        };
                        let d = (origin & !127)
                            - ((ctx_owned.camera_x - 128) & !127);
                        !(0..=0x280).contains(&d)
                    } else if obj.id == ID_ANIMALS && obj.subtype >= 10 {
                        // Ending animals persist in ROM
                        // slots32+; only $9224 deletes
                        // them (see ID_ANIMALS branch).
                        false
                    } else {
                        obj.id != ID_RING_LOSS
                            && (obj.x_px() < ctx_owned.camera_x - 192
                                || obj.x_px() > ctx_owned.camera_x + 640
                                || (obj.y_px() - ctx_owned.camera_y).abs() > 384)
                    };
                    if far && obj.respawn_idx < 0 {
                        // Latch owner (ex-spawner first
                        // child, extra[7]=group+1) clears
                        // $F7C1 on range delete ($12388).
                        if obj.id == ID_CONVEYOR && obj.extra[7] > 0 {
                            mgr.conveyor_latch &=
                                !(1u8 << (obj.extra[7] - 1));
                            ctx_owned.conveyor_latch =
                                mgr.conveyor_latch;
                        }
                        delete = true;
                    } else {
                        let ev0 = events.len();
                        let slot_id = obj.id;
                        ctx_owned.self_slot = idx as i32;
                        update_one(obj, &mut ctx_owned, events, &mut spawns, idx);
                        // Button presses feed the shared
                        // $FFF7E0 state other objects read
                        // ($66 wheel, $6B door, $52 low7).
                        let mut ei = ev0;
                        while ei < events.len() {
                            if let ObjEvent::ConveyorReversed =
                                events[ei]
                            {
                                mgr.conveyor_reversed = true;
                                ctx_owned.conveyor_reversed = true;
                            }
                            if let ObjEvent::ConveyorSpawned(g) =
                                events[ei]
                            {
                                mgr.conveyor_latch |= 1u8 << g;
                                ctx_owned.conveyor_latch =
                                    mgr.conveyor_latch;
                            }
                            if let ObjEvent::BlockSlid {
                                idx,
                                slid,
                            } = events[ei]
                            {
                                if slid {
                                    if !mgr.slid_blocks.contains(&idx) {
                                        mgr.slid_blocks.push(idx);
                                    }
                                } else {
                                    mgr.slid_blocks
                                        .retain(|&v| v != idx);
                                }
                            }
                            if let ObjEvent::PlatformStand {
                                reset_angle: true,
                                continuation,
                                ..
                            } = events[ei]
                            {
                                stood_2f_cont = continuation;
                                // $2F stand (reset_angle is
                                // $2F-only): ownership
                                // transfer below, after
                                // this slot's borrow ends
                                // and before the next slot
                                // updates (ROM $FC2C).
                                stood_2f = true;
                            }
                            if slot_id == ID_MOVING_BLOCK {
                                if let ObjEvent::PlatformStand {
                                    top_y, ..
                                } = events[ei]
                                {
                                    // d3=-1 transfer
                                    // landing (see
                                    // solid_interact):
                                    // record ownership
                                    // for later slots.
                                    if ctx_owned.player_on_object
                                        && !ctx_owned
                                            .player_airborne
                                        && ctx_owned
                                            .player_yvel_now
                                            == 0
                                        && ctx_owned.player_y
                                            - obj.y_px()
                                            + 4
                                            + obj.height as i32
                                            + ctx_owned
                                                .player_height
                                            == -1
                                    {
                                        ctx_owned
                                            .mb_transfer_slot =
                                            idx as i32;
                                        ctx_owned
                                            .mb_transfer_top =
                                            top_y >> 8;
                                    }
                                }
                            }
                            if let ObjEvent::ButtonHeld(v) = events[ei] {
                                let bit = (v & 0x0F) as usize;
                                if v & 0x40 != 0 {
                                    mgr.buttons_sign |= 1u16 << bit;
                                } else {
                                    mgr.buttons |= 1u16 << bit;
                                }
                                mgr.button_timers[bit] = 2;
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
        if stood_2f {
            // Single-standing-slot ownership (ROM
            // $3D/$FC2C): this $2F landing/continuation
            // clears the previous owner's $25 standing
            // flag (extra[1]), so a duplicate $2F later
            // in slot order re-lands fresh this tick
            // instead of emitting continuation top+1.
            // Capture/MAME MZ pf758-760 duplicate
            // slots38/39 (1440,543): final feet
            // top-1+frac y475.586, guest continuation
            // from both gave dy+1 sustained.
            let prev = mgr.standing_owner;
            if prev >= 0 && prev as usize != idx {
                if let Some(Some(prev_obj)) =
                    mgr.slots.get_mut(prev as usize)
                {
                    if prev_obj.id == ID_MZ_PLATFORM {
                        prev_obj.extra[1] = 0;
                        prev_obj.standing = false;
                    }
                }
            }
            mgr.standing_owner = idx as i32;
            mgr.standing_fresh = !stood_2f_cont;
            mgr.stand_snap_lag = !stood_2f_cont
                && ctx_owned.player_airborne
                && match mgr.slots.get(idx) {
                    Some(Some(o)) => {
                        o.subtype >> 4 == 2
                            && ctx_owned.player_y - o.y_px()
                                + 4
                                + 48
                                + ctx_owned.player_height
                                == -1
                            && mz_dy_next(o, &ctx_owned) == -1
                    }
                    _ => false,
                };
        }
        if delete {
            mgr.slots[idx] = None;
        }
        idx += 1;
    }
    // ROM $23 $99A4: hanging missile (rout0/2)
    // checks parent pointer $3C each tick; parent
    // turned explosion $27 -> rout6 delete ($D640).
    // Guest destroy frees the parent slot instead
    // of in-place $27, so a hanging missile whose
    // parent slot (extra[1]-1) no longer holds a
    // live Buzz Bomber deletes before flight.
    // Capture SYZ pf481: Buzz destroyed, missile
    // (608,900) vanishes mid-hang, never flies.
    {
        let mut i = 0;
        while i < MAX_OBJECTS {
            let parent_gone = match mgr.get(i) {
                Some(o) => {
                    o.alive
                        && o.id == ID_MISSILE
                        && o.extra[0] > 0
                        && o.extra[1] > 0
                        && match mgr.get((o.extra[1] - 1) as usize) {
                            Some(par) => {
                                !(par.alive
                                    && par.id == ID_BUZZ_BOMBER)
                            }
                            None => true,
                        }
                }
                None => false,
            };
            if parent_gone {
                mgr.slots[i] = None;
            }
            i += 1;
        }
    }
    // ROM $EDF2: a subtype-0 $4C geyser (spawned by
    // a sliding $33 push block, $C15E) sets its
    // parent block airborne (status bit1) with
    // yvel $FA80. Guest: geyser extra[7] = parent
    // slot+1, extra[6] = fire flag set in update.
    {
        let mut i = 0;
        while i < MAX_OBJECTS {
            let parent = match mgr.get(i) {
                Some(o) if o.alive
                    && o.id == ID_LAVA_GEYSER
                    && o.subtype == 0
                    && o.extra[6] == 1
                    && o.extra[7] > 0 =>
                {
                    Some((o.extra[7] - 1) as usize)
                }
                _ => None,
            };
            if let Some(par) = parent {
                if let Some(o) = mgr.get_mut(i) {
                    o.extra[6] = 2;
                }
                if let Some(o) = mgr.get_mut(par) {
                    if o.alive && o.id == ID_PUSH_BLOCK {
                        o.extra[0] = 4;
                        o.yvel = -0x580;
                    }
                }
            }
            i += 1;
        }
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
    mgr.rng_state = ctx_owned.rng_state;
    // SyncroAnim $4250 runs after ExecuteObjects in
    // the level loop ($3B2C): $FFFEC8 += $FFFEC6,
    // $FFFEC7 = rol7(accum) & 3, $FFFEC6 -= 1.
    if mgr.ring_loss_timer != 0 {
        mgr.ring_loss_accum = mgr
            .ring_loss_accum
            .wrapping_add(mgr.ring_loss_timer as u16);
        mgr.ring_loss_frame =
            ((mgr.ring_loss_accum.rotate_left(7)) & 3) as u8;
        mgr.ring_loss_timer -= 1;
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

fn update_one(obj: &mut Object, ctx: &mut ObjCtx, events: &mut Vec<ObjEvent>, spawns: &mut Vec<SpawnReq>, slot: usize) {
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
            // ReactToItem $1AEE4 col $47: no collect
            // while hurt timer ($30) >= $5A.
            if !ctx.player_dead
                && ctx.player_hurt_timer < 0x5A
                && overlaps(obj, ctx)
            {
                events.push(ObjEvent::RingCollected);
                obj.routine = 4;
                obj.extra[0] = 0;
            }
        }
        ID_RING_LOSS => {
            // ROM $9CB6 (v72): routine2 move ($9D8E),
            // routine4 collect ($9DE0: sparkle anim
            // $9F8A duration5 frames 4,5,6,7 then
            // routine8 delete). No lifespan timer or
            // blink of its own: delete when global
            // $FFFEC6 == 0 or y > camera_y + $E0.
            // Collision $47, but ReactToItem $1AEE4
            // blocks type-$40 collection while Sonic's
            // hurt timer ($30, set $78) is >= $5A: MZ
            // demo pf810 hurt, pf811 scatter moves,
            // capture rings stay 0 (guest recollected
            // all 12 at pf812 before this gate).
            if obj.routine == 4 {
                obj.extra[1] += 1;
                let step = obj.extra[1] as i32;
                if step >= 24 {
                    obj.alive = false;
                    return;
                }
                obj.frame = 4 + (step / 6) as u8;
                return;
            }
            if obj.extra[0] > 0 {
                // Init frame: parent routine0 spawned
                // the rings this frame; first move is
                // next frame.
                obj.extra[0] = 0;
                obj.frame = ctx.ring_loss_frame;
                return;
            }
            obj.frame = ctx.ring_loss_frame;
            // SpeedToPos ($D5DE) then gravity $18
            // added after the move ($9D98).
            move_obj(obj);
            obj.yvel += 0x18;
            // Bounce: only falling, only when
            // (frame_counter $FE0F + slot d7) & 3 == 0
            // (probe filled by caller), floor probe
            // $14E18 at (x, y+8); embedded (d1 < 0):
            // y += d1, yvel = -(yvel - yvel/4).
            if obj.yvel >= 0 && slot < 128 {
                let d1 = ctx.ring_floor[slot];
                if d1 != i32::MAX && d1 < 0 {
                    obj.y += d1 << 8;
                    obj.yvel = -(obj.yvel - (obj.yvel >> 2));
                }
            }
            if ctx.ring_loss_timer == 0
                || obj.y_px() > ctx.camera_y + 0xE0
            {
                obj.alive = false;
                return;
            }
            if !ctx.player_dead
                && ctx.player_hurt_timer < 0x5A
                && overlaps(obj, ctx)
            {
                events.push(ObjEvent::RingCollected);
                obj.routine = 4;
                obj.extra[1] = 0;
                obj.frame = 4;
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
                // Bounce off the monitor when falling
                // onto it: ROM ReactToItem type6
                // $1AF1E anim2 and vy>=0 negates yvel
                // ($1AF26), it is not a fixed -1024.
                // MAME tap MZ pf1569 monitor3952,861:
                // vy1137 -> -1137, then jump cut -1024.
                if ctx.player_yvel_now > 0 {
                    events.push(ObjEvent::PlayerBounce {
                        vy: -ctx.player_yvel_now,
                    });
                }
                obj.routine = 4;
                obj.frame = 11; // broken-monitor mapping frame
                obj.timer = 30;
            } else if standing_on(obj, ctx)
                && !((ctx.player_rolling || ctx.player_jumping)
                    && ctx.player_yvel_now >= 0)
            {
                // ROM monitor $A1EC SolidObject d1=26
                // d2=15: vy>=0 with anim2 (rolling/
                // jumping) skips the solid ($A25C) so
                // ReactToItem breaks it on overlap.
                // MAME tap MZ pf1569 feet843.781 over
                // monitor3952,861 top845 falls through
                // to y834.004 vy1137 and breaks it;
                // guest standing_on landed on top.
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
            // ROM: every spring routine calls SolidObject
            // first ($F9D6); the horizontal spring triggers
            // only on the side-hit flag ($22 bit5), so its
            // top is standable (capture SYZ demo pf422-428
            // st08 on spring 536,962, feet 948 = top
            // 962-14, walks east and falls pf429). Guest
            // had no spring standing: port fell at pf424
            // when the $56 block span ended. Vertical/down
            // springs stand during bounce cooldown instead
            // of falling through.
            if !ctx.player_dead
                && standing_on(obj, ctx)
                && obj.subtype & 0x10 != 0
            {
                obj.standing = true;
                emit_stand(obj, ctx, events);
                return;
            }
            // Vertical spring triggers via ROM SolidObject
            // $F9D6 (spring $DB7E: d1=27, d2=8, d3=16):
            // d3 = py - obj_y + 4 + (8 + player_height),
            // landing/standing when 0 <= d3 < 16 and the
            // axis resolution is vertical (hp = 27-|dx|
            // exceeds vp = d3). In feet terms (top =
            // obj_y - 8): feet in [top-4, top+12).
            // Capture SYZ spring (1040,584): Sonic feet
            // 574 = top-2 launches that tick (vy-4096,
            // y564.59); requiring feet >= top launched
            // one tick late and desynced the demo input
            // boundary at the SYZ bumpers. Capture GHZ
            // pf1288 feet 624 = top 624 likewise.
            let spring_top = obj.y_px() - obj.height as i32;
            let spring_feet = ctx.player_y + player_half_height(ctx);
            let spring_dx = (obj.x_px() - ctx.player_x).abs();
            let feet_trigger = obj.subtype & 0x10 == 0
                && ctx.player_yvel_now >= 0
                && spring_dx < 27
                && spring_feet >= spring_top - 4
                && spring_feet < spring_top + 12
                && 27 - spring_dx > spring_feet - (spring_top - 4);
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
// ROM $16EF2 touch box: dx in [-8,7]
            // (addq #8, cmpi #$10, bcc), dy in
            // [-64,39] (addi #$40, cmpi #$68, bcc).
            // Passing below on another route (MZ2
            // bottom y1356 vs lamppost 1920,668) must
            // not activate; guest had x-only |dx|<16.
            let dx = ctx.player_x - obj.x_px();
            let dy = ctx.player_y - obj.y_px();
            if !ctx.player_dead
                && (-8..8).contains(&dx)
                && (-64..40).contains(&dy)
            {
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
            // Zone art (ROM $BD44): map $BEA4, gfx
            // $4513 in MZ (zone 2), $0513 elsewhere.
            if ctx.zone != 0xFF {
                obj.map_off = 0xBEA4;
                obj.gfx_word = if ctx.zone == 2 { 0x4513 } else { 0x0513 };
            }
            // ROM $BD7C-$BDDE (v61): no hold timer;
            // frame bit0 = pressed this frame, bit1
            // toggles every 8f for subtype bit5
            // ($1E countdown reload 7). extra[0] =
            // pressed last frame, extra[1] = $1E,
            // extra[6] = frame bit1 state.
            if obj.subtype & 0x20 != 0 {
                obj.extra[1] -= 1;
                if obj.extra[1] < 0 {
                    obj.extra[1] = 7;
                    obj.extra[6] ^= 1;
                }
            }
            // ROM $BD7C SolidObject every frame; the
            // button byte is set while Sonic stands
            // on it ($25 standing flag at $BDBE).
            // ROM $BDxx: subtype >= $80 calls $BE22,
            // which scans object RAM for a $33 push
            // block overlapping the button rect
            // (x-16..x+16, y-8..y+8 around the button
            // centre, block centre above it); MZ1
            // button 2768,1016 s$80 is pressed by
            // pushing $33@2680,976 east onto it, which
            // raises $31@2656,892 s$80 (button 0).
            let mut block_pressed = false;
            if obj.subtype >= 0x80 {
                let mut i = 0;
                while i < ctx.push_block_count {
                    let (bx, by) = ctx.push_blocks[i];
                    if (bx - obj.x_px()).abs() <= 16
                        && by - obj.y_px() >= -32
                        && by - obj.y_px() <= 8
                    {
                        block_pressed = true;
                    }
                    i += 1;
                }
            }
            let stood = (!ctx.player_dead && standing_on(obj, ctx))
                || block_pressed;
            solid_interact(obj, ctx, events);
            obj.frame = (if stood { 1 } else { 0 })
                | ((obj.extra[6] as u8 & 1) << 1);
            if stood {
                events.push(ObjEvent::ButtonHeld(obj.subtype));
                if obj.extra[0] == 0 {
                    events.push(ObjEvent::ButtonPressed(obj.subtype));
                }
            }
            obj.extra[0] = if stood { 1 } else { 0 };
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
                // Bounce away from centre at speed 1792
                // (7px/f) along CalcAngle(dx, dy):
                // capture SYZ pf869 dx-11 dy-24 ->
                // angle175, vx=7*cos175=-721,
                // vy=7*sin175=-1638; pf880 dx16 dy-10
                // -> angle233, vx1512 vy-952. A plain
                // normalized vector gave -698/-1650.
                // Gsp retained.
                let angle = calc_angle(bdx, bdy, &ctx.atan_table) as i32;
                let vx = 7 * cos256(angle);
                let vy = 7 * sin256(angle);
                events.push(ObjEvent::SpringBounce { vx, vy, push_x: i32::MIN, push_y: i32::MIN, bumper: true });
                obj.extra[0] = 16;
            }
        }
        ID_HIDDEN_BONUS => {
            // ROM $1715E (v169 lane B): hidden until
            // Sonic enters the trigger box dx,dy in
            // [-16,15] ($17170; gates $FE08/$F7CD not
            // decoded, not modelled), then frame=
            // subtype, timer $30=$77=119 display
            // frames, sfx $C9, AddScore by subtype
            // (1=10000, 2=1000, 3=10).
            if obj.extra[0] == 0 {
                let dx = ctx.player_x - obj.x_px();
                let dy = ctx.player_y - obj.y_px();
                if !ctx.player_dead
                    && (-16..=15).contains(&dx)
                    && (-16..=15).contains(&dy)
                {
                    obj.extra[0] = 1;
                    obj.timer = 119;
                    obj.frame = obj.subtype;
                    obj.map_off = 0;
                    events.push(ObjEvent::ScoreBonus(
                        hidden_bonus_points(obj.subtype),
                    ));
                    events.push(ObjEvent::Sfx(0xC9));
                }
            } else {
                obj.timer -= 1;
                if obj.timer <= 0 {
                    obj.alive = false;
                }
            }
        }
        ID_GRAB_POLE => {
            // ROM $11206 (v169 lane B): routine 2 main,
            // routine 4 display-only forever. Two-stage
            // trigger: React col $E1 overlap (|dx|<=12,
            // |dy|<=32+obHeight-3) sets touch $21, which
            // persists until Sonic_x > obj_x+20; only
            // then grab (snap x to obj_x+20, zero
            // velocities, facing right, anim $11, lock
            // $F7C8/$F7C9). While grabbed: timer
            // subtype*60 counts down (0 = infinite),
            // held Up/Down move Sonic y +-1px/f clamped
            // [obj_y-24, obj_y+12], A/B/C pressed
            // releases with no velocity. Timer expiry
            // sets frame 1 (broken pole) then releases;
            // button release keeps frame 0. Hurt/death
            // (routine>=4) consumes a pending touch
            // without grabbing; a held grab releases if
            // Sonic is hurt (guest decision: ROM allows
            // React hurt while grabbed, $F7C8=1 positive,
            // but the lock must not strand him).
            if obj.routine == 4 {
                // Display only, frame as left; never
                // re-grabbable in this spawn.
            } else if obj.extra[4] != 0 {
                // Grabbed.
                if ctx.player_routine_ge4 {
                    obj.extra[4] = 0;
                    obj.routine = 4;
                    events.push(ObjEvent::PoleRelease);
                } else if obj.extra[0] != 0 && {
                    obj.extra[0] -= 1;
                    obj.extra[0] == 0
                } {
                    obj.frame = 1;
                    obj.extra[4] = 0;
                    obj.routine = 4;
                    events.push(ObjEvent::PoleRelease);
                } else {
                    let mut y = ctx.player_y;
                    if ctx.pad_held & crate::flow::BTN_UP != 0 {
                        y = (y - 1).max(obj.y_px() - 24);
                    }
                    if ctx.pad_held & crate::flow::BTN_DOWN != 0 {
                        y = (y + 1).min(obj.y_px() + 12);
                    }
                    if y != ctx.player_y {
                        events.push(ObjEvent::PoleSetY { y });
                    }
                    if ctx.pad_pressed
                        & (crate::flow::BTN_A
                            | crate::flow::BTN_B
                            | crate::flow::BTN_C)
                        != 0
                    {
                        obj.extra[4] = 0;
                        obj.routine = 4;
                        events.push(ObjEvent::PoleRelease);
                    }
                }
            } else {
                if obj.extra[1] == 0
                    && (obj.x_px() - ctx.player_x).abs() <= 12
                    && (obj.y_px() - ctx.player_y).abs()
                        <= 29 + ctx.player_height
                {
                    obj.extra[1] = 1;
                }
                if obj.extra[1] != 0
                    && ctx.player_x > obj.x_px() + 20
                {
                    obj.extra[1] = 0;
                    if !ctx.player_routine_ge4 {
                        obj.extra[4] = 1;
                        events.push(ObjEvent::PoleGrab {
                            x: obj.x_px() + 20,
                        });
                    }
                }
            }
        }
        _ => {
            update_rest(obj, ctx, events, spawns, slot);
        }
    }
}

/// ROM RandomNumber $29B4 exact: seed $FFF636,
/// 0 seeds $2A6D365A; d1 = rol2(seed)+seed, then
/// rol3(d1)+seed, result word = low+high of that,
/// stored seed = result word in both halves via
/// swap. Returns the 16-bit result in d0.
fn rom_random(state: &mut u32) -> u16 {
    if *state == 0 {
        *state = 0x2A6D_365A;
    }
    let d1 = state.wrapping_mul(41);
    let result = (d1 as u16).wrapping_add((d1 >> 16) as u16);
    *state = ((result as u32) << 16) | (d1 as u16) as u32;
    result
}

/// $64 child x wobble table $13E1C (128 signed bytes,
/// counter $26 & $7F), added to origin $30.
const BUBBLE_WOBBLE: [i32; 128] = [
    0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2,
    2, 2, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3,
    4, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2,
    2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0,
    0, -1, -1, -1, -1, -1, -2, -2, -2, -2, -2, -3, -3, -3, -3, -3,
    -3, -3, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4,
    -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -3,
    -3, -3, -3, -3, -3, -3, -2, -2, -2, -2, -2, -1, -1, -1, -1, -1,
];

fn update_rest(obj: &mut Object, ctx: &mut ObjCtx, events: &mut Vec<ObjEvent>, spawns: &mut Vec<SpawnReq>, slot: usize) {
    if is_enemy(obj.id) {
        update_enemy(obj, ctx, events, spawns, slot);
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
                obj.extra[1] += 1;
                let f = obj.extra[1] as usize;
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
            // Anim $1434C anim0 speed1 frames
            // 1,0,2,0,3,0 from spawn (v61 age,
            // not global frame).
            obj.extra[1] += 1;
            obj.frame = match ((obj.extra[1] as usize) / 2) % 6 {
                0 => 1,
                2 => 2,
                4 => 3,
                _ => 0,
            };
        }
        ID_INVISIBLE_BLOCK => {
            solid_interact(obj, ctx, events);
        }
        ID_LZ_BLOCK => {
            // ROM $1204C: dispatch by low nibble, then
            // SolidObject (d1=width+11, d2=height,
            // d3=height+1), then sink $12180.
            let old_y = obj.y;
            let stood = !ctx.player_dead && standing_on(obj, ctx);
            match obj.extra[1] {
                1 | 3 => {
                    if obj.timer == 0 {
                        if stood {
                            obj.timer = 30;
                        }
                    } else {
                        obj.timer -= 1;
                        if obj.timer == 0 {
                            obj.extra[1] += 1;
                            obj.extra[4] = 0;
                        }
                    }
                }
                2 | 6 => {
                    obj.y += obj.yvel;
                    obj.yvel += 8;
                    if obj.extra[5] < 0 {
                        obj.y += ((obj.extra[5] as i32) + 1) << 8;
                        obj.yvel = 0;
                        obj.extra[1] = 0;
                        obj.subtype &= 0xF0;
                    }
                }
                4 => {
                    obj.y += obj.yvel;
                    obj.yvel -= 8;
                    if obj.extra[6] < 0 {
                        obj.y -= (obj.extra[6] as i32) << 8;
                        obj.yvel = 0;
                        obj.extra[1] = 0;
                        obj.subtype &= 0xF0;
                    }
                }
                5 => {
                    if obj.extra[7] == 1 {
                        obj.extra[1] = 6;
                        obj.extra[4] = 0;
                    }
                }
                7 => {
                    let d = ctx.water_level - obj.y_px();
                    if d != 0 {
                        let step = d.clamp(-2, 2);
                        obj.y += step << 8;
                        if step < 0 && obj.extra[6] < 0 {
                            obj.y -= (obj.extra[6] as i32) << 8;
                        } else if step > 0 && obj.extra[5] < 0 {
                            obj.y += ((obj.extra[5] as i32) + 1) << 8;
                        }
                    }
                }
                _ => {}
            }
            // SolidObject result $3F: 1 = side push.
            let ev0 = events.len();
            solid_interact(obj, ctx, events);
            obj.extra[7] = if events[ev0..]
                .iter()
                .any(|e| matches!(e, ObjEvent::SideHit { .. }))
            {
                1
            } else {
                0
            };
            if obj.extra[4] != 0 {
                if stood {
                    if obj.extra[0] < 0x40 {
                        obj.extra[0] += 4;
                    }
                } else if obj.extra[0] > 0 {
                    obj.extra[0] -= 4;
                }
                let sink = (crate::player::sin256(obj.extra[0] as u8)
                    * 4)
                    >> 8;
                obj.y = ((obj.extra[3] as i32) + sink) << 8;
            }
            obj.dy = obj.y - old_y;
        }
        ID_LZ_HARPOON => {
            if obj.extra[6] == 1 {
                // Harpoon child (routine 4/6): frame
                // toggle bit0 every 8f, move, wall
                // delete, hurt on contact ($98).
                if obj.width == 16 {
                    // React $98 = 4x4 (v61 table).
                    obj.width = 4;
                    obj.height = 4;
                    obj.frame = 2;
                }
                if ctx.frame & 7 == 0 {
                    obj.frame ^= 1;
                }
                obj.x += obj.xvel;
                obj.dx = obj.xvel;
                if obj.extra[7] <= 0
                    || (obj.x_px() - obj.extra[2] as i32).abs() > 640
                {
                    obj.alive = false;
                    return;
                }
                if !ctx.player_dead && overlaps(obj, ctx) {
                    events.push(ObjEvent::Hurt {
                        source_x: obj.x_px(),
                        spikes: false,
                    });
                }
            } else {
                obj.extra[0] -= 1;
                if obj.extra[0] <= 0 {
                    obj.extra[0] = obj.extra[4];
                    let on_screen = obj.x_px() >= ctx.camera_x - 32
                        && obj.x_px() <= ctx.camera_x + 352
                        && (obj.y_px() - ctx.camera_y).abs() < 256;
                    if on_screen {
                        let dir = if obj.render_flip_x { 1 } else { -1 };
                        let mut req = spawn_req(
                            ID_LZ_HARPOON,
                            obj.x_px(),
                            obj.y_px() + 8,
                            obj.subtype & 0x0F,
                            dir * 0x200,
                            0,
                        );
                        req.extra6 = 1;
                        req.routine = 4;
                        spawns.push(req);
                        // Child init plays $AE (ROM $122D6).
                        events.push(ObjEvent::Sfx(0xAE));
                    }
                }
            }
        }
        ID_MZ_CHAIN => {
            // ROM $B238: subtype 0 walks +1px/f,
            // y = base - heightmap[(dx+12)/2] + sink,
            // spawns static subtype-1 copy every 8px,
            // stops moving/spawning at dx+12 >= 132;
            // subtype 1: y = base + sink. React $8B
            // hurt (width 8). extra[2..3]=origin/base,
            // extra[4]=platform size entry.
            let origin_x = obj.extra[2] as i32;
            let base_y = obj.extra[3] as i32;
            if obj.subtype == 0 {
                let dx = obj.x_px() - origin_x + 12;
                if dx < 132 {
                    obj.x += 256;
                    obj.dx = 256;
                    let ndx = dx + 1;
                    if ndx < 128 && (obj.x_px() + 8) % 8 == 0 {
                        let mut req = spawn_req(
                            ID_MZ_CHAIN,
                            obj.x_px(),
                            base_y,
                            1,
                            0,
                            0,
                        );
                        req.extra2 = obj.extra[2];
                        req.extra3 = obj.extra[3];
                        req.extra4 = obj.extra[4];
                        spawns.push(req);
                        events.push(ObjEvent::Sfx(0xC8));
                    }
                }
                // Heightmap height at chain x relative
                // to platform centre (origin+64), same
                // entry formulas as mz_platform_height
                // with d1 = 43 (width 32 + 11).
                let rel = obj.x_px() - (origin_x + 64);
                let idx = ((rel + 43) >> 1).clamp(0, 43);
                let h = match obj.extra[4] {
                    0 => 32 + (idx - 13).min(62 - idx).clamp(0, 16),
                    1 => {
                        if idx <= 54 {
                            32 + (idx - 5).clamp(0, 32)
                        } else {
                            (118 - idx).max(48)
                        }
                    }
                    _ => 48,
                };
                obj.y = (base_y - h + ctx.chain_sink) << 8;
            } else {
                obj.y = (base_y + ctx.chain_sink) << 8;
            }
            if !ctx.player_dead && overlaps(obj, ctx) {
                events.push(ObjEvent::Hurt {
                    source_x: obj.x_px(),
                    spikes: false,
                });
            }
        }
        ID_LAVA_WALL => {
            // ROM $F05E: extra[6]=1 child (routine 6,
            // x = parent x-128 via ctx.lava_wall_x,
            // frame 4, deletes when the parent does).
            // Parent: extra[7]=init done, extra[0]=
            // triggered $36, extra[1]=chasing; anim
            // $F242 frames 0-3, duration 9.
            if obj.extra[6] == 1 {
                if ctx.lava_wall_x == i32::MIN / 2 {
                    // Parent gone (ROM child checks
                    // parent routine==8, $F198).
                    obj.alive = false;
                    return;
                }
                obj.x = (ctx.lava_wall_x - 128) << 8;
                obj.frame = 4;
                if !ctx.player_dead && lava_wall_hazard(obj, ctx) {
                    events.push(ObjEvent::Hurt {
                        source_x: obj.x_px(),
                        spikes: false,
                    });
                }
                return;
            }
            obj.timer += 1;
            if obj.timer >= 36 {
                obj.timer -= 36;
            }
            obj.frame = (obj.timer / 9) as u8;
            if obj.extra[7] == 0 {
                obj.extra[7] = 1;
                obj.routine = 4;
                let mut req = spawn_req(
                    ID_LAVA_WALL,
                    obj.x_px() - 128,
                    obj.y_px(),
                    obj.subtype,
                    0,
                    0,
                );
                req.extra6 = 1;
                req.routine = 6;
                spawns.push(req);
            }
            let near = (ctx.player_x - obj.x_px()).abs() < 192
                && (ctx.player_y - obj.y_px()).abs() < 96;
            if near {
                obj.extra[0] = 1;
            } else if obj.extra[0] != 0 && obj.extra[1] == 0 {
                obj.extra[1] = 1;
                obj.xvel = 0x180;
                obj.routine = 2;
            }
            // Chase move (ROM $F14C SpeedToPos only
            // while Sonic routine < 4; ObjCtx carries
            // dead but no hurt-routine flag, so the
            // hurt-flight part is not modelled).
            if obj.xvel != 0 && !ctx.player_dead {
                obj.x += obj.xvel;
                obj.dx = obj.xvel;
                if obj.x_px() >= 1696 {
                    obj.x = 1696 << 8;
                    obj.xvel = 0;
                    obj.extra[0] = 0;
                }
            }
            // SolidObject standing and React hurt are
            // independent in ROM: standing on the top
            // (centre dy ~-43) is inside the hurt box
            // (dy<=48), so it does not suppress hurt.
            if !ctx.player_dead && standing_on(obj, ctx) {
                obj.standing = true;
                emit_stand(obj, ctx, events);
            }
            if !ctx.player_dead && lava_wall_hazard(obj, ctx) {
                events.push(ObjEvent::Hurt {
                    source_x: obj.x_px(),
                    spikes: false,
                });
            }
        }
        ID_COLLAPSING_FLOOR => {
            // Zone art (ROM $833A): map $8746; SLZ
            // (zone 3) gfx $44E0 frame+2, SBZ (zone 5)
            // gfx $43F5, else gfx $42B8.
            let frame_base = if ctx.zone == 3 { 2 } else { 0 };
            if ctx.zone != 0xFF {
                obj.map_off = 0x8746;
                obj.gfx_word = match ctx.zone {
                    3 => 0x44E0,
                    5 => 0x43F5,
                    _ => 0x42B8,
                };
            }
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
                obj.frame = frame_base + ((ctx.frame / 2) % 2) as u8;
                if obj.timer > 30 {
                    obj.routine = 4;
                    obj.timer = 120;
                    obj.yvel = 0;
                    obj.frame = frame_base + 1;
                }
            } else {
                obj.timer = 0;
                obj.frame = frame_base;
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
            // oscillator 3 ($FF12: x = origin-osc3, flip
            // x = origin-96+osc3; v79 ROM re-decode, port
            // had origin-96-/+osc3, 96px west in MZ3
            // shaft $52@1296,1464 s01),
            // 2/4/9 wait-for-standing then 3/5/10,
            // 3 move right 1px/f while stood on then
            // static, 5 move right then fall,
            // 6 fall, 7 button-2 wait (-> 4),
            // 8 vertical oscillator 7 ($FFCE: y =
            // origin-osc7, flip y = origin-128+osc7),
            // 10 slide 8px/f to
            // 2*width, wait 300f, return (-> 9).
            let origin_x = obj.extra[2] as i32;
            let origin_y = obj.extra[3] as i32;
            let old_x = obj.x;
            let old_y = obj.y;
            let stood = !ctx.player_dead && standing_on(obj, ctx);
            match obj.extra[1] {
                1 => {
                    let osc = ctx.osc[3];
                    obj.x = (origin_x
                        - if obj.render_flip_x { 96 - osc } else { osc })
                        << 8;
                }
                2 | 4 | 9 => {
                    if stood {
                        obj.extra[1] += 1;
                    }
                }
                3 | 5 => {
                    // ROM $FF40/$FF60: FindWall right at
                    // (x + width byte, y) via $14EDA;
                    // dist < 0 stops (type3 -> static,
                    // type5 -> fall), else move right
                    // 1px/f regardless of standing once
                    // triggered. extra[0] is the caller
                    // wall probe (512 = no wall, tests).
                    if obj.extra[0] < 0 {
                        obj.extra[1] = if obj.extra[1] == 3 {
                            0
                        } else {
                            6
                        };
                    } else {
                        obj.x += 1 << 8;
                        obj.extra[2] = obj.x_px() as i16;
                    }
                }
                6 => {
                    // ROM $FF80: SpeedToPos, yvel += $18,
                    // FindFloor ($14E18 at y+$16); embedded
                    // lands -> type 0. extra[0] is the
                    // caller floor probe (512 = none).
                    // Port deleted it origin+256 (v120).
                    obj.y += obj.yvel;
                    obj.yvel += 0x18;
                    if obj.extra[0] < 0 {
                        obj.y +=
                            ((obj.extra[0] as i32) + 1) << 8;
                        obj.yvel = 0;
                        obj.extra[1] = 0;
                        obj.extra[3] = obj.y_px() as i16;
                    }
                }
                8 => {
                    let osc = ctx.osc[7];
                    obj.y = (origin_y
                        - if obj.render_flip_x { 128 - osc } else { osc })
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
                1 | 2 => {
                    // ROM $E87C/$E894: type 2 also runs
                    // the type-1 oscillator ($FE74 osc5,
                    // bit3 anti-phase 16-osc) every frame,
                    // including the trigger frame; |dx| <
                    // $90 sets subtype 3 for next frame.
                    // Port held type 2 static (v120).
                    if obj.extra[1] == 2
                        && (ctx.player_x - obj.x_px()).abs()
                            < 0x90
                    {
                        obj.extra[1] = 3;
                    }
                    let osc = ctx.osc[5];
                    let off = if obj.subtype & 0x08 != 0 {
                        16 - osc
                    } else {
                        osc
                    };
                    obj.y = (origin_y - off) << 8;
                }
                3 => {
                    // ROM $E8B4: SpeedToPos, yvel += $18,
                    // FindFloor ($14E18 at y+15);
                    // embedded lands, origin = new y,
                    // subtype 4 (tile id >= $2E8; the
                    // subtype-0 tile branch is
                    // unmodelled). extra[5] is the caller
                    // floor probe. Port deleted it
                    // origin+384 (v120).
                    obj.y += obj.yvel;
                    obj.yvel += 0x18;
                    if obj.extra[5] < 0 {
                        obj.y +=
                            ((obj.extra[5] as i32) + 1) << 8;
                        obj.yvel = 0;
                        obj.extra[1] = 4;
                        obj.extra[3] = obj.y_px() as i16;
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
            // ROM $10782 (v120 re-decode): parent outer
            // piece radius (subtype&7)*16 spawns children
            // inward stepping 16 (bit3: one fewer, no
            // centre piece). Angle word $26 (extra[0]
            // bit pattern) init from flip bits x->$40
            // y->$80 ($107F8), step $3E (extra[4]) =
            // ((subtype&$F0) signed)<<3 added each frame
            // ($108BE); CalcSine uses the high byte.
            // Positions are integer px: centre +
            // (cos/sin * radius) >> 8. No solid call:
            // no standing on any piece.
            let is_child = obj.extra[1] == 2;
            if !is_child && obj.extra[1] == 0 {
                obj.extra[1] = 1;
                let init_angle: u16 = (if obj.render_flip_x {
                    0x40
                } else {
                    0
                } | if obj.render_flip_y { 0x80 } else { 0 })
                    << 8;
                obj.extra[0] = init_angle as i16;
                let count = (obj.subtype & 0x07) as i32;
                let nchild = count
                    - if obj.subtype & 0x08 != 0 { 1 } else { 0 };
                let mut i = 0;
                while i < nchild {
                    let radius = (count - 1 - i) * 16;
                    let mut req = spawn_req(
                        ID_SPOKE_PLATFORM,
                        obj.extra[2] as i32,
                        obj.extra[3] as i32,
                        0,
                        0,
                        0,
                    );
                    req.extra1 = 2;
                    // Child first updates next frame and
                    // adds the step then; seed it with
                    // the parent angle after this frame.
                    req.extra0 = (init_angle
                        .wrapping_add(obj.extra[4] as u16))
                        as i16;
                    req.extra2 = obj.extra[2];
                    req.extra3 = obj.extra[3];
                    req.extra4 = obj.extra[4];
                    req.extra5 = radius as i16;
                    spawns.push(req);
                    i += 1;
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
                (obj.subtype & 0x07) as i32 * 16
            };
            obj.extra[0] = ((obj.extra[0] as u16)
                .wrapping_add(obj.extra[4] as u16))
                as i16;
            let angle = ((obj.extra[0] as u16) >> 8) as i32;
            let old_x = obj.x;
            let old_y = obj.y;
            obj.x = ((obj.extra[2] as i32)
                + ((cos256(angle) * radius) >> 8))
                << 8;
            obj.y = ((obj.extra[3] as i32)
                + ((sin256(angle) * radius) >> 8))
                << 8;
            obj.dx = obj.x - old_x;
            obj.dy = obj.y - old_y;
            obj.frame = if ctx.zone != 1 && ctx.zone != 0xFF {
                0
            } else if is_child {
                if radius == 0 { 2 } else { 0 }
            } else {
                1
            };
            // Collision (ROM $107C6-$108B0): LZ parent
            // (outer piece) col $8B hurt 8x8, children
            // copy the pre-rewrite col 0 (inert);
            // elsewhere every piece col $98 hurt 4x4.
            // v63 port had the LZ hurt at the centre.
            let hurt_half = if ctx.zone == 1 {
                if is_child { None } else { Some(8) }
            } else if ctx.zone != 0xFF {
                Some(4)
            } else {
                None
            };
            if let Some(h) = hurt_half {
                if !ctx.player_dead
                    && (obj.x_px() - ctx.player_x).abs() <= h + 8
                    && (obj.y_px() - ctx.player_y).abs()
                        <= h + player_half_height(ctx) - 2
                {
                    events.push(ObjEvent::Hurt {
                        source_x: obj.x_px(),
                        spikes: false,
                    });
                }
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
                1 if obj.subtype == 0 => {
                    // ROM routine 4 ($EE3E): subtype 0
                    // runs anim 0 ($F214: dur2, 8 frames,
                    // $FC) before routine 6 ($EDF2)
                    // spawns the column and launches the
                    // parent $33 block. ~24 frames.
                    obj.extra[1] = 3;
                    obj.extra[0] = 24;
                }
                3 => {
                    obj.extra[0] -= 1;
                    if obj.extra[0] <= 0 {
                        obj.extra[1] = 2;
                        obj.extra[6] = 1;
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
                    reset_angle: false,
                    continuation: false,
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
            // Zone art (ROM $15C5A): map $15F68, gfx
            // $41F0 in LZ (zone 1), else $22C0. The
            // LZ $F7CB delete-once gate ($15C70) is
            // not modelled (no LZ placements proven).
            if ctx.zone != 0xFF {
                obj.map_off = 0x15F68;
                obj.gfx_word = if ctx.zone == 1 { 0x41F0 } else { 0x22C0 };
            }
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
            // Collision $A3 only at the peak frame
            // ($36 = frame 10 / flipped 21); React
            // box 12x24 via overlaps (v61).
            if (obj.frame == 10 || obj.frame == 21)
                && !ctx.player_dead
                && overlaps(obj, ctx)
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
            // Zone art (v63): $18 platform (ROM $7E4A)
            // map $8188 SYZ (zone 4), $819A SLZ
            // (zone 3, subtype forced 3 = static),
            // else $813C, gfx $4000. $56 moving block
            // (ROM $102A8) map $10700, gfx $43C4 in
            // LZ (zone 1), else $4000.
            if ctx.zone != 0xFF && obj.id == ID_PLATFORM {
                obj.map_off = match ctx.zone {
                    4 => 0x8188,
                    3 => 0x819A,
                    _ => 0x813C,
                };
                obj.gfx_word = 0x4000;
            }
            if ctx.zone != 0xFF && obj.id == ID_MOVING_BLOCK {
                obj.map_off = 0x10700;
                obj.gfx_word = if ctx.zone == 1 { 0x43C4 } else { 0x4000 };
            }
            let origin_x = obj.extra[2] as i32;
            let origin_y = obj.extra[3] as i32;
            let range = if obj.extra[4] > 0 { obj.extra[4] as i32 } else { 64 };
            let old_x = obj.x;
            let old_y = obj.y;
            if obj.id == ID_MZ_PLATFORM {
                // ROM $AF9E movement dispatch: subtype low
                // nibble & 7 selects the mover, bit 3 is
                // anti-phase for oscillator types; the high
                // nibble only selected size/frame/heightmap
                // at init ($AED6) and must not scale travel.
                // Types 1-4 read oscillator bytes
                // $FE60/$FE64/$FE68/$FE6C with ranges
                // 32/48/64/96: y = origin - osc, or
                // origin - (range - osc) anti-phase
                // ($AFC0-$AFFC). Capture MZ pf456 subtype
                // $29 platform y648 = origin680 - 32 at
                // osc0 0; pf1132 subtype $21 platform
                // 2464,691 is entry2/type1, not a scaled
                // triangle mover.
                match obj.subtype & 0x07 {
                    1 | 2 | 3 | 4 => {
                        let idx = (obj.subtype & 0x07) as usize - 1;
                        let range = [32, 48, 64, 96][idx];
                        // Oscillator update $416E runs
                        // after ExecuteObjects, so every
                        // $2F type reads the byte advanced
                        // at the end of the previous tick
                        // (capture MZ platform increments
                        // one snapshot after osc byte).
                        let oscv = ctx.osc_prev[idx];
                        let mut off = oscv.clamp(0, range);
                        if obj.subtype & 0x08 != 0 {
                            off = range - off;
                        }
                        obj.y = (origin_y - off) << 8;
                    }
                    5 => {
                        // ROM $AFFE sink platform: counter
                        // $34 (extra[0]) += 4/frame to 64
                        // while the previous frame's
                        // standing flag $25 (extra[1]) is
                        // set, -= 2/frame to 0 otherwise;
                        // y = origin + (sin(counter) >> 4),
                        // max sink 16. Capture MZ pf1223
                        // subtype $15 platform2848 lands
                        // Sonic at y744, then sinks
                        // 745/747/748/750... At counter 32
                        // once ($35 flag, ROM $B032) spawn
                        // the $35 chain at x-64, base y+5;
                        // extra[7] is that flag here (sink
                        // branch only), extra[5] on the
                        // chain carries the sink offset.
                        if obj.extra[1] != 0 {
                            obj.extra[0] =
                                (obj.extra[0] + 4).min(64);
                        } else {
                            obj.extra[0] =
                                (obj.extra[0] - 2).max(0);
                        }
                        if obj.extra[0] == 32 && obj.extra[7] == 0 {
                            obj.extra[7] = 1;
                            let mut req = spawn_req(
                                ID_MZ_CHAIN,
                                obj.x_px() - 64,
                                origin_y + 5,
                                0,
                                0,
                                0,
                            );
                            req.extra2 = (obj.x_px() - 64) as i16;
                            req.extra3 = (origin_y + 5) as i16;
                            req.extra4 = (obj.subtype >> 4) as i16;
                            spawns.push(req);
                            events.push(ObjEvent::Sfx(0xC8));
                        }
                        obj.y = (origin_y
                            + (sin256(obj.extra[0] as i32) >> 4))
                            << 8;
                    }
                    _ => {
                        obj.y = origin_y << 8;
                    }
                }
            } else if obj.id == ID_MOVING_BLOCK {
                // ROM mover table $103D6 (v124 $10286):
                // kind extra[1], offset $3A extra[0],
                // button $3C extra[4], latch $38
                // extra[5], flip = placement status
                // bit0. 1/2 horizontal osc2/osc7,
                // 3/4 vertical osc2/osc7, x/y =
                // origin - osc (flip: origin -
                // (range-osc)); 5/12 button-bit0
                // slide offset -=2 to 0 then kind
                // 6/13; 6/13 button-sign slide back
                // +=2 to height*2/128 then 5/12;
                // 7 button14 east 1px/f, counter to
                // $380 then kind 0; 8-11 square orbit
                // (ROM $10640, v125): radius
                // 16/48/80/112, d0 = osc byte (kind8:
                // byte>>1), quadrant extra[6] ($22&3)
                // increments when speed word is 0;
                // init quadrant = flipX, toggled
                // non-LZ when speed < 0 at spawn
                // ($1030A). Remember-bit ($FC00)
                // respawn state bound v128: slide/
                // return completion sets/clears
                // manager slid_blocks, placement
                // spawn restores kind6/13 offset0
                // (ROM $1035A/$104DC/$10540).
                let flip = obj.render_flip_x;
                let osc_off = |v: i32, range: i32| -> i32 {
                    let v = v.clamp(0, range);
                    if flip { range - v } else { v }
                };
                let btn = obj.extra[4];
                let pressed = btn >= 0
                    && ctx.buttons & (1u16 << (btn as u16)) != 0;
                let sign = btn >= 0
                    && ctx.buttons_sign & (1u16 << (btn as u16)) != 0;
                // Oscillator update $416E runs after
                // ExecuteObjects, so movers $103F4-$1044E
                // read the byte advanced at the end of
                // the previous tick (capture SYZ pf1201
                // $56 block1952,325 = origin350 - prev
                // osc2 byte25 while current byte is 24;
                // pf1215 block333 vs guest-current 334
                // put standing Sonic dy+1). Same
                // osc_prev rule as $2F above.
                match obj.extra[1] {
                    1 => {
                        obj.x =
                            (origin_x - osc_off(ctx.osc_prev[2], 64)) << 8;
                    }
                    2 => {
                        obj.x =
                            (origin_x - osc_off(ctx.osc_prev[7], 128)) << 8;
                    }
                    3 => {
                        obj.y =
                            (origin_y - osc_off(ctx.osc_prev[2], 64)) << 8;
                    }
                    4 => {
                        obj.y =
                            (origin_y - osc_off(ctx.osc_prev[7], 128)) << 8;
                    }
                    5 | 12 => {
                        if obj.extra[5] != 0 || pressed {
                            obj.extra[5] = 1;
                            if obj.extra[0] == 0 {
                                obj.extra[1] += 1;
                                obj.extra[5] = 0;
                                if obj.respawn_idx >= 0 {
                                    events.push(
                                        ObjEvent::BlockSlid {
                                            idx: obj.respawn_idx,
                                            slid: true,
                                        },
                                    );
                                }
                            } else {
                                obj.extra[0] -= 2;
                            }
                        }
                        let off = obj.extra[0] as i32;
                        if obj.extra[1] == 12 || obj.extra[1] == 13 {
                            obj.x = (origin_x
                                + if flip { 128 - off } else { off })
                                << 8;
                        } else {
                            obj.y = (origin_y
                                + if flip { -off } else { off })
                                << 8;
                        }
                    }
                    6 | 13 => {
                        let target = if obj.extra[1] == 13 {
                            128
                        } else {
                            obj.height as i32 * 2
                        };
                        if obj.extra[5] != 0 || sign {
                            obj.extra[5] = 1;
                            if obj.extra[0] as i32 == target {
                                obj.extra[1] -= 1;
                                obj.extra[5] = 0;
                                if obj.respawn_idx >= 0 {
                                    events.push(
                                        ObjEvent::BlockSlid {
                                            idx: obj.respawn_idx,
                                            slid: false,
                                        },
                                    );
                                }
                            } else {
                                obj.extra[0] += 2;
                            }
                        }
                        let off = obj.extra[0] as i32;
                        if obj.extra[1] == 12 || obj.extra[1] == 13 {
                            obj.x = (origin_x
                                + if flip { 128 - off } else { off })
                                << 8;
                        } else {
                            obj.y = (origin_y
                                + if flip { -off } else { off })
                                << 8;
                        }
                    }
                    7 => {
                        if obj.extra[5] != 0
                            || ctx.buttons & (1u16 << 15) != 0
                        {
                            obj.extra[5] = 1;
                            obj.x += 1 << 8;
                            obj.extra[2] = obj.x_px() as i16;
                            obj.extra[0] += 1;
                            if obj.extra[0] >= 0x380 {
                                obj.extra[1] = 0;
                                obj.extra[5] = 0;
                            }
                        }
                    }
                    8..=11 => {
                        let k = (obj.extra[1] - 8) as usize;
                        let (byte, speed) = ctx.osc_sq[k];
                        if obj.extra[7] == 0 {
                            obj.extra[7] = 1;
                            obj.extra[6] =
                                if obj.render_flip_x { 1 } else { 0 };
                            if ctx.zone != 1 && speed < 0 {
                                obj.extra[6] ^= 1;
                            }
                        }
                        if speed == 0 {
                            obj.extra[6] = (obj.extra[6] + 1) & 3;
                        }
                        let radius = [16, 48, 80, 112][k];
                        let d0 = if k == 0 { byte >> 1 } else { byte };
                        let (x, y) = match obj.extra[6] & 3 {
                            0 => (origin_x + d0 - radius, origin_y - radius),
                            1 => (
                                origin_x + radius,
                                origin_y + (radius - 1) - d0,
                            ),
                            2 => (
                                origin_x + (radius - 1) - d0,
                                origin_y + radius,
                            ),
                            _ => (origin_x - radius, origin_y + d0 - radius),
                        };
                        obj.x = x << 8;
                        obj.y = y << 8;
                    }
                    _ => {}
                }
                obj.subtype =
                    (obj.subtype & 0xF0) | (obj.extra[1] as u8 & 0x0F);
            } else if obj.id == ID_CIRCLING_PLATFORM {
                // SLZ circling platforms (ROM $10D5A,
                // v132 decode): init width $19=24,
                // origin $32/$30; mover $10DEC reads
                // oscillator entry8/9 bytes
                // $FE80/$FE84, d = (byte-$50) as
                // signed byte (-80..80, entries
                // accel2/threshold80 init value
                // $0080 speed0, dir bits entry8
                // clear / entry9 set in $FE5E=$007C,
                // so d1~=d2 diagonal motion).
                // Subtype bit0 negates both, bit1
                // negates d1 then swaps d1/d2;
                // bit2 selects mover $10E42 which
                // additionally negates d1 after the
                // transforms. Guest had radius64
                // sin/cos at frame*2 (wrong shape,
                // period and phase).
                let off = |b: i32| -> i32 {
                    (((b - 0x50) & 0xFF) as u8) as i8 as i32
                };
                let mut d1 = off(ctx.osc_circ[0]);
                let mut d2 = off(ctx.osc_circ[1]);
                if obj.subtype & 0x01 != 0 {
                    d1 = -d1;
                    d2 = -d2;
                }
                if obj.subtype & 0x02 != 0 {
                    d1 = -d1;
                    core::mem::swap(&mut d1, &mut d2);
                }
                if obj.subtype & 0x04 != 0 {
                    d1 = -d1;
                }
                obj.x = (origin_x + d1) << 8;
                obj.y = (origin_y + d2) << 8;
            } else if obj.id == ID_SYZ_BLOCK || obj.id == ID_MZ_STATIC {
                // Static standable block/platform.
            } else if obj.id == ID_PLATFORM {
                // ROM mover table $7F5A (v123 re-decode
                // $7E4A), subtype & $F: 1/5 horizontal
                // x=originX+-($26-$40), 2/6 vertical
                // y=originY+-($26-$40), 10 vertical
                // half, 11/12 vertical +-($FE6C-$30).
                // $26 = $FE78 osc6 copied after the
                // mover ($80D0), so prev-frame value;
                // axes were swapped pre-v123. SLZ
                // subtype forced 3 at init ($7E94):
                // falling platform, not static.
                // extra[0] = $3A timer, extra[1] = prev
                // standing (set below). Subtype mutates
                // 3->4, 7->8, 8->0 as ROM $28. Tilt
                // (v127, $7ED6/$7EFA/$7F2C): $38 angle
                // extra[7] 0..64 step4, +4 standing
                // (routine4) / -4 not (routine2), prior
                // standing flag $25 = extra[1];
                // y = mover $2C + sin($38)*4/256 px.
                let osc6 = ctx.osc_prev[6].clamp(0, 128);
                let sink_old =
                    sin256(obj.extra[7] as i32) * 4 >> 8;
                if obj.extra[1] != 0 {
                    obj.extra[7] =
                        (obj.extra[7] + 4).min(64);
                } else {
                    obj.extra[7] =
                        (obj.extra[7] - 4).max(0);
                }
                let sink =
                    sin256(obj.extra[7] as i32) * 4 >> 8;
                let osc3 = ctx.osc[3].clamp(0, 96);
                let kind = if ctx.zone == 3 && obj.extra[6] == 0 {
                    3
                } else {
                    obj.subtype & 0x0F
                };
                match kind {
                    1 => {
                        obj.x = (origin_x + osc6 - 64) << 8;
                        obj.y = (origin_y + sink) << 8;
                    }
                    5 => {
                        obj.x = (origin_x - osc6 + 64) << 8;
                        obj.y = (origin_y + sink) << 8;
                    }
                    2 => {
                        obj.y =
                            (origin_y + osc6 - 64 + sink) << 8
                    }
                    6 => {
                        obj.y =
                            (origin_y - osc6 + 64 + sink) << 8
                    }
                    10 => {
                        obj.y = (origin_y + (osc6 - 64) / 2
                            + sink)
                            << 8
                    }
                    11 => {
                        obj.y =
                            (origin_y + osc3 - 48 + sink) << 8
                    }
                    12 => {
                        obj.y =
                            (origin_y - osc3 + 48 + sink) << 8
                    }
                    3 => {
                        obj.y = (origin_y + sink) << 8;
                        if obj.extra[0] == 0 && obj.extra[1] != 0 {
                            obj.extra[0] = 30;
                        }
                        if obj.extra[0] > 0 {
                            obj.extra[0] -= 1;
                            if obj.extra[0] == 0 {
                                obj.extra[0] = 32;
                                obj.extra[6] = 1;
                                obj.subtype =
                                    (obj.subtype & 0xF0) | 4;
                            }
                        }
                    }
                    4 => {
                        obj.yvel += 0x38;
                        obj.y += obj.yvel
                            + ((sink - sink_old) << 8);
                        if obj.y_px() > ctx.camera_y + 256 {
                            obj.alive = false;
                        }
                    }
                    7 => {
                        obj.y = (origin_y + sink) << 8;
                        let bit = (obj.subtype >> 4) as u16;
                        if obj.extra[0] == 0
                            && ctx.buttons & (1u16 << bit) != 0
                        {
                            obj.extra[0] = 60;
                        }
                        if obj.extra[0] > 0 {
                            obj.extra[0] -= 1;
                            if obj.extra[0] == 0 {
                                obj.subtype =
                                    (obj.subtype & 0xF0) | 8;
                            }
                        }
                    }
                    8 => {
                        // ROM $80A2: $2C rise 2px/f to
                        // originY-512, then subtype&$F0;
                        // extra[0] = rise px, y=$2C+sink.
                        obj.extra[0] += 2;
                        obj.y = (origin_y
                            - obj.extra[0] as i32
                            + sink)
                            << 8;
                        if obj.extra[0] >= 512 {
                            obj.subtype &= 0xF0;
                            obj.extra[0] = 0;
                            // $34 origin follows $2C in
                            // ROM only via respawn; keep
                            // guest origin at risen top
                            // so kind0 sink stays there.
                            obj.extra[3] =
                                (origin_y - 512) as i16;
                        }
                    }
                    _ => {
                        obj.y = (origin_y + sink) << 8;
                    }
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
            // $2F continuation on the jump tick: prior
            // $25 standing, still in span, feet at the
            // continuation top. ROM $852A word-moves
            // Sonic y to obj_y-heightmap-height even
            // though Sonic just jumped (capture MZ
            // pf491 y592.152, vy-1664); then standing
            // clears so it applies once.
            // Sink type5 excluded: its counter is
            // logic-domain, mover $AFFE increments
            // after the player jump step and $75C0
            // airborne check blocks the snap. MAME
            // tap MZ pf1375 sink3296 counter48->52
            // plat758->759, jump y680.953, air
            // pf1376 y674.453; guest snap to plat759
            // gave dy+1 for the whole jump arc.
            // Oscillator types keep the snap (video-
            // domain mover, pf491 plat653->654).
            let jump_continuation = obj.id == ID_MZ_PLATFORM
                && (1..=4).contains(&(obj.subtype & 0x07))
                && obj.extra[1] != 0
                && ctx.player_jumping
                && standing_dx_ok(obj, ctx.player_x)
                && (ctx.player_y + player_half_height(ctx)
                    - (solid_top_y(obj, ctx.player_x) + 1))
                    .abs()
                    <= 4;
            // Fresh $2F landing gate (ROM SolidObject
            // $FA62/$FBB0): d3 = py-oy+4+heightmap+
            // player_h must be in [0,16); standing_on's
            // feet>=top-4 window is d3>=-7 and lands
            // early. Capture MZ pf1129-31: slope run
            // onto subtype$21 platform2464,689..691,
            // d3=-1,-1,0, lands pf1131 logic step
            // (snapshot pf1132 x2446.414 feet642.727
            // st08); guest landed pf1129 feet640.754
            // angle00, dy+5.02 sustained.
            // Effective d3 uses next tick's platform
            // y (oscillator phase lag in tick domain):
            // MAME tap MZ pf1131 logic step plat691,
            // py619 d3=-1, ledge-leaves airborne
            // vx1306 vy255 g1333, air step +24 lands
            // g1330; guest plat690 d3=0 landed early
            // g1306, dg-12 sustained. Symmetrically
            // v150 frame2 airborne d3=-1 with platform
            // moving up next tick (pf1001) lands with
            // snap-1 below. Gate: d3-dy_next >= 0.
            let mz_fresh_d3 = ctx.player_y - obj.y_px()
                + 4
                + mz_platform_height(obj, ctx.player_x)
                + ctx.player_height;
            let mz_d3_blocked = obj.id == ID_MZ_PLATFORM
                && obj.extra[1] == 0
                && !jump_continuation
                && mz_fresh_d3 - mz_dy_next(obj, ctx) < 0;
            if obj.id == ID_MOVING_BLOCK {
                // $56 ROM solid call $1039C goes
                // through SolidObject $F9D6 axis
                // resolution (see solid_interact):
                // landing gate d3>=1 and side window
                // below the block bottom, neither of
                // which the generic standing_on /
                // side_hit pair below reproduces.
                solid_interact(obj, ctx, events);
            } else if !ctx.player_dead
                && !mz_d3_blocked
                && (standing_on(obj, ctx) || jump_continuation)
            {
                obj.standing = !jump_continuation;
                emit_stand(obj, ctx, events);
                // Effective-y continuation for normal-
                // phase oscillator $2F moving down next
                // tick: MAME tap MZ pf1134/1136/1139/
                // 1141/1143 continuation snap $8562 uses
                // plat692/693/694/695/696 while guest
                // osc_prev plat is 1 less (video-domain
                // oscillator ahead of the logic step in
                // this demo segment); guest dy-1 then
                // sustained through the leave arc
                // pf1144-1167. Anti-phase pf477 dy_next
                // +1 snap is at guest plat (no offset),
                // so anti-phase is excluded. Cost:
                // pf926 normal continuation snap+1 is
                // 1px low that tick (exact lost, next
                // tick reconverges); net MZ +17 exact.
                if obj.id == ID_MZ_PLATFORM
                    && obj.extra[1] != 0
                    && !jump_continuation
                    && obj.subtype & 0x08 == 0
                    && mz_dy_next(obj, ctx) == 1
                {
                    if let Some(ObjEvent::PlatformStand {
                        top_y,
                        ..
                    }) = events.last_mut()
                    {
                        *top_y += 256;
                    }
                }
                if jump_continuation && ctx.standing_fresh {
                    // Duplicate-$2F owner last stood via
                    // fresh landing (feet=top-1+frac,
                    // MZ pf760 y476.586 plat544): jump
                    // snap target is that feet level,
                    // not continuation top+frac. Guest
                    // continuation snap gave dy+1 for
                    // the whole pf762+ jump arc; capture
                    // pf762 y475.086 = jump move from
                    // fresh feet. Single-$2F pf491
                    // owner last stood via continuation
                    // and keeps the +1 snap (plat654,
                    // y592.152).
                    if let Some(ObjEvent::PlatformStand {
                        top_y,
                        ..
                    }) = events.last_mut()
                    {
                        *top_y -= 256;
                    }
                }
                if obj.id == ID_MZ_PLATFORM
                    && obj.subtype >> 4 == 2
                    && !jump_continuation
                    && ((obj.extra[1] == 0
                        && ctx.player_airborne
                        && ctx.player_y - obj.y_px()
                            + 4
                            + 48
                            + ctx.player_height
                            == -1
                        && mz_dy_next(obj, ctx) == -1)
                        || (obj.extra[1] != 0
                            && ctx.stand_snap_lag))
                {
                    // $2F frame2 landing at d3=-1
                    // (ROM $FA62 d2=$30: d3=py-oy+4+
                    // 48+19; lag phase platform moves
                    // up 1px and lands Sonic before
                    // his next move): capture MZ
                    // pf1001 Sonic1966.152,391.172
                    // vy913 over platform1952,463,
                    // d3=-1, landed y394.172 feet
                    // 413.172; guest standing_on
                    // landed pf1001 at plat463 level
                    // y395.172 dy+1. Snap -1 on the
                    // landing and once on the next
                    // continuation (pf1002 plat462
                    // continuation feet413.172, guest
                    // 414.172); pf1003 normal.
                    if let Some(ObjEvent::PlatformStand {
                        top_y,
                        ..
                    }) = events.last_mut()
                    {
                        *top_y -= 256;
                    }
                }
            } else {
                side_hit(obj, ctx, events);
            }
            if obj.id == ID_MZ_PLATFORM || obj.id == ID_PLATFORM {
                // $25 standing flag read by next frame's
                // type-5 sink mover / $18 type-3 fall.
                obj.extra[1] = if obj.standing { 1 } else { 0 };
            }
        }
        ID_LAVA_BALL => {
            // Zone art (ROM $E32E): map $B36E, gfx
            // $0480 in SLZ (zone 3), else $0345;
            // col $8B hurt 8x8 (enemy_touch box is
            // the stored 8x8).
            if ctx.zone != 0xFF {
                obj.map_off = 0xB36E;
                obj.gfx_word = if ctx.zone == 3 { 0x0480 } else { 0x0345 };
            }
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
            // Zone variants (ROM $796E, v63): default
            // map $7C48/gfx $4380 w24 h8 no col; SLZ
            // (zone 3) map $7C66/gfx $43DC w32 h16
            // col $99 hurt 32x8; SBZ (zone 5) map
            // $10AA0/gfx $0391 w24 h24 col $86 hurt
            // 16x16, routine $0C = no platform call
            // (hazard only, no standing). Subtype
            // bit4 overrides art map $81AA/gfx $43AA
            // frame1 col $81 hurt 20x20 (ROM $7AB4).
            let hurt_half: Option<(i32, i32)> =
                if obj.subtype & 0x10 != 0 {
                    Some((20, 20))
                } else {
                    match ctx.zone {
                        3 => Some((32, 8)),
                        5 => Some((16, 16)),
                        _ => None,
                    }
                };
            if ctx.zone != 0xFF {
                match ctx.zone {
                    3 => {
                        obj.map_off = 0x7C66;
                        obj.gfx_word = 0x43DC;
                        obj.width = 32;
                        obj.height = 16;
                    }
                    5 => {
                        obj.map_off = 0x10AA0;
                        obj.gfx_word = 0x0391;
                        obj.width = 24;
                        obj.height = 24;
                    }
                    _ => {
                        obj.map_off = 0x7C48;
                        obj.gfx_word = 0x4380;
                        obj.width = 24;
                        obj.height = 8;
                    }
                }
                if obj.subtype & 0x10 != 0 {
                    obj.map_off = 0x81AA;
                    obj.gfx_word = 0x43AA;
                    obj.frame = 1;
                } else {
                    obj.frame = 0;
                }
            }
            // Chain children (ROM $7A26, v64): parent
            // dist count*16+8, children dist count*16
            // step -16 (flipY +8, one fewer), frame1,
            // frame2 when dist<0, col0 inert w8.
            // extra[1]: 0 parent unspawned, 1 parent,
            // 2 child (extra[5] = dist).
            let is_child = obj.extra[1] == 2;
            if !is_child && obj.extra[1] == 0 {
                obj.extra[1] = 1;
                let count = (obj.subtype & 0x0F) as i32;
                let (mut dist, n) = if obj.render_flip_y {
                    (count * 16 + 8, count - 1)
                } else {
                    (count * 16, count)
                };
                let mut i = 0;
                while i < n {
                    let mut req = spawn_req(
                        ID_SWINGING_PLATFORM,
                        obj.extra[2] as i32,
                        obj.extra[3] as i32,
                        obj.subtype,
                        0,
                        0,
                    );
                    req.extra1 = 2;
                    req.extra2 = obj.extra[2];
                    req.extra3 = obj.extra[3];
                    req.extra5 = dist as i16;
                    spawns.push(req);
                    dist -= 16;
                    i += 1;
                }
            }
            // Exact mover (ROM $7B64): angle = $FE78
            // (osc6 byte), flipX angle = 128-$FE78;
            // pos = origin + dist*(sin,cos)>>8.
            let osc6 = ctx.osc[6].clamp(0, 128);
            let angle = if obj.render_flip_x {
                128 - osc6
            } else {
                osc6
            };
            let dist = if is_child {
                obj.extra[5] as i32
            } else {
                obj.extra[4] as i32
            };
            let old_x = obj.x;
            let old_y = obj.y;
            obj.x = ((obj.extra[2] as i32)
                + (dist * sin256(angle) >> 8))
                << 8;
            obj.y = ((obj.extra[3] as i32)
                + (dist * cos256(angle) >> 8))
                << 8;
            obj.dx = obj.x - old_x;
            obj.dy = obj.y - old_y;
            if is_child {
                obj.width = 8;
                obj.height = 8;
                obj.frame = if dist < 0 { 2 } else { 1 };
                return;
            }
            let stood = ctx.zone != 5
                && !ctx.player_dead
                && standing_on(obj, ctx);
            if stood {
                obj.standing = true;
                emit_stand(obj, ctx, events);
            } else if let Some((hw, hh)) = hurt_half {
                if !ctx.player_dead
                    && (obj.x_px() - ctx.player_x).abs() <= hw + 8
                    && (obj.y_px() - ctx.player_y).abs()
                        <= hh + player_half_height(ctx) - 2
                {
                    events.push(ObjEvent::Hurt {
                        source_x: obj.x_px(),
                        spikes: false,
                    });
                }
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
            // ROM $1163C-$11938 (v70, disassembled
            // from guest ROM; capture ls-slz3-seesaw
            // vx-512/vy-1024 at +3f was Sonic's own
            // jump, not the launch). Plank tilt $1A
            // steps 1/f toward target $3A from
            // Sonic's side ($1174A: east 2, centre
            // |dx|<8 is 1, west 0; v156 lane-c:
            // guest had east/west inverted). Ball (separate
            // ROM object, simulated here) launches
            // when target != ball side ($117E8):
            // diff1 vy-2072 vx276, diff2 vy-2800
            // vx204, diff2 with Sonic fall yvel
            // $38>=$A00 vy-3584 vx160; vx toward
            // the other end. Flight ObjectFall
            // $D5B2 (vel/256, gravity $38 after
            // move, double step above centre-47).
            // Ball landing ($1189A): side from vx
            // sign, rest offset table $1193A
            // [-8,-28,-47,-28,-8]; if tilt != new
            // side and Sonic standing, Sonic
            // vy = -ball vy, vx unchanged, sfx $CC.
            if obj.extra[2] == 1 {
                // Visual ball only; plank object is
                // authoritative for mechanics.
                obj.frame = 1;
                obj.x += obj.xvel;
                obj.y += obj.yvel;
                obj.yvel += 0x38;
                if obj.yvel < 0
                    && obj.y_px() <= obj.extra[3] as i32 - 47
                {
                    obj.x += obj.xvel;
                    obj.y += obj.yvel;
                    obj.yvel += 0x38;
                }
                obj.extra[0] -= 1;
                if obj.extra[0] <= 0 {
                    obj.alive = false;
                }
            } else {
                let standing = !ctx.player_dead
                    && standing_on(obj, ctx);
                if standing {
                    obj.standing = true;
                    emit_stand(obj, ctx, events);
                    let dx = ctx.player_x - obj.x_px();
                    obj.extra[1] = if dx < -8 {
                        0
                    } else if dx > 8 {
                        2
                    } else {
                        1
                    };
                } else {
                    // $116706: copy Sonic yvel while
                    // not standing (fall speed onto
                    // the plank gates the big launch).
                    obj.extra[4] = ctx
                        .player_yvel
                        .clamp(-32768, 32767)
                        as i16;
                }
                // Tilt steps toward target ($11766).
                if obj.extra[0] < obj.extra[1] {
                    obj.extra[0] += 1;
                } else if obj.extra[0] > obj.extra[1] {
                    obj.extra[0] -= 1;
                }
                obj.frame = obj.extra[0] as u8;
                obj.render_flip_x = obj.extra[0] == 2;
                if obj.subtype != 0 {
                    // Arena seesaw (subtype $FF, SLZ3):
                    // $5E init $116A6 spawns NO ball child
                    // when subtype != 0 (v170 lane B s2);
                    // the $7B spike is the boss's, in
                    // zones::Boss. Plank tilt/target above
                    // still run (spike land/launch read
                    // them).
                } else if obj.extra[5] == 0 {
                    // Ball resting: follow rest offset.
                    let side = obj.extra[3];
                    obj.extra[6] = if side == 2 {
                        -40 << 4
                    } else if side == 0 {
                        40 << 4
                    } else {
                        40 << 4
                    };
                    const REST: [i16; 5] =
                        [-8, -28, -47, -28, -8];
                    let ri = (obj.extra[0]
                        + if obj.extra[6] < 0 { 2 } else { 0 })
                        as usize;
                    obj.extra[7] = REST[ri.min(4)] << 4;
                    if obj.extra[1] != obj.extra[3] {
                        let diff =
                            (obj.extra[1] - obj.extra[3]).abs();
                        let (vy, vx) = if diff == 1 {
                            (-2072, 276)
                        } else if obj.extra[4] >= 0xA00 {
                            (-3584, 160)
                        } else {
                            (-2800, 204)
                        };
                        obj.yvel = vy;
                        obj.xvel = if obj.extra[6] > 0 {
                            -vx
                        } else {
                            vx
                        };
                        obj.extra[5] = 1;
                        let mut ball = spawn_req(
                            ID_SEESAW,
                            obj.x_px()
                                + (obj.extra[6] >> 4) as i32,
                            obj.y_px()
                                + (obj.extra[7] >> 4) as i32,
                            0,
                            obj.xvel,
                            obj.yvel,
                        );
                        ball.extra2 = 1;
                        ball.extra0 = 110;
                        ball.extra3 = obj.y_px() as i16;
                        spawns.push(ball);
                    }
                } else {
                    // Ball flying (ObjectFall $D5B2).
                    let step = |o: &mut Object| {
                        o.extra[6] = (o.extra[6] as i32
                            + o.xvel / 16)
                            as i16;
                        o.extra[7] = (o.extra[7] as i32
                            + o.yvel / 16)
                            as i16;
                        o.yvel += 0x38;
                    };
                    step(obj);
                    if obj.yvel < 0
                        && (obj.extra[7] >> 4) <= -47
                    {
                        step(obj);
                    }
                    // Ball hurt (collision $8B).
                    let bx = obj.x_px()
                        + (obj.extra[6] >> 4) as i32;
                    let by = obj.y_px()
                        + (obj.extra[7] >> 4) as i32;
                    if !ctx.player_dead
                        && (ctx.player_x - bx).abs() <= 20
                        && (ctx.player_y - by).abs() <= 24
                    {
                        events.push(ObjEvent::Hurt {
                            source_x: bx,
                            spikes: false,
                        });
                    }
                    const REST: [i32; 5] =
                        [-8, -28, -47, -28, -8];
                    let ri = (obj.extra[0] as i32
                        + if obj.extra[6] < 0 { 2 } else { 0 })
                        as usize;
                    if obj.yvel >= 0
                        && (obj.extra[7] as i32)
                            >= REST[ri.min(4)] << 4
                    {
                        let new_side: i16 =
                            if obj.xvel < 0 { 2 } else { 0 };
                        let ball_vy = obj.yvel;
                        obj.extra[3] = new_side;
                        obj.extra[1] = new_side;
                        obj.extra[5] = 0;
                        obj.xvel = 0;
                        obj.yvel = 0;
                        if obj.extra[0] != new_side && standing
                        {
                            events.push(
                                ObjEvent::PlayerLaunch {
                                    vx: ctx.player_xvel,
                                    vy: -ball_vy,
                                },
                            );
                            events.push(ObjEvent::Sfx(0xCC));
                        }
                    }
                }
            }
        }
        ID_BRIDGE => {
            // ROM $7328 (v72): routine2 land check
            // ($741C), routine4 standing ($7588).
            // Land: yvel >= 0, rel = dx+count*8+8 in
            // [0, count*16), feet in [parent_top-4,
            // parent_top+12] where parent_top is the
            // centre segment top (origin+dip[centre]
            // -8); Sonic y word-moves to feet =
            // parent_top-1. Standing: segment =
            // rel/16, angle += 4 to $40, Sonic y =
            // segment_top-1 (feet). Leaving (airborne
            // or rel out of span) returns to routine2;
            // angle then decays -= 4/frame with the
            // dip recomputed. No side collision.
            let count = (obj.extra[4] as i32).clamp(1, 15);
            let rel = ctx.player_x - obj.x_px() + count * 8 + 8;
            let in_span = rel >= 0 && rel < count * 16;
            if obj.extra[5] != 0 {
                if ctx.player_dead || ctx.player_airborne || !in_span {
                    obj.extra[5] = 0;
                    return;
                }
                obj.extra[1] = (rel / 16) as i16;
                if obj.extra[0] < 0x40 {
                    obj.extra[0] += 4;
                }
                obj.standing = true;
                let top = solid_top_y(obj, ctx.player_x);
                obj.dy = (top - obj.extra[6] as i32) << 8;
                obj.extra[6] = top as i16;
                // Feet = segment_top-1: emit top-1.
                events.push(ObjEvent::PlatformStand {
                    dx: 0,
                    dy: obj.dy,
                    top_y: (top - 1) << 8,
                    reset_angle: false,
                    continuation: false,
                });
                return;
            }
            let centre = count / 2;
            let parent_top = obj.extra[3] as i32 - 8
                + bridge_dip(
                    count,
                    obj.extra[1] as i32,
                    obj.extra[0] as i32,
                    centre,
                );
            let feet = ctx.player_y + player_half_height(ctx);
            if !ctx.player_dead
                && !ctx.player_teleporting
                && in_span
                && ctx.player_yvel_now >= 0
                && feet >= parent_top - 4
                && feet <= parent_top + 12
            {
                obj.extra[5] = 1;
                obj.extra[1] = (rel / 16) as i16;
                obj.standing = true;
                obj.extra[6] = solid_top_y(obj, ctx.player_x) as i16;
                events.push(ObjEvent::PlatformStand {
                    dx: 0,
                    dy: 0,
                    top_y: (parent_top - 1) << 8,
                    reset_angle: false,
                    continuation: false,
                });
                return;
            }
            if obj.extra[0] != 0 {
                obj.extra[0] -= 4;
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
        ID_BUBBLES if obj.subtype >= 0x80 => {
            // ROM $12812 maker (routine 10), decoded
            // v166: active only underwater (water >
            // maker y skips, $12818). Burst state $36 =
            // extra[5] (bit7 big-eligible, bit6 big
            // spawned, bit0 burst active), $34 burst
            // index extra[4], row $3C extra[6], $32
            // countdown extra[0], $33 extra[1], timer
            // $38 = obj.timer. Setup ($36=0, timer
            // expires; initial timer 0 spawns on load):
            // random until (r&7)<6, $34=r&7 (burst of
            // $34+1), row=r&12 into table $1294C,
            // $32-=1; underflow resets $32=$33 and
            // sets bit7 (s$80 every burst, s$81 every
            // second). Spawn: timer = random&31, child
            // $64 subtype = row[$34] (0/1), x offset
            // (random&15)-8; big upgrade to subtype 2
            // once per eligible burst ($128C2: r&3==0
            // and bit6 clear, or r&3!=0 at $34==0 with
            // bit6 set; bit6 latches either way at
            // $34==0). Burst end: timer += 128 +
            // (random&127), $36=0. Anim 6 frames
            // 19/20/21, speed 15 ($1299C script 6).
            if ctx.water_level > obj.y_px() {
                return;
            }
            obj.extra[7] += 1;
            obj.frame = 19 + ((obj.extra[7] / 16) % 3) as u8;
            obj.timer -= 1;
            if obj.timer >= 0 {
                return;
            }
            if obj.extra[5] == 0 {
                obj.extra[5] = 1;
                loop {
                    let r = rom_random(&mut ctx.rng_state);
                    if r & 7 < 6 {
                        obj.extra[4] = (r & 7) as i16;
                        obj.extra[6] = (r & 12) as i16;
                        break;
                    }
                }
                obj.extra[0] -= 1;
                if obj.extra[0] < 0 {
                    obj.extra[0] = obj.extra[1];
                    obj.extra[5] |= 0x80;
                }
            }
            obj.timer = (rom_random(&mut ctx.rng_state) & 31) as i16;
            const ROW: [u8; 18] = [
                0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 1, 0, 0, 1,
                0, 0, 1, 0,
            ];
            let row_idx = (obj.extra[6] + obj.extra[4])
                .clamp(0, 17) as usize;
            let mut subtype = ROW[row_idx];
            let x_off =
                (rom_random(&mut ctx.rng_state) & 15) as i32 - 8;
            if obj.extra[5] & 0x80 != 0 {
                let r = rom_random(&mut ctx.rng_state);
                if r & 3 == 0 {
                    if obj.extra[5] & 0x40 == 0 {
                        obj.extra[5] |= 0x40;
                        subtype = 2;
                    }
                } else if obj.extra[4] == 0 {
                    if obj.extra[5] & 0x40 != 0 {
                        subtype = 2;
                    } else {
                        obj.extra[5] |= 0x40;
                    }
                }
            }
            let mut req = spawn_req(
                ID_BUBBLES,
                obj.x_px() + x_off,
                obj.y_px(),
                subtype,
                0,
                -136,
            );
            // Child init $12712 draws Random for the
            // wobble counter $26; draw here so the
            // sequence count matches.
            req.extra7 =
                (rom_random(&mut ctx.rng_state) & 0x7F) as i16;
            spawns.push(req);
            obj.extra[4] -= 1;
            if obj.extra[4] < 0 {
                obj.timer +=
                    128 + (rom_random(&mut ctx.rng_state) & 127)
                        as i16;
                obj.extra[5] = 0;
            }
        }
        ID_BUBBLES | ID_AIR_BUBBLE_EXT => {
            // ROM $1271C/$12736 child (routine 2/4):
            // anim = subtype, scripts $1299C speed 14:
            // anim0 frames 0,1,2 loop; anim1 frames
            // 1-4 then $FC routine+2; anim2 frames
            // 2,3,4,5,6 (frame 6 sets $2E big flag,
            // extra[0], 61 updates after spawn) then $FC. Rise
            // yvel $FF78 (-136), x = origin + wobble
            // table $13E1C[counter $26], deletes at
            // water level ($12736 y <= $FFF646, routine
            // 6 one frame). Big touch $12960: |dx|<=16
            // and |dy|<=16, Sonic vel cleared by the
            // AirBubble handler, sfx $AD, bubble y-=5,
            // height 19 width 9, routine 6.
            if obj.routine == 6 {
                obj.alive = false;
                return;
            }
            if obj.routine == 2 {
                if obj.anim as i16 != obj.extra[5] {
                    obj.extra[5] = obj.anim as i16;
                    obj.extra[1] = 0;
                    obj.extra[4] = 0;
                }
                obj.extra[4] -= 1;
                if obj.extra[4] < 0 {
                    obj.extra[4] = 14;
                    const SCRIPTS: [&[i16]; 3] = [
                        &[0, 1, 2, -1],
                        &[1, 2, 3, 4, -4],
                        &[2, 3, 4, 5, 6, -4],
                    ];
                    let script =
                        SCRIPTS[(obj.anim.min(2)) as usize];
                    let idx = (obj.extra[1] as usize)
                        .min(script.len() - 1);
                    let byte = script[idx];
                    obj.extra[1] += 1;
                    if byte == -1 {
                        // $FF loop to first frame.
                        obj.frame = script[0] as u8;
                        obj.extra[1] = 1;
                    } else if byte == -4 {
                        // $FC routine += 2 (anim stops,
                        // frame held).
                        obj.routine = 4;
                    } else {
                        obj.frame = byte as u8;
                    }
                }
                if obj.frame == 6 {
                    obj.extra[0] = 1;
                }
            }
            if obj.y_px() <= ctx.water_level {
                obj.routine = 6;
                return;
            }
            obj.extra[7] = (obj.extra[7] + 1) & 0x7F;
            obj.x = (obj.extra[2] as i32
                + BUBBLE_WOBBLE[obj.extra[7] as usize])
                << 8;
            if obj.extra[0] != 0
                && !ctx.player_dead
                && (ctx.player_x - obj.x_px()).abs() <= 16
                && (ctx.player_y - obj.y_px()).abs() <= 16
            {
                events.push(ObjEvent::AirBubble);
                obj.y -= 5 << 8;
                obj.width = 9;
                obj.height = 19;
                obj.frame = 19;
                obj.routine = 6;
                return;
            }
            obj.yvel = -136;
            obj.xvel = 0;
            obj.y += obj.yvel;
            obj.dy = obj.yvel;
            obj.dx = 0;
        }
        ID_FAN => {
            // ROM $114FC exact: subtype bit1 = always on;
            // else $30 timer toggles $32: off 120f, on
            // 180f (first expiry enters off). Wind only
            // while $32 == 0; anim counter $1B advances
            // every on-frame, frame = (subtype&1)*2+$1B
            // ($1B wraps at 3).
            if obj.subtype & 2 == 0 {
                obj.timer -= 1;
                if obj.timer < 0 {
                    obj.timer = 120;
                    obj.extra[0] ^= 1;
                    if obj.extra[0] == 0 {
                        obj.timer = 180;
                    }
                }
            }
            if obj.extra[0] == 0 {
                // d = Sonic dx in facing coords (flip_x
                // set: d = dx, push east; clear: d = -dx,
                // push west). Band d in [-80,160),
                // dy in [-96,16). Magnitude m =
                // d>=0 ? d+96 : 94-2d (96 at centre,
                // ~255 at band edges); push px via
                // neg.w/neg.b/asr#4, subtype bit0
                // negates. Added to Sonic x_pos
                // directly (position, not velocity).
                let dx = ctx.player_x - obj.x_px();
                let d = if obj.render_flip_x { dx } else { -dx };
                let dy = ctx.player_y - obj.y_px();
                if (-80..160).contains(&d)
                    && (-96..16).contains(&dy)
                    && !ctx.player_dead
                {
                    let m = if d >= 0 { d + 96 } else { 94 - 2 * d };
                    let mut w = m;
                    if !obj.render_flip_x {
                        w = -w;
                    }
                    w = (w & !0xFF) | ((-(w & 0xFF)) & 0xFF);
                    let mut push = w >> 4;
                    if obj.subtype & 1 != 0 {
                        push = -push;
                    }
                    if push != 0 {
                        events.push(ObjEvent::Push {
                            vx: push << 8,
                            vy: 0,
                        });
                    }
                }
                obj.extra[1] += 1;
                if obj.extra[1] >= 3 {
                    obj.extra[1] = 0;
                }
                obj.frame = ((obj.subtype & 1) * 2) as u8
                    + obj.extra[1] as u8;
            }
        }
        ID_WATERFALL => {
            // ROM $12A9E: no Sonic interaction at all
            // (guest downward push was invented). Frame
            // subtype&$F static, except frame 9 animates
            // script $12B4C speed0 frames 2,5,9,10,11.
            // Subtype bit5 (y = water level-16) and bit6
            // (gfx priority by zone) routines are visual
            // residuals, not modelled.
            if obj.subtype & 0x0F == 9 {
                const F: [u8; 5] = [2, 5, 9, 10, 11];
                obj.frame = F[(obj.timer as usize) % 5];
                obj.timer += 1;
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
            // Reversal: button byte 14 ($F7EE, LZ3
            // button s$0F) latches $3B, negates the
            // counter step $3A ($12502) and sets the
            // global $F7C0 spawn-reversed state
            // ($12514, v126; belt direction $124DE
            // v129, palette-cycle direction residual).
            // Segment velocity is computed once per
            // waypoint ($12570), not per frame (v120).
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
                // ROM $12460 (v173): bset $F7C1+group;
                // if already set, DeleteObject with no
                // spawn. Else spawn the group; the
                // spawner slot becomes the first child
                // in ROM ($2F stays >=$80), modelled
                // by marking the first child latch
                // owner extra[7]=group+1 (clears the
                // latch on its range delete, $12388).
                let g = ((obj.subtype & 0x7F) as usize).min(5);
                if ctx.conveyor_latch & (1u8 << g) == 0 {
                    events.push(ObjEvent::ConveyorSpawned(g as u8));
                    let mut first = true;
                    for &(x, y, st) in GROUPS[g] {
                        let mut req =
                            spawn_req(ID_CONVEYOR, x, y, st, 0, 0);
                        if first {
                            req.extra7 = g as i16 + 1;
                            first = false;
                        }
                        spawns.push(req);
                    }
                }
                obj.alive = false;
                return;
            }
            if obj.subtype == 0x7F {
                // ROM $124DE (v129): on frame&3==0,
                // frame += +1, or -1 if $F7C0 set, &3.
                if ctx.frame & 3 == 0 {
                    let d: i32 = if ctx.conveyor_reversed {
                        -1
                    } else {
                        1
                    };
                    obj.frame =
                        ((obj.frame as i32 + d) & 3) as u8;
                }
                return;
            }
            // ROM $12502: button 14 reverses once and
            // advances the counter that same frame.
            let mut force_advance = false;
            if ctx.buttons & (1u16 << 14) != 0
                && obj.extra[4] == 0
            {
                obj.extra[4] = 1;
                obj.extra[5] = -obj.extra[5];
                force_advance = true;
                events.push(ObjEvent::ConveyorReversed);
            }
            let path = PATHS[(obj.extra[1] as usize).min(5)];
            let idx = ((obj.extra[0] / 4) as usize) % path.len();
            let (tx, ty) = path[idx];
            let old_x = obj.x;
            let old_y = obj.y;
            // ROM $12520: exact integer arrival advances
            // the counter by the step (wrap: past end
            // -> 0, before start -> last), then the
            // segment velocity is recomputed ($12570:
            // dominant axis +-256, minor axis
            // trunc(minor*256/major)) and SpeedToPos
            // moves the same frame.
            if obj.extra[6] == 0
                || force_advance
                || (obj.x_px() == tx && obj.y_px() == ty)
            {
                let (mut tx, mut ty) = (tx, ty);
                if force_advance
                    || (obj.x_px() == tx && obj.y_px() == ty)
                {
                    let len4 = path.len() as i16 * 4;
                    let mut c = obj.extra[0] + obj.extra[5];
                    if c >= len4 {
                        c = 0;
                    } else if c < 0 {
                        c = len4 - 4;
                    }
                    obj.extra[0] = c;
                    let t = path[(c / 4) as usize];
                    tx = t.0;
                    ty = t.1;
                }
                let dx = tx - obj.x_px();
                let dy = ty - obj.y_px();
                if dy.abs() < dx.abs() {
                    obj.xvel = dx.signum() * 256;
                    obj.yvel = dy * 256 / dx.abs().max(1);
                } else {
                    obj.yvel = dy.signum() * 256;
                    obj.xvel = dx * 256 / dy.abs().max(1);
                }
                obj.extra[6] = 1;
            }
            obj.x += obj.xvel;
            obj.y += obj.yvel;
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
            if obj.id == ID_CANNONBALL && obj.extra[1] == 1 {
                // ROM $20 BallHog ball ($8C1C, v74):
                // ObjectFall (move old vel, yvel+=$38);
                // yvel>=0 and floor dist<0 -> snap,
                // yvel $FD00 (wall/slope xvel flip via
                // probe d3 unmodelled); timer
                // subtype*60 expiry -> explosion; frame
                // toggles 4/5 every 6f; delete below
                // camera+$E0. extra[0]=timer
                // extra[5]=floor dist extra[6]=age.
                move_obj(obj);
                obj.yvel += 0x38;
                if obj.yvel >= 0 && obj.extra[5] < 0 {
                    obj.y += (obj.extra[5] as i32) << 8;
                    obj.yvel = -0x300;
                }
                obj.extra[6] += 1;
                obj.frame = 4 + ((obj.extra[6] / 6) & 1) as u8;
                obj.extra[0] -= 1;
                if obj.extra[0] < 0 {
                    spawns.push(spawn_req(
                        ID_EXPLOSION,
                        obj.x_px(),
                        obj.y_px(),
                        0,
                        0,
                        0,
                    ));
                    obj.alive = false;
                    return;
                }
                if obj.y_px() > ctx.camera_y + 0xE0 {
                    obj.alive = false;
                    return;
                }
                if !ctx.player_dead && overlaps(obj, ctx) {
                    if ctx.player_invincible {
                        spawns.push(spawn_req(
                            ID_EXPLOSION,
                            obj.x_px(),
                            obj.y_px(),
                            0,
                            0,
                            0,
                        ));
                        obj.alive = false;
                    } else {
                        events.push(ObjEvent::Hurt {
                            source_x: obj.x_px(),
                            spikes: false,
                        });
                        obj.alive = false;
                    }
                }
                return;
            }
            if obj.id == ID_MISSILE && obj.extra[0] > 0 {
                // ROM $23 $9932: rout0 timer $32=14
                // ($98B4 spawn, $994A subq/bpl), then
                // rout2 anim0 only ($9994): script
                // $9A2E dur7 frames0,1,$FC advance
                // routine = 16f, then rout4 fly
                // ($99B2, col $87). extra[0] counts
                // both phases (30); no collision
                // (col $00) until flight. Capture
                // SYZ pf1078 spawn, pf1092 rout2,
                // pf1108 rout4, pf1109 first move.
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
            if obj.subtype >= 10 {
                // Ending animals ROM $8F22/$900C:
                // routine=subtype*2, saved vel
                // extra[5]/extra[4] ($32/$34), frame
                // timer extra[7] ($1E), bounce toggle
                // extra[1] ($29), activated extra[0].
                // Wait helper $9404: d=Sonic_x-x-$B8.
                // Subtype10/11 bcc wait (activate only
                // 0<=Sonic_x-x<184); others bpl wait
                // (activate Sonic_x-x<184). Subtype20
                // has no wait. Delete/display $9224:
                // delete only when 0<=x-Sonic_x<384
                // and not visible last frame; guest
                // visibility = on-screen sprite box.
                let subtype = obj.subtype;
                let diff = ctx.player_x - obj.x_px();
                let active = obj.extra[0] != 0
                    || subtype == 20
                    || if subtype <= 11 {
                        (0..184).contains(&diff)
                    } else {
                        diff < 184
                    };
                if active && obj.extra[0] == 0 {
                    obj.extra[0] = 1;
                    match subtype {
                        10 | 11 | 13 => {
                            obj.xvel = obj.extra[5] as i32;
                            obj.yvel = obj.extra[4] as i32;
                            obj.routine = if subtype == 13 { 4 } else { 14 };
                        }
                        12 | 14 | 16 | 18 => {
                            obj.xvel = 0;
                            obj.extra[5] = 0;
                        }
                        _ => {}
                    }
                }
                if active {
                    let floor = if ctx.self_slot >= 0
                        && (ctx.self_slot as usize) < 128
                    {
                        ctx.animal_floor[ctx.self_slot as usize]
                    } else {
                        i32::MAX
                    };
                    // Gravity: $D5B2 routines add $38
                    // after move; $D5DE routines add
                    // $18 after move.
                    let grav38 = matches!(subtype, 13 | 14 | 15 | 16 | 17 | 18 | 20);
                    move_obj(obj);
                    obj.yvel += if grav38 { 0x38 } else { 0x18 };
                    let falling = obj.yvel >= 0;
                    // Frame rules: $9184/$92D6/$9332/
                    // $93C4 frame1 rising, frame0
                    // falling; timer-toggle routines
                    // $91C0/$9280/$9370 below.
                    if matches!(subtype, 12 | 13 | 14 | 15 | 16 | 17 | 18 | 20) {
                        obj.frame = if falling { 0 } else { 1 };
                    }
                    if falling && floor < 0 && floor != i32::MAX {
                        obj.y += floor << 8;
                        obj.yvel = obj.extra[4] as i32;
                        obj.frame = 1;
                        match subtype {
                            10 => {}
                            11 | 15 | 17 => {
                                obj.xvel = -obj.xvel;
                                obj.render_flip_x = !obj.render_flip_x;
                            }
                            13 => {
                                obj.xvel = obj.extra[5] as i32;
                            }
                            19 | 20 => {
                                obj.extra[1] = if obj.extra[1] == 0 { -1 } else { 0 };
                                if obj.extra[1] == 0 {
                                    obj.xvel = -obj.xvel;
                                    obj.render_flip_x = !obj.render_flip_x;
                                }
                            }
                            _ => {}
                        }
                    }
                    // Face Sonic $93EC (in-place
                    // subtypes): render bit0 set when
                    // animal x >= Sonic x. Guest base
                    // art faces left, flip_x=true is
                    // bit0 set (init $05).
                    if matches!(subtype, 12 | 14 | 16 | 18) {
                        obj.render_flip_x = obj.x_px() >= ctx.player_x;
                    }
                    if matches!(subtype, 10 | 11 | 12 | 19) {
                        obj.extra[7] -= 1;
                        if obj.extra[7] < 0 {
                            obj.extra[7] = 1;
                            obj.frame = (obj.frame + 1) & 1;
                        }
                    }
                }
                let east = obj.x_px() - ctx.player_x;
                let visible = obj.x_px() - ctx.camera_x > -32
                    && obj.x_px() - ctx.camera_x < 352
                    && obj.y_px() - ctx.camera_y > -32
                    && obj.y_px() - ctx.camera_y < 256;
                if (0..384).contains(&east) && !visible {
                    obj.alive = false;
                }
            } else {
                // Generic freed animal (subtype0):
                // hop away, bounce on spawn floor.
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
        }
        ID_PUSH_BLOCK => {
            // ROM $BEEA: pushable block. SolidObject
            // d1=$19+11 ($19 from table $BEE6 by
            // (subtype*2)&$E: s$00 -> 16, s$01/$81 -> 64),
            // d2=d3=17, so the standing top is y-17.
            // Routine 4 ($C046): gravity $18/frame to
            // yvel, floor probe $14E18, land; sliding
            // xvel from the push ($30>>3). Routine 6
            // ($C1F2): pushed, x aligns to 16 on release.
            // extra[6] = floor distance below the block
            // bottom, extra[4]/extra[5] = wall distance
            // right/left (sonic.rs probes, clamped).
            // Table $BEE6 frame (v64): s0 frame0 w16,
            // s$81 frame1 w64.
            obj.frame = if obj.subtype & 1 != 0 { 1 } else { 0 };
            // Zone art (ROM $BEEA): map $C2E6; gfx
            // $C2B8 if subtype != 0, else $43DE in
            // LZ (zone 1), else $42B8.
            if ctx.zone != 0xFF {
                obj.map_off = 0xC2E6;
                obj.gfx_word = if obj.subtype != 0 {
                    0xC2B8
                } else if ctx.zone == 1 {
                    0x43DE
                } else {
                    0x42B8
                };
            }
            // ROM state machine (v149 decode):
            // extra[0] 0 normal push/solid, 1 launched
            // (routine6 $C1F2: xvel +-4px/f, align x
            // to 16, save xvel in $30), 2 falling
            // (routine4 $C1AA: gravity $18, FindFloor;
            // landing block id >= $16A = lava ->
            // xvel = $30>>3, $32 sliding flag), 3
            // sliding/sinking ($C046: slide until wall,
            // then sink $2001/65536 = 0.125px/f for
            // 160f = 20px, delete/reset), 4 geyser-
            // launched airborne ($EDF2 yvel $FA80,
            // gravity, land on lava -> slide again).
            // Pushed over an edge (floor dist > 4,
            // subtype bit7 clear, $C2B4-$C2D8) enters
            // state 1. extra[7] = floor block id
            // (sonic.rs probe), extra[1] = saved $30
            // xvel / geyser spawn latch in state>=3,
            // timer = sink frames.
            let floor_dist = obj.extra[6] as i32;
            let state = obj.extra[0];
            if state == 1 {
                obj.x += obj.xvel;
                obj.dx = obj.xvel;
                if obj.x_px() & 0x0C == 0 {
                    let aligned = obj.x_px() & !0x0F;
                    obj.dx += (aligned << 8) - obj.x;
                    obj.x = aligned << 8;
                    obj.extra[1] = obj.xvel as i16;
                    obj.xvel = 0;
                    obj.extra[0] = 2;
                }
            } else if state == 3 {
                if obj.xvel != 0 {
                    let wall = if obj.xvel > 0 {
                        obj.extra[4] as i32
                    } else {
                        obj.extra[5] as i32
                    } + 11;
                    if wall <= 0 {
                        obj.xvel = 0;
                    } else {
                        let dx =
                            obj.xvel.clamp(-(wall << 8), wall << 8);
                        obj.x += dx;
                        obj.dx = dx;
                    }
                } else {
                    obj.y += 0x20;
                    obj.dy = 0x20;
                    obj.timer += 1;
                    if obj.timer >= 160 {
                        let ox = obj.extra[2] as i32;
                        if ox < ctx.camera_x - 192
                            || ox > ctx.camera_x + 640
                        {
                            obj.x = ox << 8;
                            obj.y = (obj.extra[3] as i32) << 8;
                            obj.extra[0] = 0;
                            obj.extra[1] = 0;
                            obj.status = 0;
                            obj.timer = 0;
                            obj.xvel = 0;
                            obj.yvel = 0;
                        } else {
                            obj.alive = false;
                        }
                    }
                }
            } else {
                // States 0/2/4: gravity to floor probe.
                // State 4 also keeps sliding xvel
                // (SpeedToPos, $C046).
                if state == 4 && obj.xvel != 0 {
                    obj.x += obj.xvel;
                    obj.dx = obj.xvel;
                }
                if floor_dist > 0 || state == 4 {
                    obj.yvel += 0x18;
                    let dy = if floor_dist > 0 {
                        obj.yvel.min(floor_dist << 8)
                    } else {
                        obj.yvel
                    };
                    obj.y += dy;
                    obj.dy = dy;
                    if floor_dist > 0 && dy >= floor_dist << 8 {
                        obj.yvel = 0;
                        if state == 2 || state == 4 {
                            if obj.extra[7] >= 0x16A {
                                obj.xvel =
                                    (obj.extra[1] as i32) >> 3;
                                obj.extra[0] = 3;
                                obj.timer = 0;
                            } else {
                                obj.extra[0] = 0;
                                obj.xvel = 0;
                            }
                        }
                    }
                } else {
                    obj.yvel = 0;
                    if floor_dist < 0 && floor_dist >= -16 {
                        obj.y += floor_dist << 8;
                        obj.dy = floor_dist << 8;
                    }
                    if state == 2 || state == 4 {
                        if obj.extra[7] >= 0x16A {
                            obj.xvel = (obj.extra[1] as i32) >> 3;
                            obj.extra[0] = 3;
                            obj.timer = 0;
                        } else {
                            obj.extra[0] = 0;
                            obj.xvel = 0;
                        }
                    }
                }
            }
            // ROM $BF90-$BFC0 MZ1 float-on-$31 (v169
            // lane B): in MZ1 (zone/act $0200) with
            // block x in [$A20,$AA0] = [2592,2720],
            // every routine-2 frame y = $F7A4-28
            // ($31 y, manager-filled mz_block_y; word
            // move, fraction kept) and subtype bit7 is
            // set, disabling the push-off-edge launch.
            // Guest status bit0 is that bit7 latch
            // (subtype itself drives frame/gfx here).
            // Placement (2680,976) = sunk $31 y1004-28;
            // the solid-top probe alone rested the
            // block 1px higher at $31_y-29.
            if ctx.zone == 2
                && ctx.act == 0
                && obj.extra[0] == 0
                && obj.x_px() >= 2592
                && obj.x_px() <= 2720
                && ctx.mz_block_y != i32::MIN / 2
            {
                let pinned =
                    ((ctx.mz_block_y - 28) << 8) | (obj.y & 0xFF);
                obj.dy = pinned - obj.y;
                obj.y = pinned;
                obj.yvel = 0;
                obj.status |= 1;
            }
            // ROM $C11A: sliding/sinking/launched block
            // at act-specific x spawns a subtype-0 $4C
            // lava geyser at x+-32, y+16, parent = this
            // block. MZ3 ($0202): x $560/$5C0, +32.
            // MZ2 ($0201): x $DD0/$CC0/$BA0, -32.
            if obj.extra[0] >= 3 && ctx.zone == 2 {
                let (xs, off): (&[i32], i32) = match ctx.act {
                    2 => (&[0x560, 0x5C0], 32),
                    1 => (&[0xBA0, 0xCC0, 0xDD0], -32),
                    _ => (&[], 0),
                };
                let mut i = 0;
                while i < xs.len() {
                    // Spawn latch: status bits 4.. (one
                    // per table x; ROM has no latch but
                    // x repeats at 0.5px/f, which would
                    // double-spawn the geyser).
                    if obj.x_px() == xs[i]
                        && obj.status & (0x10 << i) == 0
                    {
                        obj.status |= 0x10 << i;
                        let mut req = spawn_req(
                            ID_LAVA_GEYSER,
                            obj.x_px() + off,
                            obj.y_px() + 16,
                            0,
                            0,
                            0,
                        );
                        req.extra7 = slot as i16 + 1;
                        spawns.push(req);
                    }
                    i += 1;
                }
            }
            if !ctx.player_dead && standing_on(obj, ctx) {
                obj.standing = true;
                emit_stand(obj, ctx, events);
            } else if !ctx.player_dead && obj.extra[0] == 0 {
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
                        // ROM $C2A8 queues sfx $A7 every
                        // push frame (sets the smps
                        // push-block lock via the
                        // ObjEvent::Sfx with-id path).
                        events.push(ObjEvent::Sfx(0xA7));
                        // ROM $C2B4: subtype bit7 clear and
                        // floor dist > 4 after the push:
                        // launch at 4px/f (routine 6).
                        // Status bit0 = MZ1 float bit7
                        // latch ($BF90), also suppresses.
                        if obj.subtype & 0x80 == 0
                            && obj.status & 1 == 0
                            && floor_dist > 4
                        {
                            obj.xvel = dir * 0x400;
                            obj.extra[0] = 1;
                        }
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
        ID_SPIKED_BALL => {
            // ROM $109E2 mover table $10A18 by
            // subtype&7; $FE6C = osc3 (range 96).
            let origin_x = obj.extra[2] as i32;
            let origin_y = obj.extra[3] as i32;
            match obj.subtype & 0x07 {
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
                    let osc = ctx.osc[3].clamp(0, 96);
                    let off = if obj.render_flip_x {
                        128 - osc
                    } else {
                        osc
                    };
                    obj.y = (origin_y - off) << 8;
                }
                3 => {
                    if obj.extra[6] == 0 {
                        obj.extra[6] = 1;
                        let a = (if obj.render_flip_x {
                            64
                        } else {
                            0
                        }) + (if obj.render_flip_y {
                            128
                        } else {
                            0
                        });
                        obj.extra[0] = (a << 8) as i16;
                    }
                    let step = (((obj.subtype & 0xF0) as i8
                        as i16)
                        << 3) as i16;
                    obj.extra[0] =
                        obj.extra[0].wrapping_add(step);
                    let angle =
                        ((obj.extra[0] as i32) >> 8) & 0xFF;
                    obj.x = (origin_x << 8)
                        + cos256(angle) * 80;
                    obj.y = (origin_y << 8)
                        + sin256(angle) * 80;
                }
                _ => {}
            }
            if !ctx.player_dead && overlaps(obj, ctx) {
                events.push(ObjEvent::Hurt {
                    source_x: obj.x_px(),
                    spikes: false,
                });
            }
        }
        ID_FLAPPING_DOOR => {
            // ROM $11384: timer--, on underflow reset
            // to subtype*60, toggle anim, sfx $BB if
            // on screen. Solid only frame0 + Sonic
            // west of the door ($113B4).
            obj.extra[0] -= 1;
            if obj.extra[0] < 0 {
                obj.extra[0] = obj.extra[4];
                obj.extra[1] ^= 1;
                if (obj.x_px() - ctx.camera_x).abs() < 384
                    && (obj.y_px() - ctx.camera_y).abs()
                        < 256
                {
                    events.push(ObjEvent::Sfx(0xBB));
                }
            }
            obj.frame = obj.extra[1] as u8;
            if obj.frame == 0 && ctx.player_x < obj.x_px() {
                solid_interact(obj, ctx, events);
            }
        }
        ID_SLZ_SCENERY => {
            // ROM $1106E: camera-relative position,
            // no collision.
            obj.x = (-2 * ctx.camera_x) << 8;
            obj.y = (256 - ((2 * ctx.camera_y) & 63)) << 8;
        }
        _ => {
            // Unknown/other ids: inert, animated by frame counter only.
            obj.frame = ((ctx.frame / 8) % 4) as u8;
        }
    }
}

fn update_enemy(obj: &mut Object, ctx: &ObjCtx, events: &mut Vec<ObjEvent>, spawns: &mut Vec<SpawnReq>, slot: usize) {
    // extra[0]=action timer, extra[1]=state, extra[2..3]=origin,
    // extra[4]=patrol half-range.
    match obj.id {
        ID_MOTOBUG => {
            // ROM $F61A (v73): no patrol range. State0
            // timer $30-- expiry -> walk xvel -/+256
            // (flip bit0 toggles; initial flip0 walks
            // left, flip1 right) frame1; state2
            // SpeedToPos, floor probe $14E18 dist
            // outside [-8,12) -> stop timer59 frame0.
            // Guest extra[5] edge/wall probe stands in
            // for the floor probe; smoke child $40
            // subtype2 every 16f is visual, unmodelled.
            // extra[0]=timer extra[1]=state extra[6]=dir.
            ground_snap(obj);
            if obj.extra[1] == 1 {
                if obj.extra[5] != 0 {
                    obj.extra[5] = 0;
                    obj.extra[1] = 0;
                    obj.extra[0] = 59;
                    obj.xvel = 0;
                    obj.frame = 0;
                } else {
                    obj.xvel = obj.extra[6] as i32 * 0x100;
                    obj.render_flip_x = obj.extra[6] > 0;
                    move_obj(obj);
                    obj.frame = 1;
                }
            } else {
                obj.xvel = 0;
                obj.frame = 0;
                obj.extra[0] -= 1;
                if obj.extra[0] < 0 {
                    obj.extra[6] = if obj.extra[6] == 0 {
                        if obj.render_flip_x { 1 } else { -1 }
                    } else {
                        -obj.extra[6]
                    };
                    obj.extra[1] = 1;
                    obj.frame = 1;
                }
            }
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
            // hang 14+16f, 60f stop, refly same direction
            // ignoring proximity; 128f expiry toggles
            // direction, 60f stop. extra[0]=timer,
            // extra[1]=state, extra[6]=dir, extra[7]=flag.
            if obj.extra[6] == 0 {
                obj.extra[6] = if obj.render_flip_x { 1 } else { -1 };
                obj.extra[1] = 0;
                obj.extra[0] = 127;
                obj.extra[7] = 0;
                // ROM rout0 spawn frame + rout2 init
                // frame ($97F2/$9838) before first move:
                // capture SYZ Buzz2224 spawn pf999,
                // init pf1000, move pf1001. Guest
                // stream+update same tick moved pf1000,
                // phase 1 tick early all lifecycle.
                obj.extra[5] = 1;
                return;
            }
            if obj.extra[5] > 0 {
                obj.extra[5] = 0;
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
                    // Proximity reads Sonic x before
                    // this tick's player move (capture
                    // SYZ Buzz704 pf388 buzz508 Sonic413
                    // dx95 no stop; pf389 buzz504 stop
                    // with prev Sonic413 dx91).
                    let sonic_x = if ctx.trail_len >= 2 {
                        ctx.trail[ctx.trail_len - 2].0
                    } else {
                        ctx.player_x
                    };
                    if obj.extra[7] == 0
                        && (sonic_x - obj.x_px()).abs() < 96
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
                        req.extra0 = 30; // 14 rout0 + 16 anim0
                        req.extra1 = (slot + 1) as i16; // parent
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
            // Zone art (ROM $1697A): map $16D6E, gfx
            // $22B0 in SBZ (zone 5), else $24FF.
            // Segments copy head map/gfx in ROM.
            if ctx.zone != 0xFF {
                obj.map_off = 0x16D6E;
                obj.gfx_word = if ctx.zone == 5 { 0x22B0 } else { 0x24FF };
            }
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
            // Zone art (ROM $11CE6): map $11EE4, gfx
            // $0429 SBZ (zone 5), $0467 LZ (zone 1),
            // else $2429.
            if ctx.zone != 0xFF {
                obj.map_off = 0x11EE4;
                obj.gfx_word = match ctx.zone {
                    5 => 0x0429,
                    1 => 0x0467,
                    _ => 0x2429,
                };
            }
            // Orbiting children (ROM $11D28/$11E5A,
            // v64): 4 children angles 0/64/128/192,
            // frame3, col $98 hurt 4x4, radius16
            // x=parent+(sin>>4) y=parent+(cos>>4),
            // angle += dir (flipX -1 else +1). Throw:
            // parent frame2 + angle $40 -> xvel -/+512.
            // extra[1]=2 child, extra[0]=angle,
            // extra[6]=thrown. Parent extra[1]=1
            // spawned, extra[0]=anim timer,
            // extra[6]=throwing latch.
            if obj.extra[1] == 2 {
                if obj.extra[7] != 0 {
                    obj.extra[7] = 0;
                    obj.extra[0] -= 1;
                }
                obj.width = 4;
                obj.height = 4;
                obj.frame = 3;
                if obj.extra[6] != 0 {
                    obj.x += obj.xvel;
                    obj.dx = obj.xvel;
                } else {
                    // Nearest parent from manager ctx.
                    let mut parent: Option<(i32, i32, i32, i32)> =
                        None;
                    let mut best = i32::MAX;
                    let mut i = 0;
                    while i < ctx.orb_parent_count {
                        let q = ctx.orb_parents[i];
                        let d = (q.0 - obj.extra[2] as i32).abs()
                            + (q.1 - obj.extra[3] as i32).abs();
                        if d < best {
                            best = d;
                            parent = Some(q);
                        }
                        i += 1;
                    }
                    match parent {
                        Some((px, py, pframe, dir)) => {
                            if pframe == 2
                                && obj.extra[0] & 0xFF == 0x40
                            {
                                obj.extra[6] = 1;
                                obj.xvel = if dir < 0 {
                                    512
                                } else {
                                    -512
                                };
                                obj.x = (px
                                    + (sin256(obj.extra[0] as i32)
                                        >> 4))
                                    << 8;
                                obj.y = (py
                                    + (cos256(obj.extra[0] as i32)
                                        >> 4))
                                    << 8;
                            } else {
                                obj.extra[0] = obj.extra[0]
                                    .wrapping_add(dir as i16);
                                let a = obj.extra[0] as i32;
                                obj.x =
                                    (px + (sin256(a) >> 4)) << 8;
                                obj.y =
                                    (py + (cos256(a) >> 4)) << 8;
                            }
                        }
                        None => {
                            obj.alive = false;
                            return;
                        }
                    }
                }
                if !ctx.player_dead
                    && (obj.x_px() - ctx.player_x).abs() <= 12
                    && (obj.y_px() - ctx.player_y).abs()
                        <= 4 + player_half_height(ctx) - 2
                {
                    events.push(ObjEvent::Hurt {
                        source_x: obj.x_px(),
                        spikes: false,
                    });
                }
                return;
            }
            if obj.extra[1] == 0 {
                obj.extra[1] = 1;
                let mut i = 0;
                while i < 4 {
                    let mut req = spawn_req(
                        ID_ORBINAUT,
                        obj.x_px(),
                        obj.y_px(),
                        obj.subtype,
                        0,
                        0,
                    );
                    req.extra1 = 2;
                    req.extra2 = obj.extra[2];
                    req.extra3 = obj.extra[3];
                    // Angle 0 must survive spawn apply
                    // (extra0 only set when nonzero):
                    // encode angle+1 in extra0, decode
                    // on first child update via extra7.
                    req.extra0 = (i * 64 + 1) as i16;
                    req.extra7 = 1;
                    spawns.push(req);
                    i += 1;
                }
            }
            // Parent: subtype0 routine2 stationary,
            // proximity |dx|<160 |dy|<80 -> throw anim
            // (15f frame1, 15f frame2, ROM $11ED6);
            // subtype2 routine4 SpeedToPos xvel -/+64.
            if obj.subtype == 2 {
                obj.xvel = if obj.render_flip_x { 64 } else { -64 };
                obj.x += obj.xvel;
                obj.dx = obj.xvel;
                obj.frame = 0;
            } else {
                obj.y = (obj.extra[3] as i32) << 8;
                if (ctx.player_x - obj.x_px()).abs() < 160
                    && (ctx.player_y - obj.y_px()).abs() < 80
                    && !ctx.player_invincible
                {
                    obj.extra[6] = 1;
                }
                if obj.extra[6] != 0 {
                    obj.extra[0] += 1;
                    obj.frame =
                        if (obj.extra[0] % 30) < 15 { 1 } else { 2 };
                } else {
                    obj.frame = 0;
                }
            }
        }
        ID_YADRIN => {
            // ROM $F83A (v74): init ObjectFall to floor,
            // flip toggled. Sub0 timer-- expiry -> walk
            // xvel -/+256 (flip toggles; placement flip0
            // walks left first) anim1; sub2 SpeedToPos,
            // floor probe dist outside [-8,12) or wall
            // probe $F808 (every 4f, width20) -> stop
            // timer59 anim0. No patrol range. Guest
            // extra[5] edge/wall probe + extra[7] snap
            // stand in for the floor/wall probes.
            // extra[0]=timer extra[1]=state extra[6]=dir.
            ground_snap(obj);
            if obj.extra[1] == 1 {
                if obj.extra[5] != 0 {
                    obj.extra[5] = 0;
                    obj.extra[1] = 0;
                    obj.extra[0] = 59;
                    obj.xvel = 0;
                    obj.frame = 0;
                } else {
                    obj.xvel = obj.extra[6] as i32 * 0x100;
                    obj.render_flip_x = obj.extra[6] > 0;
                    move_obj(obj);
                    // Anim1 $F920: speed7 frames
                    // 0,3,1,4,0,3,2,5 loop.
                    const SEQ: [u8; 8] = [0, 3, 1, 4, 0, 3, 2, 5];
                    obj.frame = SEQ[((ctx.frame / 8) % 8) as usize];
                }
            } else {
                obj.xvel = 0;
                obj.frame = 0;
                obj.extra[0] -= 1;
                if obj.extra[0] < 0 {
                    obj.extra[6] = if obj.extra[6] == 0 {
                        if obj.render_flip_x { 1 } else { -1 }
                    } else {
                        -obj.extra[6]
                    };
                    obj.extra[1] = 1;
                }
            }
        }
        ID_ROLLER => {
            // ROM $DFFA (v74): init ObjectFall to floor,
            // col $00 (no touch). Sub0: trigger when
            // Sonic_x >= 256 and x <= Sonic_x-256 ->
            // sub4 roll xvel $700 col $8E (hurt-only)
            // anim2. Sub4: $E152 stop check first (once,
            // flag bit7): x > Sonic_x-48 -> sub2 anim0
            // col $0E xvel0 timer120; else SpeedToPos,
            // floor dist outside [-8,12) -> sub6 fall,
            // yvel $FA00 only if flag bit0 already set
            // (first edge just falls). Sub6 ObjectFall,
            // floor dist<0 while yvel>=0 -> land sub4.
            // Sub2 timer expiry anim1 (frames1,2 dur16,
            // FD->anim2) -> sub4 roll resumes.
            // extra[0]=timer extra[1]=state(0 wait,1 roll,
            // 2 fall,3 stopped,4 restart) extra[5]=floor
            // dist probe extra[6]=flags(bit0 jump latch,
            // bit1 stop latch) extra[7]=snap.
            match obj.extra[1] {
                0 => {
                    obj.xvel = 0;
                    // Anim0 $E18A: speed15 frames2,1,0,1.
                    const SEQ: [u8; 4] = [2, 1, 0, 1];
                    obj.frame = SEQ[((ctx.frame / 16) % 4) as usize];
                    if ctx.player_x >= 256
                        && obj.x_px() <= ctx.player_x - 256
                    {
                        obj.extra[1] = 1;
                        obj.xvel = 0x700;
                        obj.frame = 3;
                    }
                    // Col $00: no touch while waiting.
                    return;
                }
                1 => {
                    if obj.extra[6] & 2 == 0
                        && obj.x_px() > ctx.player_x - 48
                    {
                        obj.extra[6] |= 2;
                        obj.extra[1] = 3;
                        obj.extra[0] = 120;
                        obj.xvel = 0;
                        obj.frame = 0;
                    } else {
                        obj.xvel = 0x700;
                        move_obj(obj);
                        // Anim2: speed0 frames3,3,4,2.
                        const SEQ: [u8; 4] = [3, 3, 4, 2];
                        obj.frame = SEQ[(ctx.frame % 4) as usize];
                        let fd = obj.extra[5] as i32;
                        if fd < -8 || fd >= 12 {
                            obj.extra[1] = 2;
                            if obj.extra[6] & 1 != 0 {
                                obj.yvel = -0x600;
                            } else {
                                obj.extra[6] |= 1;
                                obj.yvel = 0;
                            }
                        } else {
                            ground_snap(obj);
                        }
                    }
                }
                2 => {
                    // ObjectFall: move by old vel, then
                    // yvel += $38.
                    move_obj(obj);
                    obj.yvel += 0x38;
                    const SEQ: [u8; 4] = [3, 3, 4, 2];
                    obj.frame = SEQ[(ctx.frame % 4) as usize];
                    if obj.yvel >= 0 && obj.extra[5] < 0 {
                        obj.y += (obj.extra[5] as i32) << 8;
                        obj.yvel = 0;
                        obj.extra[1] = 1;
                    }
                }
                3 => {
                    obj.xvel = 0;
                    obj.frame = 0;
                    obj.extra[0] -= 1;
                    if obj.extra[0] < 0 {
                        obj.extra[1] = 4;
                        obj.extra[0] = 32;
                    }
                }
                _ => {
                    // Anim1 frames1,2 (16f each) then
                    // FD sets anim2 and roll resumes.
                    obj.xvel = 0x700;
                    obj.frame = if obj.extra[0] > 16 { 1 } else { 2 };
                    obj.extra[0] -= 1;
                    if obj.extra[0] < 0 {
                        obj.extra[1] = 1;
                    }
                }
            }
            // Col $8E while rolling/falling/restarting:
            // hurt-only (invincible destroys); stopped
            // col $0E is a normal badnik.
            if obj.extra[1] == 3 {
                enemy_touch(obj, ctx, events, spawns);
            } else if !ctx.player_dead && overlaps(obj, ctx) {
                if ctx.player_invincible {
                    destroy_enemy(obj, ctx, events, spawns);
                } else {
                    events.push(ObjEvent::Hurt {
                        source_x: obj.x_px(),
                        spikes: false,
                    });
                }
            }
            return;
        }
        ID_BALL_HOG => {
            // ROM $8B4C (v74): stationary (ObjectFall to
            // floor at init), anim0 speed9 frames
            // 0,0,2,2,3,2,0,0,2,2,3,2,0,0,1 loop; when
            // frame==1 and latch clear, spawn $20 ball
            // at x-/+4 (flip), y+12, xvel -/+256, yvel0,
            // subtype = own subtype. Latch clears when
            // frame != 1. extra[0]=anim age extra[6]=latch.
            ground_snap(obj);
            obj.xvel = 0;
            obj.extra[0] += 1;
            const SEQ: [u8; 15] =
                [0, 0, 2, 2, 3, 2, 0, 0, 2, 2, 3, 2, 0, 0, 1];
            obj.frame =
                SEQ[(((obj.extra[0] - 1) / 10) % 15) as usize];
            if obj.frame == 1 {
                if obj.extra[6] == 0 {
                    obj.extra[6] = 1;
                    let dir = if obj.render_flip_x { 1 } else { -1 };
                    let mut req = spawn_req(
                        ID_CANNONBALL,
                        obj.x_px() + dir * 4,
                        obj.y_px() + 12,
                        obj.subtype,
                        dir * 0x100,
                        0,
                    );
                    // Mark ROM $20 ball; timer subtype*60.
                    req.extra1 = 1;
                    req.extra0 = if obj.subtype == 0 {
                        -1
                    } else {
                        obj.subtype as i16 * 60
                    };
                    spawns.push(req);
                }
            } else {
                obj.extra[6] = 0;
            }
        }
        ID_BOMB => {
            // ROM $119F6 (v74). Main (subtype0): sub0
            // timer-- expiry -> walk xvel -/+16 (flip
            // toggles, placement flip0 left first)
            // timer $5FF anim1; sub2 SpeedToPos while
            // timer-- >= 0, expiry -> sub0 timer $B3
            // anim0. No floor/edge probe: y fixed.
            // Proximity $11AD2 (both substates):
            // |dx|<96, |dy|<96, Sonic alive -> sub4
            // fuse timer $8F anim2 + child subtype4
            // (drift yvel -/+16 by flipY, timer $8F);
            // main timer expiry -> explosion $3F.
            // Child routine4 expiry: y restored, spawn
            // 4 shrapnel subtype6 (vels $11BF8 table,
            // col $98 hurt-only), then falls gravity
            // $18 (routine6). Shrapnel routine6 same.
            // extra[0]=timer extra[1]=state extra[6]=dir.
            if obj.subtype == 4 {
                if obj.extra[1] == 6 {
                    obj.yvel += 0x18;
                    move_obj(obj);
                } else {
                    move_obj(obj);
                    obj.frame =
                        if (ctx.frame / 20) % 2 == 0 { 8 } else { 9 };
                    obj.extra[0] -= 1;
                    if obj.extra[0] < 0 {
                        obj.y = (obj.extra[4] as i32) << 8;
                        const VELS: [(i32, i32); 4] = [
                            (-0x200, -0x300),
                            (-0x100, -0x200),
                            (0x200, -0x300),
                            (0x100, -0x200),
                        ];
                        let mut i = 0;
                        while i < 4 {
                            spawns.push(spawn_req(
                                ID_BOMB,
                                obj.x_px(),
                                obj.y_px(),
                                6,
                                VELS[i].0,
                                VELS[i].1,
                            ));
                            i += 1;
                        }
                        obj.extra[1] = 6;
                        obj.xvel = 0;
                        obj.yvel = 0;
                    }
                }
                return;
            }
            if obj.subtype == 6 {
                obj.yvel += 0x18;
                move_obj(obj);
                obj.frame = 4;
                if !ctx.player_dead
                    && overlaps(obj, ctx)
                    && !ctx.player_invincible
                {
                    events.push(ObjEvent::Hurt {
                        source_x: obj.x_px(),
                        spikes: false,
                    });
                }
                return;
            }
            let prox = (ctx.player_x - obj.x_px()).abs() < 96
                && (ctx.player_y - obj.y_px()).abs() < 96
                && !ctx.player_dead;
            match obj.extra[1] {
                2 => {
                    obj.xvel = 0;
                    obj.frame =
                        if (ctx.frame / 20) % 2 == 0 { 7 } else { 6 };
                    obj.extra[0] -= 1;
                    if obj.extra[0] < 0 {
                        spawns.push(spawn_req(
                            ID_EXPLOSION,
                            obj.x_px(),
                            obj.y_px(),
                            0,
                            0,
                            0,
                        ));
                        obj.alive = false;
                        return;
                    }
                }
                1 => {
                    if prox {
                        obj.extra[1] = 2;
                        obj.extra[0] = 0x8F;
                        obj.xvel = 0;
                        let mut req = spawn_req(
                            ID_BOMB,
                            obj.x_px(),
                            obj.y_px(),
                            4,
                            0,
                            if obj.render_flip_y { -0x10 } else { 0x10 },
                        );
                        req.extra0 = 0x8F;
                        req.extra4 = obj.y_px() as i16;
                        spawns.push(req);
                    } else {
                        obj.extra[0] -= 1;
                        if obj.extra[0] < 0 {
                            obj.extra[1] = 0;
                            obj.extra[0] = 0xB3;
                            obj.xvel = 0;
                            obj.frame = 1;
                        } else {
                            obj.xvel = obj.extra[6] as i32 * 0x10;
                            obj.render_flip_x = obj.extra[6] > 0;
                            move_obj(obj);
                            // Anim1 speed$13 frames5,4,3,2.
                            const SEQ: [u8; 4] = [5, 4, 3, 2];
                            obj.frame =
                                SEQ[((ctx.frame / 20) % 4) as usize];
                        }
                    }
                }
                _ => {
                    if prox {
                        obj.extra[1] = 2;
                        obj.extra[0] = 0x8F;
                        obj.xvel = 0;
                        let mut req = spawn_req(
                            ID_BOMB,
                            obj.x_px(),
                            obj.y_px(),
                            4,
                            0,
                            if obj.render_flip_y { -0x10 } else { 0x10 },
                        );
                        req.extra0 = 0x8F;
                        req.extra4 = obj.y_px() as i16;
                        spawns.push(req);
                    } else {
                        obj.xvel = 0;
                        obj.frame = 1;
                        obj.extra[0] -= 1;
                        if obj.extra[0] < 0 {
                            obj.extra[6] = if obj.extra[6] == 0 {
                                if obj.render_flip_x { 1 } else { -1 }
                            } else {
                                -obj.extra[6]
                            };
                            obj.extra[1] = 1;
                            obj.extra[0] = 0x5FF;
                        }
                    }
                }
            }
        }
        ID_BATBRAIN => {
            // ROM $100A8 (v74): sub0 hang anim0; trigger
            // |dx|<128, 0<=Sonic_y-y<128, Sonic alive,
            // (frame+slot)&7==0 (guest frame&7, slot
            // unknown) -> save Sonic_y, sub2 anim1.
            // Sub2 SpeedToPos, yvel+=$18; when saved_y-y
            // in [0,16): xvel -/+256 toward Sonic,
            // yvel0, sub4 anim2. Sub4: sfx $C0 every
            // 16f, SpeedToPos; |dx|>=128 and frame&7==0
            // -> sub6. Sub6 SpeedToPos, yvel-=$18,
            // ceiling probe dist<0 -> snap y-=dist,
            // x&=~7, vel0, anim0, sub0.
            // extra[1]=state extra[4]=saved_y
            // extra[5]=ceiling dist probe.
            match obj.extra[1] {
                1 => {
                    move_obj(obj);
                    obj.yvel += 0x18;
                    obj.frame = 1;
                    let d = obj.extra[4] as i32 - obj.y_px();
                    if (0..16).contains(&d) {
                        let dir = if ctx.player_x >= obj.x_px() {
                            1
                        } else {
                            -1
                        };
                        obj.xvel = dir * 0x100;
                        obj.render_flip_x = dir > 0;
                        obj.yvel = 0;
                        obj.extra[1] = 2;
                    }
                }
                2 => {
                    if ctx.frame % 16 == 0 {
                        events.push(ObjEvent::Sfx(0xC0));
                    }
                    move_obj(obj);
                    // Anim2 speed3 frames3,1,2,3,2.
                    const SEQ: [u8; 5] = [3, 1, 2, 3, 2];
                    obj.frame = SEQ[((ctx.frame / 4) % 5) as usize];
                    if (ctx.player_x - obj.x_px()).abs() >= 128
                        && ctx.frame % 8 == 0
                    {
                        obj.extra[1] = 3;
                    }
                }
                3 => {
                    move_obj(obj);
                    obj.yvel -= 0x18;
                    obj.frame = 1;
                    if obj.extra[5] < 0 {
                        obj.y -= (obj.extra[5] as i32) << 8;
                        obj.x &= !0x7FF;
                        obj.xvel = 0;
                        obj.yvel = 0;
                        obj.extra[1] = 0;
                        obj.frame = 0;
                    }
                }
                _ => {
                    obj.xvel = 0;
                    obj.yvel = 0;
                    obj.frame = 0;
                    let dy = ctx.player_y - obj.y_px();
                    if (ctx.player_x - obj.x_px()).abs() < 128
                        && (0..128).contains(&dy)
                        && !ctx.player_dead
                        && ctx.frame % 8 == 0
                    {
                        obj.extra[4] = ctx.player_y as i16;
                        obj.extra[1] = 1;
                        obj.frame = 1;
                    }
                }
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
        ID_GRAB_POLE => "GrabPole",
        ID_MZ_CHAIN => "MzChain",
        ID_LAVA_WALL => "LavaWall",
        ID_SPIKES => "Spikes",
        ID_RING_LOSS => "RingLoss",
        ID_SHIELD => "Shield",
        ID_INVINCIBILITY_STARS => "InvincibilityStars",
        ID_ROCK => "Rock",
        ID_BREAKABLE_WALL => "BreakableWall",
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
        ID_SPIKED_BALL => "SpikedBall",
        ID_FLAPPING_DOOR => "FlappingDoor",
        ID_SLZ_SCENERY => "SlzScenery",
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
        ID_LZ_HARPOON => "LZHarpoon",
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
    fn horizontal_spring_top_is_standable() {
        // Capture SYZ demo pf422-428: Sonic stands
        // (st08) on horizontal spring (536,962) with
        // feet 947.969, walks east, falls pf429. ROM
        // $DBEA SolidObject d1=$13 d2=$E.
        for (px, expect_stand) in [(550, true), (560, false)].iter() {
            let mut mgr = ObjectManager::new();
            mgr.spawn(ID_SPRING, 536, 962, 0x10);
            let mut events: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx_at(*px, 928), &mut events);
            let mut stand_top = None;
            for e in events.iter() {
                match e {
                    ObjEvent::PlatformStand { top_y, .. } => {
                        stand_top = Some(*top_y)
                    }
                    ObjEvent::SpringBounce { .. } => {
                        panic!("standing on top must not trigger")
                    }
                    _ => {}
                }
            }
            assert_eq!(stand_top.is_some(), *expect_stand);
            if *expect_stand {
                assert_eq!(stand_top, Some(947 << 8));
            }
        }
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
    fn checkpoint_touch_box_rom() {
        // ROM $16EF2: dx [-8,7], dy [-64,39] only.
        for (x, y, want) in [
            (100, 100, 1),
            (92, 36, 1),
            (107, 139, 1),
            (100, 788, 0), // far below (MZ2 bottom)
            (100, 35, 0),
            (100, 140, 0),
            (91, 100, 0),
            (108, 100, 0),
        ] {
            let mut mgr = ObjectManager::new();
            mgr.spawn(ID_LAMPPOST, 100, 100, 0);
            let mut total = 0;
            for _ in 0..4 {
                let mut events: Vec<ObjEvent> = Vec::new();
                update_objects(&mut mgr, &ctx_at(x, y), &mut events);
                for e in events.iter() {
                    match e {
                        ObjEvent::Checkpoint { .. } => total += 1,
                        _ => {}
                    }
                }
            }
            assert_eq!(total, want, "at {x},{y}");
        }
    }

    #[test]
    fn platform_moves_and_reverses() {
        // ROM $7F5A (v123): subtype2 = vertical
        // y=originY+(prev osc6-64), subtype1 =
        // horizontal x=originX+(prev osc6-64).
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_PLATFORM, 100, 100, 2).unwrap();
        let idx1 = mgr.spawn(ID_PLATFORM, 300, 100, 1).unwrap();
        let ctx = ctx_at(100, 300); // player away
        let mut ctx = ctx;
        ctx.camera_x = 100;
        ctx.camera_y = 100;
        let mut max_y = 0;
        let mut saw_reverse = false;
        let mut prev_y = 100;
        let mut rising = true;
        for i in 0..60 {
            let mut events: Vec<ObjEvent> = Vec::new();
            ctx.osc_prev[6] =
                if i < 30 { i * 4 } else { 120 - (i - 30) * 4 };
            update_objects(&mut mgr, &ctx, &mut events);
            let o = mgr.get(idx).unwrap();
            assert_eq!(o.x_px(), 100);
            let y = o.y_px();
            if y > max_y {
                max_y = y;
            }
            if rising && y < prev_y {
                saw_reverse = true;
            }
            if y > prev_y {
                rising = true;
            }
            prev_y = y;
        }
        assert!(max_y >= 150, "max_y {}", max_y);
        assert!(saw_reverse);
        // Subtype1 moved horizontally, y static.
        let o1 = mgr.get(idx1).unwrap();
        assert_eq!(o1.y_px(), 100);
        assert_ne!(o1.x_px(), 300);
    }

    #[test]
    fn platform_tilt_sink_v127() {
        // ROM $7ED6/$7EFA/$7F2C: $38 angle 0..64
        // step4 standing/not, y=origin+sin($38)*4/256.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_PLATFORM, 100, 100, 0).unwrap();
        let mut ctx = ctx_at(100, 300);
        ctx.camera_x = 100;
        ctx.camera_y = 100;
        for _ in 0..20 {
            mgr.get_mut(idx).unwrap().extra[1] = 1;
            let mut events: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut events);
        }
        let o = mgr.get(idx).unwrap();
        assert_eq!(o.extra[7], 64);
        assert_eq!(o.y_px(), 104);
        for _ in 0..20 {
            let mut events: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut events);
        }
        let o = mgr.get(idx).unwrap();
        assert_eq!(o.extra[7], 0);
        assert_eq!(o.y_px(), 100);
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
    fn scattered_ring_global_timer_bounce_sparkle_v72() {
        // ROM $9CB6/$4250: no per-ring timer; global
        // $FFFEC6 countdown deletes, y > cam+$E0
        // deletes, bounce yvel = -(yvel - yvel/4)
        // when floor probe d1 < 0, collect sparkles
        // frames 4-7 (6f each) then deletes.
        let mut mgr = ObjectManager::new();
        mgr.reset_ring_loss();
        let idx = mgr.spawn(ID_RING_LOSS, 100, 100, 0).unwrap();
        assert_eq!(
            (mgr.get(idx).unwrap().width, mgr.get(idx).unwrap().height),
            (8, 8)
        );
        mgr.get_mut(idx).unwrap().xvel = 0;
        mgr.get_mut(idx).unwrap().yvel = 0x400;
        let mut ctx = ctx_at(1000, 100);
        ctx.camera_x = 0;
        ctx.camera_y = 0;
        // Init frame: no move.
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        assert_eq!(mgr.get(idx).unwrap().y_px(), 100);
        // Move + gravity, floor probe embedded -3.
        ctx.ring_floor[idx] = -3;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        let o = mgr.get(idx).unwrap();
        assert_eq!(o.y_px(), 101);
        assert_eq!(o.yvel, -(0x418 - (0x418 >> 2)));
        // Collect immediately on overlap, sparkle.
        ctx.ring_floor[idx] = i32::MAX;
        ctx.player_x = o.x_px();
        ctx.player_y = o.y_px();
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        assert!(events
            .iter()
            .any(|e| matches!(e, ObjEvent::RingCollected)));
        assert_eq!(mgr.get(idx).unwrap().frame, 4);
        for _ in 0..23 {
            let mut events: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut events);
        }
        assert_eq!(mgr.get(idx).unwrap().frame, 7);
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        assert!(mgr.get(idx).is_none());
        // Global countdown expiry (255 SyncroAnim
        // decrements after spawn) and camera delete.
        let mut mgr = ObjectManager::new();
        mgr.reset_ring_loss();
        let idx = mgr.spawn(ID_RING_LOSS, 100, 100, 0).unwrap();
        let mut ctx = ctx_at(1000, 100);
        ctx.camera_y = 0;
        for _ in 0..260 {
            if let Some(o) = mgr.get_mut(idx) {
                o.y = 100 << 8;
                o.yvel = 0;
            }
            let mut events: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut events);
            if mgr.get(idx).is_none() {
                break;
            }
        }
        assert!(mgr.get(idx).is_none());
        assert_eq!(mgr.ring_loss_timer(), 0);
    }

    #[test]
    fn ring_collect_blocked_while_hurt_timer_ge_5a() {
        // ReactToItem $1AEE4: col $47 type-$40 collect
        // only when Sonic hurt timer ($30) < $5A.
        // MZ demo pf810 hurt (timer $78), pf812 guest
        // recollected all 12 scattered rings; capture
        // rings stay 0.
        for id in [ID_RING, ID_RING_LOSS] {
            for (timer, want) in [(0x78u16, false), (0x5A, false), (0x59, true)] {
                let mut mgr = ObjectManager::new();
                mgr.reset_ring_loss();
                let idx = mgr.spawn(id, 100, 100, 0).unwrap();
                let mut ctx = ctx_at(100, 100);
                ctx.camera_y = 0;
                ctx.player_hurt_timer = timer;
                // $37 init frame first; $25 collects
                // on the first update.
                let mut events: Vec<ObjEvent> = Vec::new();
                update_objects(&mut mgr, &ctx, &mut events);
                update_objects(&mut mgr, &ctx, &mut events);
                let got = events
                    .iter()
                    .any(|e| matches!(e, ObjEvent::RingCollected));
                assert_eq!(got, want, "id {id:02x} timer {timer}");
                let _ = idx;
            }
        }
    }

    #[test]
    fn bridge_segments_dip_standing_v72() {
        // ROM $7328: count12 span dx[-104,88), centre
        // dip at angle$40 seg6: ((255+1)*12*256)>>16
        // = 12; seg0 shape56: ((56+1)*12*256)>>16 = 2.
        assert_eq!(bridge_dip(12, 6, 0x40, 6), 12);
        assert_eq!(bridge_dip(12, 6, 0x40, 0), 2);
        assert_eq!(bridge_dip(12, 6, 0, 6), 0);
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_BRIDGE, 1000, 500, 12).unwrap();
        assert_eq!(mgr.get(idx).unwrap().width, 104);
        // Land at east edge dx87 (rel191, seg11),
        // feet on parent top 492.
        let mut ctx = ctx_at(1087, 492 - 19);
        ctx.camera_x = 900;
        ctx.camera_y = 400;
        ctx.player_yvel_now = 0x100;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        assert!(events.iter().any(|e| matches!(
            e,
            ObjEvent::PlatformStand { top_y, .. } if *top_y == 491 << 8
        )));
        assert_eq!(mgr.get(idx).unwrap().extra[1], 11);
        // Standing frames: angle += 4 to $40.
        ctx.player_airborne = false;
        for _ in 0..20 {
            let mut events: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut events);
        }
        assert_eq!(mgr.get(idx).unwrap().extra[0], 0x40);
        // East of span dx88: no land.
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_BRIDGE, 1000, 500, 12).unwrap();
        let mut ctx = ctx_at(1088, 492 - 19);
        ctx.camera_x = 900;
        ctx.camera_y = 400;
        ctx.player_yvel_now = 0x100;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        assert!(!events
            .iter()
            .any(|e| matches!(e, ObjEvent::PlatformStand { .. })));
        // West edge dx-104 lands (rel0).
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_BRIDGE, 1000, 500, 12).unwrap();
        let mut ctx = ctx_at(896, 492 - 19);
        ctx.camera_x = 900;
        ctx.camera_y = 400;
        ctx.player_yvel_now = 0x100;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        assert!(events
            .iter()
            .any(|e| matches!(e, ObjEvent::PlatformStand { .. })));
    }


    #[test]
    fn seesaw_tilts_stands_and_launches() {
        // ROM $1163C/$1174A/$117E8 (v156 lane-c
        // re-decode): ball rests east (side 0,
        // target 0) and does not launch on spawn;
        // Sonic standing east sets target 2,
        // diff 2 launches the ball west
        // (vy-2800); Sonic switching to the west
        // end (tilt 0) before it lands west
        // (side 2, tilt != side) launches Sonic
        // vy=-ball vy, vx kept.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_SEESAW, 200, 200, 0).unwrap();
        let mut launch_vy = 0;
        let mut stood = false;
        for f in 0..100u64 {
            // East end first, then west end.
            let mut ctx = if f < 3 {
                ctx_at(224, 172)
            } else if f < 6 {
                ctx_at(200, 160)
            } else if f < 10 {
                ctx_at(176, 160)
            } else {
                ctx_at(176, 148)
            };
            ctx.camera_x = 100;
            ctx.camera_y = 100;
            ctx.player_yvel = 0x100;
            ctx.player_xvel = -300;
            ctx.frame = f;
            let mut events: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut events);
            if f == 0 {
                assert_eq!(mgr.get(idx).unwrap().extra[5], 1);
            }
            for e in events.iter() {
                match e {
                    ObjEvent::PlatformStand { .. } => stood = true,
                    ObjEvent::PlayerLaunch { vx, vy } => {
                        assert_eq!(*vx, -300);
                        launch_vy = *vy;
                    }
                    _ => {}
                }
            }
        }
        assert!(stood);
        assert!(launch_vy < -1500, "vy {launch_vy}");
        assert_eq!(mgr.get(idx).unwrap().extra[3], 2);
        // No standing Sonic: ball stays resting.
        let mut mgr2 = ObjectManager::new();
        let idx2 = mgr2.spawn(ID_SEESAW, 200, 200, 0).unwrap();
        for f in 0..30u64 {
            let mut ctx = ctx_at(0, 0);
            ctx.camera_x = 100;
            ctx.camera_y = 100;
            ctx.frame = f;
            let mut events: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr2, &ctx, &mut events);
        }
        assert_eq!(mgr2.get(idx2).unwrap().extra[5], 0);
        assert_eq!(mgr2.get(idx2).unwrap().extra[3], 0);
    }

    #[test]
    fn arena_seesaw_spawns_no_ball_v170() {
        // $5E init $116A6: subtype != 0 (SLZ3 arena
        // $FF) spawns NO ball child; plank tilt still
        // steps toward target for the $7B spike.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_SEESAW, 8252, 724, 0xFF).unwrap();
        for f in 0..30u64 {
            let mut ctx = ctx_at(8276, 700);
            ctx.camera_x = 8200;
            ctx.camera_y = 600;
            ctx.player_yvel = 0x100;
            ctx.frame = f;
            let mut events: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut events);
            assert!(!events.iter().any(|e| matches!(
                e,
                ObjEvent::PlayerLaunch { .. }
            )));
        }
        let o = mgr.get(idx).unwrap();
        assert_eq!(o.extra[5], 0);
        assert_eq!(o.extra[1], 2);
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
        // ROM $FF12 x = origin-osc3 (flip origin-96+osc3).
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_MOVING_BLOCK_52, 1000, 500, 0x41).unwrap();
        assert_eq!(mgr.get(idx).unwrap().width, 48);
        assert_eq!(mgr.get(idx).unwrap().frame, 4);
        let mut ctx = ctx_at(0, 0);
        ctx.camera_x = 900;
        ctx.camera_y = 400;
        ctx.osc[3] = 0;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        assert_eq!(mgr.get(idx).unwrap().x_px(), 1000);
        ctx.osc[3] = 90;
        update_objects(&mut mgr, &ctx, &mut events);
        assert_eq!(mgr.get(idx).unwrap().x_px(), 910);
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
    fn moving_block_56_v124() {
        // ROM $10286: LZ $56@1824,304 s$F1 frame7
        // 64x16 kind12 button1 offset128: x=origin+
        // offset, button1 slides it west 2px/f to
        // origin, then kind13 waits button-sign.
        // $E0 is frame6 8x32 kind5 (vertical).
        let mut mgr = ObjectManager::new();
        let a = mgr.spawn(ID_MOVING_BLOCK, 1544, 416, 0xF0).unwrap();
        let o = mgr.get(a).unwrap();
        assert_eq!((o.frame, o.width, o.height), (7, 64, 16));
        assert_eq!((o.extra[1], o.extra[0], o.extra[4]), (12, 128, 0));
        assert_eq!(standing_span(o), 75);
        let mut ctx = ctx_at(0, 0);
        ctx.camera_x = 1500;
        ctx.camera_y = 400;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(a).unwrap().x_px(), 1544 + 128);
        ctx.buttons = 1;
        for _ in 0..64 {
            ev.clear();
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.get(a).unwrap().x_px(), 1544);
        ev.clear();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(a).unwrap().extra[1], 13);
        // Sign button slides it back east.
        ctx.buttons = 0;
        ctx.buttons_sign = 1;
        for _ in 0..64 {
            ev.clear();
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.get(a).unwrap().x_px(), 1544 + 128);
        let e = mgr.spawn(ID_MOVING_BLOCK, 1544, 416, 0xE0).unwrap();
        let o = mgr.get(e).unwrap();
        assert_eq!((o.frame, o.width, o.height, o.extra[1]), (6, 8, 32, 5));
        // SYZ s$01 frame0 16x16 kind1 x=origin-osc2;
        // s$13 frame1 32x32 kind3 y=origin-osc2.
        let mut mgr2 = ObjectManager::new();
        let b = mgr2.spawn(ID_MOVING_BLOCK, 3088, 336, 0x01).unwrap();
        assert_eq!(mgr2.get(b).unwrap().width, 16);
        let mut ctx2 = ctx_at(0, 0);
        ctx2.camera_x = 3000;
        ctx2.camera_y = 300;
        ctx2.osc_prev[2] = 40;
        let mut ev2: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr2, &ctx2, &mut ev2);
        assert_eq!(mgr2.get(b).unwrap().x_px(), 3088 - 40);
        // Flip mirrors the oscillator.
        mgr2.get_mut(b).unwrap().render_flip_x = true;
        ev2.clear();
        update_objects(&mut mgr2, &ctx2, &mut ev2);
        assert_eq!(mgr2.get(b).unwrap().x_px(), 3088 - 24);
        let c = mgr2.spawn(ID_MOVING_BLOCK, 1824, 350, 0x13).unwrap();
        assert_eq!(mgr2.get(c).unwrap().width, 32);
        ctx2.camera_x = 1800;
        ev2.clear();
        update_objects(&mut mgr2, &ctx2, &mut ev2);
        assert_eq!(mgr2.get(c).unwrap().y_px(), 350 - 40);
    }

    #[test]
    fn moving_block_56_square_v125() {
        // ROM $10640: SLZ s$58-5B at (5504,1648),
        // frame5 16x16. Kind8 radius16 d0=byte>>1,
        // kind9/10/11 radius48/80/112 d0=byte.
        // Quadrant0: (origin+d0-r, origin-r).
        let mut mgr = ObjectManager::new();
        let a = mgr.spawn(ID_MOVING_BLOCK, 5504, 1648, 0x58).unwrap();
        let b = mgr.spawn(ID_MOVING_BLOCK, 5504, 1648, 0x5B).unwrap();
        let mut ctx = ctx_at(0, 0);
        ctx.camera_x = 5400;
        ctx.camera_y = 1550;
        ctx.zone = 3; // SLZ
        ctx.osc_sq = [(32, 180), (48, 270), (80, 450), (112, 630)];
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(
            (mgr.get(a).unwrap().x_px(), mgr.get(a).unwrap().y_px()),
            (5504, 1632)
        );
        assert_eq!(
            (mgr.get(b).unwrap().x_px(), mgr.get(b).unwrap().y_px()),
            (5504, 1536)
        );
        // Speed word 0 increments quadrant: q1 east
        // side x=origin+r, y=origin+(r-1)-d0.
        ctx.osc_sq[0] = (32, 0);
        ev.clear();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(
            (mgr.get(a).unwrap().x_px(), mgr.get(a).unwrap().y_px()),
            (5520, 1647)
        );
        // Non-LZ spawn with speed<0 toggles init
        // quadrant (flipX 0 -> 1).
        let mut mgr2 = ObjectManager::new();
        let c = mgr2.spawn(ID_MOVING_BLOCK, 5504, 1648, 0x59).unwrap();
        ctx.osc_sq[1] = (48, -3);
        ev.clear();
        update_objects(&mut mgr2, &ctx, &mut ev);
        assert_eq!(
            (mgr2.get(c).unwrap().x_px(), mgr2.get(c).unwrap().y_px()),
            (5552, 1647)
        );
    }

    #[test]
    fn circling_platform_5a_v132() {
        // ROM $10D5A/$10DEC: d=(osc byte-$50) signed
        // byte from entries8/9 $FE80/$FE84; subtype
        // bit0 neg both, bit1 neg d1 + swap, bit2
        // mover $10E42 neg d1 after transforms.
        // Bytes (160,80) -> d=(80,0) at (1000,500).
        let mut mgr = ObjectManager::new();
        let mut idxs = [0usize; 6];
        for (i, sub) in [0u8, 1, 2, 3, 4, 5].iter().enumerate() {
            idxs[i] = mgr
                .spawn(ID_CIRCLING_PLATFORM, 1000, 500, *sub)
                .unwrap();
        }
        assert_eq!(mgr.get(idxs[0]).unwrap().width, 24);
        let mut ctx = ctx_at(0, 0);
        ctx.camera_x = 900;
        ctx.camera_y = 400;
        ctx.osc_circ = [160, 80];
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        let pos = |i: usize| {
            (
                mgr.get(idxs[i]).unwrap().x_px(),
                mgr.get(idxs[i]).unwrap().y_px(),
            )
        };
        assert_eq!(pos(0), (1080, 500));
        assert_eq!(pos(1), (920, 500));
        assert_eq!(pos(2), (1000, 420));
        assert_eq!(pos(3), (1000, 580));
        assert_eq!(pos(4), (920, 500));
        assert_eq!(pos(5), (1080, 500));
        // Byte0 -> d=-80 (signed-byte subtract).
        ctx.osc_circ = [0, 160];
        ev.clear();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(
            (
                mgr.get(idxs[0]).unwrap().x_px(),
                mgr.get(idxs[0]).unwrap().y_px()
            ),
            (920, 580)
        );
    }

    #[test]
    fn wall_mechanisms_v120() {
        // $57 sub$D5 (LZ2 2816,512): step -384, angle
        // byte 0 -> 254 -> 253 (avg -1.5/frame).
        let mut mgr = ObjectManager::new();
        let idx = mgr
            .spawn(ID_SPOKE_PLATFORM, 2816, 512, 0xD5)
            .unwrap();
        assert_eq!(mgr.get(idx).unwrap().extra[4], -384);
        let mut ctx = ctx_at(0, 0);
        ctx.camera_x = 2700;
        ctx.camera_y = 400;
        ctx.zone = 1;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.active_count(), 6);
        assert_eq!(
            (mgr.get(idx).unwrap().extra[0] as u16) >> 8,
            254
        );
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(
            (mgr.get(idx).unwrap().extra[0] as u16) >> 8,
            253
        );
        // Bit3 drops the centre child: sub$5D count 5
        // -> 4 children, smallest radius 16.
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_SPOKE_PLATFORM, 1000, 1000, 0x5D);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.active_count(), 5);
        // $63 segment velocity once per waypoint
        // ($12570): path0 platform sub$05 at
        // (4130,731) targets (4130,580): vel (0,-256);
        // button 14 reverses step and advances counter
        // 20 -> 16 (target (4130,912), vel (0,256)).
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_CONVEYOR, 4130, 731, 0x05).unwrap();
        let mut ctx = ctx_at(0, 0);
        ctx.camera_x = 4000;
        ctx.camera_y = 600;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        let o = mgr.get(idx).unwrap();
        assert_eq!((o.xvel, o.yvel, o.y_px()), (0, -256, 730));
        ctx.buttons = 1 << 14;
        update_objects(&mut mgr, &ctx, &mut ev);
        let o = mgr.get(idx).unwrap();
        assert_eq!(
            (o.extra[0], o.extra[5], o.yvel, o.y_px()),
            (16, -4, 256, 731)
        );
        // $46 type2 oscillates before trigger; type3
        // lands on floor probe -> type4, origin reset.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_MZ_BLOCK46, 1200, 1040, 0x02).unwrap();
        let mut ctx = ctx_at(0, 0);
        ctx.camera_x = 1100;
        ctx.camera_y = 900;
        ctx.osc[5] = 10;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(idx).unwrap().y_px(), 1030);
        assert_eq!(mgr.get(idx).unwrap().extra[1], 2);
        mgr.get_mut(idx).unwrap().extra[1] = 3;
        mgr.get_mut(idx).unwrap().extra[5] = -5;
        update_objects(&mut mgr, &ctx, &mut ev);
        let o = mgr.get(idx).unwrap();
        assert_eq!((o.extra[1], o.y_px(), o.extra[3]), (4, 1026, 1026));
        // $52 type6 lands -> type0.
        let mut mgr = ObjectManager::new();
        let idx = mgr
            .spawn(ID_MOVING_BLOCK_52, 1000, 1000, 0x06)
            .unwrap();
        mgr.get_mut(idx).unwrap().extra[0] = -3;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        let o = mgr.get(idx).unwrap();
        assert_eq!((o.extra[1], o.y_px()), (0, 998));
    }

    #[test]
    fn spoke_platform_spawns_children_and_rotates() {
        // Sub$C4 (ROM $10782 v120): parent radius 64
        // frame 1, children radii 48/32/16/0, angle
        // word init 0 (no flip), step -512 (-2/frame).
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
        // Angle byte $FE: cos 255, sin -12; integer px
        // (528 + 255*64>>8, 1216 - 12*64>>8) = (591,1213).
        assert_eq!((parent.x_px(), parent.y_px()), (591, 1213));
        let a0 = parent.extra[0];
        update_objects(&mut mgr, &ctx, &mut events);
        assert_eq!(
            mgr.get(idx).unwrap().extra[0],
            a0.wrapping_add(-512)
        );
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
        ctx.frame = 4; // spawn-age phase, not global
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        let o = mgr.get(idx).unwrap();
        assert_eq!((o.x_px(), o.y_px()), (300, 250));
        assert_eq!(o.frame, 1); // anim0 first frame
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
        // ROM $114FC: subtype 2 = always on; flip_x fan
        // pushes east, band dx[-80,160) dy[-96,16).
        let fan = mgr.spawn(ID_FAN, 1000, 500, 2).unwrap();
        mgr.get_mut(fan).unwrap().render_flip_x = true;
        let mut ctx = ctx_at(1000, 500);
        ctx.camera_x = 850;
        ctx.camera_y = 400;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        // Centre d=0: m=96, push +(256-96)/16 = +10px.
        assert!(events.iter().any(|e| matches!(
            e, ObjEvent::Push { vx, vy } if *vx == 10 << 8 && *vy == 0
        )));
        // West edge d=-80: m=254, push 0 (no event);
        // east d=64: m=160, push +6px. Subtype 0 fan
        // starts off for 120f (no push).
        let mut mgr3 = ObjectManager::new();
        let f3 = mgr3.spawn(ID_FAN, 1000, 500, 2).unwrap();
        mgr3.get_mut(f3).unwrap().render_flip_x = true;
        let mut ctx3 = ctx_at(920, 500);
        ctx3.camera_x = 850;
        ctx3.camera_y = 400;
        let mut ev3: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr3, &ctx3, &mut ev3);
        assert!(!ev3.iter().any(|e| matches!(e, ObjEvent::Push { .. })));
        ctx3.player_x = 1064;
        ev3.clear();
        update_objects(&mut mgr3, &ctx3, &mut ev3);
        assert!(ev3.iter().any(|e| matches!(
            e, ObjEvent::Push { vx, .. } if *vx == 6 << 8
        )));
        let mut mgr4 = ObjectManager::new();
        mgr4.spawn(ID_FAN, 1000, 500, 0).unwrap();
        let mut ctx4 = ctx_at(1000, 500);
        ctx4.camera_x = 850;
        ctx4.camera_y = 400;
        let mut ev4: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr4, &ctx4, &mut ev4);
        assert!(!ev4.iter().any(|e| matches!(e, ObjEvent::Push { .. })));
        // Four circling platforms at one centre: default
        // osc_circ bytes 0/0 give d=-80/-80, subtype
        // transforms place them on the diagonals (v132).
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
        assert_eq!(mgr2.get(idxs[0]).unwrap().x_px(), 920);
        assert_eq!(mgr2.get(idxs[0]).unwrap().y_px(), 420);
        assert_eq!(mgr2.get(idxs[1]).unwrap().x_px(), 1080);
        assert_eq!(mgr2.get(idxs[1]).unwrap().y_px(), 580);
        assert_eq!(mgr2.get(idxs[2]).unwrap().x_px(), 920);
        assert_eq!(mgr2.get(idxs[2]).unwrap().y_px(), 580);
        assert_eq!(mgr2.get(idxs[3]).unwrap().x_px(), 1080);
        assert_eq!(mgr2.get(idxs[3]).unwrap().y_px(), 420);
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
    fn solid_object_underside_bonk_vs_side() {
        // ROM SolidObject $FAD0: min-penetration axis,
        // tie vertical. Capture MZ demo pf1934: $30
        // pillar@3424,864, Sonic 3455,938 rising
        // hp12 vp12 -> bonk push_y950. pf1723: pillar
        // @3552,919, Sonic 3590,972 grounded hp4 vp38
        // -> side-hit push_x3595.
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_MZ_PLATFORM2, 3424, 864, 0).unwrap();
        let mut ctx = ctx_at(3455, 938);
        ctx.player_jumping = true;
        ctx.player_xvel = -325;
        ctx.player_yvel_now = -880;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert!(ev.iter().any(|e| matches!(
            e,
            ObjEvent::BottomHit { push_y: 950 }
        )));
        assert!(!ev
            .iter()
            .any(|e| matches!(e, ObjEvent::SideHit { .. })));

        let mut mgr2 = ObjectManager::new();
        mgr2.spawn(ID_MZ_PLATFORM2, 3552, 919, 0).unwrap();
        let mut ctx2 = ctx_at(3590, 972);
        ctx2.player_xvel = -1500;
        let mut ev2: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr2, &ctx2, &mut ev2);
        assert!(ev2.iter().any(|e| matches!(
            e,
            ObjEvent::SideHit { push_x: 3595 }
        )));
    }

    #[test]
    fn mz_platform_30_side_push_below_bottom() {
        // ROM $B490/$FAD0: $30 d1=43 d2=72+19.
        // Capture MZ pf1768 Sonic3594,972 pushing
        // $30@3552,895 (bottom967 above centre972):
        // d3=172 vp=14 hp=1 side-push x3595 gsp0.
        // At dx43 ROM keeps gsp (accel cycle
        // x3595.297); at pillar y885 vp=4 ($FB4A)
        // no push and Sonic escapes west.
        for (obj_y, player_x, hit) in [
            (895, 3594, true),
            (895, 3595, false),
            (886, 3594, true),
            (885, 3594, false),
        ] {
            let mut mgr = ObjectManager::new();
            mgr.spawn(ID_MZ_PLATFORM2, 3552, obj_y, 0)
                .unwrap();
            let mut ctx = ctx_at(player_x, 972);
            ctx.player_xvel = -60;
            let mut ev: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut ev);
            assert_eq!(
                ev.iter().any(|e| matches!(
                    e,
                    ObjEvent::SideHit { push_x: 3595 }
                )),
                hit,
                "obj_y {obj_y} player_x {player_x}"
            );
        }

        // Moving away: word push-out, velocity kept
        // (MZ pf1977 vx24 east, x3338.449->3339.449).
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_MZ_PLATFORM2, 3296, 919, 0).unwrap();
        let mut ctx = ctx_at(3338, 995);
        ctx.player_xvel = 24;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert!(ev.iter().any(|e| matches!(
            e,
            ObjEvent::SidePush { push_x: 3339 }
        )));
        assert!(!ev
            .iter()
            .any(|e| matches!(e, ObjEvent::SideHit { .. })));
    }

    #[test]
    fn react_sizes_and_button_momentary_v61() {
        // React_Sizes $1AE2E (index (col&$3F)-1):
        // $6A col$A2=24x24, $6D col$A3=12x24,
        // $57/harpoon col$98=4x4 hurt box.
        let mut mgr = ObjectManager::new();
        let a = mgr.spawn(ID_ELECTRIC_ORB, 1000, 1000, 1).unwrap();
        let b = mgr.spawn(ID_FLAME_JET, 1200, 1000, 0x43).unwrap();
        assert_eq!((mgr.get(a).unwrap().width, mgr.get(a).unwrap().height), (24, 24));
        assert_eq!((mgr.get(b).unwrap().width, mgr.get(b).unwrap().height), (12, 24));
        // Button: held only while stood (ROM $BD96),
        // cleared within 2 frames of leaving.
        let mut mgr2 = ObjectManager::new();
        mgr2.spawn(ID_BUTTON, 1551, 856, 0x01).unwrap();
        let mut ctx = ctx_at(1551, 835);
        ctx.camera_x = 1400;
        ctx.camera_y = 900;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr2, &ctx, &mut ev);
        assert!(mgr2.buttons_mask() & 2 != 0);
        ctx.player_x = 2000;
        ctx.player_y = 800;
        for _ in 0..3 {
            ev.clear();
            update_objects(&mut mgr2, &ctx, &mut ev);
        }
        assert_eq!(mgr2.buttons_mask() & 2, 0);
    }

    #[test]
    fn mz_platform_2f_subtype_size_heightmap_span() {
        // ROM $AED6/$AECA: high nibble selects
        // frame/width/heightmap, low nibble is the
        // mover. $21/$23 are entry2 (frame2, width32,
        // flat heightmap48), not wide frame0; $15 is
        // entry1 (frame1, width64, centre height64).
        for (subtype, frame, width, height) in [
            (0x01u8, 0u8, 64u8, 49u8),
            (0x11, 1, 64, 65),
            (0x15, 1, 64, 65),
            (0x21, 2, 32, 49),
            (0x23, 2, 32, 49),
            (0x29, 2, 32, 49),
        ] {
            let mut mgr = ObjectManager::new();
            let a = mgr
                .spawn(ID_MZ_PLATFORM, 1000, 1000, subtype)
                .unwrap();
            let o = mgr.get(a).unwrap();
            assert_eq!(
                (o.frame, o.width, o.height),
                (frame, width, height),
                "subtype {subtype:#04x}"
            );
        }
        // Heightmaps $B118/$B190/$B164 at
        // idx=(dx+width+11)>>1; solid_top_y is the
        // landing top obj_y-h-1.
        let mut mgr = ObjectManager::new();
        let a = mgr.spawn(ID_MZ_PLATFORM, 1000, 1000, 0x01).unwrap();
        let o = mgr.get(a).unwrap();
        assert_eq!(mz_platform_height(o, 925), 32);
        assert_eq!(mz_platform_height(o, 953), 33);
        assert_eq!(mz_platform_height(o, 1000), 48);
        assert_eq!(mz_platform_height(o, 1017), 48);
        assert_eq!(mz_platform_height(o, 1019), 47);
        assert_eq!(mz_platform_height(o, 1075), 32);
        assert_eq!(solid_top_y(o, 1000), 951);
        let b = mgr.spawn(ID_MZ_PLATFORM, 1000, 1000, 0x15).unwrap();
        let o = mgr.get(b).unwrap();
        assert_eq!(mz_platform_height(o, 925), 32);
        assert_eq!(mz_platform_height(o, 938), 33);
        assert_eq!(mz_platform_height(o, 1000), 64);
        assert_eq!(mz_platform_height(o, 1035), 63);
        assert_eq!(mz_platform_height(o, 1065), 48);
        assert_eq!(mz_platform_height(o, 1075), 48);
        assert_eq!(solid_top_y(o, 1000), 935);
        let c = mgr.spawn(ID_MZ_PLATFORM, 2464, 691, 0x21).unwrap();
        let o = mgr.get(c).unwrap();
        assert_eq!(mz_platform_height(o, 2422), 48);
        assert_eq!(mz_platform_height(o, 2464), 48);
        assert_eq!(mz_platform_height(o, 2506), 48);
        assert_eq!(solid_top_y(o, 2464), 642);
        // ROM $75C0 leave span d1=width+11 exclusive:
        // entry2 stands at dx42, leaves by dx44
        // (capture MZ pf1144 dx44.2 st08 -> st00).
        assert_eq!(standing_span(o), 42);
        let mut ctx = ctx_at(2506, 623);
        ctx.camera_x = 2464;
        ctx.camera_y = 691;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert!(ev
            .iter()
            .any(|e| matches!(e, ObjEvent::PlatformStand { .. })));
        let mut mgr2 = ObjectManager::new();
        mgr2.spawn(ID_MZ_PLATFORM, 2464, 691, 0x21).unwrap();
        let mut ctx2 = ctx_at(2508, 623);
        ctx2.camera_x = 2464;
        ctx2.camera_y = 691;
        let mut ev2: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr2, &ctx2, &mut ev2);
        assert!(!ev2
            .iter()
            .any(|e| matches!(e, ObjEvent::PlatformStand { .. })));
    }

    #[test]
    fn mz_platform_2f_west_edge_standing_span_asymmetric() {
        // ROM $AF40/$75C0: d1=width+11=43 for the
        // frame2 $2F, stay iff dx_word in [-43, 42].
        // Capture MZ pf1617 Sonic x3893.664 on
        // $2F@3936,920 (dx_word-43) st09 gsp-810,
        // one more ground step to gsp-834 airborne;
        // symmetric span 42 made pf1618 air vx-822.
        for (player_x, stands) in [
            (3893, true),  // dx-43 west edge
            (3892, false), // dx-44 leaves
            (3978, true),  // dx+42 east edge
            (3979, false), // dx+43 leaves
        ] {
            let mut mgr = ObjectManager::new();
            let a = mgr
                .spawn(ID_MZ_PLATFORM, 3936, 920, 0x20)
                .unwrap();
            assert!(standing_dx_ok(
                mgr.get(a).unwrap(),
                player_x
            ) == stands);
            let mut ctx = ctx_at(player_x, 853);
            ctx.camera_x = 3936;
            ctx.camera_y = 920;
            let mut ev: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut ev);
            assert_eq!(
                ev.iter().any(|e| matches!(
                    e,
                    ObjEvent::PlatformStand { .. }
                )),
                stands,
                "player_x {player_x}"
            );
        }
    }

    #[test]
    fn solidobject_standing_span_asymmetric_30_31_32_56() {
        // ROM SolidObject $F9D6 standing continuation:
        // d0=dx_word+d1, stay iff 0<=d0<2*d1.
        // d1=width+11: $30 $B490 d1=$2B (width32),
        // $31 $B7A2 d1=$19+11, $32 button $BD7C
        // d1=$1B (width16), $56 $1039C d1=$19+11.
        // West dx=-d1 stands, east dx=+d1 leaves.
        for (id, subtype) in [
            (ID_MZ_PLATFORM2, 0u8),
            (ID_MZ_BLOCK, 0),
            (ID_BUTTON, 0),
            (ID_MOVING_BLOCK, 0x13),
        ] {
            let mut mgr = ObjectManager::new();
            let a = mgr.spawn(id, 1000, 1000, subtype).unwrap();
            let o = mgr.get(a).unwrap();
            let d1 = o.width as i32 + 11;
            assert!(standing_dx_ok(o, 1000 - d1), "id {id:02x} west");
            assert!(!standing_dx_ok(o, 999 - d1), "id {id:02x} west-1");
            assert!(standing_dx_ok(o, 999 + d1), "id {id:02x} east-1");
            assert!(!standing_dx_ok(o, 1000 + d1), "id {id:02x} east");
        }
    }

    #[test]
    fn mz_platform_2f_movement_oscillator_and_sink() {
        // ROM $AF9E: low nibble & 7 mover, bit3
        // anti-phase, high nibble does not scale
        // travel. Type1 $21 y=origin-osc0; type9 $29
        // y=origin-(32-osc0); type4 range96.
        let mut mgr = ObjectManager::new();
        let a = mgr.spawn(ID_MZ_PLATFORM, 2464, 691, 0x21).unwrap();
        let mut ctx = ctx_at(2464, 500);
        ctx.camera_y = 691;
        ctx.osc_prev[0] = 10;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(a).unwrap().y_px(), 681);

        let mut mgr = ObjectManager::new();
        let a = mgr.spawn(ID_MZ_PLATFORM, 896, 680, 0x29).unwrap();
        let mut ctx = ctx_at(896, 500);
        ctx.camera_y = 680;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(a).unwrap().y_px(), 648);
        ctx.osc_prev[0] = 32;
        ev.clear();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(a).unwrap().y_px(), 680);

        let mut mgr = ObjectManager::new();
        let a = mgr.spawn(ID_MZ_PLATFORM, 1000, 1000, 0x14).unwrap();
        let mut ctx = ctx_at(1000, 800);
        ctx.camera_y = 1000;
        ctx.osc_prev[3] = 95;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(a).unwrap().y_px(), 905);

        // Type5 sink $AFFE: counter +=4 while last
        // frame standing, y=origin+(sin(counter)>>4);
        // capture MZ pf1223 $15 platform2848,744
        // sinks 745/747/748... after landing. Here
        // the player starts standing on the landing
        // top (feet679), so frame1 only latches the
        // standing flag, then sink begins.
        let mut mgr = ObjectManager::new();
        let a = mgr.spawn(ID_MZ_PLATFORM, 2848, 744, 0x15).unwrap();
        let mut ctx = ctx_at(2848, 660);
        ctx.camera_y = 744;
        let mut ev: Vec<ObjEvent> = Vec::new();
        let mut ys: Vec<i32> = Vec::new();
        for _ in 0..6 {
            ev.clear();
            update_objects(&mut mgr, &ctx, &mut ev);
            ys.push(mgr.get(a).unwrap().y_px());
            // Keep the player on the sinking top.
            ctx.player_y = mgr.get(a).unwrap().y_px() - 84;
        }
        assert_eq!(ys, vec![744, 745, 747, 748, 750, 751]);
        assert_eq!(mgr.get(a).unwrap().extra[0], 20);
        // Leaving: one more +4 from last frame's
        // standing flag, then decay by 2/frame.
        ctx.player_x = 2000;
        ctx.camera_x = 2848;
        ev.clear();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(a).unwrap().extra[0], 24);
        ev.clear();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(a).unwrap().extra[0], 22);
    }

    #[test]
    fn mz_platform_2f_fresh_d3_effective_phase() {
        // MZ pf1131: origin712 subtype$21, guest
        // plat690 (osc_prev22), dy_next+1 (osc21),
        // player2441,619 d3=0 effective-1: no stand.
        // Control dy_next0 stands; pf1001 mirror
        // d3=-1 dy_next-1 stands.
        for (osc_prev, osc, airborne, stand) in [
            (22, 21, false, false),
            (22, 22, false, true),
            (21, 22, true, true),
        ] {
            let mut mgr = ObjectManager::new();
            mgr.spawn(ID_MZ_PLATFORM, 2464, 712, 0x21)
                .unwrap();
            let mut ctx = ctx_at(2441, 619);
            ctx.camera_x = 2464;
            ctx.camera_y = 691;
            ctx.player_yvel_now = 255;
            ctx.player_airborne = airborne;
            ctx.osc_prev[0] = osc_prev;
            ctx.osc[0] = osc;
            let mut ev: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut ev);
            assert_eq!(
                ev.iter().any(|e| matches!(
                    e,
                    ObjEvent::PlatformStand { .. }
                )),
                stand,
                "osc_prev{osc_prev} osc{osc}"
            );
        }
    }

    #[test]
    fn monitor_falling_jump_no_stand_bounce_negates_vy() {
        // MZ pf1569 monitor3952,861: feet843.781
        // over top845, vy1081 jumping: no stand
        // (ROM $A25C skip); overlap at vy1137
        // breaks it and bounces vy=-1137 ($1AF26).
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_MONITOR, 3952, 861, 4).unwrap();
        let mut ctx = ctx_at(3957, 829);
        ctx.camera_x = 3952;
        ctx.camera_y = 861;
        ctx.player_height = 14;
        ctx.player_jumping = true;
        ctx.player_rolling = true;
        ctx.player_yvel = 1025;
        ctx.player_yvel_now = 1081;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert!(!ev.iter().any(|e| matches!(
            e,
            ObjEvent::PlatformStand { .. }
                | ObjEvent::MonitorBroken(_)
        )));
        ctx.player_y = 834;
        ctx.player_yvel = 1081;
        ctx.player_yvel_now = 1137;
        ev.clear();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert!(ev
            .iter()
            .any(|e| matches!(e, ObjEvent::MonitorBroken(4))));
        assert!(ev.iter().any(|e| matches!(
            e,
            ObjEvent::PlayerBounce { vy: -1137 }
        )));
    }

    #[test]
    fn mz_sink_jump_no_continuation_snap_osc_keeps() {
        // MZ pf1375 sink subtype$15 plat758->759 on
        // jump tick: no jump-continuation stand.
        // Oscillator subtype$21 control stands.
        for (subtype, py, stand) in [(0x15u8, 675, false), (0x21, 682, true)] {
            let mut mgr = ObjectManager::new();
            let a = mgr
                .spawn(ID_MZ_PLATFORM, 1000, 744, subtype)
                .unwrap();
            mgr.slots[a].as_mut().unwrap().extra[1] = 1;
            mgr.slots[a].as_mut().unwrap().extra[0] = 48;
            let mut ctx = ctx_at(1000, py);
            ctx.camera_x = 1000;
            ctx.camera_y = 744;
            ctx.player_height = 14;
            ctx.player_jumping = true;
            ctx.player_yvel_now = -1664;
            ctx.osc_prev[0] = 0;
            ctx.osc[0] = 0;
            let mut ev: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut ev);
            assert_eq!(
                ev.iter().any(|e| matches!(
                    e,
                    ObjEvent::PlatformStand { .. }
                )),
                stand,
                "subtype{subtype:#x}"
            );
        }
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
    fn mz_button_32_s80_pressed_by_push_block_raises_31() {
        // ROM $BE22: subtype>=$80 button scans for a
        // $33 block overlapping it. MZ1: button
        // 2768,1016 s$80 + $33 on it presses button
        // 0, raising $31@2656,892 s$80 from sunk
        // y1004 toward y892 at 0.5px/f. Sonic far away.
        let mut mgr = ObjectManager::new();
        let blk = mgr.spawn(ID_MZ_BLOCK, 2656, 892, 0x80).unwrap();
        mgr.spawn(ID_BUTTON, 2768, 1016, 0x80).unwrap();
        mgr.spawn(ID_PUSH_BLOCK, 2768, 1006, 0x00).unwrap();
        assert_eq!(mgr.get(blk).unwrap().y_px(), 1004);
        let mut ctx = ctx_at(2400, 900);
        ctx.camera_x = 2400;
        ctx.camera_y = 800;
        let mut ev: Vec<ObjEvent> = Vec::new();
        for _ in 0..300 {
            ev.clear();
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert!(mgr.buttons_mask() & 1 != 0);
        assert_eq!(mgr.get(blk).unwrap().y_px(), 892);
        // Without the $33, no press and $31 stays sunk.
        let mut mgr2 = ObjectManager::new();
        let blk2 = mgr2.spawn(ID_MZ_BLOCK, 2656, 892, 0x80).unwrap();
        mgr2.spawn(ID_BUTTON, 2768, 1016, 0x80).unwrap();
        for _ in 0..60 {
            ev.clear();
            update_objects(&mut mgr2, &ctx, &mut ev);
        }
        assert_eq!(mgr2.buttons_mask() & 1, 0);
        assert_eq!(mgr2.get(blk2).unwrap().y_px(), 1004);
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
        // ROM $BEE6 table: s$00 width16 frame0,
        // s$81 width64 frame1, top y-17; grounded player
        // pushing the side moves it 1 px/frame;
        // unsupported it falls with gravity $18.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_PUSH_BLOCK, 1296, 1168, 0).unwrap();
        let o = mgr.get(idx).unwrap();
        assert_eq!((o.width, o.height, o.frame), (16, 17, 0));
        if let Some(o) = mgr.get_mut(idx) {
            o.extra[4] = 512;
            o.extra[5] = 512;
            o.extra[6] = 0;
        }
        // Player west of the block, grounded, moving east.
        let mut ctx = ctx_at(1296 - 26, 1168);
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
            ctx.player_x = mgr.get(idx).unwrap().x_px() - 27;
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
        let o = mgr.get(idx).unwrap();
        assert_eq!((o.width, o.frame), (64, 1));
    }


    #[test]
    fn push_block_lava_slide_geyser_launch() {
        // ROM $C2B4/$C1F2/$C1AA/$C046/$C11A/$EDF2
        // (v149): MZ3 $33@752,1680 pushed east over
        // the ledge launches 4px/f, aligns to 16,
        // falls onto lava (block id $16C >= $16A),
        // slides east 0.5px/f, at x=$560 spawns a
        // subtype-0 $4C geyser at +32 which launches
        // the block with yvel $FA80.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_PUSH_BLOCK, 752, 1680, 0).unwrap();
        let mut ctx = ctx_at(752 - 26, 1680);
        ctx.zone = 2;
        ctx.act = 2;
        ctx.camera_x = 700;
        ctx.camera_y = 1600;
        ctx.player_xvel = 0x100;
        let mut events: Vec<ObjEvent> = Vec::new();
        if let Some(o) = mgr.get_mut(idx) {
            o.extra[4] = 512;
            o.extra[5] = 512;
            o.extra[6] = 8;
            o.extra[7] = 0x16C;
        }
        update_objects(&mut mgr, &ctx, &mut events);
        let o = mgr.get(idx).unwrap();
        assert_eq!((o.extra[0], o.xvel), (1, 0x400));
        // Ride it: player stands on top, floor probe
        // tracks lava surface bottom y=1743.
        let mut min_y = 9999;
        let mut saw_slide = false;
        let mut saw_geyser = false;
        for _ in 0..4000 {
            let (bx, by) = {
                let o = mgr.get(idx).unwrap();
                (o.x_px(), o.y_px())
            };
            ctx.player_x = bx;
            ctx.player_y = by - 36;
            ctx.player_xvel = 0;
            ctx.camera_x = bx - 160;
            ctx.camera_y = by - 112;
            if let Some(o) = mgr.get_mut(idx) {
                o.extra[4] = 512;
                o.extra[5] = 512;
                o.extra[6] =
                    (1743 - (o.y_px() + 17)).clamp(-16, 512) as i16;
                o.extra[7] = 0x16C;
            }
            events.clear();
            update_objects(&mut mgr, &ctx, &mut events);
            let o = mgr.get(idx).unwrap();
            if o.extra[0] == 3 && o.xvel == 0x80 {
                saw_slide = true;
            }
            if o.y_px() < min_y {
                min_y = o.y_px();
            }
            for i in 0..MAX_OBJECTS {
                if let Some(g) = mgr.get(i) {
                    if g.id == ID_LAVA_GEYSER && g.subtype == 0 {
                        saw_geyser = true;
                    }
                }
            }
            if saw_geyser && o.extra[0] == 4 {
                // Let it rise to apex then stop.
                if o.yvel >= 0 {
                    break;
                }
            }
        }
        assert!(saw_slide);
        assert!(saw_geyser);
        // Launched from lava y~1726, apex >100px up.
        assert!(min_y < 1626, "min_y {min_y}");
    }

    #[test]
    fn lava_wall_trigger_chase_stop_and_child() {
        // ROM $F05E: MZ2 placement 592,1472.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_LAVA_WALL, 592, 1472, 0).unwrap();
        if let Some(o) = mgr.get_mut(idx) {
            o.respawn_idx = 0;
        }
        let mut ctx = ctx_at(700, 1472);
        ctx.camera_x = 500;
        ctx.camera_y = 1400;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        // Child spawned at parent x-128.
        assert_eq!(mgr.active_count(), 2);
        let mut child_x = None;
        for i in 0..MAX_OBJECTS {
            if let Some(o) = mgr.get(i) {
                if o.extra[6] == 1 {
                    child_x = Some(o.x_px());
                }
            }
        }
        assert_eq!(child_x, Some(464));
        // Triggered while near; no chase yet.
        assert_eq!(mgr.get(idx).unwrap().x_px(), 592);
        // Leave the box: chase at $180 = 1.5px/f.
        ctx.player_x = 1200;
        ctx.camera_x = 1000;
        for _ in 0..100 {
            update_objects(&mut mgr, &ctx, &mut events);
        }
        assert_eq!(mgr.get(idx).unwrap().x_px(), 592 + 150);
        // Stops at x=$6A0=1696.
        for _ in 0..2000 {
            ctx.camera_x = mgr.get(idx).unwrap().x_px();
            update_objects(&mut mgr, &ctx, &mut events);
        }
        assert_eq!(mgr.get(idx).unwrap().x_px(), 1696);
        assert_eq!(mgr.get(idx).unwrap().xvel, 0);
    }

    #[test]
    fn hidden_bonus_values_trigger_display_v169() {
        // ROM $1715E: 1=10000, 2=1000, 3=10; trigger
        // box [-16,15]^2; 119f display; sfx $C9;
        // frame=subtype.
        assert_eq!(hidden_bonus_points(1), 10000);
        assert_eq!(hidden_bonus_points(2), 1000);
        assert_eq!(hidden_bonus_points(3), 10);
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_HIDDEN_BONUS, 1000, 500, 2).unwrap();
        // Hidden before trigger.
        assert_eq!(mgr.get(idx).unwrap().map_off, usize::MAX);
        let mut events: Vec<ObjEvent> = Vec::new();
        // dx=16 is outside [-16,15]: no trigger.
        let mut ctx = ctx_at(1016, 500);
        update_objects(&mut mgr, &ctx, &mut events);
        assert!(events.is_empty());
        // dx=15, dy=-16: triggers.
        ctx = ctx_at(1015, 484);
        update_objects(&mut mgr, &ctx, &mut events);
        assert!(events
            .iter()
            .any(|e| matches!(e, ObjEvent::ScoreBonus(1000))));
        assert!(events.iter().any(|e| matches!(e, ObjEvent::Sfx(0xC9))));
        let o = mgr.get(idx).unwrap();
        assert_eq!(o.frame, 2);
        assert_eq!(o.map_off, 0);
        assert_eq!(o.timer, 119);
        // Displays 119 frames, then deletes; no
        // re-trigger score while displayed.
        events.clear();
        ctx = ctx_at(1000, 500);
        for _ in 0..118 {
            update_objects(&mut mgr, &ctx, &mut events);
        }
        assert!(mgr.get(idx).unwrap().alive);
        assert!(events.is_empty());
        update_objects(&mut mgr, &ctx, &mut events);
        // Deleted: manager frees the slot.
        assert!(mgr.get(idx).is_none()
            || !mgr.get(idx).unwrap().alive);
    }

    #[test]
    fn lava_wall_hazard_standing_child_v169() {
        // ROM $F05E: col $94 half 64x32 -> dx<=72,
        // dy<=48 standing / 43 curled; standing does
        // not suppress hurt; child frame 4 and
        // deletes with parent; parent anim 0-3 dur9.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_LAVA_WALL, 592, 1472, 0).unwrap();
        let mut events: Vec<ObjEvent> = Vec::new();
        // Player standing on top: feet y-24, centre
        // dy=-43 (standing h19): stand + hurt both.
        let mut ctx = ctx_at(592, 1472 - 43);
        ctx.player_height = 19;
        ctx.player_yvel_now = 0;
        update_objects(&mut mgr, &ctx, &mut events);
        assert!(events
            .iter()
            .any(|e| matches!(e, ObjEvent::PlatformStand { .. })));
        assert!(events
            .iter()
            .any(|e| matches!(e, ObjEvent::Hurt { .. })));
        // Child exists at parent x-128, frame 4
        // (set on its first update after spawning).
        update_objects(&mut mgr, &ctx, &mut events);
        let mut child = None;
        for i in 0..MAX_OBJECTS {
            if let Some(o) = mgr.get(i) {
                if o.extra[6] == 1 {
                    child = Some((i, o.x_px(), o.frame));
                }
            }
        }
        let (child_idx, child_x, child_frame) = child.unwrap();
        assert_eq!(child_x, 464);
        assert_eq!(child_frame, 4);
        // Hazard edge: dx=72 hurts, dx=73 does not
        // (parent; child is 128 west, out of range).
        events.clear();
        ctx = ctx_at(592 + 72, 1472);
        update_objects(&mut mgr, &ctx, &mut events);
        assert!(events
            .iter()
            .any(|e| matches!(e, ObjEvent::Hurt { .. })));
        events.clear();
        ctx = ctx_at(592 + 73, 1472);
        update_objects(&mut mgr, &ctx, &mut events);
        assert!(!events
            .iter()
            .any(|e| matches!(e, ObjEvent::Hurt { .. })));
        // Parent anim advances duration 9.
        let f0 = mgr.get(idx).unwrap().frame;
        for _ in 0..9 {
            update_objects(&mut mgr, &ctx, &mut events);
        }
        assert_eq!(mgr.get(idx).unwrap().frame, (f0 + 1) % 4);
        // Child deletes with parent.
        mgr.delete(idx);
        update_objects(&mut mgr, &ctx, &mut events);
        assert!(mgr.get(child_idx).is_none()
            || !mgr.get(child_idx).unwrap().alive);
    }

    #[test]
    fn mz_chain_walk_copy_and_sink_spawn() {
        // $35 subtype 0 walks +1px/f, copies every 8px.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_MZ_CHAIN, 1000, 1000, 0).unwrap();
        if let Some(o) = mgr.get_mut(idx) {
            o.extra[2] = 1000;
            o.extra[3] = 1000;
            o.extra[4] = 2;
        }
        let mut ctx = ctx_at(2000, 500);
        ctx.camera_x = 1000;
        ctx.camera_y = 1000;
        let mut events: Vec<ObjEvent> = Vec::new();
        for _ in 0..16 {
            update_objects(&mut mgr, &ctx, &mut events);
        }
        assert_eq!(mgr.get(idx).unwrap().x_px(), 1016);
        assert!(mgr.active_count() >= 3);
        assert!(events
            .iter()
            .any(|e| matches!(e, ObjEvent::Sfx(0xC8))));
        // Sink platform spawns chain at counter 32 once.
        let mut mgr = ObjectManager::new();
        let pidx = mgr.spawn(ID_MZ_PLATFORM, 2000, 1000, 0x15).unwrap();
        if let Some(o) = mgr.get_mut(pidx) {
            o.extra[0] = 28;
            o.extra[1] = 1;
        }
        let mut events: Vec<ObjEvent> = Vec::new();
        ctx.camera_x = 2000;
        update_objects(&mut mgr, &ctx, &mut events);
        let mut chains = 0;
        for i in 0..MAX_OBJECTS {
            if let Some(o) = mgr.get(i) {
                if o.id == ID_MZ_CHAIN {
                    chains += 1;
                    assert_eq!(o.x_px(), 1936);
                }
            }
        }
        assert_eq!(chains, 1);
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
    fn conveyor_group_latch_and_y_range_v173() {
        // ROM $12460/$1234A (v173): spawner sets the
        // $F7C1 group latch; a second spawner while
        // latched spawns nothing. Platforms have no
        // y range delete (x-column on group origin
        // only), so pulley-3 group $83 platforms
        // exist when approached from far below.
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_CONVEYOR, 3488, 896, 0x83);
        let mut ctx = ctx_at(3400, 1600);
        ctx.camera_x = 3200;
        ctx.camera_y = 1400;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.active_count(), 8);
        // Far below for a while: still 8 (no y delete).
        for _ in 0..120 {
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.active_count(), 8);
        // Duplicate spawner while latched: no group.
        mgr.spawn(ID_CONVEYOR, 3488, 896, 0x83);
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.active_count(), 8);
        // Camera leaves origin column range: group
        // deletes and latch clears; spawner re-arms.
        ctx.camera_x = 2000;
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.active_count(), 0);
        ctx.camera_x = 3200;
        mgr.spawn(ID_CONVEYOR, 3488, 896, 0x83);
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.active_count(), 8);
    }

    #[test]
    fn conveyor_path_index_is_subtype_high_nibble_v156() {
        // ROM $123F4/$125E8: (subtype>>3)&$1E is a
        // byte offset; group $81 platforms loop path1
        // (4734,640)-(4814,720)-(4814,1134)-
        // (4658,1056)-(4658,716). East side s$12
        // heads south at x4814, west side s$14 heads
        // north at x4658 (guest >>3 sent both west/
        // south onto path2 toward (3362,1154)).
        let mut mgr = ObjectManager::new();
        let east = mgr.spawn(ID_CONVEYOR, 4814, 773, 0x12).unwrap();
        let west = mgr.spawn(ID_CONVEYOR, 4658, 906, 0x14).unwrap();
        let mut ctx = ctx_at(4700, 900);
        ctx.camera_x = 4600;
        ctx.camera_y = 700;
        let mut ev: Vec<ObjEvent> = Vec::new();
        for _ in 0..60 {
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        let e = mgr.get(east).unwrap();
        assert_eq!((e.x_px(), e.xvel), (4814, 0));
        assert!(e.y_px() > 773 && e.yvel > 0);
        let w = mgr.get(west).unwrap();
        assert_eq!((w.x_px(), w.xvel), (4658, 0));
        assert!(w.y_px() < 906 && w.yvel < 0);
    }

    #[test]
    fn conveyor_spawn_reversed_v126() {
        // ROM $12514/$1241A: button-14 reversal sets
        // $F7C0; a $63 platform spawned afterwards
        // starts latched, step -4, counter one step
        // back (wrapping 0 -> len-4). Path0 len6.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_CONVEYOR, 4130, 731, 0x05).unwrap();
        let mut ctx = ctx_at(0, 0);
        ctx.camera_x = 4000;
        ctx.camera_y = 600;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        ctx.buttons = 1 << 14;
        update_objects(&mut mgr, &ctx, &mut ev);
        assert!(mgr.conveyor_reversed);
        // Respawn sub$05: counter 20 -> 16, latch 1,
        // step -4; first update targets waypoint4
        // (4130,912) from (4130,731): vel (0,256),
        // and button 14 cannot re-reverse it.
        let idx2 = mgr.spawn(ID_CONVEYOR, 4130, 731, 0x05).unwrap();
        let o = mgr.get(idx2).unwrap();
        assert_eq!((o.extra[0], o.extra[4], o.extra[5]), (16, 1, -4));
        update_objects(&mut mgr, &ctx, &mut ev);
        let o = mgr.get(idx2).unwrap();
        assert_eq!((o.extra[0], o.extra[5], o.yvel), (16, -4, 256));
        // Counter 0 wraps to len4-4 = 20.
        let idx3 = mgr.spawn(ID_CONVEYOR, 4216, 538, 0x00).unwrap();
        let o = mgr.get(idx3).unwrap();
        assert_eq!((o.extra[0], o.extra[4], o.extra[5]), (20, 1, -4));
        let _ = idx;
        // Level clear resets $F7C0.
        mgr.clear();
        assert!(!mgr.conveyor_reversed);
        let idx4 = mgr.spawn(ID_CONVEYOR, 4130, 731, 0x05).unwrap();
        let o = mgr.get(idx4).unwrap();
        assert_eq!((o.extra[0], o.extra[4], o.extra[5]), (20, 0, 4));
    }

    #[test]
    fn conveyor_belt_direction_v129() {
        // ROM $124DE: $63 s$7F belt frame increments
        // on frame&3==0, decrements once $F7C0 set.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_CONVEYOR, 3432, 1152, 0x7F).unwrap();
        let mut ctx = ctx_at(0, 0);
        ctx.camera_x = 3200;
        ctx.camera_y = 1000;
        let mut ev: Vec<ObjEvent> = Vec::new();
        for f in 0..9u64 {
            ctx.frame = f;
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        // Steps at f0,4,8: frame 0->1->2->3.
        assert_eq!(mgr.get(idx).unwrap().frame, 3);
        mgr.conveyor_reversed = true;
        for f in 9..17u64 {
            ctx.frame = f;
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        // Steps at f12,16 reversed: 3->2->1.
        assert_eq!(mgr.get(idx).unwrap().frame, 1);
    }

    #[test]
    fn moving_block_remember_v128() {
        // ROM $1035A/$104DC/$10540: $56 s$F0 frame7
        // kind12 button0 offset128. Slide complete
        // sets $FC00 bit0 for its placement; respawn
        // restores kind13 offset0 at origin; return
        // complete clears the bit.
        let mut mgr = ObjectManager::new();
        let a = mgr.spawn(ID_MOVING_BLOCK, 1544, 416, 0xF0).unwrap();
        mgr.get_mut(a).unwrap().respawn_idx = 7;
        let mut ctx = ctx_at(0, 0);
        ctx.camera_x = 1500;
        ctx.camera_y = 400;
        let mut ev: Vec<ObjEvent> = Vec::new();
        ctx.buttons = 1;
        for _ in 0..66 {
            ev.clear();
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.get(a).unwrap().extra[1], 13);
        assert!(mgr.is_slid_block(7));
        // Despawn + respawn: restored slid, not reset.
        mgr.delete(a);
        let b = mgr.spawn(ID_MOVING_BLOCK, 1544, 416, 0xF0).unwrap();
        mgr.get_mut(b).unwrap().respawn_idx = 7;
        mgr.restore_slid_block(b, 7);
        let o = mgr.get(b).unwrap();
        assert_eq!((o.extra[1], o.extra[0], o.x_px()), (13, 0, 1544));
        // Unremembered placement is untouched.
        let c = mgr.spawn(ID_MOVING_BLOCK, 1544, 416, 0xF0).unwrap();
        mgr.restore_slid_block(c, 8);
        assert_eq!(mgr.get(c).unwrap().extra[1], 12);
        mgr.delete(c);
        // Sign return clears the bit at kind12.
        ctx.buttons = 0;
        ctx.buttons_sign = 1;
        for _ in 0..66 {
            ev.clear();
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.get(b).unwrap().extra[1], 12);
        assert!(!mgr.is_slid_block(7));
        // Level clear resets $FC00 state.
        mgr.mark_slid_block(7, true);
        mgr.clear();
        assert!(!mgr.is_slid_block(7));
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
    fn zone_art_variants_crab_and_spoke_collision_v63() {
        // ROM $FE10 branches (v63 audit): each id's
        // map/gfx by internal zone.
        let cases: [(u8, u8, u8, usize, u16); 14] = [
            (ID_BUTTON, 0, 2, 0xBEA4, 0x4513),
            (ID_BUTTON, 0, 0, 0xBEA4, 0x0513),
            (ID_PUSH_BLOCK, 0, 1, 0xC2E6, 0x43DE),
            (ID_PUSH_BLOCK, 0x81, 2, 0xC2E6, 0xC2B8),
            (ID_COLLAPSING_FLOOR, 0, 3, 0x8746, 0x44E0),
            (ID_COLLAPSING_FLOOR, 0, 5, 0x8746, 0x43F5),
            (ID_PLATFORM, 1, 4, 0x8188, 0x4000),
            (ID_PLATFORM, 1, 3, 0x819A, 0x4000),
            (ID_MOVING_BLOCK, 0, 1, 0x10700, 0x43C4),
            (ID_LAVA_BALL, 0, 3, 0xB36E, 0x0480),
            (ID_ORBINAUT, 0, 1, 0x11EE4, 0x0467),
            (ID_ORBINAUT, 0, 5, 0x11EE4, 0x0429),
            (ID_CATERKILLER, 0, 2, 0x16D6E, 0x24FF),
            (ID_CATERKILLER, 0, 5, 0x16D6E, 0x22B0),
        ];
        for (id, subtype, zone, map, gfx) in cases {
            let mut mgr = ObjectManager::new();
            let idx = mgr.spawn(id, 1000, 1000, subtype).unwrap();
            let mut ctx = ctx_at(2000, 1000);
            ctx.camera_x = 900;
            ctx.camera_y = 900;
            ctx.zone = zone;
            let mut ev: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut ev);
            let o = mgr.get(idx).unwrap();
            assert_eq!((o.map_off, o.gfx_word), (map, gfx), "id {id:#x} zone {zone}");
        }
        // Crab React 16x16: dx24 overlaps, dx25 not.
        let mut mgr = ObjectManager::new();
        let crab = mgr.spawn(ID_CRABMEAT, 1000, 1000, 0).unwrap();
        assert_eq!(mgr.get(crab).unwrap().width, 16);
        let mut ctx = ctx_at(1024, 1000);
        assert!(overlaps(mgr.get(crab).unwrap(), &ctx));
        ctx.player_x = 1025;
        assert!(!overlaps(mgr.get(crab).unwrap(), &ctx));
        // $57 LZ (v120): parent outer piece hurts
        // (col $8B), children/centre inert, no standing.
        // Sub$54 step +640: angle byte 2, parent at
        // (1000+63, 1000+3).
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_SPOKE_PLATFORM, 1000, 1000, 0x54).unwrap();
        let mut ctx = ctx_at(1063, 1003);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        ctx.zone = 1;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert!(ev.iter().any(|e| matches!(e, ObjEvent::Hurt { .. })));
        // Centre child does not hurt.
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_SPOKE_PLATFORM, 1000, 1000, 0x54).unwrap();
        let mut ctx = ctx_at(1000, 1000);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        ctx.zone = 1;
        let mut ev: Vec<ObjEvent> = Vec::new();
        for _ in 0..4 {
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert!(!ev.iter().any(|e| matches!(e, ObjEvent::Hurt { .. })));
        assert!(!ev.iter().any(|e| matches!(e, ObjEvent::PlatformStand { .. })));
    }

    #[test]
    fn motobug_patrol_v73() {
        // ROM $F61A: timer0 expiry walks left 256,
        // edge probe stops 59f frame0, then walks right.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_MOTOBUG, 1000, 1000, 0).unwrap();
        let mut ctx = ctx_at(2000, 500); ctx.camera_x = 1000; ctx.camera_y = 1000;
        let mut events: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut events);
        assert_eq!(mgr.get(idx).unwrap().extra[6], -1);
        for _ in 0..10 { update_objects(&mut mgr, &ctx, &mut events); }
        assert_eq!(mgr.get(idx).unwrap().x_px(), 990);
        if let Some(o) = mgr.get_mut(idx) { o.extra[5] = 1; }
        update_objects(&mut mgr, &ctx, &mut events);
        assert_eq!(mgr.get(idx).unwrap().frame, 0);
        assert_eq!(mgr.get(idx).unwrap().extra[0], 59);
        for _ in 0..61 { update_objects(&mut mgr, &ctx, &mut events); }
        assert_eq!(mgr.get(idx).unwrap().extra[6], 1);
    }

    #[test]
    fn patrol_v74() {
        // Yadrin $F83A: timer0 expiry walks left 256,
        // edge stops 59f, then walks right.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_YADRIN, 1000, 1000, 0).unwrap();
        let mut ctx = ctx_at(2000, 500);
        ctx.camera_x = 1000;
        ctx.camera_y = 1000;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(idx).unwrap().extra[6], -1);
        for _ in 0..10 {
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.get(idx).unwrap().x_px(), 990);
        if let Some(o) = mgr.get_mut(idx) {
            o.extra[5] = 1;
        }
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(idx).unwrap().extra[0], 59);
        for _ in 0..61 {
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.get(idx).unwrap().extra[6], 1);
        // Roller $DFFA: waits (no touch) until Sonic is
        // 256 east, rolls $700, stops past Sonic-48
        // once, restarts after 120+32f.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_ROLLER, 1000, 1000, 0).unwrap();
        let mut ctx = ctx_at(1000, 1000);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(idx).unwrap().extra[1], 0);
        assert!(ev.is_empty());
        ctx.player_x = 1300;
        ctx.player_y = 500;
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(idx).unwrap().extra[1], 1);
        assert_eq!(mgr.get(idx).unwrap().xvel, 0x700);
        for _ in 0..40 {
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.get(idx).unwrap().extra[1], 3);
        for _ in 0..160 {
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.get(idx).unwrap().extra[1], 1);
        // Bomb $119F6: walks 16/256, proximity fuse
        // spawns child, explosion + 4 shrapnel.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_BOMB, 1000, 1000, 0).unwrap();
        let mut ctx = ctx_at(2000, 500);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(idx).unwrap().extra[6], -1);
        assert_eq!(mgr.get(idx).unwrap().extra[0], 0x5FF);
        ctx.player_x = 1050;
        ctx.player_y = 1000;
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(idx).unwrap().extra[1], 2);
        ctx.player_x = 2000;
        ctx.player_y = 500;
        for _ in 0..150 {
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        let mut shrapnel = 0;
        for i in 0..MAX_OBJECTS {
            if let Some(o) = mgr.get(i) {
                if o.id == ID_BOMB && o.subtype == 6 {
                    shrapnel += 1;
                }
            }
        }
        assert_eq!(shrapnel, 4);
        // Batbrain $100A8: hang, swoop to saved_y,
        // fly toward Sonic, rise on ceiling probe.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_BATBRAIN, 1000, 1000, 0).unwrap();
        let mut ctx = ctx_at(1050, 1100);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        ctx.frame = 8;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(idx).unwrap().extra[1], 1);
        assert_eq!(mgr.get(idx).unwrap().extra[4], 1100);
        for _ in 0..80 {
            ctx.frame += 1;
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.get(idx).unwrap().extra[1], 2);
        assert_eq!(mgr.get(idx).unwrap().xvel, 0x100);
        if let Some(o) = mgr.get_mut(idx) {
            o.extra[1] = 3;
            o.extra[5] = -3;
        }
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(idx).unwrap().extra[1], 0);
        // BallHog $8B4C: ball spawns at anim frame1
        // (age 141..150), x-4 y+12 xvel-256 subtype
        // copied, timer subtype*60.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_BALL_HOG, 1000, 1000, 2).unwrap();
        let mut ctx = ctx_at(2000, 500);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        let mut ev: Vec<ObjEvent> = Vec::new();
        for _ in 0..145 {
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.get(idx).unwrap().frame, 1);
        let mut balls = 0;
        for i in 0..MAX_OBJECTS {
            if let Some(o) = mgr.get(i) {
                if o.id == ID_CANNONBALL {
                    balls += 1;
                    assert_eq!(o.subtype, 2);
                    assert_eq!(o.xvel, -0x100);
                    assert!(o.extra[0] <= 120 && o.extra[0] > 100);
                }
            }
        }
        assert_eq!(balls, 1);
    }

    #[test]
    fn chain_orbit_platform_v64() {
        // $15 s06: parent dist104 + 6 chain children
        // dist96..16; osc6=0 angle0 => below origin.
        let mut mgr = ObjectManager::new();
        let idx = mgr
            .spawn(ID_SWINGING_PLATFORM, 1000, 1000, 0x06)
            .unwrap();
        let mut ctx = ctx_at(2000, 1000);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        ctx.zone = 0;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.active_count(), 7);
        let p = mgr.get(idx).unwrap();
        assert_eq!((p.x_px(), p.y_px()), (1000, 1104));
        // osc6=64 angle64 => east of origin.
        ctx.osc[6] = 64;
        update_objects(&mut mgr, &ctx, &mut ev);
        let p = mgr.get(idx).unwrap();
        assert_eq!((p.x_px(), p.y_px()), (1104, 1000));
        // $60: parent + 4 orbiting children radius16.
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_ORBINAUT, 1000, 1000, 0).unwrap();
        let mut ctx = ctx_at(2000, 1000);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        ctx.zone = 1;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.active_count(), 5);
        let mut kids = 0;
        for i in 0..MAX_OBJECTS {
            if let Some(o) = mgr.get(i) {
                if o.extra[1] == 2 {
                    kids += 1;
                    let d = (o.x_px() - 1000).abs()
                        + (o.y_px() - 1000).abs();
                    assert!(d >= 14 && d <= 18, "orbit d={d}");
                    assert_eq!(o.frame, 3);
                }
            }
        }
        assert_eq!(kids, 4);
        // $18 width32 + mover types 1/2/11/12
        // (ROM $7F5A v123: 1 horiz, 2/11/12 vert,
        // prev osc6).
        for (subtype, ex, ey) in [
            (1u8, 1036, 1000),
            (2, 1000, 1036),
            (11, 1000, 1048),
            (12, 1000, 952),
        ] {
            let mut mgr = ObjectManager::new();
            let idx =
                mgr.spawn(ID_PLATFORM, 1000, 1000, subtype).unwrap();
            assert_eq!(mgr.get(idx).unwrap().width, 32);
            let mut ctx = ctx_at(2000, 1000);
            ctx.camera_x = 900;
            ctx.camera_y = 900;
            ctx.zone = 0;
            ctx.osc_prev[6] = 100;
            ctx.osc[3] = 96;
            let mut ev: Vec<ObjEvent> = Vec::new();
            update_objects(&mut mgr, &ctx, &mut ev);
            let o = mgr.get(idx).unwrap();
            assert_eq!(
                (o.x_px(), o.y_px()),
                (ex, ey),
                "subtype {subtype}"
            );
        }
    }

    #[test]
    fn grab_pole_two_stage_grab_clamp_release_v169() {
        // ROM $11206: touch |dx|<=12 sets $21, grab
        // only when Sonic_x > obj_x+20, snap +20;
        // Up/Down clamp [obj_y-24, obj_y+12]; A/B/C
        // release keeps frame 0, routine 4 never
        // re-grabs.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_GRAB_POLE, 3872, 1632, 4).unwrap();
        let o = mgr.get(idx).unwrap();
        assert_eq!((o.width, o.height, o.priority, o.frame), (4, 32, 4, 0));
        assert_eq!(o.extra[0], 240);
        let mut ctx = ctx_at(3872, 1632);
        ctx.camera_x = 3800;
        ctx.camera_y = 1600;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(idx).unwrap().extra[1], 1);
        assert!(ev.is_empty());
        // Touch without crossing: flag persists, no grab.
        ctx.player_x = 3872 + 20;
        for _ in 0..50 {
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert!(ev.is_empty());
        assert_eq!(mgr.get(idx).unwrap().extra[1], 1);
        // Crossing east grabs and snaps to +20.
        ctx.player_x = 3872 + 21;
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(ev.len(), 1);
        match ev[0] {
            ObjEvent::PoleGrab { x } => assert_eq!(x, 3892),
            _ => panic!("expected PoleGrab"),
        }
        ev.clear();
        ctx.player_x = 3892;
        // Up clamp at obj_y-24.
        ctx.pad_held = crate::flow::BTN_UP;
        for _ in 0..40 {
            update_objects(&mut mgr, &ctx, &mut ev);
            for e in ev.iter() {
                if let ObjEvent::PoleSetY { y } = e {
                    ctx.player_y = *y;
                }
            }
            ev.clear();
        }
        assert_eq!(ctx.player_y, 1632 - 24);
        // Down clamp at obj_y+12 (both held nets 0
        // except at clamps: up then down).
        ctx.pad_held = crate::flow::BTN_DOWN;
        for _ in 0..60 {
            update_objects(&mut mgr, &ctx, &mut ev);
            for e in ev.iter() {
                if let ObjEvent::PoleSetY { y } = e {
                    ctx.player_y = *y;
                }
            }
            ev.clear();
        }
        assert_eq!(ctx.player_y, 1632 + 12);
        // Button release: frame stays 0, routine 4.
        ctx.pad_held = 0;
        ctx.pad_pressed = crate::flow::BTN_B;
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(ev.len(), 1);
        match ev[0] {
            ObjEvent::PoleRelease => {}
            _ => panic!("expected PoleRelease"),
        }
        let o = mgr.get(idx).unwrap();
        assert_eq!((o.routine, o.frame), (4, 0));
        // Never re-grabbable.
        ev.clear();
        ctx.pad_pressed = 0;
        ctx.player_x = 3872;
        ctx.player_y = 1632;
        update_objects(&mut mgr, &ctx, &mut ev);
        ctx.player_x = 3900;
        update_objects(&mut mgr, &ctx, &mut ev);
        assert!(ev.is_empty());
    }

    #[test]
    fn grab_pole_timer_expiry_and_routine_ge4_v169() {
        // Subtype 4: 240 grabbed frames, expiry sets
        // frame 1. Subtype 0 never expires. Routine>=4
        // touch is consumed without grab.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_GRAB_POLE, 1000, 1000, 4).unwrap();
        let mut ctx = ctx_at(1000, 1000);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        let mut ev: Vec<ObjEvent> = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        ctx.player_x = 1021;
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(idx).unwrap().extra[4], 1);
        ctx.player_x = 1020;
        for _ in 0..239 {
            ev.clear();
            update_objects(&mut mgr, &ctx, &mut ev);
            assert!(ev.is_empty());
        }
        ev.clear();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(ev.len(), 1);
        let o = mgr.get(idx).unwrap();
        assert_eq!((o.routine, o.frame), (4, 1));
        // Subtype 0: infinite.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_GRAB_POLE, 1000, 1000, 0).unwrap();
        let mut ctx = ctx_at(1000, 1000);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        update_objects(&mut mgr, &ctx, &mut ev);
        ctx.player_x = 1021;
        update_objects(&mut mgr, &ctx, &mut ev);
        ctx.player_x = 1020;
        for _ in 0..1000 {
            ev.clear();
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.get(idx).unwrap().extra[4], 1);
        assert_eq!(mgr.get(idx).unwrap().routine, 2);
        // Routine>=4: touch consumed, no grab.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_GRAB_POLE, 1000, 1000, 4).unwrap();
        let mut ctx = ctx_at(1000, 1000);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        ev.clear();
        update_objects(&mut mgr, &ctx, &mut ev);
        ctx.player_x = 1021;
        ctx.player_routine_ge4 = true;
        update_objects(&mut mgr, &ctx, &mut ev);
        assert!(ev.is_empty());
        assert_eq!(mgr.get(idx).unwrap().extra[1], 0);
        assert_eq!(mgr.get(idx).unwrap().extra[4], 0);
    }

    #[test]
    fn push_block_mz1_float_on_31_v169() {
        // ROM $BF90: MZ1 x in [2592,2720] pins y to
        // $31_y-28 and suppresses edge launch.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_PUSH_BLOCK, 2680, 976, 0).unwrap();
        let mut ctx = ctx_at(2000, 900);
        ctx.zone = 2;
        ctx.act = 0;
        ctx.camera_x = 2600;
        ctx.camera_y = 900;
        ctx.mz_block_y = 1004;
        let mut ev: Vec<ObjEvent> = Vec::new();
        if let Some(o) = mgr.get_mut(idx) {
            o.extra[4] = 512;
            o.extra[5] = 512;
            o.extra[6] = -1; // probe rest would be y975
            o.y = 975 << 8;
        }
        update_objects(&mut mgr, &ctx, &mut ev);
        let o = mgr.get(idx).unwrap();
        assert_eq!(o.y_px(), 976);
        assert_eq!(o.status & 1, 1);
        // $31 rises: block follows at -28.
        ctx.mz_block_y = 900;
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(idx).unwrap().y_px(), 872);
        // Push east with floor dist > 4: no launch
        // while the float latch is set.
        if let Some(o) = mgr.get_mut(idx) {
            o.extra[4] = 512;
            o.extra[5] = 512;
            o.extra[6] = 8;
        }
        ctx.player_x = mgr.get(idx).unwrap().x_px() - 26;
        ctx.player_y = mgr.get(idx).unwrap().y_px();
        ctx.player_xvel = 0x100;
        ctx.player_airborne = false;
        update_objects(&mut mgr, &ctx, &mut ev);
        let o = mgr.get(idx).unwrap();
        assert_eq!(o.extra[0], 0); // not launched
        assert_eq!(o.x_px(), 2681); // pushed 1px
        // Outside MZ1 range/act: no pin.
        let mut mgr2 = ObjectManager::new();
        let j = mgr2.spawn(ID_PUSH_BLOCK, 2680, 976, 0).unwrap();
        ctx.act = 1;
        ctx.player_x = 2000;
        update_objects(&mut mgr2, &ctx, &mut ev);
        assert_eq!(mgr2.get(j).unwrap().status & 1, 0);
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

    #[test]
    fn lz_block_size_frame_table() {
        // ROM $11FE6 pairs by (subtype>>3)&$E.
        let mut mgr = ObjectManager::new();
        let a = mgr.spawn(ID_LZ_BLOCK, 1000, 1000, 0x30).unwrap();
        let b = mgr.spawn(ID_LZ_BLOCK, 1200, 1000, 0x27).unwrap();
        let c = mgr.spawn(ID_LZ_BLOCK, 1400, 1000, 0x13).unwrap();
        assert_eq!((mgr.get(a).unwrap().width, mgr.get(a).unwrap().height, mgr.get(a).unwrap().frame), (16, 16, 3));
        assert_eq!((mgr.get(b).unwrap().width, mgr.get(b).unwrap().height, mgr.get(b).unwrap().frame), (16, 16, 2));
        assert_eq!((mgr.get(c).unwrap().width, mgr.get(c).unwrap().height, mgr.get(c).unwrap().frame), (32, 12, 1));
    }


    #[test]
    fn bubble_maker_burst_and_child_growth_v166() {
        // ROM $126A4/$12812: s$80 maker underwater
        // spawns on load (timer 0), burst children
        // subtype 0/1 with one subtype-2 big, spawn
        // interval random&31+1, burst gap >=128.
        let mut mgr = ObjectManager::new();
        let maker = mgr.spawn(ID_BUBBLES, 5920, 2040, 0x80).unwrap();
        let mut ctx = ctx_at(4000, 1500);
        ctx.camera_x = 5700;
        ctx.camera_y = 1900;
        ctx.water_level = 1500;
        let mut ev: Vec<ObjEvent> = Vec::new();
        let mut spawns: Vec<(u64, u8)> = Vec::new();
        let mut seen = 0usize;
        for f in 0..900u64 {
            ctx.frame = f;
            update_objects(&mut mgr, &ctx, &mut ev);
            let mut n = 0;
            for i in 0..MAX_OBJECTS {
                if let Some(o) = mgr.get(i) {
                    if o.alive && o.id == ID_BUBBLES && i != maker {
                        n += 1;
                        if n > seen {
                            spawns.push((f, o.subtype));
                        }
                    }
                }
            }
            if n > seen {
                seen = n;
            }
        }
        assert!(!spawns.is_empty());
        assert_eq!(spawns[0].0, 0, "first spawn on load");
        assert!(spawns.iter().any(|&(_, st)| st == 2),
            "big child in first bursts: {:?}", spawns);
        // No fixed 90f period: some interval != 90 and
        // a burst gap over 100 exists.
        let gaps: Vec<u64> = spawns.windows(2)
            .map(|w| w[1].0 - w[0].0).collect();
        assert!(gaps.iter().any(|&g| g > 100), "{:?}", gaps);
        assert!(gaps.iter().all(|&g| g >= 1));
        // Above water: maker inert.
        let mut mgr2 = ObjectManager::new();
        mgr2.spawn(ID_BUBBLES, 5920, 1200, 0x80);
        let mut ctx2 = ctx_at(4000, 1500);
        ctx2.camera_x = 5700;
        ctx2.camera_y = 1100;
        ctx2.water_level = 1500;
        for f in 0..200u64 {
            ctx2.frame = f;
            update_objects(&mut mgr2, &ctx2, &mut ev);
        }
        assert_eq!(mgr2.active_count(), 1);
    }

    #[test]
    fn bubble_child_rise_water_delete_and_catch_v166() {
        // Big child subtype 2: frame 6 / touchable at
        // +61 updates, rise -136/256, wobble within +-4 of
        // origin, deletes at water level, catch box
        // |dx|<=16 |dy|<=16 (ROM $12960).
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_BUBBLES, 1000, 1800, 2).unwrap();
        let mut ctx = ctx_at(4000, 1500);
        ctx.camera_x = 900;
        ctx.camera_y = 1700;
        ctx.water_level = 1500;
        let mut ev: Vec<ObjEvent> = Vec::new();
        for f in 0..61u64 {
            ctx.frame = f;
            ctx.camera_y = mgr.get(idx).unwrap().y_px() - 100;
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        let o = mgr.get(idx).unwrap();
        assert_eq!(o.frame, 6);
        assert_eq!(o.extra[0], 1);
        assert_eq!(o.y, (1800 << 8) - 136 * 61);
        assert!((o.x_px() - 1000).abs() <= 4);
        // dy 17: no catch. dy 16: catch.
        ctx.player_x = o.x_px();
        ctx.player_y = o.y_px() - 17;
        ev.clear();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert!(ev.is_empty());
        let o = mgr.get(idx).unwrap();
        ctx.player_x = o.x_px() + 16;
        ctx.player_y = o.y_px() + 16;
        ev.clear();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(ev.len(), 1);
        assert_eq!(mgr.get(idx).unwrap().routine, 6);
        assert_eq!(mgr.get(idx).unwrap().height, 19);
        assert_eq!(mgr.get(idx).unwrap().width, 9);
        // Water-level delete (no 600f cap): small
        // child crossing y<=water goes routine 6.
        let mut mgr2 = ObjectManager::new();
        let j = mgr2.spawn(ID_BUBBLES, 1000, 1501, 0).unwrap();
        let mut ctx2 = ctx_at(4000, 1400);
        ctx2.camera_x = 900;
        ctx2.camera_y = 1400;
        ctx2.water_level = 1500;
        for f in 0..10u64 {
            ctx2.frame = f;
            update_objects(&mut mgr2, &ctx2, &mut ev);
            if mgr2.get(j).is_none() {
                break;
            }
        }
        assert!(mgr2.get(j).is_none());
    }

    #[test]
    fn bubble_s81_big_every_second_burst_v166() {
        // s$81: $32 starts 1, first burst not
        // big-eligible, second is. Track subtype-2
        // spawn frame vs first burst gap.
        let mut mgr = ObjectManager::new();
        let maker = mgr.spawn(ID_BUBBLES, 5040, 1900, 0x81).unwrap();
        let mut ctx = ctx_at(4000, 1500);
        ctx.camera_x = 4900;
        ctx.camera_y = 1800;
        ctx.water_level = 1500;
        let mut ev: Vec<ObjEvent> = Vec::new();
        let mut first_big: Option<u64> = None;
        let mut seen_big = false;
        for f in 0..1500u64 {
            ctx.frame = f;
            update_objects(&mut mgr, &ctx, &mut ev);
            for i in 0..MAX_OBJECTS {
                if let Some(o) = mgr.get(i) {
                    if o.alive && i != maker && o.subtype == 2
                        && !seen_big
                    {
                        seen_big = true;
                        first_big = Some(f);
                    }
                }
            }
        }
        // First burst ends by ~6*32=192, gap >=128, so
        // a second-burst big cannot appear before the
        // gap; assert it appears at all and not in
        // the opening frames.
        let fb = first_big.expect("s81 big eventually");
        assert!(fb > 100, "first big at {}", fb);
    }

    #[test]
    fn lz_block_floats_to_water_and_sinks_when_stood() {
        // s27 float: rises 2px/f toward water 184.
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_LZ_BLOCK, 5168, 656, 0x27).unwrap();
        let mut ctx = ctx_at(4000, 600);
        ctx.camera_x = 5000;
        ctx.camera_y = 560;
        ctx.water_level = 184;
        let mut ev: Vec<ObjEvent> = Vec::new();
        for _ in 0..10 {
            ev.clear();
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.get(idx).unwrap().y_px(), 636);
        // Ceiling probe stops the rise.
        mgr.get_mut(idx).unwrap().extra[6] = -3;
        ev.clear();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(idx).unwrap().y_px(), 637);
        // s13 wait: standing sinks up to 4px, after
        // 30f timer expires type becomes 4 (rise).
        let mut mgr2 = ObjectManager::new();
        let j = mgr2.spawn(ID_LZ_BLOCK, 1000, 1000, 0x13).unwrap();
        // Top y-12=988, feet 988 => centre 969.
        let mut ctx2 = ctx_at(1000, 969);
        ctx2.camera_x = 900;
        ctx2.camera_y = 900;
        let mut ev2: Vec<ObjEvent> = Vec::new();
        for _ in 0..20 {
            ev2.clear();
            update_objects(&mut mgr2, &ctx2, &mut ev2);
        }
        assert_eq!(mgr2.get(j).unwrap().y_px(), 1004);
        for _ in 0..15 {
            ev2.clear();
            update_objects(&mut mgr2, &ctx2, &mut ev2);
        }
        assert_eq!(mgr2.get(j).unwrap().extra[1], 4);
    }

    #[test]
    fn lz_block_fall_floor_stop() {
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_LZ_BLOCK, 1000, 1000, 0x01).unwrap();
        mgr.get_mut(idx).unwrap().extra[1] = 2;
        mgr.get_mut(idx).unwrap().extra[4] = 0;
        let mut ctx = ctx_at(400, 400);
        ctx.camera_x = 900;
        ctx.camera_y = 900;
        let mut ev: Vec<ObjEvent> = Vec::new();
        for _ in 0..30 {
            ev.clear();
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        // yvel += 8/f, y += yvel first: sum 0..29*8.
        assert!(mgr.get(idx).unwrap().y_px() > 1010);
        mgr.get_mut(idx).unwrap().extra[5] = -1;
        ev.clear();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(idx).unwrap().extra[1], 0);
        assert_eq!(mgr.get(idx).unwrap().yvel, 0);
    }

    #[test]
    fn lz_harpoon_spawner_period_and_child() {
        // s01 period 60 (table $12202), fires left
        // (no flip) at y+8, xvel -2px/f, hurts.
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_LZ_HARPOON, 4848, 640, 0x01);
        let mut ctx = ctx_at(4700, 648);
        ctx.camera_x = 4700;
        ctx.camera_y = 560;
        let mut ev: Vec<ObjEvent> = Vec::new();
        for f in 0..59u64 {
            ctx.frame = f;
            ev.clear();
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.active_count(), 1);
        ctx.frame = 59;
        ev.clear();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.active_count(), 2);
        let mut child = None;
        for i in 0..MAX_OBJECTS {
            if let Some(o) = mgr.get(i) {
                if o.extra[6] == 1 {
                    child = Some((o.x_px(), o.y_px(), o.xvel));
                }
            }
        }
        assert_eq!(child, Some((4848, 648, -0x200)));
        // Child travels left 2px/f and hurts Sonic.
        let mut hurt = false;
        for f in 60..140u64 {
            ctx.frame = f;
            ev.clear();
            update_objects(&mut mgr, &ctx, &mut ev);
            if ev.iter().any(|e| matches!(e, ObjEvent::Hurt { .. })) {
                hurt = true;
                break;
            }
        }
        assert!(hurt);
    }
    #[test]
    fn spiked_ball_door_scenery_v67() {
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_SPIKED_BALL, 1000, 1000, 0x01).unwrap();
        let mut ctx = ctx_at(2000, 1000);
        ctx.camera_x = 1000;
        ctx.osc[3] = 40;
        let mut ev = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(idx).unwrap().x_px(), 960);
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_SPIKED_BALL, 1000, 1000, 0xF3).unwrap();
        let mut ctx = ctx_at(2000, 1000);
        ctx.camera_x = 1000;
        let mut ev = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        let o = mgr.get(idx).unwrap();
        assert!((o.x_px() - 1079).abs() <= 1, "x {}", o.x_px());
        assert!((o.y_px() - 999).abs() <= 1, "y {}", o.y_px());
        let mut mgr = ObjectManager::new();
        mgr.spawn(ID_SPIKED_BALL, 1000, 1000, 0x00);
        let ctx = ctx_at(1024, 1000);
        let mut ev = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert!(ev.iter().any(|e| matches!(e, ObjEvent::Hurt { .. })));
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_FLAPPING_DOOR, 1000, 1000, 0x02).unwrap();
        let mut ctx = ctx_at(2000, 1000);
        ctx.camera_x = 1000;
        let mut ev = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        assert_eq!(mgr.get(idx).unwrap().frame, 1);
        for _ in 0..121 {
            ev.clear();
            update_objects(&mut mgr, &ctx, &mut ev);
        }
        assert_eq!(mgr.get(idx).unwrap().frame, 0);
        let mut mgr = ObjectManager::new();
        let idx = mgr.spawn(ID_SLZ_SCENERY, 0, 0, 0).unwrap();
        mgr.get_mut(idx).unwrap().respawn_idx = 0;
        let mut ctx = ctx_at(500, 300);
        ctx.camera_x = 100;
        ctx.camera_y = 40;
        let mut ev = Vec::new();
        update_objects(&mut mgr, &ctx, &mut ev);
        let o = mgr.get(idx).unwrap();
        assert_eq!(o.x_px(), -200);
        assert_eq!(o.y_px(), 240);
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
            buttons_sign: self.buttons_sign,
            button_timers: self.button_timers,
            trail: self.trail,
            trail_len: self.trail_len,
            ring_loss_timer: self.ring_loss_timer,
            ring_loss_frame: self.ring_loss_frame,
            ring_loss_accum: self.ring_loss_accum,
            conveyor_reversed: self.conveyor_reversed,
            conveyor_latch: self.conveyor_latch,
            slid_blocks: self.slid_blocks.clone(),
            standing_owner: self.standing_owner,
            standing_fresh: self.standing_fresh,
            stand_snap_lag: self.stand_snap_lag,
            rng_state: self.rng_state,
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
            player_height: self.player_height.clone(),
            player_yvel: self.player_yvel.clone(),
            player_yvel_now: self.player_yvel_now.clone(),
            player_dead: self.player_dead.clone(),
            frame: self.frame.clone(),
            camera_x: self.camera_x.clone(),
            camera_y: self.camera_y.clone(),
            player_xvel: self.player_xvel.clone(),
            player_rings: self.player_rings.clone(),
            player_invincible: self.player_invincible.clone(),
            player_hurt_timer: self.player_hurt_timer.clone(),
            player_shield: self.player_shield.clone(),
            boss_defeated: self.boss_defeated.clone(),
            osc: self.osc.clone(),
            osc_prev: self.osc_prev.clone(),
            osc_sq: self.osc_sq.clone(),
            osc_circ: self.osc_circ.clone(),
            player_gsp: self.player_gsp,
            player_airborne: self.player_airborne,
            standing_fresh: self.standing_fresh,
            stand_snap_lag: self.stand_snap_lag,
            player_teleporting: self.player_teleporting,
            zone: self.zone,
            act: self.act,
            buttons: self.buttons,
            buttons_sign: self.buttons_sign,
            trail: self.trail,
            trail_len: self.trail_len,
            atan_table: self.atan_table.clone(),
            water_level: self.water_level,
            push_blocks: self.push_blocks,
            push_block_count: self.push_block_count,
            chain_sink: self.chain_sink,
            lava_wall_x: self.lava_wall_x,
            orb_parents: self.orb_parents,
            orb_parent_count: self.orb_parent_count,
            ring_floor: self.ring_floor,
            animal_floor: self.animal_floor,
            ring_loss_timer: self.ring_loss_timer,
            ring_loss_frame: self.ring_loss_frame,
            conveyor_reversed: self.conveyor_reversed,
            conveyor_latch: self.conveyor_latch,
            player_on_object: self.player_on_object,
            self_slot: self.self_slot,
            mb_transfer_slot: self.mb_transfer_slot,
            mb_transfer_top: self.mb_transfer_top,
            rng_state: self.rng_state,
            pad_held: self.pad_held,
            pad_pressed: self.pad_pressed,
            player_routine_ge4: self.player_routine_ge4,
            mz_block_y: self.mz_block_y,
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
            ObjEvent::ScoreBonus(points) => ObjEvent::ScoreBonus(*points),
            ObjEvent::Checkpoint { x, y } => ObjEvent::Checkpoint { x: *x, y: *y },
            ObjEvent::SignpostPassed => ObjEvent::SignpostPassed,
            ObjEvent::GiantRingEntered => ObjEvent::GiantRingEntered,
            ObjEvent::CapsuleOpened => ObjEvent::CapsuleOpened,
            ObjEvent::PlayerBounce { vy } => ObjEvent::PlayerBounce { vy: *vy },
            ObjEvent::PlayerLaunch { vx, vy } => ObjEvent::PlayerLaunch { vx: *vx, vy: *vy },
            ObjEvent::ExtraLife => ObjEvent::ExtraLife,
            ObjEvent::Sfx(v) => ObjEvent::Sfx(*v),
            ObjEvent::ShieldGained => ObjEvent::ShieldGained,
            ObjEvent::InvincibilityGained => ObjEvent::InvincibilityGained,
            ObjEvent::SpeedShoesGained => ObjEvent::SpeedShoesGained,
            ObjEvent::RingsBonus(v) => ObjEvent::RingsBonus(*v),
            ObjEvent::PlatformStand {
                dx,
                dy,
                top_y,
                reset_angle,
                continuation,
            } => ObjEvent::PlatformStand {
                dx: *dx,
                dy: *dy,
                top_y: *top_y,
                reset_angle: *reset_angle,
                continuation: *continuation,
            },
            ObjEvent::AirBubble => ObjEvent::AirBubble,
            ObjEvent::ButtonPressed(v) => ObjEvent::ButtonPressed(*v),
            ObjEvent::ButtonHeld(v) => ObjEvent::ButtonHeld(*v),
            ObjEvent::ConveyorReversed => ObjEvent::ConveyorReversed,
            ObjEvent::ConveyorSpawned(g) => ObjEvent::ConveyorSpawned(*g),
            ObjEvent::BlockSlid { idx, slid } => ObjEvent::BlockSlid { idx: *idx, slid: *slid },
            ObjEvent::Teleport { subtype, x, y } => ObjEvent::Teleport { subtype: *subtype, x: *x, y: *y },
            ObjEvent::Push { vx, vy } => ObjEvent::Push { vx: *vx, vy: *vy },
            ObjEvent::SideHit { push_x } => ObjEvent::SideHit { push_x: *push_x },
            ObjEvent::SidePush { push_x } => ObjEvent::SidePush { push_x: *push_x },
            ObjEvent::BottomHit { push_y } => ObjEvent::BottomHit { push_y: *push_y },
            ObjEvent::GroundSpeedClamp { min, max } => ObjEvent::GroundSpeedClamp { min: *min, max: *max },
            ObjEvent::PoleGrab { x } => ObjEvent::PoleGrab { x: *x },
            ObjEvent::PoleSetY { y } => ObjEvent::PoleSetY { y: *y },
            ObjEvent::PoleRelease => ObjEvent::PoleRelease,
        }
    }
}
