// Game-mode flow for Sonic the Hedgehog (Genesis, 1991):
// Sega screen, title, level select / debug unlock codes,
// attract demos, level play, pause, act-clear tally, special
// stage entry, continue / game over, ending and credits.
//
// Original Rust reimplementation of documented behavior.
// Exact frame counts for screen durations follow the
// documented structure (Sega screen ~2 s, title demo after
// idle timeout, etc.) and are marked UNVERIFIED where the
// precise count needs the disassembly / reference captures.

pub const MODE_SEGA: u8 = 0;
pub const MODE_TITLE: u8 = 1;
pub const MODE_LEVEL_SELECT: u8 = 2;
pub const MODE_DEMO: u8 = 3;
pub const MODE_LEVEL: u8 = 4;
pub const MODE_SPECIAL: u8 = 5;
pub const MODE_ACT_CLEAR: u8 = 6;
pub const MODE_CONTINUE: u8 = 7;
pub const MODE_GAME_OVER: u8 = 8;
pub const MODE_ENDING: u8 = 9;
pub const MODE_CREDITS: u8 = 10;
pub const MODE_PRESENTS: u8 = 11; // Sonic Team Presents

// Pad bitmask used by demos and flow input edges.
pub const BTN_UP: u8 = 1;
pub const BTN_DOWN: u8 = 2;
pub const BTN_LEFT: u8 = 4;
pub const BTN_RIGHT: u8 = 8;
pub const BTN_A: u8 = 16;
pub const BTN_B: u8 = 32;
pub const BTN_C: u8 = 64;
pub const BTN_START: u8 = 128;

pub fn pad_bits(up: bool, down: bool, left: bool, right: bool,
                a: bool, b: bool, c: bool, start: bool) -> u8 {
    let mut bits: u8 = 0;
    if up { bits = bits | BTN_UP; }
    if down { bits = bits | BTN_DOWN; }
    if left { bits = bits | BTN_LEFT; }
    if right { bits = bits | BTN_RIGHT; }
    if a { bits = bits | BTN_A; }
    if b { bits = bits | BTN_B; }
    if c { bits = bits | BTN_C; }
    if start { bits = bits | BTN_START; }
    bits
}

// ---- Attract demo playback ----------------------------------
//
// Demo data format (documented structure): pairs of
// (button bitmask, duration in frames). Playback holds each
// button state for its duration, then advances; end of data
// (or a 0xFF terminator byte) ends the demo.
// UNVERIFIED: exact button bit order and whether duration is
// stored as frames or frames-1; confirm against disassembly
// demo data when reference access is granted. The machinery
// (deterministic replay) is what matters for sync proof.

pub struct DemoPlayer {
    pub data: Vec<u8>,
    pub pos: usize,
    pub timer: u16,
    pub current: u8,
    pub finished: bool,
}

impl DemoPlayer {
    pub fn new(data: Vec<u8>) -> DemoPlayer {
        DemoPlayer {
            data: data,
            pos: 0,
            timer: 0,
            current: 0,
            finished: false,
        }
    }

    // Buttons for this frame; call once per frame.
    pub fn next_frame(&mut self) -> u8 {
        if self.finished {
            return 0;
        }
        if self.timer == 0 {
            if self.pos + 1 >= self.data.len() || self.data[self.pos] == 0xff {
                self.finished = true;
                self.current = 0;
                return 0;
            }
            self.current = self.data[self.pos];
            self.timer = self.data[self.pos + 1] as u16;
            if self.timer == 0 {
                self.timer = 1;
            }
            self.pos = self.pos + 2;
        }
        self.timer = self.timer - 1;
        self.current
    }
}

// Demo rotation on the title screen: GHZ, MZ, SYZ, LZ, SLZ,
// SBZ, special stage (documented order of attract demos).
pub const DEMO_ROTATION: [(u8, u8); 7] = [
    (0, 0), // Green Hill 1
    (1, 0), // Marble 1
    (2, 0), // Spring Yard 1
    (3, 0), // Labyrinth 1
    (4, 0), // Star Light 1
    (5, 0), // Scrap Brain 1
    (7, 0), // special stage (zone 7 sentinel)
];

