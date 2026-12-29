//! The offline driver. It is the host side of the nice-plug `Plugin` API: it selects a layout,
//! activates the plugin, feeds it generated audio or a WAV file, collects the output, and stops.
//! It mirrors the semantics of nice-plug's own standalone wrapper (same contexts, same parameter
//! handling) so the measurement is close to what the real standalone plays.

use std::cell::{Cell, RefCell};
use std::time::Instant;

use nice_plug::context::process::SendEventError;
use nice_plug::midi::{Channel, Key, VoiceID};
use nice_plug::prelude::*;
use serde::Serialize;
use serde_json::json;

use crate::analysis::{
    analyze_channels, first_non_silent_position, peak_position, write_frequency_response_csv,
    AudioStats,
};
use crate::audio::{read_wav, write_wav};
use crate::cli::{HostMode, MeasureOptions, NoteSpec};
use crate::signals::{generate, SignalKind, SignalRequest};

#[derive(Debug, Clone, Serialize)]
pub struct PluginReport {
    pub name: String,
    pub vendor: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LayoutReport {
    /// One-based, as shown to the person choosing `--layout`.
    pub index: usize,
    pub name: String,
    pub main_input_channels: u32,
    pub main_output_channels: u32,
    pub aux_input_ports: Vec<u32>,
    pub aux_output_ports: Vec<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ParamChange {
    pub id: String,
    pub requested: String,
    pub normalized: f32,
    pub plain: f32,
    pub display: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AutomationReport {
    pub id: String,
    pub requested: String,
    pub normalized: f32,
    pub display: String,
    pub time_seconds: f64,
    pub sample: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct TraceReport {
    pub id: String,
    pub name: String,
    pub unit: String,
    pub values: Vec<f32>,
    pub min: Option<f32>,
    pub max: Option<f32>,
    pub mean: Option<f32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LatencyReport {
    pub reported_samples: u32,
    /// The first non-silent output sample minus the generated impulse's index.
    pub measured_first_output_samples: Option<i64>,
    /// The largest output sample minus the generated impulse's index.
    pub measured_peak_samples: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CpuReport {
    pub process_seconds: f64,
    pub blocks: usize,
    pub mean_block_ms: f64,
    pub max_block_ms: f64,
    pub audio_seconds: f64,
    pub realtime_factor: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MeasureReport {
    pub plugin: PluginReport,
    pub sample_rate: f32,
    pub block_size: u32,
    pub process_mode: String,
    pub layout: LayoutReport,
    pub signal: serde_json::Value,
    pub input: AudioStats,
    pub output: AudioStats,
    pub latency: LatencyReport,
    pub cpu: CpuReport,
    pub parameters_set: Vec<ParamChange>,
    pub automations: Vec<AutomationReport>,
    pub traces: Vec<TraceReport>,
    pub midi_output_events: usize,
}

fn channel_count(channels: Option<NonZeroU32>) -> u32 {
    channels.map(NonZeroU32::get).unwrap_or(0)
}

pub fn plugin_report<P: Plugin>() -> PluginReport {
    PluginReport {
        name: P::NAME.to_string(),
        vendor: P::VENDOR.to_string(),
        version: P::VERSION.to_string(),
    }
}

pub fn layout_report(index: usize, layout: &AudioIOLayout) -> LayoutReport {
    LayoutReport {
        index: index + 1,
        name: layout.name(),
        main_input_channels: channel_count(layout.main_input_channels),
        main_output_channels: channel_count(layout.main_output_channels),
        aux_input_ports: layout
            .aux_input_ports
            .iter()
            .map(|channels| channels.get())
            .collect(),
        aux_output_ports: layout
            .aux_output_ports
            .iter()
            .map(|channels| channels.get())
            .collect(),
    }
}

pub fn layout_reports<P: Plugin>() -> Vec<LayoutReport> {
    P::AUDIO_IO_LAYOUTS
        .iter()
        .enumerate()
        .map(|(index, layout)| layout_report(index, layout))
        .collect()
}

struct ParamEntry {
    id: String,
    name: String,
    unit: String,
    ptr: ParamPtr,
}

struct TraceState {
    id: String,
    name: String,
    unit: String,
    ptr: ParamPtr,
}

struct AutomationPoint {
    sample: usize,
    ptr: ParamPtr,
    normalized: f32,
}

fn resolve_normalized(ptr: ParamPtr, raw: &str) -> Result<f32, String> {
    if let Ok(numeric) = raw.parse::<f32>() {
        if !numeric.is_finite() {
            return Err("the value is not finite".to_string());
        }
        Ok(numeric.clamp(0.0, 1.0))
    } else {
        unsafe { ptr.string_to_normalized_value(raw) }.ok_or_else(|| {
            "not a normalized 0..1 number or display text for this parameter".to_string()
        })
    }
}

struct ActivateContextImpl<'a, P: Plugin> {
    latency: &'a Cell<u32>,
    task_executor: &'a RefCell<TaskExecutor<P>>,
}

impl<P: Plugin> ActivateContext<P> for ActivateContextImpl<'_, P> {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Standalone
    }

    fn execute(&self, task: P::BackgroundTask) {
        (self.task_executor.borrow_mut())(task);
    }

    fn set_latency_samples(&self, samples: u32) {
        self.latency.set(samples);
    }

    fn set_current_voice_capacity(&self, _capacity: u32) {}
}

struct ProcessContextImpl<'a, P: Plugin> {
    input_events: &'a [PluginNoteEvent<P>],
    input_index: usize,
    output_events: &'a mut Vec<PluginNoteEvent<P>>,
    transport: Transport,
    latency: &'a Cell<u32>,
    tasks: &'a RefCell<Vec<P::BackgroundTask>>,
    restart_requested: &'a Cell<bool>,
}

impl<P: Plugin> ProcessContext<P> for ProcessContextImpl<'_, P> {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Standalone
    }

    fn execute_background(&self, task: P::BackgroundTask) {
        self.tasks.borrow_mut().push(task);
    }

    fn execute_gui(&self, task: P::BackgroundTask) {
        self.tasks.borrow_mut().push(task);
    }

    fn transport(&self) -> &Transport {
        &self.transport
    }

    fn next_event(&mut self) -> Option<PluginNoteEvent<P>> {
        let event = self.input_events.get(self.input_index).cloned();
        if event.is_some() {
            self.input_index += 1;
        }
        event
    }

    fn try_send_event(
        &mut self,
        event: PluginNoteEvent<P>,
    ) -> Result<(), (PluginNoteEvent<P>, SendEventError)> {
        if self.output_events.len() >= self.output_events.capacity() {
            return Err((event, SendEventError::HostBufferFull));
        }
        self.output_events.push(event);
        Ok(())
    }

    fn set_latency_samples(&self, samples: u32) {
        self.latency.set(samples);
    }

    fn request_restart(&self) {
        self.restart_requested.set(true);
    }

    fn set_current_voice_capacity(&self, _capacity: u32) {}
}

#[derive(Debug, Clone, Copy)]
struct ScheduledNoteEvent {
    sample: usize,
    note_on: bool,
    key: u8,
    velocity: f32,
}

fn scheduled_notes<P: Plugin>(
    notes: &[NoteSpec],
    sample_rate: f32,
    total_frames: usize,
) -> Result<Vec<ScheduledNoteEvent>, String> {
    if !notes.is_empty() && P::MIDI_INPUT == MidiConfig::None {
        return Err(format!(
            "{} does not accept MIDI note input; remove --note",
            P::NAME
        ));
    }
    let mut events = Vec::new();
    for note in notes {
        let start = (note.start_seconds * sample_rate as f64).round() as usize;
        let end =
            ((note.start_seconds + note.length_seconds) * sample_rate as f64).round() as usize;
        if start >= total_frames {
            continue;
        }
        events.push(ScheduledNoteEvent {
            sample: start,
            note_on: true,
            key: note.key,
            velocity: note.velocity,
        });
        if end < total_frames {
            events.push(ScheduledNoteEvent {
                sample: end,
                note_on: false,
                key: note.key,
                velocity: 0.0,
            });
        }
    }
    events.sort_by_key(|event| event.sample);
    Ok(events)
}

fn block_events<P: Plugin>(
    scheduled: &[ScheduledNoteEvent],
    cursor: &mut usize,
    block_start: usize,
    block_len: usize,
) -> Vec<PluginNoteEvent<P>> {
    let block_end = block_start + block_len;
    let mut events = Vec::new();
    while *cursor < scheduled.len() && scheduled[*cursor].sample < block_end {
        let event = scheduled[*cursor];
        *cursor += 1;
        let timing = (event.sample - block_start) as u32;
        if event.note_on {
            events.push(NoteEvent::NoteOn {
                timing,
                voice_id: VoiceID::Wildcard,
                channel: Channel::Number(0),
                key: Key::Number(event.key),
                velocity: event.velocity,
            });
        } else {
            events.push(NoteEvent::NoteOff {
                timing,
                voice_id: VoiceID::Wildcard,
                channel: Channel::Number(0),
                key: Key::Number(event.key),
                velocity: 0.0,
            });
        }
    }
    events
}

fn transport_for_block(block_start: usize, sample_rate: f32, tempo: f64) -> Transport {
    let mut transport = Transport::new(sample_rate);
    transport.playing = true;
    transport.tempo = Some(tempo);
    transport.time_sig_numerator = Some(4);
    transport.time_sig_denominator = Some(4);
    transport.pos_samples = Some(block_start as i64);
    let seconds = block_start as f64 / sample_rate as f64;
    transport.pos_seconds = Some(seconds);
    let beats = seconds * tempo / 60.0;
    transport.pos_beats = Some(beats);
    let bar_start = (beats / 4.0).floor() * 4.0;
    transport.bar_start_pos_beats = Some(bar_start);
    transport.bar_number = Some((beats / 4.0).floor() as i32);
    transport
}

fn make_buffer<'a>(channels: &'a mut [Vec<f32>], length: usize) -> Buffer<'a> {
    let mut buffer = Buffer::default();
    unsafe {
        buffer.set_slices(length, |slices| {
            slices.clear();
            for channel in channels.iter_mut() {
                slices.push(&mut channel[..length]);
            }
        });
    }
    buffer
}

