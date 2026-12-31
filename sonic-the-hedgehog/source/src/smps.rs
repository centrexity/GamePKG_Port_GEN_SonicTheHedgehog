// smps.rs -- SMPS (Sample Music Playback System) sequencer, Sonic 1
// 68k-driver format, original Rust reimplementation from documented format
// behaviour. This is a sequencer for the documented byte format, not a
// translation of the original driver assembly and not CPU emulation.
//
// Format behaviour below is ROM-proven against the REV00 driver
// (v169 lane-C evidence: driver entry $71B4C, coordination-flag
// jump table $72A64 for E0-F9, song load $71FD2, tempo stall
// $71B94/$7260C, speedup table $71A94, PSG envelope $72926):
//   * Music header: voice-table pointer (signed big-endian word, relative
//     to song start), FM+DAC channel count, PSG channel count, tempo
//     divider (dividing timing), main tempo. Then FM channel entries
//     (4 bytes: data pointer word relative to song start, transpose,
//     volume), then PSG entries (6 bytes: pointer, transpose, volume,
//     byte+4 read-and-discarded, byte+5 PSG envelope index; detune
//     starts at 0). With 6 FM+DAC channels the first entry is the DAC
//     track and the rest are FM1-5; 7 means DAC + FM1-6.
//   * Tempo: music tracks tick every frame. A tempo counter (init =
//     tempo at load / on EA / on speedup swap) decrements per frame;
//     on reaching 0 it reloads and that frame's duration decrement is
//     cancelled for every music track (1 stall frame per `tempo`).
//     Effective frames per duration unit = divider*tempo/(tempo-1).
//     SFX tracks are never stalled. Speed shoes swap tempo with the
//     per-song table $71A94 (ids $81-$88: 7,114,115,38,21,8,255,5);
//     larger tempo = faster (fewer stalls). Tempo 1 stalls every
//     frame, as in ROM; synthetic songs use 255 for ~no stall.
//   * Channel stream: 0x01-0x7F duration, 0x80 rest, 0x81-0xDF notes
//     (0x81 = C0, chromatic, 12 per octave), 0xE0-0xF9 coordination flags.
//     A note/rest may be followed by a duration byte; otherwise the saved
//     duration is reused. A lone duration byte holds the current state.
//   * Coordination flags (all ROM-proven): E0 pan (param OR'd with old
//     pan&$37), E1 detune, E2 comm byte -> driver RAM (stored, no
//     game-code reader), E3 return, E4 restore saved driver state +
//     fade-in (extra-life resume, 0 params), E5 this track's divider,
//     E6 volume += param with carrier-TL reload, E7 hold/tie next note,
//     E8 note fill, E9 transpose += param, EA tempo counter+reload =
//     param, EB divider = param for all music tracks, EC volume +=
//     param with NO TL reload, ED clear push-block SFX lock ($F02C),
//     EE stop track, EF set FM voice / PSG envelope, F0 modulation
//     setup (wait, speed, delta, steps; first leg steps>>1, reload
//     full steps with delta negated), F1 modulation on (unreachable
//     in all 19 songs + 49 SFX, implemented as ROM), F2 stop track,
//     F3 PSG noise (param written raw), F4 modulation OFF (fade-out
//     is queued command $E0, see fade_out_music), F5 PSG envelope,
//     F6 jump, F7 loop (index, count, offset), F8 call, F9 write YM
//     $88/$8C = $0F and continue. Jump/loop/call target =
//     pos_after_offset - 1 + offset. FA-FF unreachable; stop track.
//   * FM voices are 25 bytes: feedback/algorithm, then four operator-slot
//     bytes each for DT/MUL, TL, RS/AR, AM/D1R, D2R, SL/RR, in hardware
//     register-slot order (op1, op3, op2, op4). Channel volume is added
//     to carrier TLs only.
//   * SFX header (corrected from real REV00 streams, binding
//     2026-12-21): voice-table pointer word (relative to SFX start),
//     tempo divider byte, channel count byte, then 6-byte entries
//     (0x80, channel id, data pointer, transpose, volume) where
//     channel id is the YM voice-control value (0,1,2,4,5,6) for FM
//     or the PSG latch prefix (0x80,0xA0,0xC0,0xE0=noise) for PSG.
//     All 49 ROM SFX have entry byte 0 = 0x80.
//
// Honest caveats:
//   * E4 restore (v170 lane C) reloads FM voices only: no
//     frequency rewrite, no key-on, FM rest bit set (blocks
//     per-frame freq writes until the next note/rest), PSG
//     keyed off (att $F) until fade-in brings its volume
//     byte under 16 (~72f). A channel the jingle keyed off
//     stays off until its next note. With no snapshot
//     (extra-life with nothing playing) E4 stops the music
//     instead of restoring stale driver RAM as ROM would.
//   * Fade-out (queued $E0, ROM $724E6: kills SFX/special +
//     DAC, clears speedup flag/priority, 39 volume+1 steps
//     every 4 frames, 40th step stop-all; PSG att +1/step,
//     PSG track stops at volume+fade >= 16, FM at >= 128)
//     is fade_out_music(), wired at the 4 ROM queue sites
//     in sonic.rs. SFX loads are refused while fading,
//     fading in, or an extra-life snapshot is held
//     (ROM $721C6).
//   * ED's push-block SFX lock is modelled (set when SFX $A7 is
//     queued via play_sfx_with_id, cleared by ED), but no guest code
//     queues $A7 yet, so the lock is currently never set in play.
//   * PSG volume envelopes and SFX FM voices lived in the original driver,
//     not in song data. Supply them via set_psg_envelope /
//     set_sfx_voice_bank; without them PSG notes use flat volume and SFX
//     FM falls back to the music voice table, then a default sine voice.
//   * DAC sample data likewise came from ROM. Supply decoded unsigned
//     8-bit PCM via set_dac_sample (keyed by the DAC note byte, e.g.
//     0x81; id-0x80 is also accepted). Playback is fed to the YM DAC
//     register by render_dac()/render(); call render() for sample-accurate
//     feeding, or render_dac() in small chunks interleaved with
//     Ym2612::render_into. Per-sample DAC rates come from
//     the Z80 driver rate bytes via set_dac_rate (ROM-proven
//     8135/23244/7275 Hz for $81/$82/$83, closeout s.2);
//     11025 Hz is only the no-ROM synthetic default.
//   * stop_music()/stop_all() take no chip references (per API), so the
//     actual key-off/silence writes happen on the next update_frame call.
//     Call update_frame once after stopping to silence the chips.

use crate::psg::Psg;
use crate::ym2612::Ym2612;

const KIND_FM: u8 = 0;
const KIND_PSG: u8 = 1;
const KIND_DAC: u8 = 2;

// Default FM voice (algorithm 7, one audible sine carrier) used when no
// voice table entry is available.
const DEFAULT_VOICE: [u8; 25] = [
    0x07, // feedback 0, algorithm 7
    0x01, 0x01, 0x01, 0x01, // DT/MUL x1
    0x7F, 0x7F, 0x7F, 0x00, // TL (op4 carrier loud)
    0x1F, 0x1F, 0x1F, 0x1F, // RS/AR fast attack
    0x00, 0x00, 0x00, 0x00, // AM/D1R
    0x00, 0x00, 0x00, 0x00, // D2R
    0x08, 0x08, 0x08, 0x08, // SL 0, RR 8
];

struct Track {
    data: Vec<u8>,
    voice_offset: usize,
    is_sfx: bool,
    kind: u8,
    hw: u8, // FM channel 0-5, PSG channel 0-2, DAC = 5
    pos: usize,
    transpose: i32,
    volume: i32, // FM: added to carrier TL; PSG: attenuation
    divider: u32,
    duration_left: u32,
    saved_duration: u32,
    note_fill: u32,
    fill_left: i32, // ticks until note cut, -1 = none
    hold_next: bool,
    playing: bool,
    pan: u8,
    voice_index: u8,
    detune: i32,
    mod_wait: u32,
    mod_wait_setup: u32, // F0 wait, restored on each note (ROM $71D70)
    mod_speed: u32,
    mod_delta: i32,
    mod_steps: u32,
    mod_counter: u32,
    mod_val: i32,
    mod_dir: i32,
    mod_steps_left: u32,
    mod_active: bool,
    loop_counters: [u8; 8],
    stack: Vec<usize>,
    current_note: i32, // note byte, -1 = rest/none
    env_index: u8, // 0 = no envelope; else table[env_index - 1]
    env_pos: usize,
    env_offset: i32, // current envelope attenuation offset (signed)
    noise_mode: bool,
    /// FM rest bit (ROM track byte bit1, set by E4 restore
    /// $72B14): blocks per-frame frequency writes and
    /// key-on until the next note/rest is processed.
    rest_block: bool,
}

impl Track {
    fn dummy() -> Track {
        Track {
            data: Vec::new(), voice_offset: 0, is_sfx: false, kind: KIND_FM,
            hw: 0, pos: 0, transpose: 0, volume: 0, divider: 1,
            duration_left: 0, saved_duration: 1, note_fill: 0, fill_left: -1,
            hold_next: false, playing: false, pan: 0xC0, voice_index: 0,
            detune: 0, mod_wait: 0, mod_wait_setup: 0, mod_speed: 1,
            mod_delta: 0, mod_steps: 0,
            mod_counter: 0, mod_val: 0, mod_dir: 1, mod_steps_left: 0,
            mod_active: false, loop_counters: [0; 8], stack: Vec::new(),
            current_note: -1, env_index: 0, env_pos: 0, env_offset: 0,
            noise_mode: false, rest_block: false,
        }
    }
}

fn clone_track(t: &Track) -> Track {
    Track {
        data: t.data.clone(),
        voice_offset: t.voice_offset,
        is_sfx: t.is_sfx,
        kind: t.kind,
        hw: t.hw,
        pos: t.pos,
        transpose: t.transpose,
        volume: t.volume,
        divider: t.divider,
        duration_left: t.duration_left,
        saved_duration: t.saved_duration,
        note_fill: t.note_fill,
        fill_left: t.fill_left,
        hold_next: t.hold_next,
        playing: t.playing,
        pan: t.pan,
        voice_index: t.voice_index,
        detune: t.detune,
        mod_wait: t.mod_wait,
        mod_wait_setup: t.mod_wait_setup,
        mod_speed: t.mod_speed,
        mod_delta: t.mod_delta,
        mod_steps: t.mod_steps,
        mod_counter: t.mod_counter,
        mod_val: t.mod_val,
        mod_dir: t.mod_dir,
        mod_steps_left: t.mod_steps_left,
        mod_active: t.mod_active,
        loop_counters: t.loop_counters,
        stack: t.stack.clone(),
        current_note: t.current_note,
        env_index: t.env_index,
        env_pos: t.env_pos,
        env_offset: t.env_offset,
        noise_mode: t.noise_mode,
        rest_block: t.rest_block,
    }
}

/// Driver state saved when the extra-life jingle ($88) starts and
/// restored by its E4 flag (ROM $72008 save / $72B14 restore).
struct SavedMusic {
    tracks: Vec<Track>,
    voice_table: Vec<u8>,
    song_id: u8,
    tempo: u8,
    tempo_counter: u8,
    normal_tempo: u8,
    speedup: bool,
    /// Fade state at snapshot time, for the interrupted-
    /// fade-in/out restore arithmetic (see restore_saved).
    fade_level: i32,
    fade_steps_left: u32,
    fade_in: bool,
}