// ---- Cheat code entry (title screen) ------------------------
//
// ROM title loop $31B6-$3230 (v169 lane C): one unified
// mechanism. Each frame pressed&$0F is compared to the
// table $33AA = Up Down Left Right terminator at progress
// $FFE4. Match advances; completion fires on the first
// frame with no direction pressed after Right (terminator
// match), ring SFX $B5. No acceptance time window; a wrong
// direction press resets progress to 0 and is NOT
// re-evaluated as a fresh Up; direction combos fail exact
// equality; non-direction presses do not disturb progress.
// C presses are counted separately all title long ($FFE6),
// counted AFTER the completion check ($3222), so C on the
// terminator frame does not count toward that tier. At
// completion tier = (C_count>>1)&3 and progress becomes 5
// (terminator consumed; stays 5 through no-press frames,
// the next direction press is consumed as reset-to-0).
// Region (v170 lane C): the port's reference is overseas
// NTSC (version bit7 set). US/EU tier write ($31E4): tier
// 0 -> level select ($FFE0) only; ANY nonzero tier ->
// slow-motion ($FFE1) AND debug ($FFE2) both; credits
// flag ($FFE3) is unreachable. (JP sets the single flag
// $FFE0+tier, tier 3 = credits/sound-test specials; not
// this port's region.)

/// Overseas (US/EU) NTSC region behaviour for cheat
/// tiers / sound-test specials (ROM version bit7).
pub const REGION_OVERSEAS_NTSC: bool = true;

pub struct CodeEntry {
    pub progress: u8, // 0..4 into UDLR, 4 = awaiting terminator, 5 = consumed
    pub c_count: u8,
    pub level_select_unlocked: bool,
    pub slowmo_unlocked: bool,
    pub debug_unlocked: bool,
    pub credits_unlocked: bool,
}

const DIRECTION_CODE: [u8; 4] = [BTN_UP, BTN_DOWN, BTN_LEFT, BTN_RIGHT];

impl CodeEntry {
    pub fn new() -> CodeEntry {
        CodeEntry {
            progress: 0,
            c_count: 0,
            level_select_unlocked: false,
            slowmo_unlocked: false,
            debug_unlocked: false,
            credits_unlocked: false,
        }
    }

    // Feed newly-pressed buttons (edge bits) for one title
    // frame; call every frame, including no-press frames
    // (completion needs the first no-direction frame).
    // Returns 1 when the code completes (play ring sound).
    pub fn feed(&mut self, pressed: u8) -> u8 {
        let dir = pressed & 0x0F;
        let mut result = 0;
        if self.progress >= 5 {
            // Terminator consumed: stays 5 through
            // no-press frames; the next direction press
            // is consumed as reset-to-0, not re-evaluated.
            if dir != 0 {
                self.progress = 0;
            }
        } else if self.progress == 4 {
            if dir == 0 {
                let tier = (self.c_count >> 1) & 3;
                if REGION_OVERSEAS_NTSC {
                    if tier == 0 {
                        self.level_select_unlocked = true;
                    } else {
                        // Any nonzero tier: slow-mo AND
                        // debug; credits unreachable.
                        self.slowmo_unlocked = true;
                        self.debug_unlocked = true;
                    }
                } else {
                    match tier {
                        0 => self.level_select_unlocked = true,
                        1 => self.slowmo_unlocked = true,
                        2 => self.debug_unlocked = true,
                        _ => self.credits_unlocked = true,
                    }
                }
                self.progress = 5;
                result = 1;
            } else {
                // Direction press instead of the
                // terminator: reset, not re-evaluated.
                self.progress = 0;
            }
        } else if dir != 0 {
            if dir == DIRECTION_CODE[self.progress as usize] {
                self.progress = self.progress + 1;
            } else {
                self.progress = 0;
            }
        }
        // C counted after the completion check: C on the
        // terminator frame counts toward the NEXT entry.
        if pressed & BTN_C != 0 {
            self.c_count = self.c_count.wrapping_add(1);
        }
        result
    }
}

// ---- Score / tally ------------------------------------------

pub fn time_bonus(frames: u64) -> u32 {
    // Documented act-clear time bonus table (seconds).
    let secs = frames / 60;
    if secs < 30 {
        50000
    } else if secs < 45 {
        10000
    } else if secs < 60 {
        5000
    } else if secs < 90 {
        4000
    } else if secs < 120 {
        3000
    } else if secs < 180 {
        2000
    } else if secs < 240 {
        1000
    } else if secs < 300 {
        500
    } else {
        0
    }
}