unsafe fn make_aux_buffers<'a>(ports: &'a mut [Vec<Vec<f32>>], length: usize) -> Vec<Buffer<'a>> {
    let mut buffers = Vec::with_capacity(ports.len());
    for port in ports.iter_mut() {
        let mut buffer = Buffer::default();
        buffer.set_slices(length, |slices| {
            slices.clear();
            for channel in port.iter_mut() {
                slices.push(&mut channel[..length]);
            }
        });
        buffers.push(buffer);
    }
    buffers
}

fn trace_summary(values: &[f32]) -> (Option<f32>, Option<f32>, Option<f32>) {
    let finite: Vec<f32> = values
        .iter()
        .copied()
        .filter(|value| value.is_finite())
        .collect();
    if finite.is_empty() {
        (None, None, None)
    } else {
        let min = finite.iter().copied().fold(f32::INFINITY, f32::min);
        let max = finite.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let mean = finite.iter().map(|value| *value as f64).sum::<f64>() / finite.len() as f64;
        (Some(min), Some(max), Some(mean as f32))
    }
}

pub fn measure<P: Plugin>(options: &MeasureOptions) -> Result<MeasureReport, String> {
    let layouts = P::AUDIO_IO_LAYOUTS;
    if layouts.is_empty() {
        return Err(format!("{} declares no audio IO layouts", P::NAME));
    }
    let layout = layouts.get(options.layout).copied().ok_or_else(|| {
        format!(
            "--layout {} is out of range; {} has {} layout(s) (run `params` to list them)",
            options.layout + 1,
            P::NAME,
            layouts.len()
        )
    })?;
    let layout_report = layout_report(options.layout, &layout);
    let input_channels = layout_report.main_input_channels as usize;
    let output_channels = layout_report.main_output_channels as usize;
    if output_channels == 0 {
        return Err(format!(
            "layout {} ({}) has no main audio output",
            layout_report.index, layout_report.name
        ));
    }
    let block_size = options.block_size as usize;

    let (mut input, input_frames, sample_rate, signal_report, impulse_amplitude) =
        if let Some(path) = &options.input {
            if input_channels == 0 {
                return Err(format!(
                    "layout {} ({}) has no main audio input; --input cannot be used",
                    layout_report.index, layout_report.name
                ));
            }
            let wav = read_wav(path)?;
            if wav.channels.len() != input_channels {
                return Err(format!(
                    "{} has {} channel(s), but layout {} ({}) expects {} main input channel(s)",
                    path.display(),
                    wav.channels.len(),
                    layout_report.index,
                    layout_report.name,
                    input_channels
                ));
            }
            if let Some(requested) = options.sample_rate {
                if (requested - wav.sample_rate).abs() > 0.5 {
                    return Err(format!(
                        "--sample-rate {} does not match {}'s {} Hz; the host does not resample",
                        requested,
                        path.display(),
                        wav.sample_rate
                    ));
                }
            }
            let sample_rate = wav.sample_rate;
            let frames = wav.frames();
            let signal = json!({
                "kind": "wav",
                "path": path.display().to_string(),
                "frames": frames,
                "channels": wav.channels.len(),
                "sample_rate": sample_rate,
            });
            (wav.channels, frames, sample_rate, signal, None)
        } else {
            let kind = SignalKind::parse(options.signal.as_deref().unwrap_or("sine"))
                .ok_or_else(|| "unknown signal kind".to_string())?;
            let sample_rate = options.sample_rate.unwrap_or(48_000.0);
            let seconds = options.seconds.unwrap_or(1.0);
            let frames = (seconds * sample_rate as f64).round() as usize;
            if frames == 0 {
                return Err("--seconds produces no audio frames".to_string());
            }
            let request = SignalRequest {
                kind,
                sample_rate,
                channels: input_channels,
                frames,
                amplitude: options.amplitude,
                frequency: options.frequency,
                sweep_from: options.sweep_from,
                sweep_to: options.sweep_to,
                seed: options.seed,
            };
            let channels = generate(&request)?;
            let mut signal = json!({
                "kind": kind.name(),
                "frames": frames,
                "channels": input_channels,
                "amplitude": options.amplitude,
            });
            match kind {
                SignalKind::Sine => {
                    signal["frequency_hz"] = json!(options.frequency);
                }
                SignalKind::Sweep => {
                    signal["from_hz"] = json!(options.sweep_from);
                    signal["to_hz"] = json!(options.sweep_to);
                }
                SignalKind::Impulse => {
                    signal["impulse_index"] = json!(0);
                }
                SignalKind::Noise => {
                    signal["seed"] = json!(options.seed);
                }
                SignalKind::Silence => {}
            }
            let impulse_amplitude = (kind == SignalKind::Impulse).then_some(options.amplitude);
            (channels, frames, sample_rate, signal, impulse_amplitude)
        };

    if options.response.is_some() && impulse_amplitude.is_none() {
        return Err("--response needs --signal impulse (with no --input)".to_string());
    }
    let tail_frames = (options.tail_seconds * sample_rate as f64).round() as usize;
    let total_frames = input_frames + tail_frames;
    if total_frames == 0 {
        return Err("there are no frames to process".to_string());
    }

    // The statistics describe the signal that was fed in, without the appended silent tail.
    let input_stats = analyze_channels(&input, sample_rate);
    for channel in &mut input {
        channel.resize(total_frames, 0.0);
    }

    let sidechain = if let Some(path) = &options.sidechain {
        if layout.aux_input_ports.is_empty() {
            return Err(format!(
                "layout {} ({}) has no auxiliary input for --sidechain",
                layout_report.index, layout_report.name
            ));
        }
        let wav = read_wav(path)?;
        let expected = layout.aux_input_ports[0].get() as usize;
        if wav.channels.len() != expected {
            return Err(format!(
                "{} has {} channel(s), but the first auxiliary input of layout {} expects {}",
                path.display(),
                wav.channels.len(),
                layout_report.index,
                expected
            ));
        }
        if (wav.sample_rate - sample_rate).abs() > 0.5 {
            return Err(format!(
                "--sidechain {} is {} Hz but the main signal is {} Hz; the host does not resample",
                path.display(),
                wav.sample_rate,
                sample_rate
            ));
        }
        Some(wav.channels)
    } else {
        None
    };

    let scheduled = scheduled_notes::<P>(&options.notes, sample_rate, total_frames)?;

    let mut plugin = P::default();
    let task_executor = RefCell::new(plugin.task_executor());
    let params = plugin.params();
    let param_map = params.param_map();
    let mut entries: Vec<ParamEntry> = Vec::with_capacity(param_map.len());
    for (id, ptr, _group) in param_map {
        let name = unsafe { ptr.name() }.to_string();
        let unit = unsafe { ptr.unit() }.to_string();
        entries.push(ParamEntry {
            id,
            name,
            unit,
            ptr,
        });
    }
    // Give every smoother a clean start at its current (default) value, like the standalone
    // wrapper does before activation.
    for entry in &entries {
        unsafe {
            entry.ptr._internal_update_smoother(sample_rate, true);
        }
    }

    let mut parameters_set = Vec::new();
    for (id, raw) in &options.sets {
        let entry = entries
            .iter()
            .find(|entry| &entry.id == id)
            .ok_or_else(|| {
                format!(
                    "unknown parameter '{id}' for {}; run `params` to list parameter IDs",
                    P::NAME
                )
            })?;
        let normalized = resolve_normalized(entry.ptr, raw)
            .map_err(|reason| format!("--set {id}={raw}: {reason}"))?;
        unsafe {
            let _ = entry.ptr._internal_set_normalized_value(normalized);
            entry.ptr._internal_update_smoother(sample_rate, true);
        }
        let plain = unsafe { entry.ptr.preview_plain(normalized) };
        let display = unsafe { entry.ptr.normalized_value_to_string(normalized, true) };
        parameters_set.push(ParamChange {
            id: id.clone(),
            requested: raw.clone(),
            normalized,
            plain,
            display,
        });
    }

    let mut automation_points: Vec<AutomationPoint> = Vec::new();
    let mut automations: Vec<AutomationReport> = Vec::new();
    for (id, raw, time_seconds) in &options.automations {
        let entry = entries
            .iter()
            .find(|entry| &entry.id == id)
            .ok_or_else(|| {
                format!(
                    "unknown automation parameter '{id}' for {}; run `params` to list parameter IDs",
                    P::NAME
                )
            })?;
        let normalized = resolve_normalized(entry.ptr, raw)
            .map_err(|reason| format!("--automate {id}={raw}@{time_seconds}: {reason}"))?;
        let sample = (time_seconds * sample_rate as f64).round() as usize;
        if sample >= total_frames {
            return Err(format!(
                "--automate {id}={raw}@{time_seconds} is at or past the end of the audio ({} s)",
                total_frames as f64 / sample_rate as f64
            ));
        }
        let display = unsafe { entry.ptr.normalized_value_to_string(normalized, true) };
        automations.push(AutomationReport {
            id: id.clone(),
            requested: raw.clone(),
            normalized,
            display,
            time_seconds: *time_seconds,
            sample,
        });
        automation_points.push(AutomationPoint {
            sample,
            ptr: entry.ptr,
            normalized,
        });
    }
    automation_points.sort_by_key(|point| point.sample);
    let mut next_automation = 0usize;

    let mut trace_states = Vec::new();
    for id in &options.traces {
        let entry = entries
            .iter()
            .find(|entry| &entry.id == id)
            .ok_or_else(|| {
                format!(
                    "unknown trace parameter '{id}' for {}; run `params` to list parameter IDs",
                    P::NAME
                )
            })?;
        trace_states.push(TraceState {
            id: entry.id.clone(),
            name: entry.name.clone(),
            unit: entry.unit.clone(),
            ptr: entry.ptr,
        });
    }

    let process_mode = match options.mode {
        HostMode::Offline => ProcessMode::Offline,
        HostMode::Realtime => ProcessMode::Realtime,
    };
    let buffer_config = BufferConfig {
        sample_rate,
        min_buffer_size: None,
        max_buffer_size: options.block_size,
        process_mode,
    };
    let latency = Cell::new(0u32);
    let restart_requested = Cell::new(false);
    let activated = {
        let mut context = ActivateContextImpl {
            latency: &latency,
            task_executor: &task_executor,
        };
        plugin.activate(&layout, &buffer_config, &mut context)
    };
    if !activated {
        return Err(format!(
            "{} refused to activate layout {} ({}) with a {}-sample block size",
            P::NAME,
            layout_report.index,
            layout_report.name,
            options.block_size
        ));
    }
    plugin.reset();

    let mut output: Vec<Vec<f32>> = (0..output_channels)
        .map(|_| Vec::with_capacity(total_frames))
        .collect();
    let mut trace_values: Vec<Vec<f32>> = vec![Vec::new(); trace_states.len()];
    let mut scheduled_cursor = 0usize;
    let mut total_process_seconds = 0f64;
    let mut max_block_ms = 0f64;
    let mut block_count = 0usize;
    let mut midi_output_events = 0usize;
    let mut block_start = 0usize;

    while block_start < total_frames {
        while let Some(point) = automation_points.get(next_automation) {
            if point.sample > block_start {
                break;
            }
            unsafe {
                let _ = point.ptr._internal_set_normalized_value(point.normalized);
                point.ptr._internal_update_smoother(sample_rate, false);
            }
            next_automation += 1;
        }
        let block_len = block_size.min(total_frames - block_start);
        let events = block_events::<P>(&scheduled, &mut scheduled_cursor, block_start, block_len);

        let mut main_storage: Vec<Vec<f32>> = (0..output_channels)
            .map(|_| vec![0.0f32; block_len])
            .collect();
        for channel in 0..output_channels.min(input_channels) {
            main_storage[channel]
                .copy_from_slice(&input[channel][block_start..block_start + block_len]);
        }

        let mut aux_input_storage: Vec<Vec<Vec<f32>>> = layout
            .aux_input_ports
            .iter()
            .map(|channels| vec![vec![0.0f32; block_len]; channels.get() as usize])
            .collect();
        if let Some(sidechain) = &sidechain {
            if let Some(first_port) = aux_input_storage.first_mut() {
                for (channel, buffer) in first_port.iter_mut().enumerate() {
                    if let Some(source) = sidechain.get(channel) {
                        if block_start < source.len() {
                            let available = (source.len() - block_start).min(block_len);
                            buffer[..available]
                                .copy_from_slice(&source[block_start..block_start + available]);
                        }
                    }
                }
            }
        }
        let mut aux_output_storage: Vec<Vec<Vec<f32>>> = layout
            .aux_output_ports
            .iter()
            .map(|channels| vec![vec![0.0f32; block_len]; channels.get() as usize])
            .collect();

        let mut output_events: Vec<PluginNoteEvent<P>> = Vec::with_capacity(1024);
        let tasks: RefCell<Vec<P::BackgroundTask>> = RefCell::new(Vec::new());

        {
            let mut main_buffer = make_buffer(&mut main_storage, block_len);
            let mut aux_input_buffers =
                unsafe { make_aux_buffers(&mut aux_input_storage, block_len) };
            let mut aux_output_buffers =
                unsafe { make_aux_buffers(&mut aux_output_storage, block_len) };
            let mut aux = AuxiliaryBuffers {
                inputs: &mut aux_input_buffers,
                outputs: &mut aux_output_buffers,
            };
            let mut context = ProcessContextImpl {
                input_events: &events,
                input_index: 0,
                output_events: &mut output_events,
                transport: transport_for_block(block_start, sample_rate, options.tempo),
                latency: &latency,
                tasks: &tasks,
                restart_requested: &restart_requested,
            };

            let started = Instant::now();
            let status = plugin.process(&mut main_buffer, &mut aux, &mut context);
            let elapsed = started.elapsed().as_secs_f64();
            total_process_seconds += elapsed;
            max_block_ms = max_block_ms.max(elapsed * 1000.0);
            block_count += 1;

            if let ProcessStatus::Error(message) = status {
                plugin.deactivate();
                return Err(format!(
                    "{} returned a processing error in block {}: {message}",
                    P::NAME,
                    block_count
                ));
            }

            let pending: Vec<P::BackgroundTask> = tasks.borrow_mut().drain(..).collect();
            for task in pending {
                (task_executor.borrow_mut())(task);
            }

            for (channel, slice) in main_buffer.as_slice_immutable().iter().enumerate() {
                output[channel].extend_from_slice(slice);
            }
            midi_output_events += output_events.len();
        }

        for (state, values) in trace_states.iter().zip(trace_values.iter_mut()) {
            values.push(unsafe { state.ptr.modulated_plain_value() });
        }

        block_start += block_len;
    }

    plugin.deactivate();

    let audio_seconds = total_frames as f64 / sample_rate as f64;
    let mean_block_ms = if block_count > 0 {
        total_process_seconds / block_count as f64 * 1000.0
    } else {
        0.0
    };
    let realtime_factor = if total_process_seconds > 0.0 {
        Some(audio_seconds / total_process_seconds)
    } else {
        None
    };
    let (measured_first_output_samples, measured_peak_samples) = if impulse_amplitude.is_some() {
        (
            first_non_silent_position(&output).map(|index| index as i64),
            peak_position(&output).map(|(index, _)| index as i64),
        )
    } else {
        (None, None)
    };
    let output_stats = analyze_channels(&output, sample_rate);
    let traces: Vec<TraceReport> = trace_states
        .iter()
        .zip(trace_values)
        .map(|(state, values)| {
            let (min, max, mean) = trace_summary(&values);
            TraceReport {
                id: state.id.clone(),
                name: state.name.clone(),
                unit: state.unit.clone(),
                values,
                min,
                max,
                mean,
            }
        })
        .collect();

    let report = MeasureReport {
        plugin: plugin_report::<P>(),
        sample_rate,
        block_size: options.block_size,
        process_mode: match options.mode {
            HostMode::Offline => "offline".to_string(),
            HostMode::Realtime => "realtime".to_string(),
        },
        layout: layout_report,
        signal: signal_report,
        input: input_stats,
        output: output_stats,
        latency: LatencyReport {
            reported_samples: latency.get(),
            measured_first_output_samples,
            measured_peak_samples,
        },
        cpu: CpuReport {
            process_seconds: total_process_seconds,
            blocks: block_count,
            mean_block_ms,
            max_block_ms,
            audio_seconds,
            realtime_factor,
        },
        parameters_set,
        automations,
        traces,
        midi_output_events,
    };

    if let Some(path) = &options.output {
        write_wav(path, &output, sample_rate)?;
    }
    if let Some(path) = &options.response {
        write_frequency_response_csv(path, &output, sample_rate, options.amplitude)?;
    }
    if let Some(path) = &options.report {
        let json = serde_json::to_string_pretty(&report)
            .map_err(|error| format!("could not serialize the report: {error}"))?;
        std::fs::write(path, format!("{json}\n"))
            .map_err(|error| format!("{}: {error}", path.display()))?;
    }

    Ok(report)
}

