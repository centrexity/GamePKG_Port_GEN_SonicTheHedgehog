// Sonic the Hedgehog native-services guest package
// (GamePKG 0.1.38).
//
// A dependency-free Rust reimplementation of Sonic the
// Hedgehog (Genesis, 1991), using only GamePKG native
// services. The engine state lives in `Sonic` (sonic.rs);
// this file owns the host boundary: the `game_tick` entry,
// the persistent `SonicLoop` in the host-injected
// `GameState` cell, ROM-grant loading, input pumping, and
// the one `draw_image` presentation per tick.
//
// Guest rules: no Cargo dependencies, no build.rs / proc
// macros / unsafe, no derive macros (manual impls), no
// direct std::fs / std::net / process / env, no std::arch
// or CPUID, SIMD only through GamePKG helpers, no macros /
// aliases / closures / function pointers / dynamic dispatch
// in the guest path.

pub mod config;
pub mod decompress;
pub mod flow;
pub mod gamepkg;
pub mod gfx;
pub mod input;
pub mod level;
pub mod objects;
pub mod overlay;
pub mod player;
pub mod psg;
pub mod romdata;
pub mod smps;
pub mod sonic;
pub mod special;
pub mod vdp;
pub mod video;
pub mod ym2612;
pub mod zones;

pub use sonic::Sonic;

use video::{FrameBuffer, SCREEN_H, SCREEN_W};

// A host capability grant of kind 3 is a player-selected ROM
// file (client.rs grants(), op 13).
pub const GRANT_KIND_ROM: u32 = 3;
pub const ROM_READ_CHUNK: u64 = 1024 * 1024;

// One Genesis frame is 1/60 of a second (NTSC ~59.92 Hz;
// the host tick clock paces us, the accumulator keeps the
// long-run rate exact).
pub const FRAME_US: u64 = 1_000_000 / 60;
// USB HID usage for Backquote (the stats-overlay toggle, as
// in DOOM/TM2).
pub const HID_BACKQUOTE: u32 = 0x35;

// Read the player-selected ROM through the first kind-3 ROM
// grant, in 1 MiB chunks (the Blast/DOOM pattern). Returns
// None with no grant or on any host failure; the tick then
// keeps its no-ROM behaviour and retries on a later tick.
pub fn read_rom_from_grant() -> Option<Vec<u8>> {
    let grants = gamepkg::grants().ok()?;
    let grant = grants.iter().find(|g| g.kind == GRANT_KIND_ROM)?;
    let len = gamepkg::file_size(grant.id).ok()?;
    if len == 0 || len > sonic::ROM_MAX_BYTES as u64 {
        return None;
    }
    let view = gamepkg::file_rom_view(grant.id, 0, len).ok()?;
    let mut rom = vec![0u8; len as usize];
    let mut offset = 0u64;
    while offset < len {
        let end = (offset + ROM_READ_CHUNK).min(len) as usize;
        let n = gamepkg::scoped_file_read(view, offset, &mut rom[offset as usize..end]).ok()?;
        if n == 0 {
            let _ = gamepkg::scoped_file_close(view);
            return None;
        }
        offset += n as u64;
    }
    let _ = gamepkg::scoped_file_close(view);
    Some(rom)
}

// Per-tick state held across host ticks in the
// `gamepkg::GameState` cell: the engine (once a valid ROM
// loads), the no-ROM framebuffer, the frame counter, and
// the 60 Hz accumulator.
pub struct SonicLoop {
    pub sonic: Option<Sonic>,
    pub fb: FrameBuffer,
    pub frame: u64,
    pub stats_visible: bool,
    pub accum_us: u64,
    // Input sources kept separate and ORed (Phase 2): a
    // released pad-word button must not clear a held
    // keyboard button and vice versa.
    pub key_pad: input::PadState,
    pub host_pad: input::PadState,
    pub config_loaded: bool,
    pub saved_best_score: u32,
}

impl SonicLoop {
    pub fn new() -> SonicLoop {
        SonicLoop {
            sonic: None,
            fb: FrameBuffer::new(),
            frame: 0,
            stats_visible: false,
            accum_us: 0,
            key_pad: input::PadState::new(),
            host_pad: input::PadState::new(),
            config_loaded: false,
            saved_best_score: 0,
        }
    }

