// LOCAL DEVELOPMENT SHIM ONLY.
// In a real GamePKG package this file is REMOVED. The host injects a
// `gamepkg` module with these exact names and signatures (GamePKG
// 0.1.38: engines/native-services/client.rs frontend as assembled
// by src/port_host/preparation.rs for a game_tick package, plus
// game_state.rs and tick2d.rs). This shim mirrors that injected
// surface so the same guest code compiles and runs locally without
// a host. It uses no filesystem, network, process, environment,
// unsafe code, SDL, Winit, Vulkan or OS APIs. Every function here
// returns a safe local stub value: no host means no grants, no
// controllers, no events, no save, no audio.
//
// Deliberately NOT in this shim (the host does not inject them
// for a native game_tick package, so guest code must not call
// them): the button constants and held/pressed/held_bits helpers
// (those live in input.rs now; input_buttons.rs is only included
// by the wasm build path), rom_count / rom_size_at / rom_read_at,
// audio_submit, window_set_fullscreen, window_close.
//
// Mirrors the DOOM recipe's shim (same host contract); the
// hostcheck in ~/workspace/sonic-verification/ verifies this
// surface against the real host module.

// Host launch settings, operation 67 (native-services client
// launch_settings). Byte 0 fullscreen, 1 widescreen, 2 render
// scale 1-4, 3 antialiasing 0-2, 4 texture LOD 0-4, 5 sharpening
// 0-100, 6 widescreen HUD, 7 menu HUD scale 1-4; 0xFF/absent
// means "no override, keep the game's preference". The port
// uses fullscreen and render scale only.
pub struct LaunchSettings {
    pub fullscreen: Option<bool>,
    pub widescreen: Option<bool>,
    pub render_scale: Option<u8>,
    pub antialiasing: Option<u8>,
    pub texture_lod: Option<u8>,
    pub sharpening_percent: Option<u8>,
    pub widescreen_hud: Option<bool>,
    pub menu_hud_scale: Option<u8>,
}

pub fn launch_settings() -> Result<LaunchSettings, i32> {
    Err(-1)
}

// Guest-visible tick input event (tick2d.rs): kind 0 reset, 1 move,
// 2 down, 3 up, 4 wheel, 5 physical key-down, 6 physical key-up,
// 7 committed Unicode scalar, 9 logical key-down, 10 logical
// key-up. Pointer coordinates use the 640x480 canvas. The code
// of a physical key event is the USB HID usage (Backquote 0x35).
// There is NO modifier/alt field on the host, so key handling
// must never read one.
pub struct InputEvent {
    pub kind: u32,
    pub x: f32,
    pub y: f32,
    pub code: u32,
}

pub fn input_events() -> Option<Vec<InputEvent>> {
    None
}

// A host capability grant (client.rs grants(), op 13). Kinds:
// assets = 1, saves = 2, ROM = 3, RAM cache = 4, previous
// save = 5, user game-data directory = 6.
pub struct Grant {
    pub id: u64,
    pub kind: u32,
}

pub fn grants() -> Result<Vec<Grant>, i32> {
    Err(-1)
}

// Logical gamepad, op 41 (client.rs gamepad). device == 0 means
// unclaimed/disconnected. The button bits are the host's raw
// layout; input::apply_gamepad converts them to the Genesis pad
// state (same raw layout as tick2d.rs __gamepkg_tick_input).
pub struct Gamepad {
    pub device: u64,
    pub timestamp_ns: u64,
    pub buttons: u32,
    pub left_x: i16,
    pub left_y: i16,
    pub right_x: i16,
    pub right_y: i16,
    pub left_trigger: u16,
    pub right_trigger: u16,
}

pub fn gamepad(_player: u32) -> Result<Gamepad, i32> {
    Err(-1)
}

// Persistent game-owned state cell (game_state.rs). The host
// version is a lock-free UnsafeCell; this shim uses a Mutex,
// which needs no unsafe code and has the same try_lock API.
pub struct GameState<T> {
    inner: std::sync::Mutex<T>,
}

impl<T> GameState<T> {
    pub const fn new(value: T) -> Self {
        Self {
            inner: std::sync::Mutex::new(value),
        }
    }

    pub fn try_lock(&self) -> Option<std::sync::MutexGuard<'_, T>> {
        match self.inner.try_lock() {
            Ok(guard) => Some(guard),
            Err(_) => None,
        }
    }
}

pub fn window_size() -> Option<[u32; 2]> {
    None
}

pub fn window_fullscreen() -> Option<bool> {
    None
}

// Window control, op 71 (tick2d.rs window_control): operation 2
// with value 0 toggles fullscreen; there is no "set fullscreen"
// operation, so callers must read window_fullscreen() first and
// toggle only on a mismatch.
pub fn window_control(_operation: u32, _value: u32) -> bool {
    false
}