pub fn ring_bonus(rings: u16) -> u32 {
    (rings as u32) * 100
}

pub struct Tally {
    pub time_bonus_left: u32,
    pub ring_bonus_left: u32,
    pub done: bool,
}

impl Tally {
    pub fn new(frames: u64, rings: u16) -> Tally {
        Tally {
            time_bonus_left: time_bonus(frames),
            ring_bonus_left: ring_bonus(rings),
            done: false,
        }
    }

    // Count down into score, 100 points per frame total
    // (original counts both bonuses down; holding a button
    // speeds it — caller passes fast=true). Returns points
    // added this frame.
    pub fn update(&mut self, fast: bool) -> u32 {
        if self.done {
            return 0;
        }
        let step: u32 = if fast { 1000 } else { 100 };
        let mut added: u32 = 0;
        if self.time_bonus_left > 0 {
            let take = step.min(self.time_bonus_left);
            self.time_bonus_left = self.time_bonus_left - take;
            added = added + take;
        }
        if self.ring_bonus_left > 0 {
            let take = step.min(self.ring_bonus_left);
            self.ring_bonus_left = self.ring_bonus_left - take;
            added = added + take;
        }
        if self.time_bonus_left == 0 && self.ring_bonus_left == 0 {
            self.done = true;
        }
        added
    }
}

// Extra life every 50,000 points (documented).
pub struct ScoreTracker {
    pub score: u32,
    pub next_extra_life: u32,
}

impl ScoreTracker {
    pub fn new() -> ScoreTracker {
        ScoreTracker {
            score: 0,
            next_extra_life: 50000,
        }
    }

    // Add points; returns extra lives earned.
    pub fn add(&mut self, points: u32) -> u32 {
        self.score = self.score.wrapping_add(points);
        let mut lives: u32 = 0;
        while self.score >= self.next_extra_life {
            lives = lives + 1;
            self.next_extra_life = self.next_extra_life + 50000;
        }
        lives
    }
}

// ---- Top-level flow -----------------------------------------

pub struct Flow {
    pub mode: u8,
    pub timer: u32,
    pub zone: u8,
    pub act: u8,
    pub lives: i16,
    pub continues: u8,
    pub emeralds: u8, // bitmask, 6 emeralds
    pub demo_index: u8,
    pub paused: bool,
    pub code: CodeEntry,
    pub level_select_cursor: u8, // 0..19 levels + sound test
    /// Sound-test offset 0..=$4F; ROM id = $80 + offset
    /// (display $80-$CF, wraps, ROM $32B0/$34BC).
    pub sound_test_id: u8,
    /// Ending Start-skip fade already queued (ending
    /// object routine advances past the skip check).
    pub ending_skip_done: bool,
    pub debug_mode: bool,
    /// Next special stage to enter (0..5); advances every
    /// entry regardless of emerald, skipping won stages.
    pub ss_next: u8,
}

pub const EVENT_NONE: u8 = 0;
pub const EVENT_START_GAME: u8 = 1;
pub const EVENT_START_DEMO: u8 = 2;
pub const EVENT_TO_TITLE: u8 = 3;
pub const EVENT_RING_SOUND: u8 = 4;
pub const EVENT_LEVEL_SELECT: u8 = 5;
pub const EVENT_CONTINUE_USED: u8 = 6;
pub const EVENT_GAME_OVER_DONE: u8 = 7;
pub const EVENT_ENDING_DONE: u8 = 8;
pub const EVENT_SOUND_TEST_PLAY: u8 = 9;
pub const EVENT_ENDING_SKIP: u8 = 10;

impl Flow {
    pub fn new() -> Flow {
        Flow {
            mode: MODE_SEGA,
            timer: 0,
            zone: 0,
            act: 0,
            lives: 3,
            continues: 0,
            emeralds: 0,
            demo_index: 0,
            paused: false,
            code: CodeEntry::new(),
            level_select_cursor: 0,
            sound_test_id: 0,
            ending_skip_done: false,
            debug_mode: false,
            ss_next: 0,
        }
    }

