// ym2612.rs -- Yamaha YM2612 (OPN2) FM synthesis, original Rust reimplementation.
//
// What this is: a register-level model of the YM2612 as used in the Sega
// Genesis / Mega Drive, written from documented hardware behaviour (register
// map, operator slot permutation, algorithms, envelope stages, LFO, DAC
// channel). It is not a translation of any emulator or driver source, and it
// does not emulate a CPU.
//
// Documented behaviour relied on (verified via web references, 2026-12-21):
//   * 6 FM channels x 4 sine operators, 8 algorithms, operator-1 feedback.
//   * Operator register slots are permuted: register bits 2-3 select
//     op1, op3, op2, op4 (in that order) for registers 0x30-0x9F.
//   * Tone frequency = fnum * 2^(block-1) * clock / 144 / 2^20 Hz, with the
//     NTSC clock 7,670,454 Hz (chip sample rate = clock/144 ~= 53.3 kHz).
//   * Register groups: 0x28 key on/off, 0x2A DAC sample, 0x2B DAC enable,
//     0x30 DT/MUL, 0x40 TL, 0x50 RS/AR, 0x60 AM/D1R, 0x70 D2R, 0x80 SL/RR,
//     0x90 SSG-EG, 0xA0/A4 frequency, 0xB0 feedback/algorithm,
//     0xB4 pan/AMS/FMS, 0x22 LFO enable/rate.
//   * LFO rates approx. 3.98, 5.56, 6.02, 6.37, 6.88, 9.63, 48.1, 72.2 Hz.
//   * TL steps are 0.75 dB; SL steps are 3 dB; envelope range ~96 dB.
//
// Honest caveats:
//   * Envelope rates use hardware-like exponential/linear curves calibrated
//     to the documented rate ordering, not cycle-exact EG increment tables.
//     // UNVERIFIED: exact per-rate EG increment table and key-code scaling.
//   * SSG-EG (0x90-0x9F) registers are stored but the SSG envelope shapes
//     are NOT implemented; operators behave as plain ADSR. Sonic 1 voices
//     do not rely on SSG-EG.
//   * Channel-3 special mode (0x27 mode bits, per-operator frequencies in
//     0xA8-0xAE) is implemented in basic form (per-operator fnum/block).
//   * Timers (0x24-0x27) are stored only; read_status() always returns 0
//     (no busy flag, no timer overflow). The DAC ladder distortion and
//     other analogue quirks are not modelled.
//   * Output scale: one full-scale carrier contributes +/-6000 to the i32
//     accumulator, so a 4-carrier channel peaks near +/-24000 before the
//     caller's final mix/clip stage.

const CLOCK_HZ: f64 = 7_670_454.0;
const SINE_LEN: usize = 1024;
const OUT_SCALE: f32 = 6000.0;

// Envelope states.
const EG_OFF: u8 = 0;
const EG_ATTACK: u8 = 1;
const EG_DECAY1: u8 = 2;
const EG_DECAY2: u8 = 3;
const EG_RELEASE: u8 = 4;

struct Operator {
    dt: u8,    // detune 0-7
    mul: u8,   // frequency multiple 0-15 (0 means x0.5)
    tl: u8,    // total level 0-127 (0.75 dB steps)
    rs: u8,    // rate scaling 0-3
    ar: u8,    // attack rate 0-31
    am: bool,  // LFO amplitude modulation enable
    d1r: u8,   // decay-1 rate 0-31
    d2r: u8,   // decay-2 rate 0-31
    sl: u8,    // sustain level 0-15 (3 dB steps)
    rr: u8,    // release rate 0-15
    ssg: u8,   // SSG-EG register value (stored, shapes not implemented)
    phase: f64, // cycles, 0.0..1.0
    att: f32,  // envelope attenuation, 0 = loudest, 1023 = silent (~96 dB)
    eg: u8,
    key_on: bool,
    prev_out: f32, // previous output, for operator-1 feedback
    prev2_out: f32,
}

impl Operator {
    fn new() -> Operator {
        Operator {
            dt: 0, mul: 1, tl: 127, rs: 0, ar: 0, am: false, d1r: 0, d2r: 0,
            sl: 15, rr: 0, ssg: 0, phase: 0.0, att: 1023.0, eg: EG_OFF,
            key_on: false, prev_out: 0.0, prev2_out: 0.0,
        }
    }
}

