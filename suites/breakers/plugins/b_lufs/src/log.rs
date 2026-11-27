//! CSV logs: a header describing the measurement, then one row per measured second with the
//! readings of all three methods and the warnings (an asterisk while a warning was lit).
//!
//! Real-time logs are written as the rows arrive, on the background thread. Off-line logs keep
//! up to four hours of rows in memory and are written when the plugin is closed.

use crate::params::{BLUFSParams, Method, Slope};
use breakers_dsp::loudness::LogRow;
use nice_plug::prelude::{BoolParam, EnumParam, FloatParam};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// An off-line log holds this many seconds (four hours).
pub const OFFLINE_ROWS: usize = 4 * 3600;

/// A log row on its way to a file.
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    pub row: LogRow,
    /// The host's timeline position at the end of the second, if it reports one.
    pub position: Option<f64>,
    /// The method on the panel, for the Peak to Loudness Ratio column.
    pub method: usize,
}

/// An open real-time log.
pub struct CsvLog {
    pub path: PathBuf,
    out: BufWriter<File>,
    pub rows: u64,
}

impl CsvLog {
    /// Creates the file and writes the header.
    pub fn create(path: &Path, header: &str) -> std::io::Result<Self> {
        let mut out = BufWriter::new(File::create(path)?);
        out.write_all(header.as_bytes())?;
        out.flush()?;
        Ok(Self { path: path.to_owned(), out, rows: 0 })
    }

    pub fn write(&mut self, entry: &Entry) -> std::io::Result<()> {
        self.out.write_all(line(entry).as_bytes())?;
        self.out.flush()?;
        self.rows += 1;
        Ok(())
    }
}

/// Writes an off-line log in one go.
pub fn write_offline(path: &Path, header: &str, entries: &[Entry]) -> std::io::Result<()> {
    let mut out = BufWriter::new(File::create(path)?);
    out.write_all(header.as_bytes())?;
    for e in entries {
        out.write_all(line(e).as_bytes())?;
    }
    out.flush()
}

const COLUMNS: &str = "Time,Position,Momentary,Short Term,Long Term EBU,Long Term LM1,Long Term DIAL,Range (LU),True Peak (dBTP),True Peak Max (dBTP),Momentary Max,Short Term Max,PLR (LU),Dynamics PSR (LU),Dialog,Short Term Max Warning,Short Term Min Warning,True Peak Max Warning";

/// The settings the log was made with, then the column names.
pub fn header(p: &BLUFSParams, layout: usize, kind: &str) -> String {
    let off = |v: Option<f32>| v.map_or("Off".to_owned(), |v| format!("{v:.1}"));
    let unit = crate::unit(p);
    let filter = |on: &BoolParam, f: &FloatParam, slope: &EnumParam<Slope>| if on.value() { format!("{:.0} Hz {slope}", f.value()) } else { "Off".to_owned() };
    let lines = [
        format!("B-LUFS loudness log ({kind})"),
        format!("Created,{}", utc_now()),
        format!("Method,{}", p.method),
        format!("Channels,{}", p.channels.value().label(layout)),
        format!("Weighting,{}", p.weighting),
        format!("Units,{unit}"),
        format!("Short Time,{}", if p.method.value() == Method::Ebu { "3 sec (EBU)".to_owned() } else { p.short_time.to_string() }),
        format!("Target,{}", off(p.target())),
        format!("Short Term Max,{}", off(p.st_max())),
        format!("Short Term Min,{}", off(p.st_min())),
        format!("True Peak Max,{:.1}", p.tp_max.value()),
        format!("HPF,{}", filter(&p.hpf_on, &p.hpf_freq, &p.hpf_slope)),
        format!("LPF,{}", filter(&p.lpf_on, &p.lpf_freq, &p.lpf_slope)),
        String::new(),
        COLUMNS.to_owned(),
    ];
    let mut s = lines.join("\r\n");
    s.push_str("\r\n");
    s
}

/// One CSV row.
pub fn line(e: &Entry) -> String {
    let r = &e.row;
    let v = |x: f32| if x.is_finite() { format!("{x:.1}") } else { "-inf".to_owned() };
    let star = |b: bool| if b { "*" } else { "" };
    let lt = r.long_term[e.method.min(2)];
    let plr = if lt.is_finite() && r.true_peak_max.is_finite() { format!("{:.1}", r.true_peak_max - lt) } else { String::new() };
    let psr = if r.psr.is_finite() { format!("{:.1}", r.psr) } else { String::new() };
    format!(
        "{},{},{},{},{},{},{},{:.1},{},{},{},{},{},{},{},{},{},{}\r\n",
        clock(r.seconds),
        e.position.map_or(String::new(), clock_fine),
        v(r.momentary),
        v(r.short_term),
        v(r.long_term[0]),
        v(r.long_term[1]),
        v(r.long_term[2]),
        r.range,
        v(r.true_peak),
        v(r.true_peak_max),
        v(r.momentary_max),
        v(r.short_term_max),
        plr,
        psr,
        star(r.dialog),
        star(r.over),
        star(r.under),
        star(r.tp_over),
    )
}

/// hh:mm:ss
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// hh:mm:ss.s
fn clock_fine(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    let s = tenths / 10;
    format!("{:02}:{:02}:{:02}.{}", s / 3600, s / 60 % 60, s % 60, tenths % 10)
}

/// The current date and time (UTC), e.g. `2026-10-29 15:04:05 UTC`.
fn utc_now() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil_from_days(days as i64);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC", rem / 3600, rem / 60 % 60, rem % 60)
}

/// Gregorian date from days since 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_clocks() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(10_957), (2000, 1, 1));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(clock(3725.4), "01:02:05");
        assert_eq!(clock_fine(61.25), "00:01:01.3");
    }

    #[test]
    fn rows_have_every_column() {
        let row = LogRow {
            seconds: 12.0,
            momentary: -23.4,
            short_term: -22.9,
            long_term: [-23.0, -23.6, f32::NEG_INFINITY],
            range: 4.2,
            psr: 9.4,
            true_peak: -3.0,
            true_peak_max: -1.5,
            momentary_max: -18.0,
            short_term_max: -20.0,
            over: false,
            under: true,
            tp_over: false,
            dialog: true,
        };
        let text = line(&Entry { row, position: Some(65.0), method: 0 });
        let cells: Vec<&str> = text.trim_end().split(',').collect();
        assert_eq!(cells.len(), COLUMNS.split(',').count());
        assert_eq!(cells[0], "00:00:12");
        assert_eq!(cells[1], "00:01:05.0");
        assert_eq!(cells[6], "-inf");
        assert_eq!(cells[12], "21.5");
        assert_eq!(cells[13], "9.4");
        assert_eq!(cells[14], "*");
        assert_eq!(cells[16], "*");
    }

    #[test]
    fn the_header_ends_with_the_columns() {
        let p = BLUFSParams::default();
        let h = header(&p, 2, "real-time");
        assert!(h.contains("Channels,Stereo"));
        assert!(h.contains("Target,-24.0"));
        assert!(h.trim_end().ends_with(COLUMNS));
    }
}
