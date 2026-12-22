// Framebuffer for the Genesis VDP output.
//
// The Mega Drive/Genesis VDP in H40 mode produces a 320x224
// picture (NTSC). The software VDP renderer (Phase 1+) writes
// RGBA pixels here directly; present() hands the buffer to the
// host with one draw_image. Keeping RGBA as the render target
// means palette/shadow-highlight resolution happens in the
// renderer, exactly where the VDP does it, and the framehash
// covers the same bytes the player sees.

pub const SCREEN_W: usize = 320;
pub const SCREEN_H: usize = 224;
pub const SCREEN_SIZE: usize = SCREEN_W * SCREEN_H;

pub struct FrameBuffer {
    // Vec-backed so dev_fast planner clones can carry an
    // empty buffer (rendering is skipped there); in normal
    // use this is always SCREEN_SIZE*4 bytes.
    pub rgba: Vec<u8>,
}

impl FrameBuffer {
    pub fn new() -> FrameBuffer {
        FrameBuffer {
            rgba: vec![0u8; SCREEN_SIZE * 4],
        }
    }

    pub fn clear(&mut self, r: u8, g: u8, b: u8) {
        // Fill by doubling copies of the 4-byte pixel; the
        // compiler turns this into wide stores.
        self.rgba[0] = r;
        self.rgba[1] = g;
        self.rgba[2] = b;
        self.rgba[3] = 255;
        let mut filled: usize = 4;
        while filled < self.rgba.len() {
            let chunk = filled.min(self.rgba.len() - filled);
            self.rgba.copy_within(0..chunk, filled);
            filled = filled + chunk;
        }
    }

    pub fn set_pixel(&mut self, x: usize, y: usize, r: u8, g: u8, b: u8) {
        if x >= SCREEN_W || y >= SCREEN_H {
            return;
        }
        let i = (y * SCREEN_W + x) * 4;
        self.rgba[i] = r;
        self.rgba[i + 1] = g;
        self.rgba[i + 2] = b;
        self.rgba[i + 3] = 255;
    }

    pub fn fill_rect(&mut self, x: usize, y: usize, w: usize, h: usize, r: u8, g: u8, b: u8) {
        let mut yy = y;
        while yy < y + h && yy < SCREEN_H {
            let mut xx = x;
            while xx < x + w && xx < SCREEN_W {
                self.set_pixel(xx, yy, r, g, b);
                xx = xx + 1;
            }
            yy = yy + 1;
        }
    }

    // FNV-1a over the RGBA bytes plus the frame counter in
    // little-endian, the same framehash shape the DOOM port
    // pins. Deterministic across runs and machines.
    pub fn framehash(&self, frame: u64) -> u32 {
        let mut hash: u32 = 0x811c9dc5;
        let mut i: usize = 0;
        while i < self.rgba.len() {
            hash = hash ^ (self.rgba[i] as u32);
            hash = hash.wrapping_mul(0x01000193);
            i = i + 1;
        }
        let mut shift: u32 = 0;
        while shift < 64 {
            hash = hash ^ (((frame >> shift) & 0xff) as u32);
            hash = hash.wrapping_mul(0x01000193);
            shift = shift + 8;
        }
        hash
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_and_pixel() {
        let mut fb = FrameBuffer::new();
        fb.clear(10, 20, 30);
        assert_eq!(fb.rgba[0], 10);
        assert_eq!(fb.rgba[1], 20);
        assert_eq!(fb.rgba[2], 30);
        assert_eq!(fb.rgba[3], 255);
        fb.set_pixel(319, 223, 1, 2, 3);
        let i = (223 * SCREEN_W + 319) * 4;
        assert_eq!(fb.rgba[i], 1);
        // Out of bounds writes are dropped, not panics.
        fb.set_pixel(320, 0, 9, 9, 9);
        fb.set_pixel(0, 224, 9, 9, 9);
    }

    #[test]
    fn framehash_is_deterministic_and_frame_sensitive() {
        let mut a = FrameBuffer::new();
        a.clear(0, 0, 0);
        let mut b = FrameBuffer::new();
        b.clear(0, 0, 0);
        assert_eq!(a.framehash(7), b.framehash(7));
        assert_ne!(a.framehash(7), a.framehash(8));
        b.set_pixel(0, 0, 255, 255, 255);
        assert_ne!(a.framehash(7), b.framehash(7));
    }
}

// --- dev-tools Clone impls (Task B planner) ---
// Manual impls (no derive in the guest), cfg-gated:
// the shipped guest build never enables dev-tools,
// so these do not exist in the package. They let the
// dev harness clone engine state for lookahead search.
#[cfg(feature = "dev-tools")]
impl Clone for FrameBuffer {
    fn clone(&self) -> FrameBuffer {
        FrameBuffer {
            rgba: self.rgba.clone(),
        }
    }
}