struct Channel {
    ops: [Operator; 4], // logical op1..op4 (index 0..3)
    algorithm: u8,
    feedback: u8,
    pan_l: bool,
    pan_r: bool,
    ams: u8,
    fms: u8,
    fnum: u16,
    block: u8,
    // Channel-3 special mode per-operator frequency (logical op order).
    op_fnum: [u16; 4],
    op_block: [u8; 4],
}

impl Channel {
    fn new() -> Channel {
        Channel {
            ops: [Operator::new(), Operator::new(), Operator::new(), Operator::new()],
            algorithm: 0, feedback: 0, pan_l: true, pan_r: true, ams: 0, fms: 0,
            fnum: 0, block: 0, op_fnum: [0; 4], op_block: [0; 4],
        }
    }
    fn reset(&mut self) {
        *self = Channel::new();
    }
    fn base_freq(&self) -> f64 {
        freq_from_fnum_block(self.fnum, self.block)
    }
}

fn freq_from_fnum_block(fnum: u16, block: u8) -> f64 {
    // f = fnum * 2^(block-1) * clock / 144 / 2^20
    let scale = CLOCK_HZ / 144.0 / 1_048_576.0;
    (fnum as f64) * ((1u32 << block) as f64) * 0.5 * scale
}

// Register slot (bits 2-3 of 0x30-0x9F) -> logical operator index.
// Hardware order is op1, op3, op2, op4.
fn slot_to_op(slot: usize) -> usize {
    match slot & 3 {
        0 => 0, // op1
        1 => 2, // op3
        2 => 1, // op2
        _ => 3, // op4
    }
}

pub struct Ym2612 {
    channels: [Channel; 6],
    sine: Vec<f32>,
    lfo_enable: bool,
    lfo_rate: u8,
    lfo_phase: f64, // cycles
    dac_enable: bool,
    dac_sample: u8,
    ch3_mode: u8, // 0x27 bits 6-7
    timer_regs: [u8; 4], // 0x24-0x27 stored only
}

impl Ym2612 {
    // Empty synth for dev_fast planner clones: register
    // writes still land, but synthesis (which reads the
    // sine table) is skipped in that mode, so building
    // the table per clone would be wasted work. Never
    // use for audible output.
    pub fn new_empty() -> Ym2612 {
        Ym2612 {
            channels: [
                Channel::new(), Channel::new(), Channel::new(),
                Channel::new(), Channel::new(), Channel::new(),
            ],
            sine: Vec::new(),
            lfo_enable: false,
            lfo_rate: 0,
            lfo_phase: 0.0,
            dac_enable: false,
            dac_sample: 128,
            ch3_mode: 0,
            timer_regs: [0; 4],
        }
    }

    pub fn new() -> Ym2612 {
        let mut sine = Vec::with_capacity(SINE_LEN);
        for i in 0..SINE_LEN {
            let a = (i as f64) * 2.0 * core::f64::consts::PI / (SINE_LEN as f64);
            sine.push(a.sin() as f32);
        }
        Ym2612 {
            channels: [
                Channel::new(), Channel::new(), Channel::new(),
                Channel::new(), Channel::new(), Channel::new(),
            ],
            sine,
            lfo_enable: false,
            lfo_rate: 0,
            lfo_phase: 0.0,
            dac_enable: false,
            dac_sample: 128,
            ch3_mode: 0,
            timer_regs: [0; 4],
        }
    }

    pub fn reset(&mut self) {
        for ch in self.channels.iter_mut() {
            ch.reset();
        }
        self.lfo_enable = false;
        self.lfo_rate = 0;
        self.lfo_phase = 0.0;
        self.dac_enable = false;
        self.dac_sample = 128;
        self.ch3_mode = 0;
        self.timer_regs = [0; 4];
    }

    /// Status register. Timers/busy are not modelled: always 0.
    pub fn read_status(&self) -> u8 {
        0
    }

    /// Channel frequency registers (fnum, block), for
    /// sequencer pin tests (E4 no-rekey evidence).
    pub fn fnum_block(&self, ch: usize) -> (u16, u8) {
        let c = &self.channels[ch.min(5)];
        (c.fnum, c.block)
    }

    /// Operator TL register value (logical op order).
    pub fn tl(&self, ch: usize, op: usize) -> u8 {
        self.channels[ch.min(5)].ops[op.min(3)].tl
    }

    /// Operator key-on state (logical op order).
    pub fn key_on(&self, ch: usize, op: usize) -> bool {
        self.channels[ch.min(5)].ops[op.min(3)].key_on
    }