    pub fn emerald_count(&self) -> u8 {
        let mut n: u8 = 0;
        let mut i: u8 = 0;
        while i < 6 {
            if self.emeralds & (1 << i) != 0 {
                n = n + 1;
            }
            i = i + 1;
        }
        n
    }

    /// ROM sound-test id ($80-$CF).
    pub fn sound_test_rom_id(&self) -> u8 {
        0x80 + self.sound_test_id.min(0x4F)
    }

    /// $94-$9F are refused (silent) unless the credits
    /// flag is set (JP tier 3; unreachable overseas).
    pub fn sound_test_refused(&self) -> bool {
        let id = self.sound_test_rom_id();
        (0x94..=0x9F).contains(&id) && !self.code.credits_unlocked
    }

    /// Enter the ending sequence (fresh Start-skip check).
    pub fn enter_ending(&mut self) {
        self.mode = MODE_ENDING;
        self.timer = 0;
        self.ending_skip_done = false;
    }

    /// Stage index for the next giant-ring entry: stages
    /// cycle in order, won stages are skipped (original
    /// SS_Load behaviour). Returns None when all six
    /// emeralds are held (giant rings stop appearing).
    pub fn next_special_stage(&self) -> Option<u8> {
        if self.emerald_count() >= 6 {
            return None;
        }
        let mut i: u8 = 0;
        while i < 6 {
            let stage = (self.ss_next + i) % 6;
            if self.emeralds & (1 << stage) == 0 {
                return Some(stage);
            }
            i = i + 1;
        }
        None
    }

    /// Record a special-stage entry: the following entry
    /// moves to the next stage whether or not the emerald
    /// was won.
    pub fn note_special_stage_entered(&mut self, stage: u8) {
        self.ss_next = (stage + 1) % 6;
    }

    pub fn start_new_game(&mut self) {
        self.zone = 0;
        self.act = 0;
        self.lives = 3;
        self.continues = 0;
        self.emeralds = 0;
        self.ss_next = 0;
        self.paused = false;
        self.mode = MODE_LEVEL;
        self.timer = 0;
    }

