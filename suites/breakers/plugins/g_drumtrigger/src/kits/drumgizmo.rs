//! DrumGizmo kits (DRSKit, MuldjordKit, CrocellKit): every hit is one multichannel WAV file,
//! one channel per microphone, listed in the instrument's XML file with its power (strength).
//!
//! Each instrument becomes `<kit>/<instrument>/Close` and `/Mix`:
//! - **Close**: the drum's own microphones, summed in polarity with the loudest one (a snare
//!   bottom mic is usually inverted). Which mics are the drum's own comes from the kit file's
//!   `main` channels when it has them, else from the levels: every close mic within 12 dB of
//!   the loudest. Cymbals without a mic of their own use the overheads.
//! - **Mix**: the close mics, plus the overheads 4 dB down and the room 8 dB down, in stereo.
//!
//! Trigger channels (a kick's pickup signal) are left out.

use super::archive::{file_name, parent};
use super::audio::{attack_rms, correlation, decode, Audio, Mix};
use super::{pretty, Ctx, Hits};
use std::collections::{HashMap, HashSet};

const OVERHEAD_DB: f32 = -4.0;
const ROOM_DB: f32 = -8.0;
/// Close mics this far below the loudest one are bleed, not the drum's own.
const CLOSE_RANGE_DB: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    Close,
    Overhead(Side),
    Room(Side),
    Trigger,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    Left,
    Right,
    Center,
}

fn role(channel: &str) -> Role {
    let l = channel.to_lowercase();
    let side = if l.ends_with("center") || l.ends_with("centre") || l.ends_with("mid") {
        Side::Center
    } else if l.ends_with("left") || l.ends_with('l') && !l.ends_with("ll") {
        Side::Left
    } else if l.ends_with("right") || l.ends_with('r') {
        Side::Right
    } else {
        Side::Center
    };
    if l.contains("trig") {
        Role::Trigger
    } else if l.starts_with("amb") || l.contains("room") {
        Role::Room(side)
    } else if l.starts_with("oh") || l.contains("overhead") {
        Role::Overhead(side)
    } else {
        Role::Close
    }
}

struct Sample {
    file: String,
    /// The hit's strength from the XML.
    power: f32,
    /// Channel name -> the file's channel (0-based).
    channels: Vec<(String, usize)>,
}

struct Instrument {
    name: String,
    dir: String,
    samples: Vec<Sample>,
}

fn parse_instrument(xml: &str, path: &str) -> Option<Instrument> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "instrument" {
        return None;
    }
    let dir = parent(path).to_owned();
    let name = root.attribute("name").map(|s| s.to_owned()).unwrap_or_else(|| file_name(path).trim_end_matches(".xml").to_owned());
    let mut samples = Vec::new();
    for s in root.descendants().filter(|n| n.has_tag_name("sample")) {
        let mut file = String::new();
        let mut channels = Vec::new();
        for a in s.children().filter(|n| n.has_tag_name("audiofile")) {
            let (Some(ch), Some(f)) = (a.attribute("channel"), a.attribute("file")) else { continue };
            let fc = a.attribute("filechannel").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).max(1) - 1;
            if file.is_empty() {
                file = f.to_owned();
            }
            if f == file {
                channels.push((ch.to_owned(), fc));
            }
        }
        if !file.is_empty() {
            let power = s.attribute("power").and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
            samples.push(Sample { file, power, channels });
        }
    }
    (!samples.is_empty()).then_some(Instrument { name, dir, samples })
}