    // One host tick: load the ROM on the first tick a grant
    // is present, pump input, run whole 60 Hz frames.
    pub fn step(&mut self, pad_word: u32) {
        if self.sonic.is_none() {
            if let Some(bytes) = read_rom_from_grant() {
                if let Ok(s) = Sonic::new(bytes) {
                    self.sonic = Some(s);
                }
            }
        }
        if pump_input(self, pad_word) {
            self.stats_visible = !self.stats_visible;
        }
        // Pace the 60 Hz frames on the host tick clock. The
        // dev shim reports 0, in which case one frame runs
        // per tick (the dev harness drives ticks).
        let dt = gamepkg::frame_time_us();
        if dt == 0 {
            self.run_frame();
        } else {
            self.accum_us = self.accum_us.wrapping_add(dt);
            while self.accum_us >= FRAME_US {
                self.accum_us = self.accum_us - FRAME_US;
                self.run_frame();
            }
        }
    }

    fn run_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        if !self.config_loaded {
            self.config_loaded = true;
            let mut blob = [0u8; config::CONFIG_BLOB_LEN];
            if let Some(n) = gamepkg::save_read(0, &mut blob) {
                if n as usize >= config::CONFIG_BLOB_LEN {
                    if let Some(cfg) = config::Config::decode(&blob) {
                        self.saved_best_score = cfg.best_score;
                        if let Some(s) = self.sonic.as_mut() {
                            s.config = cfg;
                        }
                    }
                }
            }
            // Launch settings render scale overrides config.
            if let Ok(settings) = gamepkg::launch_settings() {
                if let Some(scale) = settings.render_scale {
                    if let Some(s) = self.sonic.as_mut() {
                        s.config.render_scale = scale.clamp(1, 4);
                    }
                }
            }
        }
        match self.sonic.as_mut() {
            Some(s) => {
                // Merge input sources into the engine pad.
                s.pad.up = self.key_pad.up || self.host_pad.up;
                s.pad.down = self.key_pad.down || self.host_pad.down;
                s.pad.left = self.key_pad.left || self.host_pad.left;
                s.pad.right = self.key_pad.right || self.host_pad.right;
                s.pad.a = self.key_pad.a || self.host_pad.a;
                s.pad.b = self.key_pad.b || self.host_pad.b;
                s.pad.c = self.key_pad.c || self.host_pad.c;
                s.pad.start = self.key_pad.start || self.host_pad.start;
                s.tick();
                // Drain audio to host in <=800-frame chunks.
                if !s.audio_out.is_empty() {
                    let samples = std::mem::take(&mut s.audio_out);
                    let mut offset: usize = 0;
                    while offset < samples.len() {
                        let end = (offset + 1600).min(samples.len());
                        let _ = gamepkg::audio_submit_stereo(&samples[offset..end]);
                        offset = end;
                    }
                }
                // Persist config when best score improves.
                if s.config.best_score > self.saved_best_score {
                    self.saved_best_score = s.config.best_score;
                    let blob = s.config.encode();
                    let _ = gamepkg::save_write(&blob);
                }
            }
            None => sonic::render_test_pattern(&mut self.fb, self.frame, false),
        }
    }

    // Present the current framebuffer to the host (package
    // path only; the dev launcher is headless and never
    // calls this). One draw_image of the 320x224 image, 2x
    // to 640x448 centered on the host's 640x480 tick canvas;
    // the host submits the queued draws after game_tick
    // returns. Alt+Enter fullscreen and Alt+F4 quit are
    // host window behaviour.
    pub fn present(&mut self) {
        let pixels: &[u8] = match self.sonic.as_ref() {
            Some(s) => &s.fb.rgba,
            None => &self.fb.rgba,
        };
        let scale: u32 = match self.sonic.as_ref() {
            Some(s) => s.config.render_scale.clamp(1, 4) as u32,
            None => 2,
        };
        let w = (SCREEN_W as u32 * scale) as f32;
        let h = (SCREEN_H as u32 * scale) as f32;
        let x = (640.0 - w) / 2.0;
        let y = (480.0 - h) / 2.0;
        let _ = gamepkg::draw_image(x, y, w, h, SCREEN_W as u32, SCREEN_H as u32, pixels);
        if self.stats_visible {
            let us = gamepkg::frame_time_us();
            let ms_tenths: u32 = if us == 0 {
                0
            } else {
                ((us as u64 * 10) / 1000) as u32
            };
            let fps: u32 = if us == 0 { 0 } else { (1_000_000 / us.max(1)) as u32 };
            let (win_w, win_h) = match gamepkg::window_size() {
                Some(s) => (s[0], s[1]),
                None => (640, 480),
            };
            overlay::draw_overlay(&overlay::OverlayStats {
                frame_ms_tenths: ms_tenths,
                fps: fps,
                frame: self.frame,
                scale: match self.sonic.as_ref() {
                    Some(s) => s.config.render_scale.clamp(1, 4) as u32,
                    None => 2,
                },
                win_w: win_w,
                win_h: win_h,
            });
        }
    }
}

