//! The small command line parser for the offline host. The standalone GUI keeps its own
//! nice-plug arguments; only the `measure`, `analyze`, `params` and `help` words are ours.

use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostMode {
    Offline,
    Realtime,
}

#[derive(Debug, Clone)]
pub struct NoteSpec {
    pub key: u8,
    pub velocity: f32,
    pub start_seconds: f64,
    pub length_seconds: f64,
}

#[derive(Debug, Clone)]
pub struct MeasureOptions {
    pub input: Option<PathBuf>,
    pub signal: Option<String>,
    pub seconds: Option<f64>,
    pub tail_seconds: f64,
    pub frequency: f64,
    pub sweep_from: f64,
    pub sweep_to: f64,
    pub amplitude: f32,
    pub seed: u64,
    pub sample_rate: Option<f32>,
    pub block_size: u32,
    pub layout: usize,
    pub output: Option<PathBuf>,
    pub report: Option<PathBuf>,
    pub response: Option<PathBuf>,
    pub sets: Vec<(String, String)>,
    /// `(parameter ID, display text or normalized value, time in seconds)`.
    pub automations: Vec<(String, String, f64)>,
    pub traces: Vec<String>,
    pub mode: HostMode,
    pub sidechain: Option<PathBuf>,
    pub notes: Vec<NoteSpec>,
    pub tempo: f64,
    pub json: bool,
}