/// The kit file's `main` channels per instrument (the variant listing the most instruments).
fn main_channels(ctx: &mut Ctx, names: &[String]) -> HashMap<String, HashSet<String>> {
    let mut best: HashMap<String, HashSet<String>> = HashMap::new();
    for n in names.iter().filter(|n| n.to_lowercase().ends_with(".xml") && n.matches('/').count() <= 1) {
        let Ok(text) = ctx.archive.read_text(n) else { continue };
        let Ok(doc) = roxmltree::Document::parse(&text) else { continue };
        if doc.root_element().tag_name().name() != "drumkit" {
            continue;
        }
        let mut map: HashMap<String, HashSet<String>> = HashMap::new();
        for inst in doc.descendants().filter(|n| n.has_tag_name("instrument")) {
            let Some(name) = inst.attribute("name") else { continue };
            let mains: HashSet<String> = inst.children().filter(|c| c.has_tag_name("channelmap") && c.attribute("main") == Some("true")).filter_map(|c| c.attribute("in").map(|s| s.to_owned())).collect();
            if !mains.is_empty() {
                map.insert(name.to_owned(), mains);
            }
        }
        if map.len() > best.len() {
            best = map;
        }
    }
    best
}

pub fn convert(ctx: &mut Ctx) -> Result<(), String> {
    let names = ctx.archive.names();
    let mut instruments = Vec::new();
    for n in names.iter().filter(|n| n.to_lowercase().ends_with(".xml")) {
        // Instrument files sit in their own folder, named after it
        let folder = file_name(parent(n));
        if folder.is_empty() || !file_name(n).eq_ignore_ascii_case(&format!("{folder}.xml")) {
            continue;
        }
        let text = ctx.archive.read_text(n)?;
        if let Some(i) = parse_instrument(&text, n) {
            instruments.push(i);
        }
    }
    if instruments.is_empty() {
        return Err("No DrumGizmo instruments in the download".into());
    }
    let mains = main_channels(ctx, &names);
    ctx.set_total(instruments.iter().map(|i| i.samples.len()).sum());
    for inst in &instruments {
        ctx.check()?;
        ctx.say(format!("Converting {}", pretty(&inst.name)));
        convert_instrument(ctx, inst, mains.get(&inst.name))?;
    }
    Ok(())
}

fn convert_instrument(ctx: &mut Ctx, inst: &Instrument, mains: Option<&HashSet<String>>) -> Result<(), String> {
    let out = ctx.out.join(pretty(&inst.name));
    let mut close_hits = Hits::new(out.join("Close"));
    let mut mix_hits = Hits::new(out.join("Mix"));
    // Decide the close mics and their polarity on the strongest hit
    let loudest = inst.samples.iter().enumerate().max_by(|a, b| a.1.power.total_cmp(&b.1.power)).map_or(0, |(i, _)| i);
    let read = |ctx: &mut Ctx, s: &Sample| -> Result<Audio, String> {
        let path = format!("{}/{}", inst.dir, s.file);
        decode(&ctx.archive.read(&path)?, &path)
    };
    let plan = Plan::new(&inst.samples[loudest], &read(ctx, &inst.samples[loudest])?, mains);
    if cfg!(test) {
        println!("  {}: close {:?}{}", inst.name, plan.close, if plan.close_is_overhead { " (overheads)" } else { "" });
    }
    for s in &inst.samples {
        ctx.check()?;
        let audio = read(ctx, s)?;
        let (close, mix) = plan.render(s, &audio);
        let before = ctx.hits;
        close_hits.write(ctx, &close)?;
        mix_hits.write(ctx, &mix)?;
        // Each hit counts once (the two versions are one hit)
        ctx.hits = ctx.hits.min(before + 1);
        ctx.step();
    }
    close_hits.finish()?;
    mix_hits.finish()

}

struct Plan {
    /// Close channel names and whether each is inverted.
    close: Vec<(String, bool)>,
    /// The close sound comes from the overheads (cymbals without their own mic).
    close_is_overhead: bool,
}