// Pump host input into the Genesis pad state. Returns true
// when the Backquote key went down this tick (stats-overlay
// toggle). Keyboard comes from input_events() (physical key
// down/up, USB HID codes); the host's pad-0 word and
// gamepad(0) cover the controller. There is no modifier
// field on the host, so key handling never reads one.
fn pump_input(lo: &mut SonicLoop, pad_word: u32) -> bool {
    let mut toggle = false;
    // Keyboard events first (held state), then the pad word
    // and raw gamepad, which set mapped buttons from their
    // current state every tick.
    let mut key_events: [(u32, u32); 32] = [(0, 0); 32];
    let mut key_count: usize = 0;
    if let Some(events) = gamepkg::input_events() {
        let mut i: usize = 0;
        while i < events.len() {
            let ev = &events[i];
            if ev.kind == input::KEY_PRESS && ev.code == HID_BACKQUOTE {
                toggle = true;
            }
            if (ev.kind == input::KEY_PRESS || ev.kind == input::KEY_RELEASE)
                && key_count < key_events.len()
            {
                key_events[key_count] = (ev.kind, ev.code);
                key_count = key_count + 1;
            }
            i = i + 1;
        }
    }
    // Sources split and ORed in run_frame: host pad word +
    // raw gamepad are level-based (set from current state
    // every tick); keyboard events are edge-based held
    // state. Neither clears the other.
    input::apply_pad_word(&mut lo.host_pad, pad_word);
    if let Ok(pad) = gamepkg::gamepad(0) {
        let mut raw_pad = input::PadState::new();
        input::apply_gamepad(&mut raw_pad, &pad);
        lo.host_pad.up = lo.host_pad.up || raw_pad.up;
        lo.host_pad.down = lo.host_pad.down || raw_pad.down;
        lo.host_pad.left = lo.host_pad.left || raw_pad.left;
        lo.host_pad.right = lo.host_pad.right || raw_pad.right;
        lo.host_pad.a = lo.host_pad.a || raw_pad.a;
        lo.host_pad.b = lo.host_pad.b || raw_pad.b;
        lo.host_pad.c = lo.host_pad.c || raw_pad.c;
        lo.host_pad.start = lo.host_pad.start || raw_pad.start;
    }
    let mut i: usize = 0;
    while i < key_count {
        input::apply_key_event(&mut lo.key_pad, key_events[i].0, key_events[i].1);
        i = i + 1;
    }
    toggle
}

// The SonicLoop itself lives in the host-injected
// game_state.rs cell (gamepkg::GameState), created on the
// first tick. If the cell is already borrowed (a re-entrant
// tick, which the host never does), the tick is skipped and
// the state word is returned unchanged.
static TICK_LOOP: gamepkg::GameState<Option<SonicLoop>> = gamepkg::GameState::new(None);

pub fn game_tick(input: u32, state: u64) -> u64 {
    let mut guard = match TICK_LOOP.try_lock() {
        Some(g) => g,
        None => return state,
    };
    if guard.is_none() {
        *guard = Some(SonicLoop::new());
    }
    let lo = match guard.as_mut() {
        Some(l) => l,
        None => return state,
    };
    lo.step(input);
    lo.present();
    lo.frame
}
