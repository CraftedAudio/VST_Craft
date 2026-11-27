//! The room models behind the Space knob. Space moves steplessly through them, interpolating
//! every property, so there are no jumps between models.

/// Properties of one room model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    pub name: &'static str,
    /// Scale of the delay network and early reflection pattern (1.0 = large hall).
    pub size: f32,
    /// Decay time (RT60) in seconds at 100% Decay Rate.
    pub decay: f32,
    /// Early reflection level (0..1).
    pub early: f32,
    /// Input diffusion (allpass gain).
    pub diffusion: f32,
    /// Frequency above which the room absorbs high frequencies faster.
    pub damping_hz: f32,
}

const fn room(name: &'static str, size: f32, decay: f32, early: f32, diffusion: f32, damping_hz: f32) -> Room {
    Room {
        name,
        size,
        decay,
        early,
        diffusion,
        damping_hz,
    }
}

pub const ROOMS: [Room; 10] = [
    room("Ambience", 0.12, 0.2, 0.9, 0.55, 9000.0),
    room("Small Room", 0.2, 0.35, 0.85, 0.6, 8000.0),
    room("Room", 0.3, 0.6, 0.8, 0.62, 7500.0),
    room("Studio", 0.4, 0.9, 0.7, 0.65, 7500.0),
    room("Chamber", 0.52, 1.3, 0.65, 0.68, 7000.0),
    room("Small Hall", 0.66, 1.8, 0.6, 0.7, 6500.0),
    room("Hall", 0.82, 2.6, 0.55, 0.72, 6000.0),
    room("Large Hall", 1.0, 3.6, 0.5, 0.72, 5500.0),
    room("Church", 1.25, 5.5, 0.45, 0.74, 5000.0),
    room("Cathedral", 1.6, 10.0, 0.4, 0.75, 4500.0),
];

/// The interpolated room at a Space setting (0..1).
pub fn at(space: f32) -> Room {
    let pos = space.clamp(0.0, 1.0) * (ROOMS.len() - 1) as f32;
    let i = (pos.floor() as usize).min(ROOMS.len() - 2);
    let t = pos - i as f32;
    let (a, b) = (&ROOMS[i], &ROOMS[i + 1]);
    let lin = |x: f32, y: f32| x + (y - x) * t;
    let geo = |x: f32, y: f32| x * (y / x).powf(t);
    Room {
        name: if t < 0.5 { a.name } else { b.name },
        size: geo(a.size, b.size),
        decay: geo(a.decay, b.decay),
        early: lin(a.early, b.early),
        diffusion: lin(a.diffusion, b.diffusion),
        damping_hz: geo(a.damping_hz, b.damping_hz),
    }
}

/// The Space position of a room model, for the room shortcuts around the knob.
pub fn position(index: usize) -> f32 {
    index as f32 / (ROOMS.len() - 1) as f32
}

/// Text for the Space parameter: the room name and its base decay time.
pub fn describe(space: f32) -> String {
    let r = at(space);
    format!("{} {}", r.name, format_time(r.decay))
}

pub fn format_time(seconds: f32) -> String {
    if seconds < 1.0 {
        format!("{:.0} ms", seconds * 1000.0)
    } else {
        format!("{seconds:.2} s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_spans_ambience_to_cathedral_smoothly() {
        assert!((at(0.0).decay - 0.2).abs() < 1e-6);
        assert!((at(1.0).decay - 10.0).abs() < 1e-4);
        let mut prev = at(0.0).decay;
        for k in 1..=1000 {
            let d = at(k as f32 / 1000.0).decay;
            assert!(d >= prev && d / prev < 1.01, "jump at {k}");
            prev = d;
        }
        assert_eq!(at(position(6)).name, "Hall");
    }
}