    /// Hardware-style register write. `port` 0 = channels 1-3 + global,
    /// `port` 1 = channels 4-6. Invalid addresses are ignored.
    pub fn write(&mut self, port: u8, reg: u8, value: u8) {
        let part = if port == 0 { 0usize } else { 3usize };
        match reg {
            0x22 => {
                if port == 0 {
                    self.lfo_enable = value & 0x08 != 0;
                    self.lfo_rate = value & 0x07;
                }
            }
            0x24..=0x27 => {
                if port == 0 {
                    self.timer_regs[(reg - 0x24) as usize] = value;
                    if reg == 0x27 {
                        self.ch3_mode = (value >> 6) & 0x03;
                    }
                }
            }
            0x28 => {
                if port == 0 {
                    self.key_write(value);
                }
            }
            0x2A => {
                if port == 0 {
                    self.dac_sample = value;
                }
            }
            0x2B => {
                if port == 0 {
                    self.dac_enable = value & 0x80 != 0;
                }
            }
            0x30..=0x9F => {
                let chan_idx = (reg & 0x03) as usize;
                if chan_idx == 3 {
                    return; // invalid channel bits
                }
                let slot = ((reg >> 2) & 0x03) as usize;
                let op_idx = slot_to_op(slot);
                let op = &mut self.channels[part + chan_idx].ops[op_idx];
                match reg & 0xF0 {
                    0x30 => {
                        op.dt = (value >> 4) & 0x07;
                        op.mul = value & 0x0F;
                    }
                    0x40 => op.tl = value & 0x7F,
                    0x50 => {
                        op.rs = (value >> 6) & 0x03;
                        op.ar = value & 0x1F;
                    }
                    0x60 => {
                        op.am = value & 0x80 != 0;
                        op.d1r = value & 0x1F;
                    }
                    0x70 => op.d2r = value & 0x1F,
                    0x80 => {
                        op.sl = (value >> 4) & 0x0F;
                        op.rr = value & 0x0F;
                    }
                    0x90 => op.ssg = value & 0x0F,
                    _ => {}
                }
            }
            0xA0..=0xA2 => {
                let c = &mut self.channels[part + (reg - 0xA0) as usize];
                c.fnum = (c.fnum & 0x0700) | (value as u16);
            }
            0xA4..=0xA6 => {
                let c = &mut self.channels[part + (reg - 0xA4) as usize];
                c.block = (value >> 3) & 0x07;
                c.fnum = (c.fnum & 0x00FF) | (((value & 0x07) as u16) << 8);
            }
            // Channel-3 special-mode per-operator frequencies (port 0 only).
            // 0xA8-0xAA low bytes, 0xAC-0xAE high bytes; slot order op1/op3/op2
            // (op4 uses the normal channel frequency). Basic support.
            0xA8..=0xAA => {
                if port == 0 {
                    let op_idx = slot_to_op((reg - 0xA8) as usize);
                    let c = &mut self.channels[2];
                    c.op_fnum[op_idx] = (c.op_fnum[op_idx] & 0x0700) | (value as u16);
                }
            }
            0xAC..=0xAE => {
                if port == 0 {
                    let op_idx = slot_to_op((reg - 0xAC) as usize);
                    let c = &mut self.channels[2];
                    c.op_block[op_idx] = (value >> 3) & 0x07;
                    c.op_fnum[op_idx] =
                        (c.op_fnum[op_idx] & 0x00FF) | (((value & 0x07) as u16) << 8);
                }
            }
            0xB0..=0xB2 => {
                let c = &mut self.channels[part + (reg - 0xB0) as usize];
                c.feedback = (value >> 3) & 0x07;
                c.algorithm = value & 0x07;
            }
            0xB4..=0xB6 => {
                let c = &mut self.channels[part + (reg - 0xB4) as usize];
                c.pan_l = value & 0x80 != 0;
                c.pan_r = value & 0x40 != 0;
                c.ams = (value >> 4) & 0x03;
                c.fms = value & 0x07;
            }
            _ => {}
        }
    }

