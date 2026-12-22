// Port configuration + save blob.
//
// Decision (documented in PLAN.md): Sonic 1 has no battery
// save in the original — no SRAM, no high-score table. The
// port therefore saves only port-level preferences (render
// scale, volumes) and, as a port extra clearly separated
// from original behavior, best score / best act times.
// Nothing saved here affects gameplay accuracy.
//
// Blob layout (64 bytes, little-endian):
//   0..8   magic "SONIC1CF"
//   8      version (1)
//   9      render_scale (1-4)
//   10     music_volume (0-100)
//   11     sfx_volume (0-100)
//   12     fullscreen preference (0/1)
//   13..16 reserved
//   16..20 best_score u32
//   20..24 games_completed u32
//   24..62 reserved (future best times)
//   62..64 checksum u16 (sum of bytes 0..62)

pub const CONFIG_BLOB_LEN: usize = 64;
const MAGIC: &[u8; 8] = b"SONIC1CF";

pub struct Config {
    pub render_scale: u8,
    pub music_volume: u8,
    pub sfx_volume: u8,
    pub fullscreen: bool,
    pub best_score: u32,
    pub games_completed: u32,
}

impl Config {
    pub fn new() -> Config {
        Config {
            render_scale: 2,
            music_volume: 100,
            sfx_volume: 100,
            fullscreen: false,
            best_score: 0,
            games_completed: 0,
        }
    }

    pub fn encode(&self) -> [u8; CONFIG_BLOB_LEN] {
        let mut blob = [0u8; CONFIG_BLOB_LEN];
        blob[0..8].copy_from_slice(MAGIC);
        blob[8] = 1;
        blob[9] = self.render_scale.clamp(1, 4);
        blob[10] = self.music_volume.min(100);
        blob[11] = self.sfx_volume.min(100);
        blob[12] = if self.fullscreen { 1 } else { 0 };
        blob[16..20].copy_from_slice(&self.best_score.to_le_bytes());
        blob[20..24].copy_from_slice(&self.games_completed.to_le_bytes());
        let sum = checksum(&blob);
        blob[62] = (sum & 0xff) as u8;
        blob[63] = (sum >> 8) as u8;
        blob
    }

    pub fn decode(blob: &[u8]) -> Option<Config> {
        if blob.len() < CONFIG_BLOB_LEN {
            return None;
        }
        if &blob[0..8] != MAGIC {
            return None;
        }
        if blob[8] != 1 {
            return None;
        }
        let stored = (blob[62] as u16) | ((blob[63] as u16) << 8);
        if stored != checksum(blob) {
            return None;
        }
        let mut score_bytes = [0u8; 4];
        score_bytes.copy_from_slice(&blob[16..20]);
        let mut games_bytes = [0u8; 4];
        games_bytes.copy_from_slice(&blob[20..24]);
        Some(Config {
            render_scale: blob[9].clamp(1, 4),
            music_volume: blob[10].min(100),
            sfx_volume: blob[11].min(100),
            fullscreen: blob[12] != 0,
            best_score: u32::from_le_bytes(score_bytes),
            games_completed: u32::from_le_bytes(games_bytes),
        })
    }
}

fn checksum(blob: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut i: usize = 0;
    while i < 62 && i < blob.len() {
        sum = sum + blob[i] as u32;
        i = i + 1;
    }
    (sum & 0xffff) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trip() {
        let mut cfg = Config::new();
        cfg.render_scale = 3;
        cfg.music_volume = 80;
        cfg.best_score = 123456;
        cfg.games_completed = 2;
        cfg.fullscreen = true;
        let blob = cfg.encode();
        let back = Config::decode(&blob).expect("decodes");
        assert_eq!(back.render_scale, 3);
        assert_eq!(back.music_volume, 80);
        assert_eq!(back.best_score, 123456);
        assert_eq!(back.games_completed, 2);
        assert!(back.fullscreen);
    }

    #[test]
    fn config_rejects_garbage() {
        assert!(Config::decode(&[0u8; 64]).is_none());
        assert!(Config::decode(&[0u8; 10]).is_none());
        let mut blob = Config::new().encode();
        blob[10] = 55; // corrupt without fixing checksum
        assert!(Config::decode(&blob).is_none());
    }

    #[test]
    fn config_clamps_values() {
        let mut cfg = Config::new();
        cfg.render_scale = 9;
        cfg.music_volume = 200;
        let back = Config::decode(&cfg.encode()).expect("decodes");
        assert_eq!(back.render_scale, 4);
        assert_eq!(back.music_volume, 100);
    }
}

// --- dev-tools Clone impls (Task B planner) ---
// Manual impls (no derive in the guest), cfg-gated:
// the shipped guest build never enables dev-tools,
// so these do not exist in the package. They let the
// dev harness clone engine state for lookahead search.
#[cfg(feature = "dev-tools")]
impl Clone for Config {
    fn clone(&self) -> Config {
        Config {
            render_scale: self.render_scale.clone(),
            music_volume: self.music_volume.clone(),
            sfx_volume: self.sfx_volume.clone(),
            fullscreen: self.fullscreen.clone(),
            best_score: self.best_score.clone(),
            games_completed: self.games_completed.clone(),
        }
    }
}