#[cfg(feature = "dev-tools")]
fn clone_saved(s: &SavedMusic) -> SavedMusic {
    SavedMusic {
        tracks: s.tracks.iter().map(clone_track).collect(),
        voice_table: s.voice_table.clone(),
        song_id: s.song_id,
        tempo: s.tempo,
        tempo_counter: s.tempo_counter,
        normal_tempo: s.normal_tempo,
        speedup: s.speedup,
        fade_level: s.fade_level,
        fade_steps_left: s.fade_steps_left,
        fade_in: s.fade_in,
    }
}

pub struct Smps {
    music_tracks: Vec<Track>,
    sfx_tracks: Vec<Track>,
    music_playing: bool,
    sfx_playing: bool,
    sfx_priority: u8,
    tempo: u8,         // stall reload value (ROM $F002)
    tempo_counter: u8, // frames until next stall (ROM $F001)
    normal_tempo: u8,  // song tempo at load (ROM $F028)
    song_id: u8,       // ROM music id $81-$93, 0 = synthetic/unknown
    /// ROM $E2/$E3 speed-shoes speedup: tempo swaps between
    /// normal_tempo and the $71A94 table value for song_id.
    speedup: bool,
    saved: Option<SavedMusic>, // extra-life snapshot for E4
    restore_pending: bool,     // E4 hit; restore after this track tick
    push_sfx_lock: bool,       // ROM $F02C, cleared by ED
    pending_silence_music: bool,
    pending_silence_sfx: bool,
    pending_dac_silence: bool,
    last_overridden: Vec<(u8, u8)>, // (kind, hw) overridden last frame
    music_voice_table: Vec<u8>,
    sfx_voice_bank: Vec<u8>,
    psg_envelopes: Vec<(u8, Vec<u8>)>,
    dac_samples: Vec<(u8, Vec<u8>, u32)>, // id, PCM, rate Hz
    dac_data: Vec<u8>,
    dac_pos: f64,
    dac_rate: u32,
    dac_active: bool,
    fading: bool,
    fade_in: bool, // true: E4 fade-in (40 steps, -1/3f); false: $E0 fade-out (40, +1/4f)
    fade_level: i32, // volume offset added to FM TL / PSG att
    fade_steps_left: u32,
    fade_counter: u32,
    comm: u8,
}

fn read_be_i16(data: &[u8], pos: usize) -> Option<i32> {
    if pos + 1 < data.len() {
        Some((((data[pos] as u16) << 8) | (data[pos + 1] as u16)) as i16 as i32)
    } else {
        None
    }
}

fn resolve(data_len: usize, base: usize, offset: i32) -> Option<usize> {
    let target = (base as i64) + (offset as i64);
    if target >= 0 && (target as usize) < data_len {
        Some(target as usize)
    } else {
        None
    }
}

impl Smps {
    pub fn new() -> Smps {
        Smps {
            music_tracks: Vec::new(),
            sfx_tracks: Vec::new(),
            music_playing: false,
            sfx_playing: false,
            sfx_priority: 0,
            tempo: 255,
            tempo_counter: 255,
            normal_tempo: 255,
            song_id: 0,
            speedup: false,
            saved: None,
            restore_pending: false,
            push_sfx_lock: false,
            pending_silence_music: false,
            pending_silence_sfx: false,
            pending_dac_silence: false,
            last_overridden: Vec::new(),
            music_voice_table: Vec::new(),
            sfx_voice_bank: Vec::new(),
            psg_envelopes: Vec::new(),
            dac_samples: Vec::new(),
            dac_data: Vec::new(),
            dac_pos: 0.0,
            dac_rate: 11025,
            dac_active: false,
            fading: false,
            fade_in: false,
            fade_level: 0,
            fade_steps_left: 0,
            fade_counter: 0,
            comm: 0,
        }
    }

    /// Supply decoded unsigned 8-bit PCM for a DAC note id (e.g. 0x81).
    pub fn set_dac_sample(&mut self, id: u8, data: Vec<u8>) {
        for entry in self.dac_samples.iter_mut() {
            if entry.0 == id {
                entry.1 = data;
                return;
            }
        }
        self.dac_samples.push((id, data, 11025));
    }

    /// Set playback rate (Hz) for a DAC sample id.
    pub fn set_dac_rate(&mut self, id: u8, rate_hz: u32) {
        for entry in self.dac_samples.iter_mut() {
            if entry.0 == id {
                entry.2 = rate_hz.max(1);
                return;
            }
        }
        self.dac_samples.push((id, Vec::new(), rate_hz.max(1)));
    }

    /// Supply the SFX FM voice bank (25-byte voices) that lived in the
    /// original driver. Without it, SFX voices fall back to music voices.
    pub fn set_sfx_voice_bank(&mut self, data: Vec<u8>) {
        self.sfx_voice_bank = data;
    }

    /// Supply a PSG volume envelope under its stream id: id 0 means
    /// no envelope and is never looked up; ROM envelope i (table
    /// $719A8) is registered under id i+1. Bytes are signed
    /// attenuation offsets, one per frame; 0x80 = hold (position
    /// stays, no volume write).
    pub fn set_psg_envelope(&mut self, id: u8, data: Vec<u8>) {
        for entry in self.psg_envelopes.iter_mut() {
            if entry.0 == id {
                entry.1 = data;
                return;
            }
        }
        self.psg_envelopes.push((id, data));
    }