    fn key_write(&mut self, value: u8) {
        // Low bits select channel: 0,1,2 = ch1-3; 4,5,6 = ch4-6.
        let sel = value & 0x07;
        let chan_idx = match sel {
            0 => 0usize,
            1 => 1,
            2 => 2,
            4 => 3,
            5 => 4,
            6 => 5,
            _ => return,
        };
        let mask = (value >> 4) & 0x0F;
        for op_idx in 0..4 {
            let on = mask & (1u8 << op_idx) != 0;
            let op = &mut self.channels[chan_idx].ops[op_idx];
            if on && !op.key_on {
                op.key_on = true;
                op.phase = 0.0;
                op.prev_out = 0.0;
                op.prev2_out = 0.0;
                op.eg = EG_ATTACK;
                if op.ar >= 31 {
                    op.att = 0.0;
                    op.eg = EG_DECAY1;
                }
            } else if !on && op.key_on {
                op.key_on = false;
                if op.eg != EG_OFF {
                    op.eg = EG_RELEASE;
                }
            }
        }
    }

    fn sine_at(&self, phase_cycles: f64) -> f32 {
        let mut p = phase_cycles - phase_cycles.floor();
        if p < 0.0 {
            p += 1.0;
        }
        let idx = ((p * (SINE_LEN as f64)) as usize) & (SINE_LEN - 1);
        self.sine[idx]
    }

