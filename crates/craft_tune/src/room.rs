//! A small stage room for the choir: early reflections off the walls and floor, then a short,
//! diffuse tail, so the singers sound as if they stand in one hall. Size moves the walls (the
//! reflection times and the tail's delays) and lengthens the tail.
//!
//! The reflections are a tapped delay on each side, every tap taking either the same side or
//! the other (a wall's reflection of a singer on the left arrives from the right too). The
//! tail is a four-line feedback delay network with a Householder mix and a gentle treble
//! loss in the loop, fed from a later point of the same delay (its pre-delay).

const ER_TAPS: usize = 8;
/// Reflection times (ms) at size 1, and their levels; odd taps come from the other side.
const ER_L_MS: [f32; ER_TAPS] = [7.1, 11.3, 17.9, 23.4, 31.0, 38.7, 47.3, 58.1];
const ER_R_MS: [f32; ER_TAPS] = [8.3, 13.7, 19.2, 26.6, 29.4, 41.5, 52.0, 61.7];
const ER_GAIN: [f32; ER_TAPS] = [0.62, 0.55, 0.47, 0.41, 0.35, 0.30, 0.25, 0.21];
/// The tail's delays (ms) at size 1.
const FDN_MS: [f32; 4] = [31.3, 37.9, 43.1, 49.7];
const PREDELAY_MS: f32 = 18.0;
/// Size 0..1 scales the room's times by this range.
const SCALE_MIN: f32 = 0.5;
const SCALE_MAX: f32 = 1.6;

pub struct Room {
    sr: f32,
    line: [Vec<f32>; 2],
    mask: usize,
    pos: usize,
    taps: [[(usize, f32); ER_TAPS]; 2],
    predelay: usize,
    fdn: [Vec<f32>; 4],
    fdn_len: [usize; 4],
    fdn_pos: [usize; 4],
    feedback: [f32; 4],
    damp: [f32; 4],
    damp_coef: f32,
    size: f32,
}

impl Room {
    pub fn new(sr: f32) -> Self {
        let longest = ER_R_MS[ER_TAPS - 1].max(PREDELAY_MS) * SCALE_MAX * 0.001 * sr;
        let len = (longest as usize + 8).next_power_of_two();
        let fdn_max = (FDN_MS[3] * SCALE_MAX * 0.001 * sr) as usize + 4;
        let mut r = Self {
            sr,
            line: [vec![0.0; len], vec![0.0; len]],
            mask: len - 1,
            pos: 0,
            taps: [[(1, 0.0); ER_TAPS]; 2],
            predelay: 1,
            fdn: std::array::from_fn(|_| vec![0.0; fdn_max]),
            fdn_len: [1; 4],
            fdn_pos: [0; 4],
            feedback: [0.0; 4],
            damp: [0.0; 4],
            damp_coef: 1.0 - (-std::f32::consts::TAU * 6500.0 / sr).exp(),
            size: -1.0,
        };
        r.set_size(0.5);
        r
    }

    pub fn reset(&mut self) {
        for l in &mut self.line {
            l.fill(0.0);
        }
        for l in &mut self.fdn {
            l.fill(0.0);
        }
        self.damp = [0.0; 4];
    }

    /// Room size, 0 (a small room) .. 1 (a hall).
    pub fn set_size(&mut self, size: f32) {
        let size = size.clamp(0.0, 1.0);
        if (size - self.size).abs() < 1e-4 {
            return;
        }
        self.size = size;
        let scale = SCALE_MIN + (SCALE_MAX - SCALE_MIN) * size;
        let ms = |t: f32| ((t * scale * 0.001 * self.sr) as usize).clamp(1, self.mask);
        for k in 0..ER_TAPS {
            self.taps[0][k] = (ms(ER_L_MS[k]), ER_GAIN[k]);
            self.taps[1][k] = (ms(ER_R_MS[k]), ER_GAIN[k]);
        }
        self.predelay = ms(PREDELAY_MS);
        let rt60 = 0.5 + 1.9 * size;
        for i in 0..4 {
            let len = ((FDN_MS[i] * scale * 0.001 * self.sr) as usize).clamp(2, self.fdn[i].len());
            self.fdn_len[i] = len;
            self.fdn_pos[i] %= len;
            self.feedback[i] = 10f32.powf(-3.0 * len as f32 / (rt60 * self.sr));
        }
    }

