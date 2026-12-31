// psg.rs -- SN76489 programmable sound generator (Genesis VDP-integrated
// variant), original Rust reimplementation from documented hardware behaviour.
//
// What this is: 3 square-wave tone channels plus a noise channel, programmed
// through the SN76489 latch/data byte protocol, mixed additively into an
// interleaved stereo i32 buffer (mono duplicated to both sides).
//
// Documented behaviour relied on (verified via web references, 2026-12-21):
//   * NTSC clock 3,579,545 Hz; internal divider /16. Tone frequency =
//     clock / (32 * N) where N is the 10-bit period register.
//   * Latch byte: 1 cc t dddd (cc = channel 0-2 tone, 3 = noise;
//     t = 0 tone/noise data, 1 = attenuation). Data byte: 0 - dddddd
//     supplies the high 6 bits of a tone period (or low 4 bits otherwise).
//   * Attenuation is 4-bit: 0 = loudest (0 dB), steps of about 2 dB down
//     to 14 (-28 dB), 15 = off.
//   * Noise register: bit 2 selects white (1) vs periodic (0); bits 0-1
//     select the shift rate: clock/512, clock/1024, clock/2048, or the
//     third tone channel's output. Writing the noise register resets the
//     shift register.
//   * The Sega-integrated variant uses a 16-bit LFSR; white-noise feedback
//     taps bits 0 and 3. Periodic mode feeds bit 0 back, producing a thin
//     pulse train rather than true noise.
//
// Honest caveats:
//   * Attenuation uses the ideal 2 dB/step law (10^(-2a/20)); measured
//     hardware steps vary slightly per step. // UNVERIFIED: exact measured
//     per-step voltages.
//   * Period N = 0 is treated as 1024 (documented for Sega variants in
//     some references). // UNVERIFIED: period-0 behaviour on Genesis VDP.
//   * Tone-3-clocked noise shifts on tone-3 phase wrap (rising edge
//     approximation); exact edge selection is not modelled.
//   * Output scale: one full-volume channel contributes +/-5000.

const CLOCK_HZ: f64 = 3_579_545.0;
const OUT_SCALE: f32 = 5000.0;

pub struct Psg {
    period: [u16; 3],      // 10-bit tone periods
    phase: [f64; 3],       // tone phase in cycles
    attenuation: [u8; 4],   // 0-15 per channel (3 tone + noise); 15 = off
    noise_white: bool,
    noise_rate: u8,        // 0-3
    lfsr: u16,
    noise_phase: f64,      // accumulator for fixed noise shift rates
    latched_channel: usize,
    latched_volume: bool,
}

impl Psg {
    pub fn new() -> Psg {
        Psg {
            period: [0; 3],
            phase: [0.0; 3],
            attenuation: [15; 4],
            noise_white: false,
            noise_rate: 0,
            lfsr: 0x8000,
            noise_phase: 0.0,
            latched_channel: 0,
            latched_volume: false,
        }
    }

    pub fn reset(&mut self) {
        *self = Psg::new();
    }

    /// Current attenuation (0-15) of a channel (3 = noise).
    pub fn attenuation(&self, ch: usize) -> u8 {
        self.attenuation[ch.min(3)]
    }

    /// Current tone period of a channel (0-2).
    pub fn period(&self, ch: usize) -> u16 {
        self.period[ch.min(2)]
    }

    /// SN76489 latch/data protocol write.
    pub fn write(&mut self, byte: u8) {
        if byte & 0x80 != 0 {
            // Latch byte: 1 cc t dddd
            self.latched_channel = ((byte >> 5) & 0x03) as usize;
            self.latched_volume = byte & 0x10 != 0;
            let data = byte & 0x0F;
            if self.latched_volume {
                self.attenuation[self.latched_channel] = data;
            } else if self.latched_channel == 3 {
                self.write_noise(data & 0x07);
            } else {
                let ch = self.latched_channel;
                self.period[ch] = (self.period[ch] & 0x03F0) | (data as u16);
            }
        } else {
            // Data byte: 0 - dddddd
            let ch = self.latched_channel;
            if self.latched_volume {
                self.attenuation[ch] = byte & 0x0F;
            } else if ch == 3 {
                self.write_noise(byte & 0x07);
            } else {
                self.period[ch] =
                    (self.period[ch] & 0x000F) | (((byte & 0x3F) as u16) << 4);
            }
        }
    }