    /// Mix additively into an interleaved stereo i32 buffer (L,R,L,R,...).
    pub fn render_into(&mut self, buf: &mut [i32], sample_rate: u32) {
        if sample_rate == 0 {
            return;
        }
        let sr = sample_rate as f64;
        let frames = buf.len() / 2;
        let lfo_rates: [f64; 8] = [3.98, 5.56, 6.02, 6.37, 6.88, 9.63, 48.1, 72.2];
        // AMS depth in dB and FMS depth in cents (documented approximations).
        // UNVERIFIED: exact AMS/FMS depth tables.
        let ams_db: [f32; 4] = [0.0, 1.4, 5.9, 11.8];
        let fms_cents: [f64; 8] = [0.0, 3.4, 6.7, 10.0, 14.0, 20.0, 40.0, 80.0];

        for frame in 0..frames {
            // LFO value in -1..1 (triangle-ish; hardware is a stepped triangle).
            let lfo_val: f32 = if self.lfo_enable {
                let p = self.lfo_phase - self.lfo_phase.floor();
                if p < 0.5 { (p * 4.0 - 1.0) as f32 } else { (3.0 - p * 4.0) as f32 }
            } else {
                0.0
            };
            if self.lfo_enable {
                self.lfo_phase += lfo_rates[self.lfo_rate as usize] / sr;
                if self.lfo_phase >= 1.0 {
                    self.lfo_phase -= self.lfo_phase.floor();
                }
            }

            let mut out_l: f32 = 0.0;
            let mut out_r: f32 = 0.0;

            for chan_idx in 0..6 {
                // DAC replaces FM channel 6 when enabled.
                if chan_idx == 5 && self.dac_enable {
                    let v = ((self.dac_sample as f32) - 128.0) / 128.0;
                    let (pl, pr) = {
                        let c = &self.channels[5];
                        (c.pan_l, c.pan_r)
                    };
                    if pl { out_l += v * OUT_SCALE * 2.0; }
                    if pr { out_r += v * OUT_SCALE * 2.0; }
                    continue;
                }

                let (alg, fb, pan_l, pan_r, ams, fms, base_freq) = {
                    let c = &self.channels[chan_idx];
                    (c.algorithm, c.feedback, c.pan_l, c.pan_r, c.ams, c.fms, c.base_freq())
                };
                if !pan_l && !pan_r {
                    // Still advance envelopes/phases below via op loop; skip mix.
                }
                let fms_factor = if self.lfo_enable && fms > 0 {
                    let cents = fms_cents[fms as usize] * (lfo_val as f64);
                    (2.0f64).powf(cents / 1200.0)
                } else {
                    1.0
                };

                // Compute operator outputs. Modulation is applied as phase
                // offset in cycles; a full-scale modulator shifts the carrier
                // by up to ~0.75 cycle (hardware-like modulation index).
                // UNVERIFIED: exact hardware phase-modulation scaling.
                let mut op_out = [0.0f32; 4];
                for op_idx in 0..4 {
                    // Frequency for this operator.
                    let freq = {
                        let c = &self.channels[chan_idx];
                        let bf = if chan_idx == 2 && self.ch3_mode != 0 && op_idx != 3 {
                            freq_from_fnum_block(c.op_fnum[op_idx], c.op_block[op_idx])
                        } else {
                            base_freq
                        };
                        let op = &c.ops[op_idx];
                        let mul = if op.mul == 0 { 0.5 } else { op.mul as f64 };
                        // Detune: small signed offset, magnitude grows with dt.
                        // UNVERIFIED: exact detune table (key-code dependent).
                        let dt_mag = (op.dt & 0x03) as f64;
                        let dt_sign = if op.dt & 0x04 != 0 { -1.0 } else { 1.0 };
                        let dt_factor = 1.0 + dt_sign * dt_mag * 0.0012;
                        bf * mul * dt_factor * fms_factor
                    };

                    // Envelope update + amplitude.
                    let amp = {
                        let c = &mut self.channels[chan_idx];
                        let op = &mut c.ops[op_idx];
                        update_envelope(op, base_freq, sample_rate);
                        let mut att = op.att + (op.tl as f32) * 8.0;
                        if self.lfo_enable && op.am && ams > 0 {
                            // AMS: attenuation wobble, depth in dB -> att units
                            // (64 att units = 6 dB, so ~10.67 units per dB).
                            att += ams_db[ams as usize] * 10.667 * (0.5 - 0.5 * lfo_val);
                        }
                        if att >= 1023.0 {
                            0.0
                        } else {
                            (2.0f32).powf(-att / 64.0)
                        }
                    };

                    // Phase modulation input depends on algorithm routing;
                    // operators are evaluated op1..op4, which is valid for
                    // every algorithm's dependency order.
                    let mod_in: f32 = match alg {
                        0 => match op_idx { 0 => 0.0, 1 => op_out[0], 2 => op_out[1], _ => op_out[2] },
                        1 => match op_idx { 0 => 0.0, 1 => 0.0, 2 => op_out[0] + op_out[1], _ => op_out[2] },
                        2 => match op_idx { 0 => 0.0, 1 => 0.0, 2 => op_out[1], _ => op_out[0] + op_out[2] },
                        3 => match op_idx { 0 => 0.0, 1 => op_out[0], 2 => 0.0, _ => op_out[1] + op_out[2] },
                        4 => match op_idx { 0 => 0.0, 1 => op_out[0], 2 => 0.0, _ => op_out[2] },
                        5 => match op_idx { 0 => 0.0, _ => op_out[0] },
                        6 => match op_idx { 0 => 0.0, 1 => op_out[0], _ => 0.0 },
                        _ => 0.0, // algorithm 7: all carriers
                    };

                    let phase = {
                        let op = &mut self.channels[chan_idx].ops[op_idx];
                        op.phase += freq / sr;
                        if op.phase >= 1.0 {
                            op.phase -= op.phase.floor();
                        }
                        let mut ph = op.phase + (mod_in as f64) * 0.75;
                        if op_idx == 0 && fb > 0 {
                            // Feedback: average of previous two outputs,
                            // scaled by 2^(fb-8) cycles.
                            let fb_scale = ((1u32 << fb) as f64) / 256.0;
                            ph += ((op.prev_out + op.prev2_out) * 0.5) as f64 * fb_scale;
                        }
                        ph
                    };
                    let v = self.sine_at(phase) * amp;
                    op_out[op_idx] = v;
                    let op = &mut self.channels[chan_idx].ops[op_idx];
                    op.prev2_out = op.prev_out;
                    op.prev_out = v;
                }

                let carriers: f32 = match alg {
                    0 | 1 | 2 | 3 => op_out[3],
                    4 => op_out[1] + op_out[3],
                    5 | 6 => op_out[1] + op_out[2] + op_out[3],
                    _ => op_out[0] + op_out[1] + op_out[2] + op_out[3],
                };
                if pan_l { out_l += carriers * OUT_SCALE; }
                if pan_r { out_r += carriers * OUT_SCALE; }
            }

            buf[frame * 2] = buf[frame * 2].saturating_add(out_l as i32);
            buf[frame * 2 + 1] = buf[frame * 2 + 1].saturating_add(out_r as i32);
        }
    }
}