pub fn write_report(path: &std::path::Path, value: &impl Serialize) -> Result<(), String> {
    let json = serde_json::to_string_pretty(value)
        .map_err(|error| format!("could not serialize the report: {error}"))?;
    std::fs::write(path, format!("{json}\n"))
        .map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[derive(Params)]
    struct GainParams {
        #[id = "gain"]
        gain: FloatParam,
    }

    impl Default for GainParams {
        fn default() -> Self {
            Self {
                gain: FloatParam::new("Gain", 1.0, FloatRange::Linear { min: 0.0, max: 2.0 }),
            }
        }
    }

    #[derive(Default)]
    struct GainPlugin {
        params: Arc<GainParams>,
    }

    impl Plugin for GainPlugin {
        const NAME: &'static str = "Gain Test";
        const VENDOR: &'static str = "VST Craft";
        const URL: &'static str = "";
        const EMAIL: &'static str = "";
        const VERSION: &'static str = "0.0.0";
        const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        }];

        type Editor = ();
        type SysExMessage = ();
        type BackgroundTask = ();

        fn params(&self) -> Arc<dyn Params> {
            self.params.clone()
        }

        fn process(
            &mut self,
            buffer: &mut Buffer,
            _aux: &mut AuxiliaryBuffers,
            _context: &mut impl ProcessContext<Self>,
        ) -> ProcessStatus {
            let gain = self.params.gain.value();
            for channel in buffer.as_slice() {
                for sample in channel.iter_mut() {
                    *sample *= gain;
                }
            }
            ProcessStatus::Normal
        }
    }

    fn impulse_options() -> MeasureOptions {
        MeasureOptions {
            signal: Some("impulse".to_string()),
            seconds: Some(0.05),
            block_size: 128,
            ..MeasureOptions::default()
        }
    }

    #[test]
    fn driver_feeds_sets_traces_and_captures_a_gain() {
        let mut options = impulse_options();
        options.sets.push(("gain".to_string(), "0.25".to_string()));
        options.traces.push("gain".to_string());

        let report = measure::<GainPlugin>(&options).unwrap();
        assert_eq!(report.output.frames, 2_400);
        assert_eq!(report.layout.index, 1);
        assert_eq!(report.latency.reported_samples, 0);
        assert_eq!(report.latency.measured_peak_samples, Some(0));
        assert!((report.output.peak - 0.25).abs() < 1e-5);
        assert_eq!(report.parameters_set.len(), 1);
        assert_eq!(report.parameters_set[0].normalized, 0.25);
        assert_eq!(report.parameters_set[0].plain, 0.5);
        assert_eq!(report.traces.len(), 1);
        assert_eq!(report.traces[0].values.len(), report.cpu.blocks);
        assert!(report
            .traces
            .first()
            .and_then(|trace| trace.mean)
            .is_some_and(|mean| (mean - 0.5).abs() < 1e-5));
    }

    #[test]
    fn driver_reads_generated_sine_without_clipping() {
        let mut options = MeasureOptions {
            signal: Some("sine".to_string()),
            seconds: Some(0.05),
            ..MeasureOptions::default()
        };
        options.amplitude = 0.25;

        let report = measure::<GainPlugin>(&options).unwrap();
        assert_eq!(report.signal["kind"], "sine");
        assert_eq!(report.output.frames, 2_400);
        assert_eq!(report.output.non_finite_samples, 0);
        assert!(report.output.peak <= 0.25 + 1e-5);
        assert!(report.output.rms > 0.1);
        assert!(report.latency.measured_peak_samples.is_none());
    }

    #[test]
    fn automation_changes_a_parameter_at_the_next_block() {
        let mut options = MeasureOptions {
            signal: Some("sine".to_string()),
            seconds: Some(0.05),
            block_size: 128,
            ..MeasureOptions::default()
        };
        options.sets.push(("gain".to_string(), "0.25".to_string()));
        options
            .automations
            .push(("gain".to_string(), "0.75".to_string(), 0.025));
        options.traces.push("gain".to_string());

        let report = measure::<GainPlugin>(&options).unwrap();
        assert_eq!(report.automations.len(), 1);
        assert_eq!(report.automations[0].sample, 1_200);
        let trace = &report.traces[0].values;
        // 1200 samples is 9.375 blocks of 128; the change lands at the start of block 10.
        assert!(trace[..10].iter().all(|&value| (value - 0.5).abs() < 1e-5));
        assert!(trace[10..].iter().all(|&value| (value - 1.5).abs() < 1e-5));
    }

    #[test]
    fn driver_reports_unknown_parameters_and_out_of_range_layouts() {
        let mut options = impulse_options();
        options
            .sets
            .push(("missing".to_string(), "0.5".to_string()));
        let error = measure::<GainPlugin>(&options).unwrap_err();
        assert!(error.contains("unknown parameter"));

        let mut options = impulse_options();
        options.layout = 7;
        let error = measure::<GainPlugin>(&options).unwrap_err();
        assert!(error.contains("out of range"));
    }
}
