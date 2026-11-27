//! The kits' recipes: how each publisher's folders become `<kit>/<drum>/` folders.
//!
//! Kits recorded with several mics keep each take as one file per mic, with matching names.
//! [`write_multi_mic`] pairs those files back into takes and writes each take twice: **Close**
//! (the drum's own mics, in polarity) and **Mix** (close mics plus the others at set levels).
//! Single-mic kits are copied one folder per sound.

use super::archive::{file_name, is_audio, parent};
use super::audio::{attack_rms, correlation, decode, Mix};
use super::{pretty, Ctx, Hits};
use std::collections::BTreeMap;

/// What a mic is to the drum being played.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mic {
    /// The drum's own mic(s).
    Close,
    /// A mono mic in the middle of the kit (Virtuosity).
    Mid,
    Overhead,
    Room,
    /// Another drum's close mic picking this one up.
    Bleed,
}

impl Mic {
    /// Level in the Mix version (dB).
    fn mix_db(self) -> f32 {
        match self {
            Mic::Close => 0.0,
            Mic::Mid => -3.0,
            Mic::Overhead => -4.0,
            Mic::Room => -8.0,
            Mic::Bleed => -10.0,
        }
    }
}

/// Instrument folder (relative to the kit) -> take -> the take's files, one per mic.
pub type Takes = BTreeMap<String, BTreeMap<String, Vec<(Mic, String)>>>;

pub fn add_take(t: &mut Takes, dir: &str, take: &str, mic: Mic, file: &str) {
    t.entry(dir.to_owned()).or_default().entry(take.to_owned()).or_default().push((mic, file.to_owned()));
}

/// Writes every take of every instrument (Close and Mix when there's more than one mic).
pub fn write_multi_mic(ctx: &mut Ctx, takes: &Takes) -> Result<(), String> {
    ctx.set_total(takes.values().map(|t| t.len()).sum());
    for (dir, list) in takes {
        ctx.check()?;
        ctx.say(format!("Converting {}", dir.replace('/', " ")));
        let mics: Vec<Mic> = list.values().flat_map(|f| f.iter().map(|(m, _)| *m)).collect();
        // The close sound: the drum's own mics, or the nearest there is
        let close_role = [Mic::Close, Mic::Mid, Mic::Overhead, Mic::Room].into_iter().find(|r| mics.contains(r)).unwrap_or(Mic::Close);
        let several = list.values().any(|f| f.len() > 1);
        let base = ctx.out.join(dir);
        let mut close_hits = Hits::new(if several { base.join("Close") } else { base.clone() });
        let mut mix_hits = Hits::new(base.join("Mix"));
        for files in list.values() {
            ctx.check()?;
            let mut decoded = Vec::new();
            for (mic, f) in files {
                match decode(&ctx.archive.read(f)?, f) {
                    Ok(a) if a.frames() > 0 => decoded.push((*mic, a)),
                    Ok(_) => ctx.skipped.push(format!("{f}: empty")),
                    Err(e) => ctx.skipped.push(e),
                }
            }
            if decoded.is_empty() {
                ctx.step();
                continue;
            }
            let rate = decoded.first().map_or(44_100, |(_, a)| a.rate);
            // Close: the close-role files, in polarity with the loudest
            let closes: Vec<&super::audio::Audio> = decoded.iter().filter(|(m, _)| *m == close_role).map(|(_, a)| a).collect();
            let loudest = closes.iter().enumerate().max_by(|a, b| attack_rms(&a.1.channels[0], rate, 0.05).total_cmp(&attack_rms(&b.1.channels[0], rate, 0.05))).map(|(i, _)| i);
            let mut close = Mix::new(rate);
            let trim = -10.0 * (closes.len().max(1) as f32).log10();
            for (i, a) in closes.iter().enumerate() {
                let invert = match loudest {
                    Some(l) if l != i => correlation(&closes[l].channels[0], &a.channels[0], rate, 0.03) < -0.2,
                    _ => false,
                };
                if invert {
                    let flipped = super::audio::Audio { rate: a.rate, channels: a.channels.iter().map(|c| c.iter().map(|v| -v).collect()).collect() };
                    close.add_audio(&flipped, trim);
                } else {
                    close.add_audio(a, trim);
                }
            }
            let before = ctx.hits;
            close_hits.write(ctx, &close)?;
            if several {
                let mut mix = Mix::new(rate);
                mix.add_stereo(&close.left, &close.right, 0.0);
                for (mic, a) in &decoded {
                    if *mic != close_role && a.rate == rate {
                        // Relative to the close sound's role
                        mix.add_audio(a, mic.mix_db() - close_role.mix_db());
                    }
                }
                mix_hits.write(ctx, &mix)?;
                // The two versions are one hit
                ctx.hits = ctx.hits.min(before + 1);
            }
            ctx.step();
        }
        close_hits.finish()?;
        mix_hits.finish()?;
    }
    Ok(())
}