// Envelope: attenuation-domain ADSR. Attack is exponential (attenuation
// falls proportionally to itself, as on hardware); decay/sustain/release
// increase attenuation linearly. Rate 0 means "never moves" for decay
// stages and "never attacks" for attack, matching documented behaviour.
fn update_envelope(op: &mut Operator, base_freq: f64, sample_rate: u32) {
    if op.eg == EG_OFF {
        return;
    }
    let sr = sample_rate as f32;
    // Key-code / rate-scaling approximation: higher notes and higher RS
    // make the envelope faster. UNVERIFIED: exact key-code derivation.
    // Dead for Sonic: RS=0 in every operator of every voice (128-voice
    // census, v171 lane C), so rs_boost is identically 0 in this game;
    // EG/DT/PM tables remain UNVERIFIED without hardware capture.
    let key_code = if base_freq > 1.0 {
        ((base_freq.log2() - 4.0) * 4.0).clamp(0.0, 31.0)
    } else {
        0.0
    };
    let rs_boost = (op.rs as f32) * (key_code as f32) / 8.0;

    match op.eg {
        EG_ATTACK => {
            if op.ar == 0 {
                return; // never attacks
            }
            if op.ar >= 31 {
                op.att = 0.0;
                op.eg = EG_DECAY1;
                return;
            }
            let rate = (op.ar as f32) + rs_boost;
            // Exponential approach: coefficient per second grows with rate.
            let coeff = 8.0 * (2.0f32).powf((rate - 16.0) / 2.0);
            op.att -= op.att * (coeff / sr).min(1.0) + (coeff * 4.0 / sr);
            if op.att <= 0.0 {
                op.att = 0.0;
                op.eg = EG_DECAY1;
            }
        }
        EG_DECAY1 => {
            let sl_att = if op.sl >= 15 { 1023.0 } else { (op.sl as f32) * 32.0 };
            if op.att >= sl_att {
                op.att = sl_att;
                op.eg = EG_DECAY2;
                return;
            }
            op.att += decay_inc(op.d1r, rs_boost) / sr;
            if op.att >= sl_att {
                op.att = sl_att;
                op.eg = EG_DECAY2;
            }
        }
        EG_DECAY2 => {
            op.att += decay_inc(op.d2r, rs_boost) / sr;
            if op.att >= 1023.0 {
                op.att = 1023.0;
                // Stay in decay2 while key held (silent); release on key-off.
            }
        }
        EG_RELEASE => {
            // RR is 4-bit; effective rate is 2*RR+1 on hardware.
            let eff = (op.rr as u32) * 2 + 1;
            op.att += decay_inc(eff.min(31) as u8, rs_boost) / sr;
            if op.att >= 1023.0 {
                op.att = 1023.0;
                op.eg = EG_OFF;
            }
        }
        _ => {}
    }
}

