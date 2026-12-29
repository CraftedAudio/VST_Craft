# craft_host

The offline measurement host used by every plugin's standalone binary. Each plugin's `src/main.rs`
calls `craft_host::run::<Plugin>()`. With no subcommand, this forwards to the original nice-plug
standalone (audio device, editor, `FP_*` helpers). With a subcommand it drives the same plugin
headlessly: no audio device, no editor, deterministic offline processing, captured output and a
measurement report.

The host calls the plugin's `Plugin` implementation directly, the same way the standalone does.
It does not load the CLAP or VST3 bundle, so it measures the DSP, parameter and layout behaviour;
a later CLAP-only loader (using `clap-sys`, already a nice-plug dependency) will cover the exported
bundle boundary.

## Quick start

```powershell
# What layouts and parameter IDs does this plugin have?
cargo run -p contour_eq --features standalone -- params

# Run a 1 kHz sine for one second, print the measurements as a table.
cargo run -p contour_eq --features standalone -- measure --signal sine --frequency 1000

# Same, but write the processed audio, a JSON report and the frequency response.
cargo run -p contour_eq --features standalone -- measure --signal impulse `
  --seconds 2 --tail 1 --output out.wav --report report.json --response response.csv

# Set parameters and record a meter or gain-reduction parameter after each block.
cargo run -p b_comp --features standalone -- measure --seconds 1 `
  --set "threshold=-30 dB" --set "ratio=0.7" --trace threshold

# Analyse an existing WAV, and compare two renders sample by sample.
cargo run -p contour_eq --features standalone -- analyze out.wav --against reference.wav
```

The original standalone is unchanged: the following still opens the editor and uses an audio
device (or the dummy backend for a GUI-only check):

```powershell
cargo run -p contour_eq --features standalone --release -- --backend dummy
```

## Subcommands

- **`measure`** — generate or read a signal, process it offline through the plugin, then print a
  summary or `--json`, optionally write `--output`, `--report` and `--response`.
- **`analyze FILE`** — measure a WAV file without loading a plugin. `--against OTHER.wav` compares
  two files (shorter files are taken as silent past their end; the channel count and sample rate
  must match). Writes `--report` and/or prints `--json`.
- **`params`** — list the plugin's audio layouts and parameter IDs with their defaults. `--json`
  gives the full values.
- **`help`** — list the subcommands. `measure --help`, `analyze --help` and `params --help` show
  their own options.

Run any `measure` option through `--help` for the complete list. The main ones:

| Option | Meaning |
|---|---|
| `--input FILE.wav` | process a WAV file instead of a generated signal |
| `--signal sine\|sweep\|impulse\|noise\|silence` | generated test signal (default `sine`) |
| `--seconds N` | generated length (default 1) |
| `--tail N` | append N seconds of silence after the signal |
| `--frequency HZ`, `--sweep-from HZ`, `--sweep-to HZ`, `--amplitude A`, `--seed N` | signal settings |
| `--sample-rate HZ` | generated rate (default 48000); with `--input`, the WAV's rate is used |
| `--block-size N` | maximum process block (default 512) |
| `--layout N` | one-based audio IO layout from `params` (default 1) |
| `--mode offline\|realtime` | `BufferConfig::process_mode` (default offline) |
| `--set ID=VALUE` | set a parameter; a number is normalized 0..1, anything else is display text |
| `--automate ID=VALUE@SECONDS` | change a parameter at the start of the first block at or after that time (repeatable) |
| `--trace ID` | record the parameter's plain value after each block |
| `--sidechain FILE.wav` | feed the first auxiliary input port |
| `--note KEY[@START[+LENGTH]][:VELOCITY]` | play a MIDI note (repeatable; default start 0, length 0.5, velocity 0.8) |
| `--tempo BPM` | transport tempo (default 120) |
| `--output FILE.wav` | write 32-bit float output audio |
| `--report FILE.json` | write the full JSON report |
| `--response FILE.csv` | write the impulse-response magnitude spectrum (needs `--signal impulse`) |
| `--json` | print the JSON report instead of the summary |

## What is measured

- Input and output: sample peak, RMS, 4x-interpolated true peak, DC offset, samples above full
  scale, non-finite samples, per-channel values, and integrated loudness and range (EBU R128 via
  `craft_dsp::loudness`, for mono and stereo only).
- Latency: what the plugin reports through the activation and process contexts, plus two readings
  from an impulse response — the first sample above the silence floor and the largest sample.
  Filter pre-ringing can make the first reading earlier than the reported latency; the peak is the
  useful companion for a look-ahead processor.
- CPU: wall time spent inside `Plugin::process`, per-block mean and maximum, and the ratio to the
  audio duration (offline only; not a realtime scheduling/jitter test).
- Optional per-block traces of any parameter (meters, gain reduction, etc.) in plain units.
- `--automate` changes: applied at block boundaries (not split inside a block).
- `--response`: magnitude response in dB per channel, from an FFT of the captured impulse response.
- `analyze`: the same file statistics for any WAV, plus sample-by-sample comparison against a
  second file (maximum and RMS difference, bit-identical flag, non-finite differences).

The host allocates all audio layouts' main and auxiliary buffers, pre-fills main inputs the way
nice-plug hosts do, passes auxiliary inputs (zero unless `--sidechain` feeds the first port) and
sends MIDI note on/off events at sample offsets. Parameter changes are applied by ID before
processing, with smoothers snapped like the standalone does. Any background tasks the plugin
schedules are executed between blocks. The report is the same shape for every plugin; plugins
with more layouts, sidechain ports or MIDI input just expose more of those through the same flags.