// ROM view, op 19 (client.rs file_rom_view): opens an
// independently closeable read-only byte range over a live ROM
// grant; returns an opaque file id, or Err. Reads through the
// range use relative offsets (scoped_file_read, op 2, renamed
// from file_read for game_tick packages) and stop at the range's
// logical EOF; file_size reports the range length (or, for a
// ROM grant id itself, the ROM file's length).
pub fn file_rom_view(_grant: u64, _start: u64, _length: u64) -> Result<u64, i32> {
    Err(-1)
}

pub fn file_size(_handle: u64) -> Result<u64, i32> {
    Err(-1)
}

pub fn scoped_file_read(_handle: u64, _offset: u64, _reply: &mut [u8]) -> Result<usize, i32> {
    Err(-1)
}

pub fn scoped_file_close(_handle: u64) -> Result<(), i32> {
    Err(-1)
}

// Tick save file "tick-save" in the save grant (tick2d.rs):
// save_read(offset, out) reads from the saved blob at an
// offset; save_write replaces it atomically (1 MiB limit).
pub fn save_read(_offset: u32, _out: &mut [u8]) -> Option<u32> {
    None
}

pub fn save_write(_bytes: &[u8]) -> bool {
    false
}

// Stereo 48 kHz PCM16 submit (tick2d.rs audio_submit_stereo):
// at most 1600 samples (800 frames) per call.
pub fn audio_submit_stereo(_samples: &[i16]) -> bool {
    // Dev-only capture: the shim has no host, so record
    // what the guest would have submitted, so the dev
    // harness can write it out as a WAV. The real host
    // module replaces this whole file, so no capture code
    // ships in a package. The buffer is capped (about 10
    // minutes of audio) so a long run cannot grow it
    // without bound.
    if let Ok(mut cap) = AUDIO_CAPTURE.lock() {
        if cap.len() < 60_000_000 {
            cap.extend_from_slice(_samples);
        }
        if let Ok(mut n) = AUDIO_SUBMITS.lock() {
            *n = n.wrapping_add(1);
        }
    }
    false
}

// Dev-only audio capture (see audio_submit_stereo).
// Returns all captured samples so far and clears the
// buffer; also returns the number of submit calls made.
pub static AUDIO_CAPTURE: std::sync::Mutex<Vec<i16>> = std::sync::Mutex::new(Vec::new());
pub static AUDIO_SUBMITS: std::sync::Mutex<u64> = std::sync::Mutex::new(0);

pub fn audio_capture_take() -> (Vec<i16>, u64) {
    let samples = match AUDIO_CAPTURE.lock() {
        Ok(mut cap) => std::mem::take(&mut *cap),
        Err(_) => Vec::new(),
    };
    let submits = match AUDIO_SUBMITS.lock() {
        Ok(mut n) => {
            let v = *n;
            *n = 0;
            v
        }
        Err(_) => 0,
    };
    (samples, submits)
}

// 2D tick draw (tick2d.rs draw_image): queue an RGBA image for
// the host to submit after game_tick returns. The host accepts
// sources up to 512x512, a finite positive destination rect on
// its 640x480 logical canvas, and exactly width*height*4 RGBA
// bytes (image_create rejects anything else); this stub mirrors
// that acceptance and drops the pixels.
pub fn draw_image(x: f32, y: f32, w: f32, h: f32, pw: u32, ph: u32, pixels: &[u8]) -> bool {
    if pw > 512 || ph > 512 {
        return false;
    }
    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() {
        return false;
    }
    if w <= 0.0 || h <= 0.0 {
        return false;
    }
    if pixels.len() != (pw as usize) * (ph as usize) * 4 {
        return false;
    }
    true
}

// Asset file read from the asset grant (tick2d.rs asset_read).
pub fn asset_read(_name: &str, _offset: u32, _out: &mut [u8]) -> Option<u32> {
    None
}

pub fn random_u64() -> u64 {
    0
}

pub fn simd_f32x4_add(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]]
}

pub fn simd_f32x4_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]]
}

pub fn simd_f32x4_dot(a: [f32; 4], b: [f32; 4]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

pub fn simd_f32x4_sum(v: [f32; 4]) -> f32 {
    v[0] + v[1] + v[2] + v[3]
}

pub fn simd_u32x4_add(a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
    [
        a[0].wrapping_add(b[0]),
        a[1].wrapping_add(b[1]),
        a[2].wrapping_add(b[2]),
        a[3].wrapping_add(b[3]),
    ]
}

// 2D tick solid rect (tick2d.rs draw_rect) and the host tick clock
// (tick2d.rs frame_time_us). The real host injects these; the dev
// shim stubs them so the overlay compiles and runs locally. The
// hostcheck strips this whole file and injects the real module.
pub fn draw_rect(_x: f32, _y: f32, _w: f32, _h: f32, _rgba: u32) -> bool {
    true
}

pub fn frame_time_us() -> u64 {
    0
}
