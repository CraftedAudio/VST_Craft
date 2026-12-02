//! DSP shared by Breakers Audio plugins: models of analog hardware.
//!
//! - [`opto`]: an optical gain cell with program-dependent, two-stage release
//! - [`fet`]: a FET compressor with 1-7 attack/release scales, ratio-dependent thresholds and
//!   the all-buttons mode
//! - [`tape`]: a tube tape machine (speed, bias, flux, wow and flutter, hiss)
//! - [`varimu`]: a variable-mu tube limiter with six time constants
//! - [`passive`]: a passive tube program equalizer
//! - [`console`]: a large-format console channel strip (filters, four-band EQ, dynamics)
//! - [`buscomp`]: a console master bus compressor (stepped attack, release and ratio, auto
//!   release)
//! - [`imager`]: a stereo image processor (width, asymmetry, rotation and a phase-compensated
//!   bass shuffler)
//! - [`maximizer`]: a mastering peak maximizer (look-ahead brickwall limiter, automatic
//!   release) and a requantizer with dither and noise shaping
//! - [`florence`]: the Florence Series: a smooth program compressor with automatic release, a
//!   gate/expander, side-chain filters, a four-band channel equalizer and the vocal processor
//! - [`session`]: the Session Series channel strip (Pre, Gate, DS, EQ and Comp modules in any
//!   order, each in stereo, dual mono or mid/side, and a master section with a limiter)
//! - [`space`]: the Session Series delay and reverb console (four delays routed into four
//!   reverbs, each on a fader strip)
//! - [`rider`]: a vocal gain rider (automatic fader riding toward a target, with vocal activity
//!   detection and a music side chain)
//! - [`tame`]: the Session Series vocal smoother (dynamic de-boxing, de-harshing and de-essing)
//! - [`vocals`]: the Session Series vocal chain (six fader stages with three colors each:
//!   bass, treble, compression, reverb, tempo delay and pitch doubling)
//! - [`loudness`]: a program loudness meter (BS.1770 / EBU R 128 / ATSC A/85: momentary, short
//!   term, three long-term methods including dialog-gated, loudness range, true peak, warnings
//!   and log rows)
//! - [`bigvocal`]: the Session Series big-vocal channel (fixed-frequency filters, de-esser,
//!   compressor and EQ, a Focus band and oversampled tube and solid-state saturation)
//! - [`stack`]: the Session Series vocal aligner (take analysis, alignment to a reference,
//!   time warping and pitch matching)
//! - [`tubes`]: the Guild Series dual-stage tube saturator (even- and odd-harmonic stages with
//!   sag, a transformer, bass relief, tone shelves and a THD reading, oversampled up to 8x)
//! - [`adt`]: artificial double tracking with two tape machines (a source and one or two
//!   varispeed doubles with motor inertia, wow and flutter, an LFO and tape drive)
//! - [`transfer`]: the Vintage Series mastering transfer console (input with tape equalization
//!   and a 90 degree phase shift, a stepped four-band tone equalizer, a diode/modern limiter
//!   with linear-phase side-chain filters, stepped filters and a spreader; reorderable, each
//!   module in stereo, dual or mid/side)
//! - [`doubler`]: a pitch doubler (up to six detuned, delayed and panned voices with pitch
//!   modulation, an octave switch, feedback and voice shelves)
//! - [`fourtrack`]: a one-inch four-track tube tape machine (three tape formulas, two speeds,
//!   three bias settings, two modeled tracks, tube saturation, wow, flutter, hiss, oversampling)
//!   with a slap, feedback and ping-pong tape delay
//! - [`trigger`]: drum triggering (a hit detector with detection filters, sensitivity, retrigger
//!   time and bleed suppression from a reference; a transient-driven gate; velocity curves) and
//!   the built-in synthesized drums
//! - [`analog`]: mains hum and noise, and the harmonic coloration of tube and transistor stages
//!
//! Levels follow studio hardware calibration: [`REFERENCE_DBFS`] (-18 dBFS) is 0 VU (+4 dBu).

pub mod adt;
pub mod analog;
pub mod bigvocal;
pub mod buscomp;
pub mod console;
pub mod doubler;
pub mod effects;
pub mod fet;
pub mod florence;
pub mod fourtrack;
pub mod imager;
pub mod loudness;
pub mod maximizer;
pub mod multimax;
pub mod opto;
pub mod passive;
pub mod rider;
pub mod session;
pub mod space;
pub mod stack;
pub mod tame;
pub mod tape;
pub mod transfer;
pub mod trigger;
pub mod tubes;
pub mod varimu;
pub mod vocals;

/// The digital level that corresponds to 0 VU.
pub const REFERENCE_DBFS: f32 = -18.0;

pub(crate) fn coef(ms: f32, sample_rate: f32) -> f32 {
    1.0 - (-1.0 / (ms.max(0.001) * 0.001 * sample_rate)).exp()
}

/// dB to linear gain.
pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Linear gain to dB.
pub fn gain_to_db(g: f32) -> f32 {
    20.0 * (g.abs() + 1e-12).log10()
}

/// Static gain reduction (dB, positive) of a soft-knee compressor `over` dB above threshold.
pub(crate) fn soft_knee(over: f32, ratio: f32, knee: f32) -> f32 {
    let slope = 1.0 - 1.0 / ratio.max(1.0);
    if over <= -knee / 2.0 {
        0.0
    } else if over >= knee / 2.0 || knee <= 0.0 {
        over * slope
    } else {
        slope * (over + knee / 2.0).powi(2) / (2.0 * knee)
    }
}