    pub fn play_music(&mut self, data: &[u8]) -> Result<(), &'static str> {
        self.play_music_with_id(data, 0)
    }

    /// Play a song with its ROM music id ($81-$93; 0 = unknown).
    /// Starting the extra-life jingle ($88) snapshots the playing
    /// song first (only if no snapshot is held, ROM $72008) so its
    /// E4 flag can resume it with a fade-in.
    pub fn play_music_with_id(&mut self, data: &[u8], song_id: u8) -> Result<(), &'static str> {
        if data.len() < 6 {
            return Err("music header truncated");
        }
        let voice_off = read_be_i16(data, 0).ok_or("music header truncated")?;
        let voice_offset = resolve(data.len(), 0, voice_off).unwrap_or(data.len());
        let fm_count = data[2] as usize;
        let psg_count = data[3] as usize;
        let divider = (data[4] as u32).max(1);
        let tempo = data[5].max(1);
        if fm_count > 7 || psg_count > 3 {
            return Err("music channel count out of range");
        }
        let header_len = 6 + fm_count * 4 + psg_count * 6;
        if header_len > data.len() {
            return Err("music channel headers truncated");
        }

        let mut tracks: Vec<Track> = Vec::new();
        let has_dac = fm_count >= 6;
        for i in 0..fm_count {
            let entry = 6 + i * 4;
            let ptr = read_be_i16(data, entry).ok_or("fm header truncated")?;
            let pos = resolve(data.len(), 0, ptr).ok_or("fm data pointer out of range")?;
            let mut t = Track::dummy();
            t.data = data.to_vec();
            t.voice_offset = voice_offset;
            t.pos = pos;
            t.divider = divider;
            t.duration_left = 0;
            if has_dac && i == 0 {
                t.kind = KIND_DAC;
                t.hw = 5;
            } else {
                t.kind = KIND_FM;
                t.hw = if has_dac { (i - 1) as u8 } else { i as u8 };
                t.transpose = data[entry + 2] as i8 as i32;
                t.volume = data[entry + 3] as i32;
            }
            t.playing = true;
            tracks.push(t);
        }
        for i in 0..psg_count {
            let entry = 6 + fm_count * 4 + i * 6;
            let ptr = read_be_i16(data, entry).ok_or("psg header truncated")?;
            let pos = resolve(data.len(), 0, ptr).ok_or("psg data pointer out of range")?;
            let mut t = Track::dummy();
            t.data = data.to_vec();
            t.voice_offset = voice_offset;
            t.kind = KIND_PSG;
            t.hw = i as u8;
            t.pos = pos;
            t.divider = divider;
            t.transpose = data[entry + 2] as i8 as i32;
            t.volume = data[entry + 3] as i32;
            // entry+4 is read and discarded by the ROM loader
            // ($72148); entry+5 is the envelope index. Detune = 0.
            t.env_index = data[entry + 5];
            t.voice_index = data[entry + 5];
            t.playing = true;
            tracks.push(t);
        }

        if song_id == 0x88 && self.music_playing && self.saved.is_none() {
            self.saved = Some(SavedMusic {
                tracks: self.music_tracks.iter().map(clone_track).collect(),
                voice_table: self.music_voice_table.clone(),
                song_id: self.song_id,
                tempo: self.tempo,
                tempo_counter: self.tempo_counter,
                normal_tempo: self.normal_tempo,
                speedup: self.speedup,
                fade_level: self.fade_level,
                fade_steps_left: self.fade_steps_left,
                fade_in: self.fading && self.fade_in,
            });
        }
        if self.music_playing {
            self.pending_silence_music = true;
        }
        self.music_voice_table = if voice_offset < data.len() {
            data[voice_offset..].to_vec()
        } else {
            Vec::new()
        };
        self.music_tracks = tracks;
        self.music_playing = true;
        self.song_id = song_id;
        self.normal_tempo = tempo;
        self.tempo = tempo;
        self.tempo_counter = tempo;
        if self.speedup {
            if let Some(fast) = Self::speedup_tempo(song_id) {
                self.tempo = fast;
                self.tempo_counter = fast;
            }
        }
        self.fading = false;
        self.fade_in = false;
        self.fade_level = 0;
        self.fade_steps_left = 0;
        self.fade_counter = 0;
        Ok(())
    }

    /// Speed-shoes tempo for a song id (ROM table $71A94, ids
    /// $81-$88). Beyond $88 ROM reads music-index bytes; shoes are
    /// unreachable there, so no speedup is applied.
    fn speedup_tempo(song_id: u8) -> Option<u8> {
        const TABLE: [u8; 8] = [7, 114, 115, 38, 21, 8, 255, 5];
        if (0x81..=0x88).contains(&song_id) {
            Some(TABLE[(song_id - 0x81) as usize])
        } else {
            None
        }
    }

    pub fn song_id(&self) -> u8 {
        self.song_id
    }

    pub fn play_sfx(&mut self, data: &[u8], priority: u8) -> Result<(), &'static str> {
        self.play_sfx_with_id(data, priority, 0)
    }

    /// Play an SFX with its ROM id ($A0-$D0; 0 = unknown). Queueing
    /// the push-block SFX $A7 sets the lock (ROM $F02C via $721F4)
    /// that its stream's ED flag clears at the end.
    pub fn play_sfx_with_id(
        &mut self,
        data: &[u8],
        priority: u8,
        sfx_id: u8,
    ) -> Result<(), &'static str> {
        // ROM $721C6: SFX loads refused while fade-out
        // ($4 != 0), fade-in ($24 != 0), or an extra-life
        // snapshot is held ($27 != 0).
        if self.fading || self.saved.is_some() {
            return Ok(());
        }
        if data.len() < 4 {
            return Err("sfx header truncated");
        }
        // Priority: a playing SFX is only preempted by >= priority.
        if self.sfx_playing && priority < self.sfx_priority {
            return Ok(());
        }
        let voice_off = read_be_i16(data, 0).ok_or("sfx header truncated")?;
        let voice_offset = resolve(data.len(), 0, voice_off).unwrap_or(data.len());
        let divider = (data[2] as u32).max(1);
        let count = data[3] as usize;
        if count == 0 || count > 6 {
            return Err("sfx channel count out of range");
        }
        if 4 + count * 6 > data.len() {
            return Err("sfx channel headers truncated");
        }
        let mut tracks: Vec<Track> = Vec::new();
        for i in 0..count {
            let entry = 4 + i * 6;
            // entry+0 is 0x80 in every ROM SFX; entry+1 is the channel.
            let chan_id = data[entry + 1];
            let ptr = read_be_i16(data, entry + 2).ok_or("sfx header truncated")?;
            let pos = resolve(data.len(), 0, ptr).ok_or("sfx data pointer out of range")?;
            let mut t = Track::dummy();
            t.data = data.to_vec();
            t.voice_offset = voice_offset;
            t.is_sfx = true;
            t.pos = pos;
            t.divider = divider;
            t.transpose = data[entry + 4] as i8 as i32;
            t.volume = data[entry + 5] as i32;
            match chan_id {
                0 | 1 | 2 => { t.kind = KIND_FM; t.hw = chan_id; }
                4 | 5 | 6 => { t.kind = KIND_FM; t.hw = chan_id - 1; }
                0x80 => { t.kind = KIND_PSG; t.hw = 0; }
                0xA0 => { t.kind = KIND_PSG; t.hw = 1; }
                0xC0 => { t.kind = KIND_PSG; t.hw = 2; }
                0xE0 => { t.kind = KIND_PSG; t.hw = 2; t.noise_mode = true; }
                _ => return Err("sfx channel id out of range"),
            }
            t.playing = true;
            tracks.push(t);
        }
        if self.sfx_playing {
            self.pending_silence_sfx = true;
        }
        self.sfx_tracks = tracks;
        self.sfx_playing = true;
        self.sfx_priority = priority;
        if sfx_id == 0xA7 {
            self.push_sfx_lock = true;
        }
        Ok(())
    }

    pub fn push_sfx_lock(&self) -> bool {
        self.push_sfx_lock
    }

    pub fn stop_music(&mut self) {
        self.music_playing = false;
        self.pending_silence_music = true;
        self.fading = false;
        self.fade_in = false;
        self.fade_level = 0;
        self.fade_steps_left = 0;
        self.song_id = 0;
        self.saved = None;
    }

    /// Queued fade-out command $E0 (ROM $724E6, v170 lane
    /// C): first kills SFX + special tracks (restoring
    /// overridden music channels via the release path) and
    /// the DAC track, clears the speedup flag (tempo value
    /// kept) and SFX priority, then 39 volume+1 steps
    /// every 4 frames (first step frame 4); the 40th step
    /// (frame 160) is stop-all. Not a stream flag -- F4 is
    /// modulation off. Loading a new song cancels the fade
    /// (ROM song-load clear), so at level load the fade is
    /// audible only for the ROM load gap: 29f measured
    /// v171 lane C (5 steps, 7f driver stall), modelled
    /// as a delayed zone-song load in sonic.rs.
    pub fn fade_out_music(&mut self) {
        if self.sfx_playing {
            self.pending_silence_sfx = true;
        }
        self.sfx_playing = false;
        self.sfx_priority = 0;
        self.dac_active = false;
        self.pending_dac_silence = true;
        self.speedup = false;
        self.fading = true;
        self.fade_in = false;
        self.fade_counter = 0;
        self.fade_steps_left = 40;
        // fade_level keeps the current volume offset (0 in
        // the normal case; nonzero if interrupting a
        // fade-in, as ROM volume bytes already carry it).
    }

    /// Queued stop-all command $E4 (ROM $7259E): clears
    /// all driver state, silences PSG, key-offs FM. Chip
    /// writes land on the next update_frame.
    pub fn stop_all(&mut self) {
        self.stop_music();
        self.sfx_playing = false;
        self.pending_silence_sfx = true;
        self.sfx_priority = 0;
        self.dac_active = false;
        self.pending_dac_silence = true;
        self.speedup = false;
        self.push_sfx_lock = false;
        self.comm = 0;
        self.last_overridden.clear();
    }

    pub fn fading(&self) -> bool {
        self.fading
    }

    /// Current fade volume offset (steps applied).
    pub fn fade_level(&self) -> i32 {
        self.fade_level
    }

    pub fn sfx_playing(&self) -> bool {
        self.sfx_playing
    }

    /// Set the stall tempo directly (counter and reload, as EA):
    /// one stall frame per `tempo` frames, so larger is faster.
    /// 0 is treated as 1 (stall every frame, as ROM would).
    pub fn set_tempo(&mut self, tempo: u8) {
        self.tempo = tempo.max(1);
        self.tempo_counter = self.tempo;
    }

    /// ROM $E2 (true) / $E3 (false) speed-shoes command: swap the
    /// stall tempo between the song's normal tempo and its $71A94
    /// speedup tempo, resetting the counter with it ($72624).
    /// Songs outside $81-$88 have no table entry; tempo is left.
    pub fn set_speedup(&mut self, on: bool) {
        self.speedup = on;
        if on {
            if let Some(fast) = Self::speedup_tempo(self.song_id) {
                self.tempo = fast;
                self.tempo_counter = fast;
            }
        } else {
            self.tempo = self.normal_tempo;
            self.tempo_counter = self.normal_tempo;
        }
    }

    pub fn speedup(&self) -> bool {
        self.speedup
    }

    pub fn music_playing(&self) -> bool {
        self.music_playing
    }

    fn silence_channel(&mut self, kind: u8, hw: u8, ym: &mut Ym2612, psg: &mut Psg) {
        match kind {
            KIND_FM => {
                let sel = [0u8, 1, 2, 4, 5, 6][(hw as usize).min(5)];
                ym.write(0, 0x28, sel); // key off all operators
            }
            KIND_PSG => {
                psg.write(0x90 | (hw.min(2) << 5) | 0x0F);
                if hw == 2 {
                    psg.write(0xFF); // noise attenuation off
                }
            }
            _ => {
                self.dac_active = false;
                ym.write(0, 0x2A, 128);
            }
        }
    }

    fn overridden_set(&self) -> Vec<(u8, u8)> {
        let mut set = Vec::new();
        if self.sfx_playing {
            for t in self.sfx_tracks.iter() {
                if t.playing {
                    set.push((t.kind, t.hw));
                }
            }
        }
        set
    }

    /// Advance the sequencer one 60 Hz frame, issuing register writes.
    pub fn update_frame(&mut self, ym: &mut Ym2612, psg: &mut Psg) {
        if self.pending_silence_music {
            self.pending_silence_music = false;
            let chans: Vec<(u8, u8)> =
                self.music_tracks.iter().map(|t| (t.kind, t.hw)).collect();
            for (kind, hw) in chans {
                self.silence_channel(kind, hw, ym, psg);
            }
            if !self.music_playing {
                self.music_tracks.clear();
                self.last_overridden.clear();
            }
        }
        if self.pending_silence_sfx {
            self.pending_silence_sfx = false;
            let chans: Vec<(u8, u8)> =
                self.sfx_tracks.iter().map(|t| (t.kind, t.hw)).collect();
            for (kind, hw) in chans {
                self.silence_channel(kind, hw, ym, psg);
            }
            if !self.sfx_playing {
                self.sfx_tracks.clear();
            }
        }
        if self.pending_dac_silence {
            self.pending_dac_silence = false;
            ym.write(0, 0x2A, 128);
        }

        // Fade progression: fade-out ($E0) 39 steps +1/4f,
        // 40th step stop-all; fade-in (E4 restore) 40 steps
        // -1/3f, first step next frame (counter preset).
        // Both counters run even if every track already
        // stopped (PSG >= $10 / FM >= $80 / song end), as
        // ROM $4/$24 count down regardless and SFX stay
        // refused until they end.
        if self.fading {
            self.fade_counter += 1;
            let step_frames = if self.fade_in { 3 } else { 4 };
            if self.fade_counter >= step_frames {
                self.fade_counter = 0;
                if self.fade_in {
                    self.fade_level -= 1;
                    self.fade_steps_left = self.fade_steps_left.saturating_sub(1);
                    self.apply_fade(ym, psg);
                    if self.fade_steps_left == 0 {
                        self.fading = false;
                        self.fade_in = false;
                    }
                } else if self.fade_steps_left <= 1 {
                    self.stop_music();
                    return;
                } else {
                    self.fade_steps_left -= 1;
                    self.fade_level += 1;
                    self.apply_fade(ym, psg);
                }
            }
        }

        let overridden = self.overridden_set();

        // Tempo stall (ROM $71B94): counter decrements per frame;
        // on expiry it reloads and every music track's duration
        // decrement is cancelled that frame. Other per-frame
        // timers (note fill, modulation, envelope) still run.
        // SFX tracks tick every frame, never stalled.
        let mut stall = false;
        if self.music_playing {
            self.tempo_counter = self.tempo_counter.saturating_sub(1);
            if self.tempo_counter == 0 {
                self.tempo_counter = self.tempo.max(1);
                stall = true;
            }
            for i in 0..self.music_tracks.len() {
                let mut t = std::mem::replace(&mut self.music_tracks[i], Track::dummy());
                let suppressed = overridden.contains(&(t.kind, t.hw));
                self.tick_track(&mut t, ym, psg, suppressed, stall);
                if self.restore_pending {
                    // E4 unwound the track update (ROM $72B14):
                    // the jingle track is discarded, the saved
                    // song resumes, remaining tracks tick next frame.
                    self.restore_pending = false;
                    self.restore_saved(ym, psg);
                    break;
                }
                self.music_tracks[i] = t;
            }
            if self.music_playing
                && !self.music_tracks.is_empty()
                && self.music_tracks.iter().all(|t| !t.playing)
            {
                self.music_playing = false;
            }
        }

        if self.sfx_playing {
            for i in 0..self.sfx_tracks.len() {
                let mut t = std::mem::replace(&mut self.sfx_tracks[i], Track::dummy());
                self.tick_track(&mut t, ym, psg, false, false);
                self.sfx_tracks[i] = t;
            }
            if self.sfx_tracks.iter().all(|t| !t.playing) {
                self.sfx_playing = false;
                self.sfx_priority = 0;
            }
        }

        // Restore music channels that were overridden last frame but no
        // longer are (SFX ended or moved): reload voice/pan/frequency and
        // re-key the current note.
        let now_overridden = self.overridden_set();
        let released: Vec<(u8, u8)> = self
            .last_overridden
            .iter()
            .filter(|c| !now_overridden.contains(c))
            .cloned()
            .collect();
        if self.music_playing && !released.is_empty() {
            for i in 0..self.music_tracks.len() {
                let mut t = std::mem::replace(&mut self.music_tracks[i], Track::dummy());
                if released.contains(&(t.kind, t.hw)) && t.playing {
                    self.silence_channel(t.kind, t.hw, ym, psg);
                    if t.current_note >= 0x81 && !t.rest_block {
                        let note = t.current_note as u8;
                        self.start_note(&mut t, ym, psg, note, false);
                    }
                }
                self.music_tracks[i] = t;
            }
        }
        self.last_overridden = now_overridden;
    }

    fn apply_fade(&mut self, ym: &mut Ym2612, psg: &mut Psg) {
        let overridden = self.overridden_set();
        for i in 0..self.music_tracks.len() {
            let mut t = std::mem::replace(&mut self.music_tracks[i], Track::dummy());
            if t.playing && !overridden.contains(&(t.kind, t.hw)) {
                match t.kind {
                    // Fade-out track stops (ROM $72524):
                    // FM volume byte negative (>= $80),
                    // PSG volume byte >= $10.
                    KIND_FM => {
                        if !self.fade_in && t.volume + self.fade_level >= 128 {
                            t.playing = false;
                            t.current_note = -1;
                            self.silence_channel(t.kind, t.hw, ym, psg);
                        } else {
                            self.load_voice(&t, ym);
                        }
                    }
                    KIND_PSG => {
                        if !self.fade_in && t.volume + self.fade_level >= 16 {
                            t.playing = false;
                            t.current_note = -1;
                            self.silence_channel(t.kind, t.hw, ym, psg);
                        } else {
                            self.write_psg_volume(&t, psg);
                        }
                    }
                    _ => {}
                }
            }
            self.music_tracks[i] = t;
        }
    }

    /// E4: restore the snapshot taken when $88 started and
    /// fade in (40 steps, volume-1 every 3 frames, first
    /// step next frame; ROM $72B14/$7267C, v170 lane C).
    /// FM: rest bit set, voice reloaded, NO frequency
    /// rewrite and NO key-on (the jingle's last pitch /
    /// envelope continues until the next note). PSG:
    /// keyed off (att $F), no frequency rewrite; audible
    /// again when fade-in brings volume+fade under 16.
    /// No snapshot: stop the music rather than restore
    /// stale RAM.
    fn restore_saved(&mut self, ym: &mut Ym2612, psg: &mut Psg) {
        let saved = match self.saved.take() {
            Some(s) => s,
            None => {
                self.stop_music();
                return;
            }
        };
        // Restore volume arithmetic: ROM snapshot volume
        // bytes already carry any fade offset in effect at
        // snapshot time, and E4 adds 40 - $26 (steps
        // remaining). Guest track volumes are base values
        // with the offset in fade_level, so the initial
        // offset is 40 plus the fade floor already baked
        // into the snapshot (fade_level - steps_left when
        // interrupting a fade-in, the whole offset when
        // interrupting a fade-out / settled quieter state).
        // Normal case: initial offset 40, ends at 0.
        let floor = if saved.fade_in {
            saved.fade_level - saved.fade_steps_left as i32
        } else {
            saved.fade_level
        };
        self.music_tracks = saved.tracks;
        self.music_voice_table = saved.voice_table;
        self.song_id = saved.song_id;
        self.tempo = saved.tempo;
        self.tempo_counter = saved.tempo_counter;
        self.normal_tempo = saved.normal_tempo;
        self.speedup = saved.speedup;
        self.music_playing = true;
        self.fading = true;
        self.fade_in = true;
        self.fade_level = 40 + floor.max(0);
        self.fade_steps_left = 40;
        // Timer restored (usually 0): first step next frame.
        self.fade_counter = 2;
        self.dac_active = false;
        ym.write(0, 0x2A, 128);
        let overridden = self.overridden_set();
        for i in 0..self.music_tracks.len() {
            let mut t = std::mem::replace(&mut self.music_tracks[i], Track::dummy());
            if t.kind == KIND_FM && t.playing {
                t.rest_block = true;
            }
            if t.playing && !overridden.contains(&(t.kind, t.hw)) {
                match t.kind {
                    KIND_FM => self.load_voice(&t, ym),
                    KIND_PSG => self.silence_channel(t.kind, t.hw, ym, psg),
                    _ => {}
                }
            }
            self.music_tracks[i] = t;
        }
    }

    fn voice_bytes(&self, t: &Track) -> [u8; 25] {
        let idx = (t.voice_index as usize) * 25;
        // Real SFX carry their own voice table at the header voice
        // offset; an explicitly supplied bank still wins.
        let table: &[u8] = if t.is_sfx && !self.sfx_voice_bank.is_empty() {
            &self.sfx_voice_bank
        } else {
            &t.data[t.voice_offset.min(t.data.len())..]
        };
        if idx + 25 <= table.len() {
            let mut v = [0u8; 25];
            v.copy_from_slice(&table[idx..idx + 25]);
            v
        } else {
            DEFAULT_VOICE
        }
    }

    fn load_voice(&self, t: &Track, ym: &mut Ym2612) {
        if t.kind != KIND_FM {
            return;
        }
        let voice = self.voice_bytes(t);
        let port = if t.hw < 3 { 0 } else { 1 };
        let ch = t.hw % 3;
        ym.write(port, 0xB0 + ch, voice[0]);
        // Carrier slots (slot order op1,op3,op2,op4) per algorithm.
        let alg = voice[0] & 0x07;
        let carrier_ops: &[usize] = match alg {
            0 | 1 | 2 | 3 => &[3],
            4 => &[1, 3],
            5 | 6 => &[1, 2, 3],
            _ => &[0, 1, 2, 3],
        };
        let slot_of_op = [0usize, 2, 1, 3];
        let vol = t.volume + if t.is_sfx { 0 } else { self.fade_level };
        for group in 0..6usize {
            let reg_base = 0x30 + (group as u8) * 0x10;
            for slot in 0..4usize {
                let mut value = voice[1 + group * 4 + slot];
                if group == 1 {
                    // TL group: add channel volume to carriers only.
                    let is_carrier =
                        carrier_ops.iter().any(|op| slot_of_op[*op] == slot);
                    if is_carrier {
                        let tl = ((value & 0x7F) as i32 + vol).clamp(0, 127);
                        value = tl as u8;
                    } else {
                        value &= 0x7F;
                    }
                }
                ym.write(port, reg_base + (slot as u8) * 4 + ch, value);
            }
        }
        ym.write(port, 0xB4 + ch, t.pan);
    }

    fn note_freq(note: u8, transpose: i32) -> f64 {
        // 0x81 = C0 (MIDI 12), chromatic.
        let midi = 12.0 + ((note as i32 - 0x81) + transpose) as f64;
        440.0 * (2.0f64).powf((midi - 69.0) / 12.0)
    }

    fn write_fm_freq(&self, t: &Track, ym: &mut Ym2612, note: u8) {
        let freq = Self::note_freq(note, t.transpose);
        // Choose block so fnum lands in [1024, 2048) where possible:
        // freq = fnum * 2^(block-1) * 7670454/144/2^20.
        let scale = 7_670_454.0 / 144.0 / 1_048_576.0;
        let mut block: i32 = 0;
        let mut fnum = freq / (0.5 * scale);
        while fnum >= 2048.0 && block < 7 {
            fnum /= 2.0;
            block += 1;
        }
        while fnum < 1024.0 && block > 0 {
            fnum *= 2.0;
            block -= 1;
        }
        let fnum_i = ((fnum.round() as i32) + t.detune + t.mod_val).clamp(0, 2047);
        let port = if t.hw < 3 { 0 } else { 1 };
        let ch = t.hw % 3;
        ym.write(port, 0xA4 + ch, ((block as u8) << 3) | (((fnum_i >> 8) as u8) & 0x07));
        ym.write(port, 0xA0 + ch, (fnum_i & 0xFF) as u8);
    }

    fn write_psg_freq(&self, t: &Track, psg: &mut Psg, note: u8) {
        if t.noise_mode {
            return; // noise pitch comes from the noise register / tone 3
        }
        let freq = Self::note_freq(note, t.transpose);
        let period = (3_579_545.0 / (32.0 * freq)).round() as i32;
        let period = (period - t.detune - t.mod_val).clamp(1, 1023) as u16;
        psg.write(0x80 | (t.hw.min(2) << 5) | ((period & 0x0F) as u8));
        psg.write(((period >> 4) & 0x3F) as u8);
    }

    /// Envelope bytes for a track, or None: index 0 = no envelope
    /// (ROM $72926), else table[env_index - 1], registered under
    /// id env_index.
    fn psg_envelope(&self, t: &Track) -> Option<&[u8]> {
        if t.env_index == 0 {
            return None;
        }
        for (id, env) in self.psg_envelopes.iter() {
            if *id == t.env_index && !env.is_empty() {
                return Some(env);
            }
        }
        None
    }

    fn write_psg_volume(&self, t: &Track, psg: &mut Psg) {
        // PSG fade att is +1 per fade step (ROM $72524),
        // not the old fade_level/4.
        let fade = if t.is_sfx { 0 } else { self.fade_level };
        let att = (t.volume + t.env_offset + fade).clamp(0, 15) as u8;
        if t.noise_mode {
            psg.write(0xF0 | att);
        } else {
            psg.write(0x90 | (t.hw.min(2) << 5) | att);
        }
    }

    fn start_note(&mut self, t: &mut Track, ym: &mut Ym2612, psg: &mut Psg, note: u8, hold: bool) {
        match t.kind {
            KIND_FM => {
                if !hold {
                    self.load_voice(t, ym);
                    let sel = [0u8, 1, 2, 4, 5, 6][(t.hw as usize).min(5)];
                    ym.write(0, 0x28, sel); // key off before retrigger
                }
                self.write_fm_freq(t, ym, note);
                if !hold {
                    let sel = [0u8, 1, 2, 4, 5, 6][(t.hw as usize).min(5)];
                    ym.write(0, 0x28, 0xF0 | sel); // key on all operators
                }
            }
            KIND_PSG => {
                if !hold {
                    t.env_pos = 0;
                    t.env_offset = match self.psg_envelope(t) {
                        Some(env) if env[0] != 0x80 => env[0] as i8 as i32,
                        _ => 0,
                    };
                }
                self.write_psg_freq(t, psg, note);
                self.write_psg_volume(t, psg);
            }
            _ => {}
        }
    }

    fn start_dac(&mut self, id: u8, ym: &mut Ym2612) {
        let mut found: Option<(Vec<u8>, u32)> = None;
        for (sid, data, rate) in self.dac_samples.iter() {
            if *sid == id || *sid == id.wrapping_sub(0x80) {
                if !data.is_empty() {
                    found = Some((data.clone(), *rate));
                }
                break;
            }
        }
        match found {
            Some((data, rate)) => {
                self.dac_data = data;
                self.dac_pos = 0.0;
                self.dac_rate = rate.max(1);
                self.dac_active = true;
                ym.write(1, 0xB6, 0xC0); // DAC pan both
                ym.write(0, 0x2B, 0x80); // DAC enable
                ym.write(0, 0x2A, self.dac_data[0]);
            }
            None => {
                self.dac_active = false;
            }
        }
    }

    /// Feed DAC playback into the YM DAC register for `frames` output
    /// frames at `sample_rate`. Writes the sample current at the end of
    /// the chunk, so call in small chunks (or use render()) interleaved
    /// with Ym2612::render_into for accurate playback.
    pub fn render_dac(&mut self, ym: &mut Ym2612, frames: usize, sample_rate: u32) {
        if !self.dac_active || sample_rate == 0 {
            return;
        }
        self.dac_pos += (frames as f64) * (self.dac_rate as f64) / (sample_rate as f64);
        if self.dac_pos >= self.dac_data.len() as f64 {
            self.dac_active = false;
            ym.write(0, 0x2A, 128);
        } else {
            ym.write(0, 0x2A, self.dac_data[self.dac_pos as usize]);
        }
    }

    /// Convenience sample-accurate render: feeds DAC per sample and mixes
    /// YM + PSG additively into the interleaved stereo buffer.
    pub fn render(&mut self, ym: &mut Ym2612, psg: &mut Psg, buf: &mut [i32], sample_rate: u32) {
        if !self.dac_active {
            // Fast path: no DAC sample feeding needed, render
            // both chips in one pass each. Identical output
            // to the per-sample loop.
            ym.render_into(buf, sample_rate);
            psg.render_into(buf, sample_rate);
            return;
        }
        let frames = buf.len() / 2;
        for i in 0..frames {
            self.render_dac(ym, 1, sample_rate);
            ym.render_into(&mut buf[i * 2..i * 2 + 2], sample_rate);
            psg.render_into(&mut buf[i * 2..i * 2 + 2], sample_rate);
        }
    }

    fn stop_track(&mut self, t: &mut Track, ym: &mut Ym2612, psg: &mut Psg, suppressed: bool) {
        t.playing = false;
        t.current_note = -1;
        if !suppressed {
            self.silence_channel(t.kind, t.hw, ym, psg);
        }
    }

    fn tick_track(
        &mut self,
        t: &mut Track,
        ym: &mut Ym2612,
        psg: &mut Psg,
        suppressed: bool,
        stall: bool,
    ) {
        if !t.playing {
            return;
        }
        // Note-fill (staccato) cut.
        if t.fill_left > 0 {
            t.fill_left -= 1;
            if t.fill_left == 0 && !suppressed {
                self.silence_channel(t.kind, t.hw, ym, psg);
            }
        }
        // Modulation (vibrato) update.
        if t.mod_active && t.current_note >= 0x81 {
            if t.mod_wait > 0 {
                t.mod_wait -= 1;
            } else {
                t.mod_counter += 1;
                if t.mod_counter >= t.mod_speed.max(1) {
                    t.mod_counter = 0;
                    t.mod_val += t.mod_delta * t.mod_dir;
                    if t.mod_steps > 0 {
                        if t.mod_steps_left > 0 {
                            t.mod_steps_left -= 1;
                        }
                        if t.mod_steps_left == 0 {
                            // ROM $71DF2: negate delta, reload the
                            // full step count (first leg was >>1).
                            t.mod_dir = -t.mod_dir;
                            t.mod_steps_left = t.mod_steps;
                        }
                    }
                    if !suppressed && !t.rest_block {
                        let note = t.current_note as u8;
                        match t.kind {
                            KIND_FM => self.write_fm_freq(t, ym, note),
                            KIND_PSG => self.write_psg_freq(t, psg, note),
                            _ => {}
                        }
                    }
                }
            }
        }
        // PSG envelope advance (runs on stall frames too).
        // $80 = hold: position stays, no volume write. Other
        // bytes >= $81 are signed offsets.
        if t.kind == KIND_PSG && t.current_note >= 0x81 && !suppressed {
            let next = match self.psg_envelope(t) {
                Some(env) if t.env_pos + 1 < env.len() => Some(env[t.env_pos + 1]),
                _ => None,
            };
            if let Some(v) = next {
                if v != 0x80 {
                    t.env_pos += 1;
                    t.env_offset = v as i8 as i32;
                    self.write_psg_volume(t, psg);
                }
            }
        }

        // Duration decrement, cancelled on tempo-stall frames.
        if t.duration_left > 0 {
            if stall {
                return;
            }
            t.duration_left -= 1;
            if t.duration_left > 0 {
                return;
            }
        }

        // Process stream until a note/rest/duration sets the next duration.
        for _ in 0..1000 {
            if t.pos >= t.data.len() {
                self.stop_track(t, ym, psg, suppressed);
                return;
            }
            let byte = t.data[t.pos];
            t.pos += 1;
            match byte {
                0x00 => {
                    t.duration_left = t.divider.max(1);
                    return;
                }
                0x01..=0x7F => {
                    // Lone duration: hold current state.
                    t.saved_duration = byte as u32;
                    t.duration_left = (byte as u32) * t.divider.max(1);
                    return;
                }
                0x80..=0xDF => {
                    // Note/rest processing clears the E4
                    // rest bit (ROM bit1).
                    t.rest_block = false;
                    // Note or rest, optionally followed by a duration byte.
                    let mut dur = t.saved_duration;
                    if t.pos < t.data.len() {
                        let next = t.data[t.pos];
                        if next >= 0x01 && next <= 0x7F {
                            dur = next as u32;
                            t.saved_duration = dur;
                            t.pos += 1;
                        }
                    }
                    let ticks = dur.max(1) * t.divider.max(1);
                    t.duration_left = ticks;
                    t.fill_left = if t.note_fill > 0 && t.note_fill < ticks {
                        t.note_fill as i32
                    } else {
                        -1
                    };
                    if byte == 0x80 {
                        t.current_note = -1;
                        if !suppressed {
                            self.silence_channel(t.kind, t.hw, ym, psg);
                        }
                        return;
                    }
                    t.current_note = byte as i32;
                    // Reset modulation for the new note (ROM
                    // $71D70: wait/speed/delta restored; first
                    // excursion leg is steps>>1).
                    t.mod_val = 0;
                    t.mod_counter = 0;
                    t.mod_dir = 1;
                    t.mod_wait = t.mod_wait_setup;
                    t.mod_steps_left = t.mod_steps >> 1;
                    if t.kind == KIND_DAC {
                        if !suppressed {
                            self.start_dac(byte, ym);
                        }
                    } else if !suppressed {
                        let hold = t.hold_next;
                        self.start_note(t, ym, psg, byte, hold);
                    }
                    t.hold_next = false;
                    return;
                }
                _ => {
                    // Coordination flag 0xE0-0xFF.
                    if !self.coord_flag(t, byte, ym, psg, suppressed) {
                        return; // track stopped
                    }
                }
            }
        }
        // Flag loop with no note (malformed): stop rather than spin.
        self.stop_track(t, ym, psg, suppressed);
    }

    // Returns false if the track stopped.
    fn coord_flag(&mut self, t: &mut Track, flag: u8, ym: &mut Ym2612, psg: &mut Psg, suppressed: bool) -> bool {
        // Parameter readers (bounds-checked).
        let param = |t: &mut Track| -> Option<u8> {
            if t.pos < t.data.len() {
                let v = t.data[t.pos];
                t.pos += 1;
                Some(v)
            } else {
                None
            }
        };
        match flag {
            0xE0 => {
                // Pan: param OR'd with old pan&$37 (AMS/FMS kept);
                // PSG tracks: no-op in ROM.
                match param(t) {
                    Some(v) => {
                        t.pan = v | (t.pan & 0x37);
                        if t.kind == KIND_FM && !suppressed {
                            let port = if t.hw < 3 { 0 } else { 1 };
                            ym.write(port, 0xB4 + (t.hw % 3), t.pan);
                        }
                    }
                    None => { self.stop_track(t, ym, psg, suppressed); return false; }
                }
            }
            0xE1 => match param(t) {
                Some(v) => t.detune = v as i8 as i32,
                None => { self.stop_track(t, ym, psg, suppressed); return false; }
            },
            0xE2 => match param(t) {
                // Communication byte -> driver RAM $F007 (loop
                // marker, always $01 in data; no game reader).
                Some(v) => self.comm = v,
                None => { self.stop_track(t, ym, psg, suppressed); return false; }
            },
            0xE3 => {
                // Return from F8 call.
                match t.stack.pop() {
                    Some(pos) => t.pos = pos,
                    None => { self.stop_track(t, ym, psg, suppressed); return false; }
                }
            }
            0xE4 => {
                // Restore saved driver state + fade-in (extra-life
                // resume), 0 params; unwinds the track update.
                // Handled by update_frame after this tick.
                self.restore_pending = true;
                return false;
            }
            0xE5 => match param(t) {
                Some(v) => t.divider = (v as u32).max(1),
                None => { self.stop_track(t, ym, psg, suppressed); return false; }
            },
            0xEB => match param(t) {
                // Divider = param for ALL music tracks (ROM $72BD0).
                Some(v) => {
                    t.divider = (v as u32).max(1);
                    for m in self.music_tracks.iter_mut() {
                        m.divider = (v as u32).max(1);
                    }
                }
                None => { self.stop_track(t, ym, psg, suppressed); return false; }
            },
            0xE6 => match param(t) {
                // Volume += signed param, carrier TLs reloaded now.
                Some(v) => {
                    t.volume = (t.volume + (v as i8 as i32)).clamp(-32, 127);
                    if !suppressed {
                        match t.kind {
                            KIND_FM => self.load_voice(t, ym),
                            KIND_PSG => self.write_psg_volume(t, psg),
                            _ => {}
                        }
                    }
                }
                None => { self.stop_track(t, ym, psg, suppressed); return false; }
            },
            0xEC => match param(t) {
                // Volume += signed param, NO TL reload: applies at
                // the next voice load / note (ROM $72BE6).
                Some(v) => {
                    t.volume = (t.volume + (v as i8 as i32)).clamp(-32, 127);
                }
                None => { self.stop_track(t, ym, psg, suppressed); return false; }
            },
            0xE7 => {
                t.hold_next = true; // tie: next note does not attack
            }
            0xE8 => match param(t) {
                Some(v) => t.note_fill = v as u32,
                None => { self.stop_track(t, ym, psg, suppressed); return false; }
            },
            0xE9 => match param(t) {
                Some(v) => t.transpose += v as i8 as i32,
                None => { self.stop_track(t, ym, psg, suppressed); return false; }
            },
            0xEA => match param(t) {
                // Tempo counter AND reload = param (ROM $72BC6).
                Some(v) => {
                    if !t.is_sfx {
                        self.tempo = v.max(1);
                        self.tempo_counter = self.tempo;
                    }
                }
                None => { self.stop_track(t, ym, psg, suppressed); return false; }
            },
            0xED => {
                // Clear push-block SFX lock $F02C (ROM $72BEE).
                self.push_sfx_lock = false;
            }
            0xEE | 0xF2 => {
                // Stop track (EE also restores the overridden
                // channel in ROM; guest restore runs per frame).
                self.stop_track(t, ym, psg, suppressed);
                return false;
            }
            0xEF => match param(t) {
                Some(v) => {
                    t.voice_index = v;
                    t.env_index = v;
                    if t.kind == KIND_FM && !suppressed {
                        self.load_voice(t, ym);
                    }
                }
                None => { self.stop_track(t, ym, psg, suppressed); return false; }
            },
            0xF0 => {
                // Modulation setup: wait, speed, delta, steps.
                let mut p = [0u8; 4];
                for i in 0..4 {
                    match param(t) {
                        Some(v) => p[i] = v,
                        None => { self.stop_track(t, ym, psg, suppressed); return false; }
                    }
                }
                t.mod_wait = p[0] as u32;
                t.mod_wait_setup = p[0] as u32;
                t.mod_speed = (p[1] as u32).max(1);
                t.mod_delta = p[2] as i8 as i32;
                t.mod_steps = p[3] as u32;
                // First excursion leg is steps>>1 (ROM $72D30).
                t.mod_steps_left = t.mod_steps >> 1;
                t.mod_val = 0;
                t.mod_counter = 0;
                t.mod_dir = 1;
                t.mod_active = true;
            }
            0xF1 => {
                // Modulation on. Unreachable in all ROM streams;
                // implemented as ROM $72D52 anyway.
                t.mod_active = true;
            }
            0xF3 => match param(t) {
                // PSG noise: param stored and written raw
                // ($E7-form in data; ROM $72E06).
                Some(v) => {
                    if t.kind == KIND_PSG {
                        t.noise_mode = true;
                        t.hw = 2;
                        if !suppressed {
                            psg.write(v);
                            self.write_psg_volume(t, psg);
                        }
                    }
                }
                None => { self.stop_track(t, ym, psg, suppressed); return false; }
            },
            0xF4 => {
                // Modulation off (ROM $72E20). Fade-out is the
                // queued $E0 command, not a stream flag.
                t.mod_active = false;
            }
            0xF9 => {
                // Write YM $88/$8C = $0F (SL/RR, FM1 slots 2/4)
                // and continue (ROM $72E64; 1 occ, SYZ FM1).
                if !suppressed {
                    ym.write(0, 0x88, 0x0F);
                    ym.write(0, 0x8C, 0x0F);
                }
            }
            0xF5 => match param(t) {
                // PSG envelope index = param (0 = none).
                Some(v) => {
                    t.env_index = v;
                    t.env_pos = 0;
                    t.env_offset = match self.psg_envelope(t) {
                        Some(env) if env[0] != 0x80 => env[0] as i8 as i32,
                        _ => 0,
                    };
                }
                None => { self.stop_track(t, ym, psg, suppressed); return false; }
            },
            0xF6 | 0xF8 => {
                // Jump / call: target = pos_after_offset - 1 + offset
                // (ROM $72E2C/$72E52).
                let off = match read_be_i16(&t.data, t.pos) {
                    Some(v) => v,
                    None => { self.stop_track(t, ym, psg, suppressed); return false; }
                };
                t.pos += 2;
                let target = match resolve(t.data.len(), t.pos - 1, off) {
                    Some(v) => v,
                    None => { self.stop_track(t, ym, psg, suppressed); return false; }
                };
                if flag == 0xF8 {
                    if t.stack.len() >= 16 {
                        self.stop_track(t, ym, psg, suppressed);
                        return false;
                    }
                    t.stack.push(t.pos);
                }
                t.pos = target;
            }
            0xF7 => {
                // Loop: counter index, repeat count, signed offset word.
                let idx = match param(t) {
                    Some(v) => (v as usize) & 7,
                    None => { self.stop_track(t, ym, psg, suppressed); return false; }
                };
                let count = match param(t) {
                    Some(v) => v,
                    None => { self.stop_track(t, ym, psg, suppressed); return false; }
                };
                let off = match read_be_i16(&t.data, t.pos) {
                    Some(v) => v,
                    None => { self.stop_track(t, ym, psg, suppressed); return false; }
                };
                t.pos += 2;
                if t.loop_counters[idx] == 0 {
                    t.loop_counters[idx] = count.max(1);
                }
                t.loop_counters[idx] -= 1;
                if t.loop_counters[idx] > 0 {
                    // Loop target = pos_after_offset - 1 + offset.
                    match resolve(t.data.len(), t.pos - 1, off) {
                        Some(target) => t.pos = target,
                        None => { self.stop_track(t, ym, psg, suppressed); return false; }
                    }
                }
            }
            _ => {
                // Unknown flag (incl. FA-FF): stop this track, never panic.
                self.stop_track(t, ym, psg, suppressed);
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Hand-built synthetic song in the documented Sonic 1 SMPS format:
    //   header: voice ptr, FM count 1, PSG count 1, divider 1, tempo 255
    //   FM entry (4 bytes), PSG entry (6 bytes)
    //   FM stream: EF 00 (voice 0), A4 note 30 ticks, A5 note 30, F6 loop
    //   PSG stream: A4 30, A5 30, F6 loop
    //   voice table: one 25-byte voice (algorithm 7, op4 sine carrier)
    // Note bytes: 0x81 = C0, so A4 = 0x81+57 = 0xBA, A5 = 0xC6.
    fn synthetic_song() -> Vec<u8> {
        let header_len = 6 + 4 + 6;
        let fm_data: [u8; 8] = [0xEF, 0x00, 0xBA, 30, 0xC6, 30, 0xF6, 0x00];
        // F6 needs a 2-byte offset; build streams as Vec instead.
        let mut fm: Vec<u8> = vec![0xEF, 0x00, 0xBA, 30, 0xC6, 30, 0xF6, 0, 0];
        let fm_start = header_len;
        let after_f6 = fm_start + fm.len();
        // Jump target = after_offset - 1 + offset.
        let off = (fm_start as i32 - after_f6 as i32 + 1) as i16;
        fm[7] = (off >> 8) as u8;
        fm[8] = (off & 0xFF) as u8;
        let _ = fm_data;

        let psg_start = fm_start + fm.len();
        let mut psg_stream: Vec<u8> = vec![0xBA, 30, 0xC6, 30, 0xF6, 0, 0];
        let after = psg_start + psg_stream.len();
        let off2 = (psg_start as i32 - after as i32 + 1) as i16;
        psg_stream[5] = (off2 >> 8) as u8;
        psg_stream[6] = (off2 & 0xFF) as u8;

        let voice_start = psg_start + psg_stream.len();
        let mut song: Vec<u8> = Vec::new();
        song.extend_from_slice(&(voice_start as u16).to_be_bytes()); // voice ptr
        song.push(1); // FM+DAC count
        song.push(1); // PSG count
        song.push(1); // tempo divider
        song.push(255); // main tempo (stall 1 frame in 255)
        // FM entry: ptr, transpose 0, volume 0
        song.extend_from_slice(&(fm_start as u16).to_be_bytes());
        song.push(0);
        song.push(0);
        // PSG entry: ptr, transpose 0, volume 2, discarded 0, envelope 0
        song.extend_from_slice(&(psg_start as u16).to_be_bytes());
        song.push(0);
        song.push(2);
        song.push(0);
        song.push(0);
        song.extend_from_slice(&fm);
        song.extend_from_slice(&psg_stream);
        song.extend_from_slice(&DEFAULT_VOICE);
        song
    }

    fn run_frames(smps: &mut Smps, ym: &mut Ym2612, psg: &mut Psg, frames: usize) -> Vec<i32> {
        // 800 samples per 60 Hz frame at 48 kHz.
        let mut out = Vec::new();
        for _ in 0..frames {
            smps.update_frame(ym, psg);
            let mut buf = vec![0i32; 800 * 2];
            smps.render(ym, psg, &mut buf, 48000);
            out.extend_from_slice(&buf);
        }
        out
    }

    fn peak(buf: &[i32]) -> i32 {
        buf.iter().map(|v| v.abs()).max().unwrap_or(0)
    }

    fn zero_crossing_freq(buf: &[i32], sample_rate: u32) -> f64 {
        // Hysteresis thresholds avoid extra crossings from the PSG square
        // wave riding on the FM sine.
        let mut crossings = 0usize;
        let mut armed = false;
        let frames = buf.len() / 2;
        for i in 0..frames {
            let v = buf[i * 2];
            if v < -1000 {
                armed = true;
            } else if armed && v > 1000 {
                crossings += 1;
                armed = false;
            }
        }
        (crossings as f64) * (sample_rate as f64) / (frames as f64)
    }

    #[test]
    fn synthetic_song_plays_notes_and_loops() {
        let mut smps = Smps::new();
        let mut ym = Ym2612::new();
        let mut psg = Psg::new();
        smps.play_music(&synthetic_song()).unwrap();
        assert!(smps.music_playing());

        // Frames 0-29: A4 (440 Hz). Measure frames 5-25.
        let first = run_frames(&mut smps, &mut ym, &mut psg, 30);
        let seg = &first[5 * 800 * 2..25 * 800 * 2];
        assert!(peak(seg) > 1000, "song silent, peak {}", peak(seg));
        let f1 = zero_crossing_freq(seg, 48000);
        assert!((f1 - 440.0).abs() / 440.0 < 0.05, "first note freq {}", f1);

        // Frames 30-59: A5 (880 Hz).
        let second = run_frames(&mut smps, &mut ym, &mut psg, 30);
        let seg2 = &second[5 * 800 * 2..25 * 800 * 2];
        let f2 = zero_crossing_freq(seg2, 48000);
        assert!((f2 - 880.0).abs() / 880.0 < 0.05, "second note freq {}", f2);

        // Loop jump: still playing and non-silent well past the loop point.
        let later = run_frames(&mut smps, &mut ym, &mut psg, 90);
        assert!(smps.music_playing());
        assert!(peak(&later[later.len() - 800 * 2 * 10..]) > 1000, "loop went silent");
    }

    #[test]
    fn stop_music_silences_after_release() {
        let mut smps = Smps::new();
        let mut ym = Ym2612::new();
        let mut psg = Psg::new();
        smps.play_music(&synthetic_song()).unwrap();
        let _ = run_frames(&mut smps, &mut ym, &mut psg, 20);
        smps.stop_music();
        assert!(!smps.music_playing());
        // update_frame applies the pending silence; render 2 s of release.
        let tail = run_frames(&mut smps, &mut ym, &mut psg, 120);
        let last = &tail[tail.len() - 800 * 2 * 10..];
        assert!(peak(last) < 100, "not silent after stop+release: {}", peak(last));
    }

    #[test]
    fn sfx_overrides_and_music_resumes() {
        let mut smps = Smps::new();
        let mut ym = Ym2612::new();
        let mut psg = Psg::new();
        smps.play_music(&synthetic_song()).unwrap();
        let _ = run_frames(&mut smps, &mut ym, &mut psg, 10);

        // SFX (real header format): voice ptr, divider 1, one
        // channel (FM1 id 0), entry 6 bytes, stream: EF 00,
        // A5 for 10 ticks, F2 stop. Voice table after stream:
        // reuse the synthetic song voice via a zero voice offset
        // pointing at the stream is wrong, so append a voice.
        let stream_start = 4 + 6;
        let voice_start = stream_start + 5;
        let mut sfx: Vec<u8> = Vec::new();
        sfx.extend_from_slice(&(voice_start as u16).to_be_bytes());
        sfx.push(1); // divider
        sfx.push(1); // channel count
        sfx.push(0x80);
        sfx.push(0); // channel id FM1
        sfx.extend_from_slice(&(stream_start as u16).to_be_bytes());
        sfx.push(0); // transpose
        sfx.push(0); // volume
        sfx.extend_from_slice(&[0xEF, 0x00, 0xC6, 10, 0xF2]);
        sfx.extend_from_slice(&DEFAULT_VOICE);
        smps.play_sfx(&sfx, 10).unwrap();

        let during = run_frames(&mut smps, &mut ym, &mut psg, 8);
        assert!(peak(&during) > 1000, "sfx silent");
        // SFX ends after 10 ticks; music channel is restored and resumes.
        let after = run_frames(&mut smps, &mut ym, &mut psg, 60);
        assert!(smps.music_playing());
        assert!(peak(&after[after.len() - 800 * 2 * 20..]) > 1000,
            "music did not resume after sfx");
    }

    #[test]
    fn dac_track_plays_supplied_sample() {
        // Header FM+DAC count 6: DAC entry + 5 FM entries (all stop).
        let header_len = 6 + 6 * 4;
        let dac_start = header_len;
        let stop_start = dac_start + 4; // DAC stream: 0x81, 60, F2, pad
        let mut song: Vec<u8> = Vec::new();
        song.extend_from_slice(&(stop_start as u16).to_be_bytes()); // voice ptr (unused)
        song.push(6);
        song.push(0);
        song.push(1); // divider
        song.push(255); // tempo (stall 1 in 255)
        song.extend_from_slice(&(dac_start as u16).to_be_bytes());
        song.push(0);
        song.push(0);
        for _ in 0..5 {
            song.extend_from_slice(&(stop_start as u16).to_be_bytes());
            song.push(0);
            song.push(1);
        }
        song.extend_from_slice(&[0x81, 60, 0xF2, 0x00]); // DAC stream
        song.push(0xF2); // FM stop stream

        let mut smps = Smps::new();
        let mut ym = Ym2612::new();
        let mut psg = Psg::new();
        smps.set_dac_sample(0x81, vec![255u8; 22050]);
        smps.play_music(&song).unwrap();
        let out = run_frames(&mut smps, &mut ym, &mut psg, 10);
        assert!(peak(&out) > 4000, "dac sample not audible: {}", peak(&out));
    }

    #[test]
    fn garbage_data_does_not_panic() {
        let mut smps = Smps::new();
        let mut ym = Ym2612::new();
        let mut psg = Psg::new();
        assert!(smps.play_music(&[]).is_err());
        assert!(smps.play_music(&[0xFF, 0xFF, 0xFF]).is_err());
        assert!(smps.play_sfx(&[], 1).is_err());
        // Deterministic pseudo-random garbage of many shapes.
        let mut state: u32 = 0x12345678;
        let mut next = || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 24) as u8
        };
        for len in [6usize, 16, 64, 256, 1024] {
            for _ in 0..20 {
                let data: Vec<u8> = (0..len).map(|_| next()).collect();
                let _ = smps.play_music(&data);
                let _ = smps.play_sfx(&data, 5);
                for _ in 0..30 {
                    smps.update_frame(&mut ym, &mut psg);
                    let mut buf = vec![0i32; 160];
                    smps.render(&mut ym, &mut psg, &mut buf, 48000);
                }
                smps.stop_all();
                smps.update_frame(&mut ym, &mut psg);
            }
        }
    }

    #[test]
    fn tempo_and_priority() {
        let mut smps = Smps::new();
        smps.set_tempo(0); // treated as 1, must not divide by zero
        let mut ym = Ym2612::new();
        let mut psg = Psg::new();
        smps.play_music(&synthetic_song()).unwrap();
        smps.set_tempo(2);
        let out = run_frames(&mut smps, &mut ym, &mut psg, 30);
        assert!(peak(&out) > 1000);
        // Lower-priority SFX does not preempt a playing higher one.
        // Real SFX header format (see sfx_overrides test).
        let stream_start = 4 + 6;
        let voice_start = stream_start + 5;
        let mut sfx: Vec<u8> = Vec::new();
        sfx.extend_from_slice(&(voice_start as u16).to_be_bytes());
        sfx.push(1);
        sfx.push(1);
        sfx.push(0x80);
        sfx.push(0);
        sfx.extend_from_slice(&(stream_start as u16).to_be_bytes());
        sfx.extend_from_slice(&[0, 0, 0xEF, 0x00, 0xC6, 60, 0xF2]);
        sfx.extend_from_slice(&DEFAULT_VOICE);
        smps.play_sfx(&sfx, 20).unwrap();
        smps.play_sfx(&sfx, 1).unwrap(); // ignored, no error
        let out2 = run_frames(&mut smps, &mut ym, &mut psg, 10);
        assert!(peak(&out2) > 1000);
    }

    // Minimal one-FM-track song: divider 1, given tempo, stream
    // placed right after the header, voice table after stream.
    fn fm_song(tempo: u8, stream: &[u8]) -> Vec<u8> {
        let stream_start = 6 + 4;
        let voice_start = stream_start + stream.len();
        let mut song: Vec<u8> = Vec::new();
        song.extend_from_slice(&(voice_start as u16).to_be_bytes());
        song.push(1); // FM count
        song.push(0); // PSG count
        song.push(1); // divider
        song.push(tempo);
        song.extend_from_slice(&(stream_start as u16).to_be_bytes());
        song.push(0);
        song.push(0);
        song.extend_from_slice(stream);
        song.extend_from_slice(&DEFAULT_VOICE);
        song
    }

    #[test]
    fn tempo_stall_cancels_one_duration_frame_per_tempo() {
        // Tempo 3, divider 1: note of duration 2 lasts 3 frames
        // (frame 3 is the stall), so note 2 starts on frame 4.
        // Old tick-every-tempo model would start it on frame 7.
        let mut smps = Smps::new();
        let mut ym = Ym2612::new();
        let mut psg = Psg::new();
        let song = fm_song(3, &[0xBA, 2, 0xC6, 10, 0xF2]);
        smps.play_music(&song).unwrap();
        for _ in 0..3 {
            smps.update_frame(&mut ym, &mut psg);
        }
        assert_eq!(smps.music_tracks[0].current_note, 0xBA);
        smps.update_frame(&mut ym, &mut psg);
        assert_eq!(smps.music_tracks[0].current_note, 0xC6);
    }

    #[test]
    fn speedup_swaps_to_table_tempo_and_back() {
        let mut smps = Smps::new();
        let song = fm_song(3, &[0xBA, 60, 0xF2]); // GHZ-like tempo 3
        smps.play_music_with_id(&song, 0x81).unwrap();
        smps.set_speedup(true);
        assert_eq!(smps.tempo, 7); // $71A94[$81]
        assert_eq!(smps.tempo_counter, 7);
        smps.set_speedup(false);
        assert_eq!(smps.tempo, 3);
        assert_eq!(smps.tempo_counter, 3);
    }

    #[test]
    fn jump_target_is_after_offset_minus_one_plus_offset() {
        // Stream: note 1, F6 back to stream start. Offset encodes
        // target = after_offset - 1 + offset; the old model landed
        // one byte early (on the header volume byte 0 = duration).
        let stream_start = 6 + 4;
        let mut stream: Vec<u8> = vec![0xBA, 1, 0xF6, 0, 0];
        let after = stream_start + stream.len();
        let off = (stream_start as i32 - after as i32 + 1) as i16;
        stream[3] = (off >> 8) as u8;
        stream[4] = (off & 0xFF) as u8;
        let mut smps = Smps::new();
        let mut ym = Ym2612::new();
        let mut psg = Psg::new();
        smps.play_music(&fm_song(255, &stream)).unwrap();
        for _ in 0..6 {
            smps.update_frame(&mut ym, &mut psg);
            assert_eq!(smps.music_tracks[0].current_note, 0xBA);
            assert!(smps.music_tracks[0].playing);
        }
    }

    #[test]
    fn f4_is_modulation_off_not_fade_out() {
        // F0 setup, note, F4, note: modulation turns off, the
        // music keeps playing at full volume (no fade started).
        let stream = [
            0xF0, 0, 1, 1, 4, // wait 0 speed 1 delta 1 steps 4
            0xBA, 2, 0xF4, 0xC6, 30, 0xF2,
        ];
        let mut smps = Smps::new();
        let mut ym = Ym2612::new();
        let mut psg = Psg::new();
        smps.play_music(&fm_song(255, &stream)).unwrap();
        smps.update_frame(&mut ym, &mut psg);
        assert!(smps.music_tracks[0].mod_active);
        assert_eq!(smps.music_tracks[0].mod_steps_left, 2); // steps>>1
        for _ in 0..3 {
            smps.update_frame(&mut ym, &mut psg);
        }
        assert_eq!(smps.music_tracks[0].current_note, 0xC6);
        assert!(!smps.music_tracks[0].mod_active);
        assert!(!smps.fading);
        assert_eq!(smps.fade_level, 0);
        assert!(smps.music_playing());
    }

    #[test]
    fn psg_header_envelope_is_byte5_and_id0_is_none() {
        // PSG entry: ptr, transpose, volume, byte+4 discarded (9),
        // byte+5 envelope index 1. Envelope id 1 = [0, 6, $80 hold];
        // a bogus id-0 envelope must never be looked up.
        let stream_start = 6 + 6;
        let stream: [u8; 3] = [0xBA, 60, 0xF2];
        let voice_start = stream_start + stream.len();
        let build = |env_index: u8| -> Vec<u8> {
            let mut song: Vec<u8> = Vec::new();
            song.extend_from_slice(&(voice_start as u16).to_be_bytes());
            song.push(0); // FM count
            song.push(1); // PSG count
            song.push(1); // divider
            song.push(255); // tempo
            song.extend_from_slice(&(stream_start as u16).to_be_bytes());
            song.push(0); // transpose
            song.push(2); // volume
            song.push(9); // byte+4: discarded
            song.push(env_index); // byte+5: envelope index
            song.extend_from_slice(&stream);
            song.extend_from_slice(&DEFAULT_VOICE);
            song
        };
        let mut smps = Smps::new();
        let mut ym = Ym2612::new();
        let mut psg = Psg::new();
        smps.set_psg_envelope(0, vec![9, 9, 9]);
        smps.set_psg_envelope(1, vec![0, 6, 0x80]);
        smps.play_music(&build(1)).unwrap();
        assert_eq!(smps.music_tracks[0].env_index, 1);
        assert_eq!(smps.music_tracks[0].detune, 0);
        for _ in 0..6 {
            smps.update_frame(&mut ym, &mut psg);
        }
        // Advanced 0 -> 6, then $80 holds at 6.
        assert_eq!(smps.music_tracks[0].env_offset, 6);
        assert_eq!(smps.music_tracks[0].env_pos, 1);

        let mut smps2 = Smps::new();
        smps2.set_psg_envelope(0, vec![9, 9, 9]);
        smps2.play_music(&build(0)).unwrap();
        for _ in 0..6 {
            smps2.update_frame(&mut ym, &mut psg);
        }
        assert_eq!(smps2.music_tracks[0].env_offset, 0);
    }

    #[test]
    fn e4_restores_saved_song_with_fade_in() {
        let mut smps = Smps::new();
        let mut ym = Ym2612::new();
        let mut psg = Psg::new();
        let level = fm_song(3, &[0xBA, 127, 0xF2]);
        smps.play_music_with_id(&level, 0x81).unwrap();
        for _ in 0..5 {
            smps.update_frame(&mut ym, &mut psg);
        }
        // Extra-life jingle: short note then E4 (0 params; the
        // bytes after it must not be consumed as parameters).
        let jingle = fm_song(5, &[0xC6, 2, 0xE4, 0xBA, 60, 0xF2]);
        smps.play_music_with_id(&jingle, 0x88).unwrap();
        assert_eq!(smps.song_id(), 0x88);
        for _ in 0..4 {
            smps.update_frame(&mut ym, &mut psg);
        }
        assert_eq!(smps.song_id(), 0x81); // level song resumed
        assert!(smps.music_playing());
        assert!(smps.fading && smps.fade_in);
        assert!(smps.fade_level > 0 && smps.fade_level <= 40);
        // Fade-in completes: 40 steps x 3 frames.
        for _ in 0..130 {
            smps.update_frame(&mut ym, &mut psg);
        }
        assert!(!smps.fading);
        assert_eq!(smps.fade_level, 0);
    }

    // One-channel FM SFX (real header format), A5 60 ticks.
    fn fm_sfx() -> Vec<u8> {
        let stream_start = 4 + 6;
        let voice_start = stream_start + 5;
        let mut sfx: Vec<u8> = Vec::new();
        sfx.extend_from_slice(&(voice_start as u16).to_be_bytes());
        sfx.push(1); // divider
        sfx.push(1); // channel count
        sfx.push(0x80);
        sfx.push(0); // channel id FM1
        sfx.extend_from_slice(&(stream_start as u16).to_be_bytes());
        sfx.extend_from_slice(&[0, 0, 0xEF, 0x00, 0xC6, 60, 0xF2]);
        sfx.extend_from_slice(&DEFAULT_VOICE);
        sfx
    }

    #[test]
    fn fade_out_steps_psg_att_and_kills_sfx_v170() {
        // ROM $724E6/$72524 (v170 lane C): fade kills SFX +
        // DAC, clears speedup, PSG att +1 per 4f step (not
        // /4), PSG track stops at volume+fade >= 16, FM TL
        // +39 by f156, stop-all at f160, SFX refused while
        // fading.
        let mut smps = Smps::new();
        let mut ym = Ym2612::new();
        let mut psg = Psg::new();
        smps.play_music(&synthetic_song()).unwrap(); // FM vol 0, PSG vol 2
        for _ in 0..5 {
            smps.update_frame(&mut ym, &mut psg);
        }
        assert_eq!(psg.attenuation(0), 2);
        smps.play_sfx(&fm_sfx(), 10).unwrap();
        assert!(smps.sfx_playing());
        smps.set_speedup(true);
        smps.dac_active = true;
        smps.fade_out_music();
        assert!(!smps.sfx_playing(), "fade must kill SFX at start");
        assert!(!smps.dac_active, "fade must kill DAC");
        assert!(!smps.speedup(), "fade clears speedup flag");
        assert!(smps.fading());
        // SFX loads refused while fading.
        smps.play_sfx(&fm_sfx(), 10).unwrap();
        assert!(!smps.sfx_playing());
        // First step frame 4: PSG att 2+1, FM carrier TL 1.
        for _ in 0..4 {
            smps.update_frame(&mut ym, &mut psg);
        }
        assert_eq!(smps.fade_level, 1);
        assert_eq!(psg.attenuation(0), 3);
        assert_eq!(ym.tl(0, 3), 1);
        assert!(smps.sfx_tracks.is_empty());
        for _ in 0..4 {
            smps.update_frame(&mut ym, &mut psg);
        }
        assert_eq!(psg.attenuation(0), 4);
        // PSG vol 2 stops at fade level 14 (frame 56).
        for _ in 0..48 {
            smps.update_frame(&mut ym, &mut psg);
        }
        assert_eq!(smps.fade_level, 14);
        assert!(!smps.music_tracks[1].playing, "PSG track stops >= $10");
        assert_eq!(psg.attenuation(0), 15);
        assert!(smps.music_tracks[0].playing, "FM still fading");
        // Frame 156: level 39, FM TL +39; frame 160 stop.
        for _ in 0..100 {
            smps.update_frame(&mut ym, &mut psg);
        }
        assert_eq!(smps.fade_level, 39);
        assert_eq!(ym.tl(0, 3), 39);
        assert!(smps.music_playing());
        for _ in 0..4 {
            smps.update_frame(&mut ym, &mut psg);
        }
        assert!(!smps.music_playing(), "40th step is stop-all");
        assert!(!smps.fading());
    }

    #[test]
    fn e4_no_freq_rewrite_psg_keyed_off_first_step_next_frame_v170() {
        // ROM $72B14 (v170 lane C): voice-only FM reload,
        // rest bit set, no freq rewrite / key-on, PSG
        // keyed off silent until volume+fade < 16, first
        // fade-in step next frame then every 3f.
        let mut smps = Smps::new();
        let mut ym = Ym2612::new();
        let mut psg = Psg::new();
        smps.play_music_with_id(&synthetic_song(), 0x81).unwrap();
        for _ in 0..5 {
            smps.update_frame(&mut ym, &mut psg);
        }
        let psg_period = psg.period(0);
        assert_eq!(psg.attenuation(0), 2);
        // Jingle: FM A5 (different pitch) 2 ticks, then E4.
        let jingle = fm_song(255, &[0xC6, 2, 0xE4]);
        smps.play_music_with_id(&jingle, 0x88).unwrap();
        // SFX refused while snapshot held.
        smps.play_sfx(&fm_sfx(), 10).unwrap();
        assert!(!smps.sfx_playing());
        smps.update_frame(&mut ym, &mut psg); // jingle note starts
        let jingle_freq = ym.fnum_block(0);
        let jingle_key = ym.key_on(0, 3);
        assert!(jingle_key);
        let mut guard = 0;
        while smps.song_id() != 0x81 && guard < 10 {
            smps.update_frame(&mut ym, &mut psg);
            guard += 1;
        }
        assert_eq!(smps.song_id(), 0x81);
        assert!(smps.fading() && smps.fade_in);
        assert_eq!(smps.fade_level, 40);
        // No freq rewrite, no key change, rest bit set.
        assert_eq!(ym.fnum_block(0), jingle_freq);
        assert_eq!(ym.key_on(0, 3), jingle_key);
        assert!(smps.music_tracks[0].rest_block);
        // PSG keyed off, period untouched.
        assert_eq!(psg.attenuation(0), 15);
        assert_eq!(psg.period(0), psg_period);
        // SFX refused during fade-in.
        smps.play_sfx(&fm_sfx(), 10).unwrap();
        assert!(!smps.sfx_playing());
        // First fade step next frame, then every 3f.
        smps.update_frame(&mut ym, &mut psg);
        assert_eq!(smps.fade_level, 39);
        smps.update_frame(&mut ym, &mut psg);
        smps.update_frame(&mut ym, &mut psg);
        assert_eq!(smps.fade_level, 39);
        smps.update_frame(&mut ym, &mut psg);
        assert_eq!(smps.fade_level, 38);
        // PSG vol 2: att 15 while level >= 13, att 14 at
        // level 12 (step 28, frame 82 after restore; we
        // are at frame 4, level 38).
        for _ in 0..75 {
            smps.update_frame(&mut ym, &mut psg);
        }
        assert_eq!(psg.attenuation(0), 15);
        for _ in 0..3 {
            smps.update_frame(&mut ym, &mut psg);
        }
        assert_eq!(smps.fade_level, 12);
        assert_eq!(psg.attenuation(0), 14);
        // Fade-in ends at full volume (step 40, frame 118).
        for _ in 0..40 {
            smps.update_frame(&mut ym, &mut psg);
        }
        assert!(!smps.fading());
        assert_eq!(smps.fade_level, 0);
        assert_eq!(psg.attenuation(0), 2);
    }

    #[test]
    fn e4_interrupted_fade_in_ends_at_full_volume_v170() {
        // Second extra life during fade-in: snapshot ROM
        // volumes already carry the remaining offset and
        // E4 adds 40 - steps-remaining, so the resumed
        // song ends at base volume (guest offset 40 -> 0).
        let mut smps = Smps::new();
        let mut ym = Ym2612::new();
        let mut psg = Psg::new();
        let level = fm_song(255, &[0xBA, 127, 0xF2]);
        smps.play_music_with_id(&level, 0x81).unwrap();
        for _ in 0..5 {
            smps.update_frame(&mut ym, &mut psg);
        }
        let jingle = fm_song(255, &[0xC6, 2, 0xE4]);
        smps.play_music_with_id(&jingle, 0x88).unwrap();
        let mut guard = 0;
        while smps.song_id() != 0x81 && guard < 10 {
            smps.update_frame(&mut ym, &mut psg);
            guard += 1;
        }
        assert!(smps.fading());
        for _ in 0..10 {
            smps.update_frame(&mut ym, &mut psg);
        }
        assert!(smps.fade_level < 40 && smps.fade_level > 0);
        smps.play_music_with_id(&jingle, 0x88).unwrap();
        guard = 0;
        while smps.song_id() != 0x81 && guard < 10 {
            smps.update_frame(&mut ym, &mut psg);
            guard += 1;
        }
        assert_eq!(smps.fade_level, 40);
        for _ in 0..130 {
            smps.update_frame(&mut ym, &mut psg);
        }
        assert!(!smps.fading());
        assert_eq!(smps.fade_level, 0);
    }

    #[test]
    fn stop_all_kills_music_and_sfx_v170() {
        // ROM $E4 $7259E (Sega/title/ending init).
        let mut smps = Smps::new();
        let mut ym = Ym2612::new();
        let mut psg = Psg::new();
        smps.play_music(&synthetic_song()).unwrap();
        for _ in 0..5 {
            smps.update_frame(&mut ym, &mut psg);
        }
        smps.play_sfx(&fm_sfx(), 10).unwrap();
        assert!(smps.music_playing() && smps.sfx_playing());
        smps.stop_all();
        assert!(!smps.music_playing() && !smps.sfx_playing());
        smps.update_frame(&mut ym, &mut psg);
        assert!(smps.music_tracks.is_empty());
        assert!(smps.sfx_tracks.is_empty());
        assert_eq!(psg.attenuation(0), 15);
    }
}

