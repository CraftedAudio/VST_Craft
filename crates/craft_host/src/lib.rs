//! A small offline host for the same nice-plug `Plugin` implementations that the standalone
//! applications and the CLAP/VST3 bundles use.
//!
//! The standalone binaries call [`run`] from their `main`. With no recognised subcommand the
//! original nice-plug standalone runs exactly as before (GUI, audio devices, `FP_*` debug helpers).
//! The `measure`, `analyze` and `params` subcommands instead drive the plugin headlessly without an
//! audio device, so they can generate a signal, capture the output and report measurements.

mod analysis;
mod audio;
mod cli;
mod driver;
mod signals;

use std::process::ExitCode;

use nice_plug::prelude::*;
use serde_json::json;

use crate::analysis::{analyze_channels, compare_channels, AudioStats};
use crate::audio::read_wav;
use crate::cli::{parse_analyze, parse_measure, parse_params, AnalyzeOptions};
use crate::driver::{
    layout_reports, measure, plugin_report, write_report, CpuReport, LatencyReport, MeasureReport,
};

fn wants_help(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--help" || arg == "-h")
}

pub fn run<P: Plugin>() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("measure") => run_measure::<P>(&args[1..]),
        Some("analyze") => run_analyze(&args[1..]),
        Some("params") => run_params::<P>(&args[1..]),
        Some("help") | Some("--host-help") => {
            print_help::<P>();
            Ok(())
        }
        _ => {
            #[cfg(feature = "standalone")]
            {
                let ok = nice_plug::wrapper::standalone::nice_export_standalone_with_args::<P, _>(
                    std::env::args(),
                );
                return if ok {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                };
            }
            #[cfg(not(feature = "standalone"))]
            {
                eprintln!(
                    "craft_host: the GUI standalone is not available without the `standalone` feature"
                );
                return ExitCode::from(2);
            }
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("craft_host: {message}");
            ExitCode::from(2)
        }
    }
}

fn run_measure<P: Plugin>(args: &[String]) -> Result<(), String> {
    if wants_help(args) {
        print_measure_help::<P>();
        return Ok(());
    }
    let options = parse_measure(args)?;
    let report = measure::<P>(&options)?;
    if options.json {
        let json = serde_json::to_string_pretty(&report)
            .map_err(|error| format!("could not serialize the report: {error}"))?;
        println!("{json}");
    } else {
        print_measure_report(&report, &options);
    }
    Ok(())
}

fn run_analyze(args: &[String]) -> Result<(), String> {
    if wants_help(args) {
        print_analyze_help();
        return Ok(());
    }
    let options = parse_analyze(args)?;
    report_analysis(&options)
}

fn report_analysis(options: &AnalyzeOptions) -> Result<(), String> {
    let first = read_wav(&options.file)?;
    let stats = analyze_channels(&first.channels, first.sample_rate);
    let against = if let Some(path) = &options.against {
        let second = read_wav(path)?;
        if second.channels.len() != first.channels.len() {
            return Err(format!(
                "{} has {} channel(s), but {} has {}",
                path.display(),
                second.channels.len(),
                options.file.display(),
                first.channels.len()
            ));
        }
        if (second.sample_rate - first.sample_rate).abs() > 0.5 {
            return Err(format!(
                "{} is {} Hz, but {} is {} Hz",
                path.display(),
                second.sample_rate,
                options.file.display(),
                first.sample_rate
            ));
        }
        let comparison = compare_channels(&first.channels, &second.channels);
        Some((path, comparison))
    } else {
        None
    };

    let report = json!({
        "audio": stats,
        "against": against.as_ref().map(|(path, comparison)| json!({
            "path": path.display().to_string(),
            "comparison": comparison,
        })),
    });

    if let Some(path) = &options.report {
        write_report(path, &report)?;
    }
    if options.json {
        let json = serde_json::to_string_pretty(&report)
            .map_err(|error| format!("could not serialize the report: {error}"))?;
        println!("{json}");
    } else {
        println!("{}", options.file.display());
        print_audio_stats("audio", &stats);
        if let Some((path, comparison)) = &against {
            println!("against {}", path.display());
            println!(
                "  difference: max {} ({}), RMS {} ({}), bit-identical: {}, non-finite differences: {}",
                format_linear(comparison.max_abs_difference),
                format_db(comparison.max_abs_difference_dbfs),
                format_linear(comparison.rms_difference),
                format_db(comparison.rms_difference_dbfs),
                comparison.bit_identical,
                comparison.non_finite_differences,
            );
        }
    }
    Ok(())
}