/// Copies (or converts) single-mic files into one folder per group.
pub fn write_grouped(ctx: &mut Ctx, groups: &BTreeMap<String, Vec<String>>) -> Result<(), String> {
    ctx.set_total(groups.values().map(|g| g.len()).sum());
    for (dir, files) in groups {
        ctx.check()?;
        ctx.say(format!("Converting {}", dir.replace('/', " ")));
        let mut hits = Hits::new(ctx.out.join(dir));
        for f in files {
            ctx.check()?;
            let bytes = ctx.archive.read(f)?;
            // WAV files the loader reads as they are are copied; others are converted
            let readable = f.to_lowercase().ends_with(".wav") && hound::WavReader::new(std::io::Cursor::new(&bytes)).is_ok();
            if readable {
                hits.copy(ctx, &bytes)?;
            } else {
                match decode(&bytes, f) {
                    Ok(a) => {
                        let mut m = Mix::new(a.rate);
                        m.add_audio(&a, 0.0);
                        hits.write(ctx, &m)?;
                    }
                    Err(e) => ctx.skipped.push(e),
                }
            }
            ctx.step();
        }
        hits.finish()?;
    }
    Ok(())
}

/// A file name's stem without counters: "crash-bell12" -> "crash-bell".
fn strip_counter(stem: &str) -> String {
    stem.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-' || c == '_' || c == ' ').to_owned()
}

/// Removes `_vl3`, `_v2`, `_rr4` style tokens.
fn strip_tokens(s: &str) -> String {
    s.split('_')
        .filter(|t| {
            let l = t.to_lowercase();
            let num = |p: &str| l.strip_prefix(p).is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_digit()));
            !(num("vl") || num("v") || num("rr"))
        })
        .collect::<Vec<_>>()
        .join("_")
}

// ---------------------------------------------------------------------------------------------
// Big Rusty Drums: Samples/<drum>/<articulation>/<mic>/<take>.flac

fn rusty_word(w: &str) -> String {
    match w {
        "cl" => "Closed".into(),
        "lc" => "Loose Closed".into(),
        "tc" => "Tight Closed".into(),
        "ho" => "Half Open".into(),
        "qo" => "Quarter Open".into(),
        "chik" => "Chick".into(),
        "footspl" => "Foot Splash".into(),
        "phit" => "Pedal Hit".into(),
        "preturn" => "Pedal Return".into(),
        "rc" => "Rim Click".into(),
        "sc" => "Shell Click".into(),
        "rd" => "Ride".into(),
        "bl" => "Bell".into(),
        "ed" => "Edge".into(),
        "cr" => "Crash".into(),
        "cn" => "China".into(),
        "bdig" => "Brush Dig".into(),
        "bstir" => "Brush Stir".into(),
        "bflutter" => "Brush Flutter".into(),
        "brelease" => "Brush Release".into(),
        "nodamp" => "Undamped".into(),
        // Stick shank hits (the others are tip hits)
        "s" => "Shank".into(),
        w => pretty(w),
    }
}

fn rusty_name(s: &str) -> String {
    s.split('_').map(rusty_word).collect::<Vec<_>>().join(" ")
}

