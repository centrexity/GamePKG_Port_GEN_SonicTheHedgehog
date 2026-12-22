// Host input -> Genesis control pad.
//
// Sonic the Hedgehog uses the 3-button pad: D-pad, A, B, C,
// Start. (The 6-button pad's X/Y/Z/Mode are not read by the
// game.) The host gives the guest three input sources, the
// same as the DOOM port: physical key events with USB HID
// usage codes (tick2d.rs kinds 5/6), the pad-0 tick input
// word, and the raw gamepad (op 41). All three merge into one
// PadState; the engine reads held state plus pressed edges,
// matching how the original reads the pad once per frame
// (VBlank) and derives "pressed this frame" from the change.

pub struct PadState {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub a: bool,
    pub b: bool,
    pub c: bool,
    pub start: bool,
}

impl PadState {
    pub fn new() -> PadState {
        PadState {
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

    pub fn any_direction(&self) -> bool {
        self.up || self.down || self.left || self.right
    }

    pub fn any_button(&self) -> bool {
        self.a || self.b || self.c
    }
}

// USB HID keyboard usage IDs (HID Usage Tables, keyboard page).
const HID_ENTER: u32 = 0x28;
const HID_RIGHT: u32 = 0x4f;
const HID_LEFT: u32 = 0x50;
const HID_DOWN: u32 = 0x51;
const HID_UP: u32 = 0x52;
// Letters: 'a' is HID 0x04. Z = 0x1d, X = 0x1b, C = 0x06.
const HID_Z: u32 = 0x1d;
const HID_X: u32 = 0x1b;
const HID_C: u32 = 0x06;

// Host tick input-event kinds for physical keys (tick2d.rs).
pub const KEY_PRESS: u32 = 5;
pub const KEY_RELEASE: u32 = 6;

// Keyboard layout: arrows = D-pad, Z = A, X = B, C = C,
// Enter = Start (the common emulator layout for the 3-button
// pad). Key events set/clear held state; unmapped codes are
// ignored.
pub fn apply_key_event(pad: &mut PadState, kind: u32, code: u32) {
    if kind != KEY_PRESS && kind != KEY_RELEASE {
        return;
    }
    let down = kind == KEY_PRESS;
    match code {
        HID_UP => pad.up = down,
        HID_DOWN => pad.down = down,
        HID_LEFT => pad.left = down,
        HID_RIGHT => pad.right = down,
        HID_Z => pad.a = down,
        HID_X => pad.b = down,
        HID_C => pad.c = down,
        HID_ENTER => pad.start = down,
        _ => (),
    }
}

// Host tick input word bit layout (tick2d.rs
// __gamepkg_tick_input): press bits in the low byte and bits
// 16-19, held bits 8 higher.
pub const PAD_LEFT: u32 = 1;
pub const PAD_RIGHT: u32 = 1 << 1;
pub const PAD_UP: u32 = 1 << 2;
pub const PAD_DOWN: u32 = 1 << 3;
pub const PAD_B: u32 = 1 << 4;
pub const PAD_Y: u32 = 1 << 5;
pub const PAD_START: u32 = 1 << 6;
pub const PAD_SELECT: u32 = 1 << 7;
pub const PAD_A: u32 = 1 << 16;
pub const PAD_X: u32 = 1 << 17;
pub const PAD_L: u32 = 1 << 18;
pub const PAD_R: u32 = 1 << 19;

fn pad_held(word: u32, buttons: u32) -> bool {
    let held_bits = ((buttons & 0xff) << 8) | ((buttons & 0x000f0000) << 4);
    word & held_bits != 0
}

// Pad-0 tick word -> Genesis pad. The host builds this word
// from the keyboard and pad 0 together, so mapped buttons are
// set from the word every tick: a released button clears.
// Layout: D-pad -> D-pad, A -> A, B -> B, X/Y -> C,
// Start -> Start.
pub fn apply_pad_word(pad: &mut PadState, word: u32) {
    pad.up = pad_held(word, PAD_UP);
    pad.down = pad_held(word, PAD_DOWN);
    pad.left = pad_held(word, PAD_LEFT);
    pad.right = pad_held(word, PAD_RIGHT);
    pad.a = pad_held(word, PAD_A);
    pad.b = pad_held(word, PAD_B);
    pad.c = pad_held(word, PAD_X) || pad_held(word, PAD_Y);
    pad.start = pad_held(word, PAD_START);
}

// Raw gamepad stick dead zone, as in tick2d.rs
// __gamepkg_tick_input.
pub const STICK_DEAD_ZONE: i16 = 10500;

// Raw gamepad (op 41) -> Genesis pad. Raw button bits, same
// layout as tick2d.rs __gamepkg_tick_input: bit 0 up, 1 down,
// 2 left, 3 right (D-pad); 4 START, 5 SELECT; 8 L, 9 R;
// 12 A, 13 B, 14 Y, 15 X. Sticks use the host dead zone.
// device == 0 means unclaimed/disconnected: the pad is
// ignored entirely, so it never clears state another device
// set.
pub fn apply_gamepad(pad: &mut PadState, raw: &crate::gamepkg::Gamepad) {
    if raw.device == 0 {
        return;
    }
    let b = raw.buttons;
    pad.up = b & 1 != 0 || raw.left_y > STICK_DEAD_ZONE;
    pad.down = b & 2 != 0 || raw.left_y < -STICK_DEAD_ZONE;
    pad.left = b & 4 != 0 || raw.left_x < -STICK_DEAD_ZONE;
    pad.right = b & 8 != 0 || raw.left_x > STICK_DEAD_ZONE;
    pad.a = b & (1 << 12) != 0;
    pad.b = b & (1 << 13) != 0;
    pad.c = b & (1 << 15) != 0 || b & (1 << 14) != 0;
    pad.start = b & (1 << 4) != 0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_mapping() {
        let mut pad = PadState::new();
        apply_key_event(&mut pad, KEY_PRESS, HID_RIGHT);
        apply_key_event(&mut pad, KEY_PRESS, HID_X);
        assert!(pad.right);
        assert!(pad.b);
        assert!(!pad.left);
        apply_key_event(&mut pad, KEY_RELEASE, HID_RIGHT);
        assert!(!pad.right);
        assert!(pad.b);
        // Unmapped codes and kinds are ignored.
        apply_key_event(&mut pad, KEY_PRESS, 0x04);
        apply_key_event(&mut pad, 1, HID_LEFT);
        assert!(!pad.left);
    }

    #[test]
    fn pad_word_held_bits() {
        // Held bits sit 8 above press bits (low byte) and 4
        // above bits 16-19.
        let word = (PAD_RIGHT << 8) | (PAD_B << 8) | (PAD_A << 4) | (PAD_START << 8);
        let mut pad = PadState::new();
        apply_pad_word(&mut pad, word);
        assert!(pad.right);
        assert!(pad.b);
        assert!(pad.a);
        assert!(pad.start);
        assert!(!pad.left);
        // A zero word clears everything the word owns.
        apply_pad_word(&mut pad, 0);
        assert!(!pad.right);
        assert!(!pad.b);
        assert!(!pad.a);
        assert!(!pad.start);
    }

    #[test]
    fn gamepad_ignored_when_disconnected() {
        let raw = crate::gamepkg::Gamepad {
            device: 0,
            timestamp_ns: 0,
            buttons: 0xffffffff,
            left_x: 32767,
            left_y: 32767,
            right_x: 0,
            right_y: 0,
            left_trigger: 0,
            right_trigger: 0,
        };
        let mut pad = PadState::new();
        pad.left = true;
        apply_gamepad(&mut pad, &raw);
        assert!(pad.left);
        assert!(!pad.right);
    }
}

// --- dev-tools Clone impls (Task B planner) ---
// Manual impls (no derive in the guest), cfg-gated:
// the shipped guest build never enables dev-tools,
// so these do not exist in the package. They let the
// dev harness clone engine state for lookahead search.
#[cfg(feature = "dev-tools")]
impl Clone for PadState {
    fn clone(&self) -> PadState {
        PadState {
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