fn run_params<P: Plugin>(args: &[String]) -> Result<(), String> {
    if wants_help(args) {
        print_params_help();
        return Ok(());
    }
    let options = parse_params(args)?;
    let plugin = plugin_report::<P>();
    let layouts = layout_reports::<P>();

    let local_plugin = P::default();
    let params = local_plugin.params();
    let param_map = params.param_map();
    let mut parameters = Vec::with_capacity(param_map.len());
    for (id, ptr, group) in &param_map {
        let (name, unit, default_normalized, default_plain, display) = unsafe {
            let name = ptr.name().to_string();
            let unit = ptr.unit().to_string();
            let default_normalized = ptr.default_normalized_value();
            let default_plain = ptr.preview_plain(default_normalized);
            let display = ptr.normalized_value_to_string(default_normalized, true);
            (name, unit, default_normalized, default_plain, display)
        };
        parameters.push(json!({
            "id": id,
            "name": name,
            "unit": unit,
            "group": group,
            "default_normalized": default_normalized,
            "default_plain": default_plain,
            "default_display": display,
        }));
    }

    if options.json {
        let json = serde_json::to_string_pretty(&json!({
            "plugin": plugin,
            "layouts": layouts,
            "parameters": parameters,
        }))
        .map_err(|error| format!("could not serialize the parameters: {error}"))?;
        println!("{json}");
    } else {
        println!("{} — {} {}", plugin.name, plugin.vendor, plugin.version);
        println!("Layouts:");
        for layout in &layouts {
            print_layout(layout);
        }
        println!();
        println!("Parameters ({}):", parameters.len());
        println!("  {:<22} {:<30} {:<12} shown as", "id", "name", "default");
        for parameter in &parameters {
            let id = parameter["id"].as_str().unwrap_or("");
            let name = parameter["name"].as_str().unwrap_or("");
            let normalized = parameter["default_normalized"].as_f64().unwrap_or(0.0);
            let display = parameter["default_display"].as_str().unwrap_or("");
            println!("  {id:<22} {name:<30} {normalized:<12.4} {display}");
        }
    }
    Ok(())
}

fn print_layout(layout: &driver::LayoutReport) {
    let mut ports = format!(
        "{} in, {} out",
        layout.main_input_channels, layout.main_output_channels
    );
    if !layout.aux_input_ports.is_empty() {
        ports.push_str(&format!(", aux in {:?}", layout.aux_input_ports));
    }
    if !layout.aux_output_ports.is_empty() {
        ports.push_str(&format!(", aux out {:?}", layout.aux_output_ports));
    }
    println!("  {:>2}: {} ({})", layout.index, layout.name, ports);
}

fn format_db(value: Option<f32>) -> String {
    match value {
        Some(value) => format!("{value:.2} dB"),
        None => "silent".to_string(),
    }
}

fn format_linear(value: Option<f32>) -> String {
    match value {
        Some(value) => format!("{value:.6}"),
        None => "n/a".to_string(),
    }
}

fn print_audio_stats(label: &str, stats: &AudioStats) {
    println!(
        "  {label}: {} frames, {} ch, {} Hz; peak {} ({}), RMS {} ({}), true peak {} ({}), DC {:.6}",
        stats.frames,
        stats.channels,
        stats.sample_rate,
        stats.peak,
        format_db(stats.peak_dbfs),
        stats.rms,
        format_db(stats.rms_dbfs),
        stats.true_peak,
        format_db(stats.true_peak_dbtp),
        stats.dc_offset_max_abs,
    );
    if let Some(lufs) = stats.loudness_integrated_lufs {
        let range = stats
            .loudness_range_lu
            .map_or("n/a".to_string(), |range| format!("{range:.2} LU"));
        println!("         integrated loudness {lufs:.2} LUFS, range {range}");
    }
    if stats.non_finite_samples > 0 || stats.samples_above_full_scale > 0 {
        println!(
            "         non-finite samples {}, samples above full scale {}",
            stats.non_finite_samples, stats.samples_above_full_scale
        );
    }
}