/// An articulation's name on a drum. The kit doesn't label every variant: the kick's `tc` is
/// another click, and the snare's `p`/`t` prefixed strokes keep their letter.
fn rusty_art(drum: &str, art: &str) -> String {
    if drum.starts_with("kick") && art == "tc" {
        return "Click".into();
    }
    for stroke in ["center", "rimshot", "sidestick"] {
        if let Some(prefix) = art.strip_suffix(stroke) {
            if prefix.len() == 1 {
                return format!("{} {}", prefix.to_uppercase(), pretty(stroke));
            }
        }
    }
    rusty_name(art)
}

pub fn big_rusty(ctx: &mut Ctx) -> Result<(), String> {
    let mut takes = Takes::new();
    for n in ctx.archive.names().iter().filter(|n| is_audio(n)) {
        let parts: Vec<&str> = n.split('/').collect();
        let Some(i) = parts.iter().position(|p| *p == "Samples") else { continue };
        let rest = &parts[i + 1..];
        if rest.len() != 4 {
            continue;
        }
        let (drum, art, mic, file) = (rest[0], rest[1], rest[2], rest[3]);
        let role = match mic {
            "cl" | "kick" | "top" | "btm" => Mic::Close,
            "oh" => Mic::Overhead,
            "sn" => Mic::Bleed,
            _ => Mic::Room,
        };
        let dir = format!("{}/{}", rusty_name(drum), rusty_art(drum, art));
        add_take(&mut takes, &dir, file, role, n);
    }
    write_multi_mic(ctx, &takes)
}

// ---------------------------------------------------------------------------------------------
// Virtuosity Drums: Samples/<mic>/<drum>/<mic>_<drum>_<articulation>_vl1_rr1.flac, and
// Samples/perc/<mic>/<instrument>/<Name>_v1_rr1_<Mic>.wav

fn virtuosity_drum(d: &str) -> String {
    match d {
        "hh" => "Hihat".into(),
        "htom" => "High Tom".into(),
        "ltom" => "Low Tom".into(),
        "flatride" => "Flat Ride".into(),
        "snareoff" => "Snare Off".into(),
        d => pretty(d),
    }
}

fn virtuosity_art(a: &str) -> String {
    match a {
        "34" => "Three Quarter Open".into(),
        "snon" => "Snares On".into(),
        "snoff" => "Snares Off".into(),
        "offcenter" => "Off Center".into(),
        "halfopen" => "Half Open".into(),
        "crossstick" => "Cross Stick".into(),
        "stickshot1" => "Stick Shot 1".into(),
        "stickshot2" => "Stick Shot 2".into(),
        a => pretty(a),
    }
}

pub fn virtuosity(ctx: &mut Ctx) -> Result<(), String> {
    let mut takes = Takes::new();
    for n in ctx.archive.names().iter().filter(|n| is_audio(n)) {
        let parts: Vec<&str> = n.split('/').collect();
        let Some(i) = parts.iter().position(|p| *p == "Samples") else { continue };
        let rest = &parts[i + 1..];
        let stem = file_name(n).rsplit_once('.').map_or(file_name(n), |(s, _)| s);
        if rest.first() == Some(&"perc") && rest.len() == 4 {
            let role = match rest[1] {
                "close" => Mic::Close,
                "mid" => Mic::Mid,
                "oh" => Mic::Overhead,
                _ => Mic::Room,
            };
            // The take without its mic: "Agogo_High_v1_rr1_Close", "Close_BallWhistle_Long-001"
            let take: String = stem.split(['_', '-']).filter(|t| !matches!(t.to_lowercase().as_str(), "close" | "mid" | "main" | "oh" | "overhead" | "room" | "far")).collect::<Vec<_>>().join("_");
            // The instrument: the take without velocity, round robin or velocity-range numbers
            let group: Vec<&str> = take.split('_').filter(|t| !t.is_empty()).collect();
            let mut name = strip_tokens(&group.join("_"));
            while let Some((head, tail)) = name.rsplit_once('_') {
                if tail.chars().all(|c| c.is_ascii_digit()) {
                    name = head.to_owned();
                } else {
                    break;
                }
            }
            let dir = format!("Percussion/{}", pretty(&name));
            add_take(&mut takes, &dir, &take, role, n);
        } else if rest.len() == 3 {
            let (mic, drum) = (rest[0], rest[1]);
            let role = match mic {
                "kickmic" if drum == "kick" => Mic::Close,
                "snaremic" if drum.starts_with("snare") => Mic::Close,
                "kickmic" | "snaremic" => Mic::Bleed,
                "mid" => Mic::Mid,
                "oh" => Mic::Overhead,
                "room" => Mic::Room,
                // The lo-fi mic is an effect, not part of the kit's sound
                _ => continue,
            };
            // "<mic>_<drum>_<art>_vl1_rr1" -> take "<art>_vl1_rr1", articulation "<art>"
            let Some(after) = stem.strip_prefix(&format!("{mic}_{drum}_")) else { continue };
            let art = strip_tokens(after);
            let dir = format!("{}/{}", virtuosity_drum(drum), virtuosity_art(&art));
            add_take(&mut takes, &dir, after, role, n);
        }
    }
    write_multi_mic(ctx, &takes)
}