impl Default for MeasureOptions {
    fn default() -> Self {
        Self {
            input: None,
            signal: None,
            seconds: None,
            tail_seconds: 0.0,
            frequency: 1000.0,
            sweep_from: 20.0,
            sweep_to: 20000.0,
            amplitude: 0.5,
            seed: 1,
            sample_rate: None,
            block_size: 512,
            layout: 0,
            output: None,
            report: None,
            response: None,
            sets: Vec::new(),
            automations: Vec::new(),
            traces: Vec::new(),
            mode: HostMode::Offline,
            sidechain: None,
            notes: Vec::new(),
            tempo: 120.0,
            json: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AnalyzeOptions {
    pub file: PathBuf,
    pub against: Option<PathBuf>,
    pub report: Option<PathBuf>,
    pub json: bool,
}

#[derive(Debug, Clone)]
pub struct ParamsOptions {
    pub json: bool,
}

fn expand_eq(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    for arg in args {
        if arg.starts_with("--") {
            if let Some((flag, value)) = arg.split_once('=') {
                out.push(flag.to_string());
                out.push(value.to_string());
                continue;
            }
        }
        out.push(arg.clone());
    }
    out
}

fn next_value(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    *i += 1;
    args.get(*i)
        .cloned()
        .ok_or_else(|| format!("{flag} needs a value"))
}

fn number<T: std::str::FromStr>(value: &str, flag: &str) -> Result<T, String> {
    value
        .parse::<T>()
        .map_err(|_| format!("{flag} expects a number, got '{value}'"))
}

fn parse_note(spec: &str) -> Result<NoteSpec, String> {
    let (body, velocity) = match spec.rsplit_once(':') {
        Some((body, velocity)) => (body, number::<f32>(velocity, "--note velocity")?),
        None => (spec, 0.8),
    };
    let (key_part, timing_part) = match body.split_once('@') {
        Some((key, timing)) => (key, timing),
        None => (body, ""),
    };
    let key = number::<u8>(key_part, "--note key")?;
    if key > 127 {
        return Err(format!("--note key must be 0..127, got {key}"));
    }
    let (start_seconds, length_seconds) = if timing_part.is_empty() {
        (0.0, 0.5)
    } else {
        let (start, length) = match timing_part.split_once('+') {
            Some((start, length)) => (start, length),
            None => (timing_part, "0.5"),
        };
        (
            number::<f64>(start, "--note start")?,
            number::<f64>(length, "--note length")?,
        )
    };
    if start_seconds < 0.0 {
        return Err("--note start cannot be negative".to_string());
    }
    if length_seconds <= 0.0 {
        return Err("--note length must be positive".to_string());
    }
    if !(0.0..=1.0).contains(&velocity) {
        return Err("--note velocity must be in 0..1".to_string());
    }
    Ok(NoteSpec {
        key,
        velocity,
        start_seconds,
        length_seconds,
    })
}

pub fn parse_measure(args: &[String]) -> Result<MeasureOptions, String> {
    let args = expand_eq(args);
    let mut options = MeasureOptions::default();
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        match flag {
            "--input" => {
                options.input = Some(PathBuf::from(next_value(&args, &mut i, flag)?));
            }
            "--signal" => {
                options.signal = Some(next_value(&args, &mut i, flag)?);
            }
            "--seconds" => {
                options.seconds = Some(number(&next_value(&args, &mut i, flag)?, flag)?);
            }
            "--tail" => {
                options.tail_seconds = number(&next_value(&args, &mut i, flag)?, flag)?;
            }
            "--frequency" => {
                options.frequency = number(&next_value(&args, &mut i, flag)?, flag)?;
            }
            "--sweep-from" => {
                options.sweep_from = number(&next_value(&args, &mut i, flag)?, flag)?;
            }
            "--sweep-to" => {
                options.sweep_to = number(&next_value(&args, &mut i, flag)?, flag)?;
            }
            "--amplitude" => {
                options.amplitude = number(&next_value(&args, &mut i, flag)?, flag)?;
            }
            "--seed" => {
                options.seed = number(&next_value(&args, &mut i, flag)?, flag)?;
            }
            "--sample-rate" => {
                options.sample_rate = Some(number(&next_value(&args, &mut i, flag)?, flag)?);
            }
            "--block-size" => {
                options.block_size = number(&next_value(&args, &mut i, flag)?, flag)?;
            }
            "--layout" => {
                let layout = number::<usize>(&next_value(&args, &mut i, flag)?, flag)?;
                if layout == 0 {
                    return Err("--layout is 1-based; use 1 for the first layout".to_string());
                }
                options.layout = layout - 1;
            }
            "--output" => {
                options.output = Some(PathBuf::from(next_value(&args, &mut i, flag)?));
            }
            "--report" => {
                options.report = Some(PathBuf::from(next_value(&args, &mut i, flag)?));
            }
            "--response" => {
                options.response = Some(PathBuf::from(next_value(&args, &mut i, flag)?));
            }
            "--set" => {
                let value = next_value(&args, &mut i, flag)?;
                let (id, raw) = value.split_once('=').ok_or_else(|| {
                    format!("--set expects PARAM=VALUE, got '{value}' (use `params` to list IDs)")
                })?;
                if id.is_empty() {
                    return Err("--set needs a parameter ID before '='".to_string());
                }
                options.sets.push((id.to_string(), raw.to_string()));
            }
            "--trace" => {
                options.traces.push(next_value(&args, &mut i, flag)?);
            }
            "--automate" => {
                let value = next_value(&args, &mut i, flag)?;
                let (id, rest) = value.split_once('=').ok_or_else(|| {
                    format!("--automate expects PARAM=VALUE@SECONDS, got '{value}'")
                })?;
                let (raw, seconds) = rest.rsplit_once('@').ok_or_else(|| {
                    format!("--automate expects PARAM=VALUE@SECONDS, got '{value}'")
                })?;
                if id.is_empty() {
                    return Err("--automate needs a parameter ID before '='".to_string());
                }
                let seconds = number::<f64>(seconds, "--automate time")?;
                if seconds < 0.0 {
                    return Err("--automate time cannot be negative".to_string());
                }
                options
                    .automations
                    .push((id.to_string(), raw.to_string(), seconds));
            }
            "--mode" => {
                match next_value(&args, &mut i, flag)?
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "offline" => options.mode = HostMode::Offline,
                    "realtime" => options.mode = HostMode::Realtime,
                    other => {
                        return Err(format!("--mode expects offline or realtime, got '{other}'"))
                    }
                }
            }
            "--sidechain" => {
                options.sidechain = Some(PathBuf::from(next_value(&args, &mut i, flag)?));
            }
            "--note" => {
                let value = next_value(&args, &mut i, flag)?;
                options.notes.push(parse_note(&value)?);
            }
            "--tempo" => {
                options.tempo = number(&next_value(&args, &mut i, flag)?, flag)?;
            }
            "--json" => {
                options.json = true;
            }
            other => return Err(format!("unknown measure option '{other}'")),
        }
        i += 1;
    }

    // Validate the combinations here so every plugin gives the same message.
    if options.input.is_some() && options.signal.is_some() {
        return Err("use either --input or --signal, not both".to_string());
    }
    if options.input.is_some() && options.seconds.is_some() {
        return Err(
            "--seconds only applies to a generated signal; use --tail with --input".to_string(),
        );
    }
    if let Some(kind) = &options.signal {
        if !matches!(
            kind.to_ascii_lowercase().as_str(),
            "sine" | "sweep" | "impulse" | "noise" | "silence"
        ) {
            return Err(format!(
                "--signal expects sine, sweep, impulse, noise or silence, got '{kind}'"
            ));
        }
    }
    if options.seconds.is_some_and(|seconds| seconds <= 0.0) {
        return Err("--seconds must be positive".to_string());
    }
    if options.tail_seconds < 0.0 {
        return Err("--tail cannot be negative".to_string());
    }
    if options.frequency <= 0.0 {
        return Err("--frequency must be positive".to_string());
    }
    if options.sweep_from <= 0.0 || options.sweep_to <= 0.0 {
        return Err("--sweep-from and --sweep-to must be positive".to_string());
    }
    if options.sweep_from == options.sweep_to {
        return Err("--sweep-from and --sweep-to must differ".to_string());
    }
    if options.amplitude <= 0.0 || options.amplitude > 8.0 {
        return Err("--amplitude must be in (0, 8]".to_string());
    }
    if let Some(sample_rate) = options.sample_rate {
        if !sample_rate.is_finite() || sample_rate <= 0.0 {
            return Err("--sample-rate must be positive".to_string());
        }
    }
    if options.block_size == 0 || options.block_size > 65536 {
        return Err("--block-size must be in 1..=65536".to_string());
    }
    if options.tempo <= 0.0 {
        return Err("--tempo must be positive".to_string());
    }

    Ok(options)
}

pub fn parse_analyze(args: &[String]) -> Result<AnalyzeOptions, String> {
    let args = expand_eq(args);
    let mut file: Option<PathBuf> = None;
    let mut against: Option<PathBuf> = None;
    let mut report: Option<PathBuf> = None;
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        match flag {
            "--against" => {
                against = Some(PathBuf::from(next_value(&args, &mut i, flag)?));
            }
            "--report" => {
                report = Some(PathBuf::from(next_value(&args, &mut i, flag)?));
            }
            "--json" => {
                json = true;
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown analyze option '{other}'"));
            }
            other => {
                if file.is_some() {
                    return Err(format!("unexpected extra file '{other}'"));
                }
                file = Some(PathBuf::from(other));
            }
        }
        i += 1;
    }
    let file = file.ok_or_else(|| "analyze needs a WAV file".to_string())?;
    Ok(AnalyzeOptions {
        file,
        against,
        report,
        json,
    })
}

pub fn parse_params(args: &[String]) -> Result<ParamsOptions, String> {
    let args = expand_eq(args);
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            other => return Err(format!("unknown params option '{other}'")),
        }
    }
    Ok(ParamsOptions { json })
}