// Attenuation units per second for a 5-bit decay rate. Rate 0 = frozen.
// Calibrated so mid rates decay over ~0.1-2 s and rate 31 is near-instant,
// matching the documented ordering (every few rate steps halve the time).
fn decay_inc(rate: u8, rs_boost: f32) -> f32 {
    if rate == 0 {
        return 0.0;
    }
    let r = (rate as f32) + rs_boost;
    24.0 * (2.0f32).powf((r - 10.0) / 1.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Program channel 1 as algorithm 7 with only op4 audible (TL 0),
    // fast attack, no decay (SL 0, D1R/D2R 0), moderate release.
    fn setup_sine(ym: &mut Ym2612, fnum: u16, block: u8, pan: u8) {
        // DT/MUL = x1 for all operator slots.
        for slot in 0..4u8 {
            ym.write(0, 0x30 + slot * 4, 0x01);
        }
        // TL: slots op1,op3,op2 silent; op4 (slot 3) loud.
        ym.write(0, 0x40, 0x7F);
        ym.write(0, 0x44, 0x7F);
        ym.write(0, 0x48, 0x7F);
        ym.write(0, 0x4C, 0x00);
        // RS/AR fast, AM/D1R 0, D2R 0, SL/RR: SL 0, RR 8.
        for slot in 0..4u8 {
            ym.write(0, 0x50 + slot * 4, 0x1F);
            ym.write(0, 0x60 + slot * 4, 0x00);
            ym.write(0, 0x70 + slot * 4, 0x00);
            ym.write(0, 0x80 + slot * 4, 0x08);
        }
        ym.write(0, 0xB0, 0x07); // algorithm 7, feedback 0
        ym.write(0, 0xB4, pan);
        ym.write(0, 0xA4, (block << 3) | ((fnum >> 8) as u8 & 0x07));
        ym.write(0, 0xA0, (fnum & 0xFF) as u8);
    }

    fn fnum_for(freq: f64, block: u8) -> u16 {
        // Invert freq = fnum * 2^(block-1) * clock/144/2^20.
        let scale = CLOCK_HZ / 144.0 / 1_048_576.0;
        (freq / (((1u32 << block) as f64) * 0.5 * scale)).round() as u16
    }

    fn zero_crossing_freq(buf: &[i32], channel: usize, sample_rate: u32) -> f64 {
        let mut crossings = 0usize;
        let mut prev = 0i32;
        let frames = buf.len() / 2;
        for i in 0..frames {
            let v = buf[i * 2 + channel];
            if prev <= 0 && v > 0 {
                crossings += 1;
            }
            if v != 0 {
                prev = v;
            }
        }
        (crossings as f64) * (sample_rate as f64) / (frames as f64)
    }

    fn peak(buf: &[i32], channel: usize) -> i32 {
        let mut p = 0i32;
        for i in 0..buf.len() / 2 {
            let v = buf[i * 2 + channel].abs();
            if v > p { p = v; }
        }
        p
    }

    #[test]
    fn sine_frequency_a440() {
        let mut ym = Ym2612::new();
        let block = 4u8;
        let fnum = fnum_for(440.0, block);
        setup_sine(&mut ym, fnum, block, 0xC0);
        ym.write(0, 0x28, 0xF0); // key on all ops, channel 1
        let mut buf = vec![0i32; 48000 * 2];
        ym.render_into(&mut buf, 48000);
        let f = zero_crossing_freq(&buf, 0, 48000);
        assert!((f - 440.0).abs() / 440.0 < 0.02, "freq {} not ~440", f);
        assert!(peak(&buf, 0) > 3000, "too quiet: {}", peak(&buf, 0));
    }

    #[test]
    fn envelope_attack_then_decay_and_release() {
        let mut ym = Ym2612::new();
        setup_sine(&mut ym, fnum_for(440.0, 4), 4, 0xC0);
        // Slower attack (AR 24) and real decay: D1R 20 to SL 8, on op4 slot.
        ym.write(0, 0x5C, 24);
        ym.write(0, 0x6C, 20);
        ym.write(0, 0x8C, 0x88); // SL 8, RR 8
        ym.write(0, 0x28, 0xF0);
        let mut early = vec![0i32; 4800 * 2]; // 0.1 s
        ym.render_into(&mut early, 48000);
        let mut late = vec![0i32; 48000 * 2]; // next 1 s
        ym.render_into(&mut late, 48000);
        let p_early = peak(&early, 0);
        let p_late = peak(&late[late.len() / 2..], 0);
        assert!(p_early > 2000, "attack did not reach peak: {}", p_early);
        assert!(p_late < p_early / 2, "did not decay: early {} late {}", p_early, p_late);
        // Release silences.
        ym.write(0, 0x28, 0x00);
        let mut rel = vec![0i32; 48000 * 2];
        ym.render_into(&mut rel, 48000);
        let tail = peak(&rel[rel.len() - 4800 * 2..], 0);
        assert!(tail < 50, "release did not silence: {}", tail);
    }

    #[test]
    fn dac_passthrough() {
        let mut ym = Ym2612::new();
        ym.write(1, 0xB6, 0xC0); // channel 6 pan both
        ym.write(0, 0x2B, 0x80); // DAC enable
        ym.write(0, 0x2A, 255); // full-scale positive
        let mut buf = vec![0i32; 100 * 2];
        ym.render_into(&mut buf, 48000);
        assert!(buf[0] > 8000 && buf[1] > 8000, "dac high missing: {} {}", buf[0], buf[1]);
        ym.write(0, 0x2A, 0); // full-scale negative
        let mut buf2 = vec![0i32; 100 * 2];
        ym.render_into(&mut buf2, 48000);
        assert!(buf2[0] < -8000, "dac low missing: {}", buf2[0]);
        ym.write(0, 0x2A, 128); // centre = silence
        let mut buf3 = vec![0i32; 100 * 2];
        ym.render_into(&mut buf3, 48000);
        assert!(peak(&buf3, 0) < 100, "dac centre not silent");
    }

    #[test]
    fn panning_left_only() {
        let mut ym = Ym2612::new();
        setup_sine(&mut ym, fnum_for(440.0, 4), 4, 0x80); // left only
        ym.write(0, 0x28, 0xF0);
        let mut buf = vec![0i32; 4800 * 2];
        ym.render_into(&mut buf, 48000);
        assert!(peak(&buf, 0) > 3000);
        assert_eq!(peak(&buf, 1), 0);
    }

    #[test]
    fn determinism() {
        let render = || {
            let mut ym = Ym2612::new();
            setup_sine(&mut ym, fnum_for(330.0, 4), 4, 0xC0);
            ym.write(0, 0xB0, 0x3F); // feedback 7, algorithm 7
            ym.write(0, 0x28, 0xF0);
            let mut buf = vec![0i32; 9600 * 2];
            ym.render_into(&mut buf, 48000);
            let mut hash: u64 = 1469598103934665603;
            for v in buf.iter() {
                hash ^= (*v as i64) as u64;
                hash = hash.wrapping_mul(1099511628211);
            }
            hash
        };
        assert_eq!(render(), render());
    }

    #[test]
    fn algorithm0_bounded_nonzero() {
        let mut ym = Ym2612::new();
        // All operators loud, algorithm 0 chain, feedback 5.
        for slot in 0..4u8 {
            ym.write(0, 0x30 + slot * 4, 0x01);
            ym.write(0, 0x40 + slot * 4, 0x10);
            ym.write(0, 0x50 + slot * 4, 0x1F);
            ym.write(0, 0x60 + slot * 4, 0x00);
            ym.write(0, 0x70 + slot * 4, 0x00);
            ym.write(0, 0x80 + slot * 4, 0x08);
        }
        ym.write(0, 0xB0, (5 << 3) | 0);
        ym.write(0, 0xB4, 0xC0);
        let fnum = fnum_for(220.0, 4);
        ym.write(0, 0xA4, (4 << 3) | ((fnum >> 8) as u8 & 0x07));
        ym.write(0, 0xA0, (fnum & 0xFF) as u8);
        ym.write(0, 0x28, 0xF0);
        let mut buf = vec![0i32; 48000 * 2];
        ym.render_into(&mut buf, 48000);
        let p = peak(&buf, 0);
        assert!(p > 500, "algorithm 0 silent");
        assert!(p <= 24000, "algorithm 0 unbounded: {}", p);
    }

    #[test]
    fn status_and_reset() {
        let mut ym = Ym2612::new();
        assert_eq!(ym.read_status(), 0);
        setup_sine(&mut ym, fnum_for(440.0, 4), 4, 0xC0);
        ym.write(0, 0x28, 0xF0);
        ym.reset();
        let mut buf = vec![0i32; 4800 * 2];
        ym.render_into(&mut buf, 48000);
        assert_eq!(peak(&buf, 0), 0);
    }
}

// --- dev-tools Clone impls (Task B planner) ---
// Manual impls (no derive in the guest), cfg-gated:
// the shipped guest build never enables dev-tools,
// so these do not exist in the package. They let the
// dev harness clone engine state for lookahead search.
#[cfg(feature = "dev-tools")]
impl Clone for Operator {
    fn clone(&self) -> Operator {
        Operator {
            dt: self.dt.clone(),
            mul: self.mul.clone(),
            tl: self.tl.clone(),
            rs: self.rs.clone(),
            ar: self.ar.clone(),
            am: self.am.clone(),
            d1r: self.d1r.clone(),
            d2r: self.d2r.clone(),
            sl: self.sl.clone(),
            rr: self.rr.clone(),
            ssg: self.ssg.clone(),
            phase: self.phase.clone(),
            att: self.att.clone(),
            eg: self.eg.clone(),
            key_on: self.key_on.clone(),
            prev_out: self.prev_out.clone(),
            prev2_out: self.prev2_out.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for Channel {
    fn clone(&self) -> Channel {
        Channel {
            ops: self.ops.clone(),
            algorithm: self.algorithm.clone(),
            feedback: self.feedback.clone(),
            pan_l: self.pan_l.clone(),
            pan_r: self.pan_r.clone(),
            ams: self.ams.clone(),
            fms: self.fms.clone(),
            fnum: self.fnum.clone(),
            block: self.block.clone(),
            op_fnum: self.op_fnum.clone(),
            op_block: self.op_block.clone(),
        }
    }
}
#[cfg(feature = "dev-tools")]
impl Clone for Ym2612 {
    fn clone(&self) -> Ym2612 {
        Ym2612 {
            channels: self.channels.clone(),
            sine: self.sine.clone(),
            lfo_enable: self.lfo_enable.clone(),
            lfo_rate: self.lfo_rate.clone(),
            lfo_phase: self.lfo_phase.clone(),
            dac_enable: self.dac_enable.clone(),
            dac_sample: self.dac_sample.clone(),
            ch3_mode: self.ch3_mode.clone(),
            timer_regs: self.timer_regs.clone(),
        }
    }
}