// ---------------------------------------------------------------------------------------------
// SM Drums: stereo mixes, one folder per sound with round robins in RR1.. sub-folders

fn sm_name(s: &str) -> String {
    let s = s.replace(" (Samples)", "").replace("_Stereo", "").replace("_Str_", " ").replace("SMD Cymbals Stereo", "Cymbals").replace("SMDrum Stereo", "Drums");
    let s = s.trim_start_matches("SMD_").trim_start_matches("SMD ").replace("Clsd#2", "Closed 2").replace("Kik", "Kick").replace("Snr", "Snare").replace("HyB", "Hybrid ");
    pretty(&s.replace(',', " "))
}

pub fn sm_drums(ctx: &mut Ctx) -> Result<(), String> {
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for n in ctx.archive.names().iter().filter(|n| n.to_lowercase().ends_with(".wav")) {
        let parts: Vec<&str> = n.split('/').collect();
        let Some(i) = parts.iter().position(|p| *p == "Samples") else { continue };
        let mut dirs: Vec<&str> = parts[i + 1..parts.len() - 1].to_vec();
        // Round-robin folders hold takes of the same sound
        while dirs.last().is_some_and(|d| d.len() <= 4 && d.to_uppercase().starts_with("RR")) {
            dirs.pop();
        }
        if dirs.is_empty() {
            continue;
        }
        let dir = dirs.iter().map(|d| sm_name(d)).collect::<Vec<_>>().join("/");
        groups.entry(dir).or_default().push(n.clone());
    }
    write_grouped(ctx, &groups)
}

// ---------------------------------------------------------------------------------------------
// The Open Source Drum Kit: <drum>/<sound>12.wav, one folder per sound

pub fn open_source(ctx: &mut Ctx) -> Result<(), String> {
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for n in ctx.archive.names().iter().filter(|n| n.to_lowercase().ends_with(".wav")) {
        let parts: Vec<&str> = n.split('/').collect();
        if parts.len() < 3 {
            continue;
        }
        // Skip the archive's top folder
        let folders = &parts[1..parts.len() - 1];
        let stem = file_name(n).rsplit_once('.').map_or("", |(s, _)| s);
        let drum = pretty(folders[0]);
        // A sub-folder names the sound ("hihat/closed-hihat/chh12.wav"); else the file does
        let sound = match folders.get(1) {
            Some(sub) => pretty(sub),
            None => pretty(&strip_counter(stem.split("-0-").next().unwrap_or(stem))),
        };
        groups.entry(format!("{drum}/{sound}")).or_default().push(n.clone());
    }
    write_grouped(ctx, &groups)
}

// ---------------------------------------------------------------------------------------------
// AVL Drumkits: one folder of "36-Maker-22-Kick-3.wav" files per kit