// --- dev-tools Clone impls (Task B planner) ---
// Manual impls (no derive in the guest), cfg-gated:
// the shipped guest build never enables dev-tools,
// so these do not exist in the package. They let the
// dev harness clone engine state for lookahead search.
#[cfg(feature = "dev-tools")]
impl Clone for Track {
    fn clone(&self) -> Track {
        clone_track(self)
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for Smps {
    fn clone(&self) -> Smps {
        Smps {
            music_tracks: self.music_tracks.clone(),
            sfx_tracks: self.sfx_tracks.clone(),
            music_playing: self.music_playing.clone(),
            sfx_playing: self.sfx_playing.clone(),
            sfx_priority: self.sfx_priority.clone(),
            tempo: self.tempo.clone(),
            tempo_counter: self.tempo_counter.clone(),
            normal_tempo: self.normal_tempo.clone(),
            song_id: self.song_id.clone(),
            speedup: self.speedup.clone(),
            saved: self.saved.as_ref().map(clone_saved),
            restore_pending: self.restore_pending.clone(),
            push_sfx_lock: self.push_sfx_lock.clone(),
            pending_silence_music: self.pending_silence_music.clone(),
            pending_silence_sfx: self.pending_silence_sfx.clone(),
            pending_dac_silence: self.pending_dac_silence.clone(),
            last_overridden: self.last_overridden.clone(),
            music_voice_table: self.music_voice_table.clone(),
            sfx_voice_bank: self.sfx_voice_bank.clone(),
            psg_envelopes: self.psg_envelopes.clone(),
            dac_samples: self.dac_samples.clone(),
            dac_data: self.dac_data.clone(),
            dac_pos: self.dac_pos.clone(),
            dac_rate: self.dac_rate.clone(),
            dac_active: self.dac_active.clone(),
            fading: self.fading.clone(),
            fade_in: self.fade_in.clone(),
            fade_level: self.fade_level.clone(),
            fade_steps_left: self.fade_steps_left.clone(),
            fade_counter: self.fade_counter.clone(),
            comm: self.comm.clone(),
        }
    }
}