    /// One stereo sample in, the room's sound out (reflections and tail, no direct sound).
    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> [f32; 2] {
        self.pos = (self.pos + 1) & self.mask;
        self.line[0][self.pos] = l;
        self.line[1][self.pos] = r;
        let at = |line: &Vec<f32>, d: usize| line[(self.pos + self.mask + 1 - d) & self.mask];
        // Early reflections
        let mut er = [0.0f32; 2];
        for ch in 0..2 {
            for (k, &(d, g)) in self.taps[ch].iter().enumerate() {
                let src = if k % 2 == 0 { ch } else { 1 - ch };
                er[ch] += g * at(&self.line[src], d);
            }
        }
        // The tail, after the pre-delay
        let inl = at(&self.line[0], self.predelay);
        let inr = at(&self.line[1], self.predelay);
        let mut outs = [0.0f32; 4];
        for (i, o) in outs.iter_mut().enumerate() {
            *o = self.fdn[i][self.fdn_pos[i]];
        }
        let sum = 0.5 * (outs[0] + outs[1] + outs[2] + outs[3]);
        let ins = [inl, inr, inl, inr];
        for i in 0..4 {
            let mixed = outs[i] - sum;
            self.damp[i] += (mixed - self.damp[i]) * self.damp_coef;
            let len = self.fdn_len[i];
            self.fdn[i][self.fdn_pos[i]] = self.damp[i] * self.feedback[i] + 0.35 * ins[i];
            self.fdn_pos[i] = (self.fdn_pos[i] + 1) % len;
        }
        let tail = [0.5 * (outs[0] + outs[2]), 0.5 * (outs[1] + outs[3])];
        [0.55 * er[0] + tail[0], 0.55 * er[1] + tail[1]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn energy_after(room: &mut Room, from_s: f32, to_s: f32) -> f32 {
        let sr = room.sr;
        let mut e = 0.0;
        for i in 0..(to_s * sr) as usize {
            let x = if i == 0 { 1.0 } else { 0.0 };
            let y = room.process(x, x);
            if i as f32 >= from_s * sr {
                e += y[0] * y[0] + y[1] * y[1];
            }
        }
        e
    }

    #[test]
    fn the_tail_decays_and_a_hall_rings_longer() {
        let mut small = Room::new(48_000.0);
        small.set_size(0.0);
        let mut hall = Room::new(48_000.0);
        hall.set_size(1.0);
        let (s_late, h_late) = (energy_after(&mut small, 0.6, 1.2), energy_after(&mut hall, 0.6, 1.2));
        assert!(h_late > s_late * 4.0, "{h_late} {s_late}");
        // Dies away: the energy after 4 s is tiny
        let mut hall = Room::new(48_000.0);
        hall.set_size(1.0);
        let total = energy_after(&mut hall, 0.0, 6.0);
        let mut hall = Room::new(48_000.0);
        hall.set_size(1.0);
        let late = energy_after(&mut hall, 4.0, 6.0);
        assert!(total.is_finite() && late < total * 1e-4, "{late} {total}");
    }

    #[test]
    fn reflections_arrive_after_the_first_wall() {
        let mut room = Room::new(48_000.0);
        room.set_size(0.5);
        let first = (ER_L_MS[0] * (SCALE_MIN + 0.5 * (SCALE_MAX - SCALE_MIN)) * 48.0) as usize;
        for i in 0..first - 2 {
            let x = if i == 0 { 1.0 } else { 0.0 };
            let y = room.process(x, 0.0);
            assert_eq!(y, [0.0, 0.0], "sample {i}");
        }
    }
}