    // One frame of flow logic for non-level modes. `held` and
    // `pressed` are pad bitmasks. Level/special gameplay is
    // driven by the engine, which calls the transition
    // helpers below.
    pub fn update(&mut self, held: u8, pressed: u8) -> u8 {
        self.timer = self.timer.wrapping_add(1);
        match self.mode {
            MODE_SEGA => {
                // Capture timing (event-aligned, logo appear
                // = timer 0): logo 89-325, fade 326-345,
                // black 346-365, Presents at 366. So 277
                // frames logo-to-Presents. Start skips.
                if self.timer >= 277 || pressed & BTN_START != 0 {
                    self.mode = MODE_PRESENTS;
                    self.timer = 0;
                }
            }
            MODE_PRESENTS => {
                // Presents 366-468, black 469-496, title at
                // 497: 131 frames Presents-to-title.
                if self.timer >= 131 || pressed & BTN_START != 0 {
                    self.mode = MODE_TITLE;
                    self.timer = 0;
                    return EVENT_TO_TITLE;
                }
            }
            MODE_TITLE => {
                let code_result = self.code.feed(pressed);
                if pressed & BTN_START != 0 {
                    if self.code.level_select_unlocked && held & BTN_A != 0 {
                        self.mode = MODE_LEVEL_SELECT;
                        self.timer = 0;
                        return EVENT_LEVEL_SELECT;
                    }
                    // Debug active only when A held at
                    // level start (ROM $3982), tier 2.
                    self.debug_mode =
                        self.code.debug_unlocked && held & BTN_A != 0;
                    self.start_new_game();
                    return EVENT_START_GAME;
                }
                if code_result != 0 {
                    return EVENT_RING_SOUND;
                }
                // Idle -> attract demo. Capture: title
                // appears 497, demo triggers 921, so 424
                // frames title-appear to demo.
                if self.timer >= 424 {
                    self.mode = MODE_DEMO;
                    self.timer = 0;
                    return EVENT_START_DEMO;
                }
            }
            MODE_DEMO => {
                if pressed != 0 {
                    self.mode = MODE_TITLE;
                    self.timer = 0;
                    self.demo_index =
                        (self.demo_index + 1) % (DEMO_ROTATION.len() as u8);
                    return EVENT_TO_TITLE;
                }
            }
            MODE_LEVEL_SELECT => {
                if pressed & BTN_UP != 0 {
                    if self.level_select_cursor == 0 {
                        self.level_select_cursor = 20;
                    } else {
                        self.level_select_cursor = self.level_select_cursor - 1;
                    }
                }
                if pressed & BTN_DOWN != 0 {
                    self.level_select_cursor =
                        (self.level_select_cursor + 1) % 21;
                }
                if self.level_select_cursor == 20 {
                    // Sound test row (ROM $32B0): left/right
                    // choose id offset 0..=$4F wrapping
                    // ($80-$CF), A/B/C play. Held+11f
                    // repeat ($3460) not modelled.
                    if pressed & BTN_LEFT != 0 {
                        self.sound_test_id = if self.sound_test_id == 0 {
                            0x4F
                        } else {
                            self.sound_test_id - 1
                        };
                    }
                    if pressed & BTN_RIGHT != 0 {
                        self.sound_test_id = if self.sound_test_id >= 0x4F {
                            0
                        } else {
                            self.sound_test_id + 1
                        };
                    }
                    if pressed & (BTN_A | BTN_B | BTN_C) != 0 {
                        return EVENT_SOUND_TEST_PLAY;
                    }
                }
                if pressed & BTN_START != 0 && self.level_select_cursor < 19 {
                    self.debug_mode =
                        self.code.debug_unlocked && held & BTN_A != 0;
                    if let Some((z, a)) =
                        crate::zones::level_from_index(self.level_select_cursor)
                    {
                        self.zone = z;
                        self.act = a;
                        self.lives = 3;
                        self.mode = MODE_LEVEL;
                        self.timer = 0;
                        return EVENT_START_GAME;
                    }
                }
                if pressed & BTN_START != 0 && self.level_select_cursor == 19 {
                    self.debug_mode =
                        self.code.debug_unlocked && held & BTN_A != 0;
                    self.mode = MODE_SPECIAL;
                    self.timer = 0;
                    return EVENT_START_GAME;
                }
            }
            MODE_CONTINUE => {
                // 10-second countdown; Start uses a continue.
                if pressed & BTN_START != 0 && self.continues > 0 {
                    self.continues = self.continues - 1;
                    self.lives = 3;
                    self.mode = MODE_LEVEL;
                    self.timer = 0;
                    return EVENT_CONTINUE_USED;
                }
                if self.timer >= 60 * 10 {
                    self.mode = MODE_GAME_OVER;
                    self.timer = 0;
                }
            }
            MODE_GAME_OVER => {
                if self.timer >= 60 * 4 || pressed & BTN_START != 0 {
                    self.mode = MODE_SEGA;
                    self.timer = 0;
                    return EVENT_GAME_OVER_DONE;
                }
            }
            MODE_ENDING => {
                // Ending sequence (Green Hill return, emeralds
                // shown / Eggman juggling) then credits.
                // UNVERIFIED duration. Start-skip (ending
                // object $81 routine $4FE6): fade ending
                // music ($5018, one of 4 $E0 sites), once.
                if pressed & BTN_START != 0 && !self.ending_skip_done {
                    self.ending_skip_done = true;
                    return EVENT_ENDING_SKIP;
                }
                if self.timer >= 60 * 20 {
                    self.mode = MODE_CREDITS;
                    self.timer = 0;
                }
            }
            MODE_CREDITS => {
                if self.timer >= 60 * 30 || pressed & BTN_START != 0 {
                    self.mode = MODE_SEGA;
                    self.timer = 0;
                    return EVENT_ENDING_DONE;
                }
            }
            _ => (),
        }
        EVENT_NONE
    }

    // Pause toggle during level/special play.
    pub fn toggle_pause(&mut self, pressed: u8) -> bool {
        if (self.mode == MODE_LEVEL || self.mode == MODE_SPECIAL)
            && pressed & BTN_START != 0
        {
            self.paused = !self.paused;
            return true;
        }
        false
    }