impl Plan {
    fn new(s: &Sample, a: &Audio, mains: Option<&HashSet<String>>) -> Self {
        let level = |name: &str| s.channels.iter().find(|(n, _)| n == name).and_then(|(_, c)| a.channels.get(*c)).map_or(0.0, |x| attack_rms(x, a.rate, 0.05));
        let closes: Vec<&str> = s.channels.iter().map(|(n, _)| n.as_str()).filter(|n| role(n) == Role::Close).collect();
        let overhead_level = s.channels.iter().filter(|(n, _)| matches!(role(n), Role::Overhead(_))).map(|(n, _)| level(n)).fold(0.0f32, f32::max);
        let mut chosen: Vec<&str> = match mains {
            Some(m) => closes.iter().copied().filter(|n| m.contains(*n)).collect(),
            None => {
                let top = closes.iter().map(|n| level(n)).fold(0.0f32, f32::max);
                let floor = top * super::audio::db(-CLOSE_RANGE_DB);
                if top <= overhead_level {
                    Vec::new()
                } else {
                    closes.iter().copied().filter(|n| level(n) >= floor && level(n) > 0.0).collect()
                }
            }
        };
        chosen.sort_by(|a, b| level(b).total_cmp(&level(a)));
        let close_is_overhead = chosen.is_empty();
        // Polarity against the loudest close mic
        let reference = chosen.first().and_then(|n| s.channels.iter().find(|(c, _)| c == n)).and_then(|(_, c)| a.channels.get(*c));
        let close = chosen
            .iter()
            .map(|n| {
                let inv = match (reference, s.channels.iter().find(|(c, _)| c == n).and_then(|(_, c)| a.channels.get(*c))) {
                    (Some(r), Some(x)) => correlation(r, x, a.rate, 0.03) < -0.2,
                    _ => false,
                };
                (n.to_string(), inv)
            })
            .collect();
        Plan { close, close_is_overhead }
    }

    fn render(&self, s: &Sample, a: &Audio) -> (Mix, Mix) {
        let get = |name: &str| s.channels.iter().find(|(n, _)| n == name).and_then(|(_, c)| a.channels.get(*c));
        let mut close = Mix::new(a.rate);
        let n = self.close.len().max(1) as f32;
        // Several close mics: keep the sum near one mic's level
        let trim = -10.0 * n.log10();
        for (name, inv) in &self.close {
            if let Some(x) = get(name) {
                if *inv {
                    let y: Vec<f32> = x.iter().map(|v| -v).collect();
                    close.add_mono(&y, trim, 0.0);
                } else {
                    close.add_mono(x, trim, 0.0);
                }
            }
        }
        let mut overheads = Mix::new(a.rate);
        let mut room = Mix::new(a.rate);
        for (name, c) in &s.channels {
            let Some(x) = a.channels.get(*c) else { continue };
            match role(name) {
                Role::Overhead(side) => overheads.add_mono(x, 0.0, pan(side)),
                Role::Room(side) => room.add_mono(x, 0.0, pan(side)),
                _ => {}
            }
        }
        if self.close_is_overhead {
            close = overheads;
            let mut mix = Mix::new(a.rate);
            mix.add_stereo(&close.left, &close.right, 0.0);
            mix.add_stereo(&room.left, &room.right, ROOM_DB - OVERHEAD_DB);
            return (close, mix);
        }
        let mut mix = Mix::new(a.rate);
        mix.add_stereo(&close.left, &close.right, 0.0);
        mix.add_stereo(&overheads.left, &overheads.right, OVERHEAD_DB);
        mix.add_stereo(&room.left, &room.right, ROOM_DB);
        (close, mix)
    }
}

fn pan(side: Side) -> f32 {
    match side {
        Side::Left => -1.0,
        Side::Right => 1.0,
        Side::Center => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_roles() {
        assert_eq!(role("AmbL"), Role::Room(Side::Left));
        assert_eq!(role("AmbRight"), Role::Room(Side::Right));
        assert_eq!(role("OHR"), Role::Overhead(Side::Right));
        assert_eq!(role("OHCenter"), Role::Overhead(Side::Center));
        assert_eq!(role("Trigger"), Role::Trigger);
        assert_eq!(role("Snare_top"), Role::Close);
        assert_eq!(role("KdrumL"), Role::Close);
        assert_eq!(role("Hihat"), Role::Close);
    }
}
