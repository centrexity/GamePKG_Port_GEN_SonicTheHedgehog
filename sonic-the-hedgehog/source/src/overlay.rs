// Backtick stats overlay (package path only).
//
// Same pattern as the DOOM/TM2 overlays: a 3x5 pixel font
// rendered as solid draw_rect calls on the host's 640x480
// tick canvas, after the game's draw_image, so it sits on
// top. There is no host text API in GamePKG 0.1.38 (tick2d.rs
// offers draw_clear / draw_rect / draw_circle / draw_image /
// draw_clip only). One font pixel is a 2x2 canvas rect; a
// character cell is 8 wide, lines are 12 apart.
//
// Lines shown:
//   "<ms>.<tenths>MS <fps>FPS" frame time from
//                              gamepkg::frame_time_us()
//   "FRAME <frame>"            60 Hz game frame counter
//   "2X <w>X<h>"               render scale, window px
// When the overlay is off, present() queues no extra draws,
// so the framebuffer and framehash are untouched.

pub struct OverlayStats {
    pub frame_ms_tenths: u32,
    pub fps: u32,
    pub frame: u64,
    pub scale: u32,
    pub win_w: u32,
    pub win_h: u32,
}

const PANEL_X: f32 = 8.0;
const PANEL_Y: f32 = 8.0;
const PANEL_W: f32 = 184.0;
const PANEL_H: f32 = 44.0;
const TEXT_X: f32 = 12.0;
const TEXT_Y: f32 = 12.0;
const CHAR_W: f32 = 8.0;
const LINE_H: f32 = 12.0;
const PIXEL: f32 = 2.0;

const PANEL_RGBA: u32 = 0x000000ff;
const TEXT_RGBA: u32 = 0x00ff00ff;

// 3x5 glyphs, one byte per row, low 3 bits left to right.
// Only the characters the overlay lines use.
fn glyph_rows(ch: u8) -> [u8; 5] {
    match ch {
        b'0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        b'1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        b'2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        b'3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        b'4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        b'5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        b'6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        b'7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        b'8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        b'9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        b'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        b'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        b'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        b'M' => [0b101, 0b111, 0b111, 0b101, 0b101],
        b'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        b'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        b'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        b'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        b'.' => [0b000, 0b000, 0b000, 0b000, 0b010],
        _ => [0b000, 0b000, 0b000, 0b000, 0b000],
    }
}

fn push_u64(buf: &mut [u8; 64], mut len: usize, mut value: u64) -> usize {
    let mut digits = [0u8; 20];
    let mut n: usize = 0;
    if value == 0 {
        digits[0] = b'0';
        n = 1;
    } else {
        while value > 0 {
            digits[n] = b'0' + (value % 10) as u8;
            value = value / 10;
            n = n + 1;
        }
    }
    while n > 0 {
        n = n - 1;
        if len < buf.len() {
            buf[len] = digits[n];
            len = len + 1;
        }
    }
    len
}

fn push_str(buf: &mut [u8; 64], mut len: usize, text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut i: usize = 0;
    while i < bytes.len() && len < buf.len() {
        buf[len] = bytes[i];
        len = len + 1;
        i = i + 1;
    }
    len
}

fn draw_line(text: &[u8], line: usize) {
    let mut i: usize = 0;
    while i < text.len() {
        let rows = glyph_rows(text[i]);
        let mut row: usize = 0;
        while row < 5 {
            let mut col: usize = 0;
            while col < 3 {
                if rows[row] & (1 << (2 - col)) != 0 {
                    let x = TEXT_X + (i as f32) * CHAR_W + (col as f32) * PIXEL;
                    let y = TEXT_Y + (line as f32) * LINE_H + (row as f32) * PIXEL;
                    let _ = crate::gamepkg::draw_rect(x, y, PIXEL, PIXEL, TEXT_RGBA);
                }
                col = col + 1;
            }
            row = row + 1;
        }
        i = i + 1;
    }
}

pub fn draw_overlay(stats: &OverlayStats) {
    let _ = crate::gamepkg::draw_rect(PANEL_X, PANEL_Y, PANEL_W, PANEL_H, PANEL_RGBA);
    let mut buf = [0u8; 64];
    let mut len = push_u64(&mut buf, 0, (stats.frame_ms_tenths / 10) as u64);
    len = push_str(&mut buf, len, ".");
    len = push_u64(&mut buf, len, (stats.frame_ms_tenths % 10) as u64);
    len = push_str(&mut buf, len, "MS ");
    len = push_u64(&mut buf, len, stats.fps as u64);
    len = push_str(&mut buf, len, "FPS");
    draw_line(&buf[..len], 0);

    let mut buf = [0u8; 64];
    let mut len = push_str(&mut buf, 0, "FRAME ");
    len = push_u64(&mut buf, len, stats.frame);
    draw_line(&buf[..len], 1);

    let mut buf = [0u8; 64];
    let mut len = push_u64(&mut buf, 0, stats.scale as u64);
    len = push_str(&mut buf, len, "X ");
    len = push_u64(&mut buf, len, stats.win_w as u64);
    len = push_str(&mut buf, len, "X");
    len = push_u64(&mut buf, len, stats.win_h as u64);
    draw_line(&buf[..len], 2);
}

// --- dev-tools Clone impls (Task B planner) ---
// Manual impls (no derive in the guest), cfg-gated:
// the shipped guest build never enables dev-tools,
// so these do not exist in the package. They let the
// dev harness clone engine state for lookahead search.
#[cfg(feature = "dev-tools")]
impl Clone for OverlayStats {
    fn clone(&self) -> OverlayStats {
        OverlayStats {
            frame_ms_tenths: self.frame_ms_tenths.clone(),
            fps: self.fps.clone(),
            frame: self.frame.clone(),
            scale: self.scale.clone(),
            win_w: self.win_w.clone(),
            win_h: self.win_h.clone(),
        }
    }
}