fn print_measure_report(report: &MeasureReport, options: &crate::cli::MeasureOptions) {
    println!(
        "{} — {} {}",
        report.plugin.name, report.plugin.vendor, report.plugin.version
    );
    println!(
        "  {} Hz, block {}, layout {} ({}), {}",
        report.sample_rate,
        report.block_size,
        report.layout.index,
        report.layout.name,
        report.process_mode
    );
    println!("  signal: {}", report.signal);
    print_audio_stats("input", &report.input);
    print_audio_stats("output", &report.output);
    let LatencyReport {
        reported_samples,
        measured_first_output_samples,
        measured_peak_samples,
    } = report.latency;
    println!(
        "  latency: reported {reported_samples} samples; measured first {}, peak {}",
        format_offset(measured_first_output_samples),
        format_offset(measured_peak_samples)
    );
    let CpuReport {
        process_seconds,
        blocks,
        mean_block_ms,
        max_block_ms,
        realtime_factor,
        ..
    } = report.cpu;
    println!(
        "  CPU: {:.3} s in {} blocks ({:.3} ms mean, {:.3} ms max), {}x realtime",
        process_seconds,
        blocks,
        mean_block_ms,
        max_block_ms,
        realtime_factor.map_or("n/a".to_string(), |factor| format!("{factor:.1}"))
    );
    if report.midi_output_events > 0 {
        println!("  MIDI output events: {}", report.midi_output_events);
    }
    for set in &report.parameters_set {
        println!(
            "  set {} = {} (normalized {:.4}, {})",
            set.id, set.display, set.normalized, set.requested
        );
    }
    for automation in &report.automations {
        println!(
            "  automate {} -> {} at {} s (sample {})",
            automation.id, automation.display, automation.time_seconds, automation.sample
        );
    }
    for trace in &report.traces {
        println!(
            "  trace {} ({}): {} blocks, min {}, max {}, mean {}",
            trace.id,
            trace.name,
            trace.values.len(),
            trace
                .min
                .map_or("n/a".to_string(), |value| format!("{value:.4}")),
            trace
                .max
                .map_or("n/a".to_string(), |value| format!("{value:.4}")),
            trace
                .mean
                .map_or("n/a".to_string(), |value| format!("{value:.4}")),
        );
    }
    if let Some(path) = &options.output {
        println!("  wrote audio: {}", path.display());
    }
    if let Some(path) = &options.response {
        println!("  wrote frequency response: {}", path.display());
    }
    if let Some(path) = &options.report {
        println!("  wrote report: {}", path.display());
    }
}

fn format_offset(value: Option<i64>) -> String {
    match value {
        Some(value) => format!("{value} samples"),
        None => "n/a".to_string(),
    }
}

fn print_help<P: Plugin>() {
    println!("VST Craft offline host for {}", P::NAME);
    println!();
    println!("Usage:");
    println!("  <plugin_standalone> [nice-plug standalone options]   GUI + audio standalone");
    println!("  <plugin_standalone> measure [options]               render offline and measure");
    println!("  <plugin_standalone> analyze FILE [options]          measure a WAV file");
    println!("  <plugin_standalone> params [--json]                 list layouts and parameters");
    println!("  <plugin_standalone> help                            this message");
    println!();
    println!("Run `measure --help`, `analyze --help` or `params --help` for their options.");
    println!(
        "With no such subcommand the original nice-plug standalone arguments are passed through."
    );
}

fn print_measure_help<P: Plugin>() {
    println!("{} — offline measurement", P::NAME);
    println!("Usage: <plugin_standalone> measure [options]");
    println!();
    println!("Input (one of):");
    println!("  --input PATH              process a WAV file (channels must match the layout)");
    println!("  --signal KIND             sine (default), sweep, impulse, noise or silence");
    println!("  --seconds SECONDS         generated signal length (default 1.0)");
    println!("  --tail SECONDS            append silence after the input (default 0)");
    println!("  --frequency HZ            sine frequency (default 1000)");
    println!("  --sweep-from HZ           sweep start (default 20)");
    println!("  --sweep-to HZ             sweep end (default 20000)");
    println!("  --amplitude A             signal amplitude (default 0.5)");
    println!("  --seed N                  noise seed (default 1)");
    println!("  --sidechain PATH          WAV for the first auxiliary input port");
    println!("  --note SPEC               play MIDI note: KEY[@START[+LENGTH]][:VELOCITY]");
    println!("                            (repeatable; default START 0, LENGTH 0.5, VELOCITY 0.8)");
    println!("  --tempo BPM               transport tempo (default 120)");
    println!();
    println!("Processing (same for every plugin):");
    println!(
        "  --sample-rate HZ          generated signal rate (default 48000; WAV keeps its rate)"
    );
    println!("  --block-size N            maximum process block in frames (default 512)");
    println!("  --layout N                1-based audio IO layout (default 1; see `params`)");
    println!("  --mode offline|realtime   process mode (default offline)");
    println!(
        "  --set ID=VALUE            set a parameter by ID (repeatable); VALUE is normalized 0..1"
    );
    println!("                            or the parameter's own display text");
    println!("  --automate ID=VALUE@SECONDS");
    println!("                            change a parameter at block boundaries (repeatable)");
    println!("  --trace ID                record a parameter's plain value after each block (repeatable)");
    println!();
    println!("Output:");
    println!("  --output PATH             write the processed audio as 32-bit float WAV");
    println!("  --report PATH             write the full JSON measurement report");
    println!("  --response PATH           write the impulse-response spectrum as CSV");
    println!("                            (needs --signal impulse)");
    println!("  --json                    print the JSON report instead of the summary");
    println!("  --help                    this message");
}

fn print_analyze_help() {
    println!("Measure a WAV file");
    println!(
        "Usage: <plugin_standalone> analyze FILE [--against OTHER.wav] [--report PATH] [--json]"
    );
}

fn print_params_help() {
    println!("List audio layouts and parameters of this plugin");
    println!("Usage: <plugin_standalone> params [--json]");
}