    fn write_noise(&mut self, value: u8) {
        self.noise_white = value & 0x04 != 0;
        self.noise_rate = value & 0x03;
        self.lfsr = 0x8000; // writing the noise register resets the LFSR
        self.noise_phase = 0.0;
    }

    fn shift_lfsr(&mut self) {
        let feedback = if self.noise_white {
            // Sega 16-bit LFSR: taps bits 0 and 3, fed back into bit 15.
            let tapped = self.lfsr & 0x0009;
            let parity = (tapped.count_ones() & 1) as u16;
            parity
        } else {
            // Periodic: bit 0 fed back (thin pulse train).
            self.lfsr & 0x0001
        };
        self.lfsr = (self.lfsr >> 1) | (feedback << 15);
    }

    fn tone_freq(&self, ch: usize) -> f64 {
        let n = if self.period[ch] == 0 { 1024.0 } else { self.period[ch] as f64 };
        CLOCK_HZ / (32.0 * n)
    }

    fn amplitude(&self, ch: usize) -> f32 {
        let a = self.attenuation[ch];
        if a >= 15 {
            0.0
        } else {
            // Ideal 2 dB per step.
            (10.0f32).powf(-2.0 * (a as f32) / 20.0)
        }
    }

    /// Mix additively into an interleaved stereo i32 buffer (mono duplicated).
    pub fn render_into(&mut self, buf: &mut [i32], sample_rate: u32) {
        if sample_rate == 0 {
            return;
        }
        let sr = sample_rate as f64;
        let frames = buf.len() / 2;
        // Fixed noise shift rates: clock/512, /1024, /2048.
        let noise_rates: [f64; 3] = [CLOCK_HZ / 512.0, CLOCK_HZ / 1024.0, CLOCK_HZ / 2048.0];

        for frame in 0..frames {
            let mut mix: f32 = 0.0;

            for ch in 0..3 {
                let amp = self.amplitude(ch);
                let freq = self.tone_freq(ch);
                let prev_phase = self.phase[ch];
                self.phase[ch] += freq / sr;
                if self.phase[ch] >= 1.0 {
                    self.phase[ch] -= self.phase[ch].floor();
                    // Tone-3 clocked noise shifts on tone-3 wrap.
                    if ch == 2 && self.noise_rate == 3 {
                        self.shift_lfsr();
                    }
                }
                let _ = prev_phase;
                if amp > 0.0 {
                    let square = if self.phase[ch] < 0.5 { 1.0 } else { -1.0 };
                    mix += square * amp;
                }
            }

            // Noise channel.
            if self.noise_rate < 3 {
                self.noise_phase += noise_rates[self.noise_rate as usize] / sr;
                while self.noise_phase >= 1.0 {
                    self.noise_phase -= 1.0;
                    self.shift_lfsr();
                }
            }
            let namp = self.amplitude(3);
            if namp > 0.0 {
                let bit = self.lfsr & 0x0001;
                let v = if bit != 0 { 1.0 } else { -1.0 };
                mix += v * namp;
            }

            let sample = (mix * OUT_SCALE) as i32;
            buf[frame * 2] = buf[frame * 2].saturating_add(sample);
            buf[frame * 2 + 1] = buf[frame * 2 + 1].saturating_add(sample);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_tone(psg: &mut Psg, ch: u8, period: u16, attenuation: u8) {
        // Latch: tone low 4 bits; data: high 6 bits; latch attenuation.
        psg.write(0x80 | (ch << 5) | ((period & 0x0F) as u8));
        psg.write(((period >> 4) & 0x3F) as u8);
        psg.write(0x90 | (ch << 5) | (attenuation & 0x0F));
    }

    fn peak(buf: &[i32]) -> i32 {
        let mut p = 0i32;
        for i in 0..buf.len() / 2 {
            let v = buf[i * 2].abs();
            if v > p { p = v; }
        }
        p
    }

    fn zero_crossing_freq(buf: &[i32], sample_rate: u32) -> f64 {
        let mut crossings = 0usize;
        let mut prev = 0i32;
        let frames = buf.len() / 2;
        for i in 0..frames {
            let v = buf[i * 2];
            if prev <= 0 && v > 0 {
                crossings += 1;
            }
            if v != 0 {
                prev = v;
            }
        }
        (crossings as f64) * (sample_rate as f64) / (frames as f64)
    }

    #[test]
    fn tone_frequency() {
        // Period for ~440 Hz: N = clock/(32*440) ~= 254.
        let period = (CLOCK_HZ / (32.0 * 440.0)).round() as u16;
        let mut psg = Psg::new();
        set_tone(&mut psg, 0, period, 0);
        let mut buf = vec![0i32; 48000 * 2];
        psg.render_into(&mut buf, 48000);
        let f = zero_crossing_freq(&buf, 48000);
        assert!((f - 440.0).abs() / 440.0 < 0.02, "freq {} not ~440", f);
        // Mono duplicated: L == R.
        assert_eq!(buf[100], buf[101]);
        assert!(peak(&buf) > 4000);
    }

    #[test]
    fn attenuation_steps_reduce_amplitude() {
        let mut peaks = [0i32; 4];
        for (i, att) in [0u8, 4, 8, 12].iter().enumerate() {
            let mut psg = Psg::new();
            set_tone(&mut psg, 0, 254, *att);
            let mut buf = vec![0i32; 4800 * 2];
            psg.render_into(&mut buf, 48000);
            peaks[i] = peak(&buf);
        }
        assert!(peaks[0] > peaks[1] && peaks[1] > peaks[2] && peaks[2] > peaks[3],
            "attenuation not monotonic: {:?}", peaks);
        // 12 steps = 24 dB down: amplitude ratio ~0.063.
        assert!(peaks[3] < peaks[0] / 8, "attenuation too weak: {:?}", peaks);
    }

    #[test]
    fn silence_at_attenuation_f() {
        let mut psg = Psg::new();
        set_tone(&mut psg, 0, 254, 15);
        set_tone(&mut psg, 1, 127, 15);
        psg.write(0xE4); // white noise, rate 0
        psg.write(0xFF); // noise attenuation 15 = off
        let mut buf = vec![0i32; 4800 * 2];
        psg.render_into(&mut buf, 48000);
        assert_eq!(peak(&buf), 0);
    }

    #[test]
    fn noise_nonconstant_and_deterministic() {
        let render = || {
            let mut psg = Psg::new();
            psg.write(0xE6); // white noise, rate 2 (clock/2048)
            psg.write(0xF0); // noise attenuation 0
            let mut buf = vec![0i32; 48000 * 2];
            psg.render_into(&mut buf, 48000);
            buf
        };
        let a = render();
        let b = render();
        assert_eq!(a, b, "noise not deterministic");
        let mut changes = 0usize;
        for i in 1..a.len() / 2 {
            if a[i * 2] != a[(i - 1) * 2] {
                changes += 1;
            }
        }
        assert!(changes > 100, "noise looks constant: {} changes", changes);
        assert!(peak(&a) > 4000);
    }

    #[test]
    fn periodic_noise_and_reset() {
        let mut psg = Psg::new();
        psg.write(0xE2); // periodic noise, rate 2
        psg.write(0xF0);
        let mut buf = vec![0i32; 48000 * 2];
        psg.render_into(&mut buf, 48000);
        assert!(peak(&buf) > 4000, "periodic noise silent");
        psg.reset();
        let mut buf2 = vec![0i32; 4800 * 2];
        psg.render_into(&mut buf2, 48000);
        assert_eq!(peak(&buf2), 0);
    }

    #[test]
    fn latch_data_protocol_high_bits() {
        // Period 0x3FF (lowest tone ~109 Hz) via latch + data bytes.
        let mut psg = Psg::new();
        set_tone(&mut psg, 2, 0x3FF, 0);
        let mut buf = vec![0i32; 48000 * 2];
        psg.render_into(&mut buf, 48000);
        let f = zero_crossing_freq(&buf, 48000);
        let expected = CLOCK_HZ / (32.0 * 1023.0);
        assert!((f - expected).abs() / expected < 0.03, "freq {} expected {}", f, expected);
    }
}

// --- dev-tools Clone impls (Task B planner) ---
// Manual impls (no derive in the guest), cfg-gated:
// the shipped guest build never enables dev-tools,
// so these do not exist in the package. They let the
// dev harness clone engine state for lookahead search.
#[cfg(feature = "dev-tools")]
impl Clone for Psg {
    fn clone(&self) -> Psg {
        Psg {
            period: self.period.clone(),
            phase: self.phase.clone(),
            attenuation: self.attenuation.clone(),
            noise_white: self.noise_white.clone(),
            noise_rate: self.noise_rate.clone(),
            lfsr: self.lfsr.clone(),
            noise_phase: self.noise_phase.clone(),
            latched_channel: self.latched_channel.clone(),
            latched_volume: self.latched_volume.clone(),
        }
    }
}