    // Player died: lose a life, or continue/game-over flow.
    // Returns the new mode.
    pub fn on_player_death(&mut self) -> u8 {
        self.lives = self.lives - 1;
        self.paused = false;
        if self.lives >= 0 {
            self.mode = MODE_LEVEL; // restart act / checkpoint
        } else if self.continues > 0 {
            self.mode = MODE_CONTINUE;
        } else {
            self.mode = MODE_GAME_OVER;
        }
        self.timer = 0;
        self.mode
    }

    // Act cleared: advance progression; after Final Zone go
    // to ending. Returns true when the game is finished.
    pub fn on_act_clear(&mut self) -> bool {
        match crate::zones::next_level(self.zone, self.act) {
            Some((z, a)) => {
                self.zone = z;
                self.act = a;
                self.mode = MODE_LEVEL;
                self.timer = 0;
                false
            }
            None => {
                self.enter_ending();
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_playback_deterministic() {
        let data = vec![BTN_RIGHT, 30, BTN_RIGHT | BTN_B, 10, 0, 5, 0xff, 0];
        let mut a = DemoPlayer::new(data.clone());
        let mut b = DemoPlayer::new(data);
        let mut i = 0;
        while i < 60 {
            assert_eq!(a.next_frame(), b.next_frame());
            i = i + 1;
        }
        assert!(a.finished);
    }

    #[test]
    fn demo_holds_buttons_for_duration() {
        let mut d = DemoPlayer::new(vec![BTN_RIGHT, 3, BTN_LEFT, 2]);
        assert_eq!(d.next_frame(), BTN_RIGHT);
        assert_eq!(d.next_frame(), BTN_RIGHT);
        assert_eq!(d.next_frame(), BTN_RIGHT);
        assert_eq!(d.next_frame(), BTN_LEFT);
        assert_eq!(d.next_frame(), BTN_LEFT);
        assert_eq!(d.next_frame(), 0);
        assert!(d.finished);
    }

    fn feed_code(code: &mut CodeEntry, c_presses: u8) -> u8 {
        // C presses count anywhere on the title screen;
        // then UDLR, completing on the no-direction frame.
        let mut i = 0;
        while i < c_presses {
            assert_eq!(code.feed(BTN_C), 0);
            i += 1;
        }
        assert_eq!(code.feed(BTN_UP), 0);
        assert_eq!(code.feed(BTN_DOWN), 0);
        assert_eq!(code.feed(BTN_LEFT), 0);
        // Right alone does not complete: the terminator
        // matches on the first no-direction frame.
        assert_eq!(code.feed(BTN_RIGHT), 0);
        code.feed(0)
    }

    #[test]
    fn cheat_tiers_us_eu_ntsc_v170() {
        // Overseas NTSC (v170 lane C): tier 0 level select
        // only; any nonzero tier slow-mo AND debug both;
        // credits unreachable.
        let mut code = CodeEntry::new();
        assert_eq!(feed_code(&mut code, 0), 1);
        assert!(code.level_select_unlocked);
        assert!(!code.slowmo_unlocked && !code.debug_unlocked);
        assert!(!code.credits_unlocked);
        for c in [2u8, 4, 6, 7] {
            let mut code = CodeEntry::new();
            assert_eq!(feed_code(&mut code, c), 1);
            assert!(code.slowmo_unlocked && code.debug_unlocked, "c={}", c);
            assert!(!code.level_select_unlocked, "c={}", c);
            assert!(!code.credits_unlocked, "c={}", c);
        }
        // Documented U C D C L C R C: the final C is on
        // the terminator frame and does NOT count toward
        // this tier (c_count 3 -> tier 1), but overseas
        // tier 1 still gives debug (with slow-mo).
        let mut code = CodeEntry::new();
        for b in [BTN_UP, BTN_C, BTN_DOWN, BTN_C, BTN_LEFT, BTN_C, BTN_RIGHT] {
            assert_eq!(code.feed(b), 0);
        }
        assert_eq!(code.feed(BTN_C), 1);
        assert!(code.debug_unlocked && code.slowmo_unlocked);
        assert!(!code.level_select_unlocked && !code.credits_unlocked);
        assert_eq!(code.c_count, 4); // terminator C counted after
    }

    #[test]
    fn cheat_c_on_terminator_not_counted_progress_stays_5_v170() {
        let mut code = CodeEntry::new();
        assert_eq!(code.feed(BTN_C), 0); // c_count 1
        for b in [BTN_UP, BTN_DOWN, BTN_LEFT, BTN_RIGHT] {
            assert_eq!(code.feed(b), 0);
        }
        // C on terminator frame: tier from c_count 1 = 0.
        assert_eq!(code.feed(BTN_C), 1);
        assert!(code.level_select_unlocked);
        assert!(!code.slowmo_unlocked && !code.debug_unlocked);
        assert_eq!(code.c_count, 2);
        // Progress stays 5 through no-press frames; next
        // direction is consumed as reset, not re-evaluated
        // as a fresh Up.
        assert_eq!(code.progress, 5);
        assert_eq!(code.feed(0), 0);
        assert_eq!(code.progress, 5);
        assert_eq!(code.feed(BTN_UP), 0);
        assert_eq!(code.progress, 0);
        // Re-entry now works; c_count 2 -> tier 1.
        for b in [BTN_UP, BTN_DOWN, BTN_LEFT, BTN_RIGHT] {
            assert_eq!(code.feed(b), 0);
        }
        assert_eq!(code.feed(0), 1);
        assert!(code.slowmo_unlocked && code.debug_unlocked);
    }

    #[test]
    fn sound_test_wrap_refusal_and_ending_skip_v170() {
        let mut flow = Flow::new();
        flow.mode = MODE_LEVEL_SELECT;
        flow.level_select_cursor = 20;
        flow.sound_test_id = 0;
        assert_eq!(flow.sound_test_rom_id(), 0x80);
        flow.update(BTN_LEFT, BTN_LEFT);
        assert_eq!(flow.sound_test_id, 0x4F);
        assert_eq!(flow.sound_test_rom_id(), 0xCF);
        flow.update(BTN_RIGHT, BTN_RIGHT);
        assert_eq!(flow.sound_test_rom_id(), 0x80);
        // $94-$9F refused overseas (credits unreachable).
        for id in 0x94u8..=0x9F {
            flow.sound_test_id = id - 0x80;
            assert!(flow.sound_test_refused(), "id {:#x}", id);
        }
        flow.sound_test_id = 0x93 - 0x80;
        assert!(!flow.sound_test_refused());
        flow.sound_test_id = 0xA0 - 0x80;
        assert!(!flow.sound_test_refused());
        // A/B/C play event.
        assert_eq!(flow.update(BTN_A, BTN_A), EVENT_SOUND_TEST_PLAY);
        assert_eq!(flow.update(BTN_B, BTN_B), EVENT_SOUND_TEST_PLAY);
        assert_eq!(flow.update(BTN_C, BTN_C), EVENT_SOUND_TEST_PLAY);
        // Ending Start-skip fires once.
        flow.enter_ending();
        assert_eq!(flow.update(BTN_START, BTN_START), EVENT_ENDING_SKIP);
        assert_eq!(flow.update(BTN_START, BTN_START), EVENT_NONE);
    }

    #[test]
    fn cheat_wrong_press_resets_without_reeval_v169() {
        let mut code = CodeEntry::new();
        code.feed(BTN_UP);
        // Wrong direction (Up again) resets and is not
        // re-evaluated as a fresh Up: Down next fails too.
        code.feed(BTN_UP);
        assert_eq!(code.progress, 0);
        code.feed(BTN_DOWN);
        assert_eq!(code.progress, 0);
        // Direction combo fails exact equality.
        code.feed(BTN_UP | BTN_LEFT);
        assert_eq!(code.progress, 0);
        // Non-direction presses do not disturb progress,
        // and there is no time window: idle frames pass.
        code.feed(BTN_UP);
        code.feed(BTN_A);
        for _ in 0..1000 {
            code.feed(0);
        }
        assert_eq!(code.progress, 1);
        code.feed(BTN_DOWN);
        code.feed(BTN_LEFT);
        code.feed(BTN_RIGHT);
        // A direction press instead of the release frame
        // cancels completion.
        code.feed(BTN_UP);
        assert_eq!(code.progress, 0);
        assert!(!code.level_select_unlocked);
    }

    #[test]
    fn tally_counts_down_to_total() {
        let mut tally = Tally::new(60 * 25, 37);
        let mut total: u32 = 0;
        let mut guard = 0;
        while !tally.done && guard < 10000 {
            total = total + tally.update(false);
            guard = guard + 1;
        }
        assert_eq!(total, 50000 + 3700);
    }

    #[test]
    fn time_bonus_table() {
        assert_eq!(time_bonus(60 * 29), 50000);
        assert_eq!(time_bonus(60 * 30), 10000);
        assert_eq!(time_bonus(60 * 44), 10000);
        assert_eq!(time_bonus(60 * 45), 5000);
        assert_eq!(time_bonus(60 * 299), 500);
        assert_eq!(time_bonus(60 * 300), 0);
    }

    #[test]
    fn score_extra_lives() {
        let mut s = ScoreTracker::new();
        assert_eq!(s.add(49900), 0);
        assert_eq!(s.add(200), 1);
        assert_eq!(s.add(100000), 2);
    }

    #[test]
    fn flow_sega_title_game() {
        let mut flow = Flow::new();
        let mut i = 0;
        while flow.mode != MODE_TITLE && i < 600 {
            flow.update(0, 0);
            i = i + 1;
        }
        assert_eq!(flow.mode, MODE_TITLE);
        assert_eq!(flow.update(BTN_START, BTN_START), EVENT_START_GAME);
        assert_eq!(flow.mode, MODE_LEVEL);
        assert_eq!(flow.lives, 3);
    }

    #[test]
    fn flow_death_continue_gameover() {
        let mut flow = Flow::new();
        flow.start_new_game();
        flow.lives = 0;
        flow.continues = 1;
        assert_eq!(flow.on_player_death(), MODE_CONTINUE);
        assert_eq!(flow.update(BTN_START, BTN_START), EVENT_CONTINUE_USED);
        assert_eq!(flow.lives, 3);
        flow.lives = 0;
        flow.continues = 0;
        assert_eq!(flow.on_player_death(), MODE_GAME_OVER);
    }

    #[test]
    fn flow_full_progression_to_ending() {
        let mut flow = Flow::new();
        flow.start_new_game();
        let mut acts = 0;
        loop {
            acts = acts + 1;
            if flow.on_act_clear() {
                break;
            }
            assert!(acts < 25);
        }
        assert_eq!(acts, 19);
        assert_eq!(flow.mode, MODE_ENDING);
    }
}

// --- dev-tools Clone impls (Task B planner) ---
// Manual impls (no derive in the guest), cfg-gated:
// the shipped guest build never enables dev-tools,
// so these do not exist in the package. They let the
// dev harness clone engine state for lookahead search.
#[cfg(feature = "dev-tools")]
impl Clone for DemoPlayer {
    fn clone(&self) -> DemoPlayer {
        DemoPlayer {
            data: self.data.clone(),
            pos: self.pos.clone(),
            timer: self.timer.clone(),
            current: self.current.clone(),
            finished: self.finished.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for CodeEntry {
    fn clone(&self) -> CodeEntry {
        CodeEntry {
            progress: self.progress.clone(),
            c_count: self.c_count.clone(),
            level_select_unlocked: self.level_select_unlocked.clone(),
            slowmo_unlocked: self.slowmo_unlocked.clone(),
            debug_unlocked: self.debug_unlocked.clone(),
            credits_unlocked: self.credits_unlocked.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for Tally {
    fn clone(&self) -> Tally {
        Tally {
            time_bonus_left: self.time_bonus_left.clone(),
            ring_bonus_left: self.ring_bonus_left.clone(),
            done: self.done.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for ScoreTracker {
    fn clone(&self) -> ScoreTracker {
        ScoreTracker {
            score: self.score.clone(),
            next_extra_life: self.next_extra_life.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for Flow {
    fn clone(&self) -> Flow {
        Flow {
            mode: self.mode.clone(),
            timer: self.timer.clone(),
            zone: self.zone.clone(),
            act: self.act.clone(),
            lives: self.lives.clone(),
            continues: self.continues.clone(),
            emeralds: self.emeralds.clone(),
            demo_index: self.demo_index.clone(),
            paused: self.paused.clone(),
            code: self.code.clone(),
            level_select_cursor: self.level_select_cursor.clone(),
            sound_test_id: self.sound_test_id.clone(),
            ending_skip_done: self.ending_skip_done.clone(),
            debug_mode: self.debug_mode.clone(),
            ss_next: self.ss_next.clone(),
        }
    }
}