pub fn avl(ctx: &mut Ctx, download: &str) -> Result<(), String> {
    let kit = match download {
        "avl-black-pearl.zip" => "Black Pearl",
        "avl-red-zeppelin.zip" => "Red Zeppelin",
        "avl-blonde-bop.zip" => "Blonde Bop",
        "avl-blonde-bop-hr.zip" => "Blonde Bop HR",
        "avl-buskmans-holiday.zip" => "Buskmans Holiday",
        _ => "Kit",
    };
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for n in ctx.archive.names().iter().filter(|n| n.to_lowercase().ends_with(".wav")) {
        let stem = file_name(n).rsplit_once('.').map_or("", |(s, _)| s);
        let sound = strip_counter(stem);
        // "36-TAMA-18-Kick" -> "36 TAMA 18 Kick" (the note number keeps the kit's order)
        groups.entry(format!("{kit}/{}", pretty(&sound))).or_default().push(n.clone());
    }
    write_grouped(ctx, &groups)
}

// ---------------------------------------------------------------------------------------------
// Salamander Drumkit: OH/<sound>_OH_<dynamic>_<n>.wav

pub fn salamander(ctx: &mut Ctx) -> Result<(), String> {
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for n in ctx.archive.names().iter().filter(|n| n.to_lowercase().ends_with(".wav")) {
        let stem = file_name(n).rsplit_once('.').map_or("", |(s, _)| s);
        // "<sound>_OH_<dynamic>_<n>" or "<sound>_<dynamic>_<n>"
        let sound = stem.split('_').next().unwrap_or(stem);
        // "hihatSemiOpen1" -> "Hihat Semi Open 1", "crash1Choke" -> "Crash 1 Choke"
        let mut spaced = String::new();
        let chars: Vec<char> = sound.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            if i > 0 && ((c.is_ascii_digit() && !chars[i - 1].is_ascii_digit()) || (c.is_uppercase() && (chars[i - 1].is_lowercase() || chars[i - 1].is_ascii_digit()))) {
                spaced.push(' ');
            }
            spaced.push(c);
        }
        let name = pretty(&spaced.to_lowercase());
        groups.entry(name).or_default().push(n.clone());
    }
    write_grouped(ctx, &groups)
}

// ---------------------------------------------------------------------------------------------
// Groove MIDI Dataset: groove/<drummer>/<session>/*.mid and info.csv

pub fn groove_midi(ctx: &mut Ctx) -> Result<(), String> {
    let names: Vec<String> = ctx.archive.names().into_iter().filter(|n| {
        let l = n.to_lowercase();
        l.ends_with(".mid") || l.ends_with(".midi") || l.ends_with(".csv") || l.ends_with("license") || l.ends_with(".txt")
    }).collect();
    ctx.set_total(names.len());
    for n in &names {
        ctx.check()?;
        // Drop the archive's top folder ("groove/")
        let rel = n.split_once('/').map_or(n.as_str(), |(_, r)| r);
        let dest = ctx.out.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if let Some(d) = dest.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let bytes = ctx.archive.read(n)?;
        std::fs::write(&dest, bytes).map_err(|e| format!("{}: {e}", dest.display()))?;
        if n.to_lowercase().ends_with(".mid") || n.to_lowercase().ends_with(".midi") {
            ctx.hits += 1;
        }
        ctx.step();
    }
    let _ = parent;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(strip_tokens("snare_center_vl12_rr3"), "snare_center");
        assert_eq!(strip_tokens("Agogo_High_v1_rr1"), "Agogo_High");
        assert_eq!(strip_counter("crash-bell12"), "crash-bell");
        assert_eq!(rusty_name("kick_24_nodamp"), "Kick 24 Undamped");
        assert_eq!(rusty_name("tc_s"), "Tight Closed Shank");
        assert_eq!(rusty_art("kick_24", "tc"), "Click");
        assert_eq!(rusty_art("snare_14", "primshot"), "P Rimshot");
        assert_eq!(rusty_art("snare_14", "center"), "Center");
        assert_eq!(sm_name("SMD_Snr_Str_HyB1 (Samples)"), "Snare Hybrid 1");
        assert_eq!(sm_name("Hi-Hat Clsd#2 (Samples)"), "Hi Hat Closed 2");
        assert_eq!(sm_name("02 Hat, Loose"), "02 Hat Loose");
    }
}
