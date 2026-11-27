//! A small SFZ reader, enough to find which sample files a kit plays for each note, velocity
//! range and round robin: `#define` / `#include`, the header hierarchy, `default_path`, CC
//! gating with the program's `set_cc` values, and keyswitches (the default one only).
//!
//! It doesn't render: kits whose takes are spread over several mic files (Naked Drums) are
//! paired back into takes and handed to [`super::convert::write_multi_mic`].

use super::archive::{file_name, parent, Archive};
use super::convert::{add_take, write_multi_mic, Mic, Takes};
use super::Ctx;
use std::collections::HashMap;

pub type Opcodes = HashMap<String, String>;

pub struct Program {
    pub regions: Vec<Opcodes>,
    /// The `#define`s as they stood at the end.
    pub defines: HashMap<String, String>,
    /// `set_ccN` values from `<control>` (0..127).
    pub cc: HashMap<u32, f32>,
    pub default_path: String,
    pub sw_default: Option<i32>,
}

/// Reads an SFZ program and everything it includes. Includes are relative to the program's
/// folder, as players resolve them.
pub fn load(archive: &mut Archive, path: &str) -> Result<Program, String> {
    let mut defines = HashMap::new();
    let mut text = String::new();
    let base = parent(path).to_owned();
    expand(archive, path, &base, &mut defines, &mut text, 0)?;
    Ok(parse(&text, defines))
}

fn expand(archive: &mut Archive, path: &str, base: &str, defines: &mut HashMap<String, String>, out: &mut String, depth: usize) -> Result<(), String> {
    if depth > 16 {
        return Err("SFZ includes nest too deep".into());
    }
    let src = archive.read_text(path)?;
    for line in src.lines() {
        let line = match line.find("//") {
            Some(i) => &line[..i],
            None => line,
        };
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("#define") {
            let rest = rest.trim();
            if let Some((name, value)) = rest.split_once(char::is_whitespace) {
                let value = substitute(value.trim(), defines);
                defines.insert(name.trim_start_matches('$').to_owned(), value);
            }
            continue;
        }
        if let Some(rest) = t.strip_prefix("#include") {
            let rel = substitute(rest.trim().trim_matches('"'), defines);
            let target = join(base, &rel);
            // A missing optional include is skipped, as players do
            if archive_has(archive, &target) {
                expand(archive, &target, base, defines, out, depth + 1)?;
            }
            continue;
        }
        out.push_str(&substitute(line, defines));
        out.push('\n');
    }
    Ok(())
}

fn archive_has(archive: &mut Archive, name: &str) -> bool {
    archive.read(name).is_ok()
}

/// Replaces `$NAME` with its value (the longest defined name that fits).
fn substitute(s: &str, defines: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'$' {
            let start = i + 1;
            let mut end = start;
            while end < b.len() && (b[end].is_ascii_alphanumeric() || b[end] == b'_') {
                end += 1;
            }
            let mut matched = false;
            let mut e = end;
            while e > start {
                if let Some(v) = defines.get(&s[start..e]) {
                    out.push_str(v);
                    i = e;
                    matched = true;
                    break;
                }
                e -= 1;
            }
            if matched {
                continue;
            }
        }
        out.push(b[i] as char);
        i += 1;
    }
    out
}

/// Joins a relative path to a folder, resolving `..` (forward slashes).
pub fn join(base: &str, rel: &str) -> String {
    let rel = rel.replace('\\', "/");
    let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
    for p in rel.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

#[derive(PartialEq, Clone, Copy)]
enum Level {
    Control,
    Global,
    Master,
    Group,
    Region,
    Other,
}

fn parse(text: &str, defines: HashMap<String, String>) -> Program {
    let mut prog = Program { regions: Vec::new(), defines, cc: HashMap::new(), default_path: String::new(), sw_default: None };
    let mut global = Opcodes::new();
    let mut master = Opcodes::new();
    let mut group = Opcodes::new();
    let mut region: Option<Opcodes> = None;
    let mut level = Level::Other;
    let flush = |region: &mut Option<Opcodes>, prog: &mut Program, global: &Opcodes, master: &Opcodes, group: &Opcodes| {
        if let Some(r) = region.take() {
            let mut all = global.clone();
            all.extend(master.clone());
            all.extend(group.clone());
            all.extend(r);
            prog.regions.push(all);
        }
    };
    for (tag, ops) in tokens(text) {
        if let Some(tag) = tag {
            flush(&mut region, &mut prog, &global, &master, &group);
            level = match tag.as_str() {
                "control" => Level::Control,
                "global" => {
                    global.clear();
                    master.clear();
                    group.clear();
                    Level::Global
                }
                "master" => {
                    master.clear();
                    group.clear();
                    Level::Master
                }
                "group" => {
                    group.clear();
                    Level::Group
                }
                "region" => {
                    region = Some(Opcodes::new());
                    Level::Region
                }
                _ => Level::Other,
            };
        }
        for (k, v) in ops {
            match level {
                Level::Control => {
                    if let Some(n) = k.strip_prefix("set_cc").and_then(|n| n.parse::<u32>().ok()) {
                        prog.cc.insert(n, v.parse::<f32>().unwrap_or(0.0));
                    } else if let Some(n) = k.strip_prefix("set_hdcc").and_then(|n| n.parse::<u32>().ok()) {
                        prog.cc.insert(n, v.parse::<f32>().unwrap_or(0.0) * 127.0);
                    } else if k == "default_path" {
                        prog.default_path = v;
                    }
                }
                Level::Global | Level::Master | Level::Group => {
                    if k == "sw_default" {
                        prog.sw_default = v.parse().ok();
                    }
                    let target = match level {
                        Level::Global => &mut global,
                        Level::Master => &mut master,
                        _ => &mut group,
                    };
                    target.insert(k, v);
                }
                Level::Region => {
                    if let Some(r) = region.as_mut() {
                        r.insert(k, v);
                    }
                }
                Level::Other => {}
            }
        }
    }
    flush(&mut region, &mut prog, &global, &master, &group);
    prog
}

/// A header (None before the first one) and the opcodes after it.
type Section = (Option<String>, Vec<(String, String)>);

/// Splits SFZ text into headers and their opcodes. A value runs to the next `name=` (sample
/// names may hold spaces) or the end of the line.
fn tokens(text: &str) -> Vec<Section> {
    let mut out: Vec<Section> = Vec::new();
    for line in text.lines() {
        let mut rest = line.trim();
        while !rest.is_empty() {
            if let Some(r) = rest.strip_prefix('<') {
                let Some(end) = r.find('>') else { break };
                out.push((Some(r[..end].trim().to_lowercase()), Vec::new()));
                rest = r[end + 1..].trim_start();
                continue;
            }
            let Some(eq) = rest.find('=') else { break };
            let key = rest[..eq].trim().to_owned();
            let after = &rest[eq + 1..];
            // The value ends where the next "name=" or "<" starts
            let mut end = after.len();
            let bytes = after.as_bytes();
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] == b'<' {
                    end = i;
                    break;
                }
                if bytes[i].is_ascii_whitespace() {
                    let mut j = i + 1;
                    while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                        j += 1;
                    }
                    if j < bytes.len() && j > i + 1 && bytes[j] == b'=' {
                        end = i;
                        break;
                    }
                }
                i += 1;
            }
            let value = after[..end].trim().to_owned();
            if out.is_empty() {
                out.push((None, Vec::new()));
            }
            if let Some(last) = out.last_mut() {
                last.1.push((key, value));
            }
            rest = after[end..].trim_start();
        }
    }
    out
}

impl Program {
    fn cc(&self, n: u32) -> f32 {
        self.cc.get(&n).copied().unwrap_or(0.0)
    }

    /// Whether a region plays with the program's default controllers and keyswitch.
    pub fn plays(&self, r: &Opcodes) -> bool {
        if r.get("trigger").is_some_and(|t| t != "attack" && t != "first" && t != "legato") {
            return false;
        }
        if let (Some(sw), Some(def)) = (r.get("sw_last").and_then(|v| v.parse::<i32>().ok()), self.sw_default) {
            if sw != def {
                return false;
            }
        }
        for (k, v) in r {
            let num = |p: &str| k.strip_prefix(p).and_then(|n| n.parse::<u32>().ok());
            if let Some(n) = num("locc") {
                if self.cc(n) < v.parse::<f32>().unwrap_or(0.0) {
                    return false;
                }
            }
            if let Some(n) = num("hicc") {
                if self.cc(n) > v.parse::<f32>().unwrap_or(127.0) {
                    return false;
                }
            }
        }
        true
    }

    /// The region's key, as a number.
    pub fn key(&self, r: &Opcodes) -> Option<i32> {
        r.get("key").or_else(|| r.get("lokey")).and_then(|k| note_number(k))
    }

    /// The sample's name in the archive, given the program's folder.
    pub fn sample(&self, r: &Opcodes, program_dir: &str) -> Option<String> {
        let s = r.get("sample")?;
        Some(join(program_dir, &format!("{}{}", self.default_path.replace('\\', "/"), s.replace('\\', "/"))))
    }
}

/// "36", "c1", "f#2" -> a MIDI note number (C4 = 60).
pub fn note_number(s: &str) -> Option<i32> {
    if let Ok(n) = s.parse::<i32>() {
        return Some(n);
    }
    let l = s.to_lowercase();
    let mut c = l.chars();
    let base = match c.next()? {
        'c' => 0,
        'd' => 2,
        'e' => 4,
        'f' => 5,
        'g' => 7,
        'a' => 9,
        'b' => 11,
        _ => return None,
    };
    let rest: String = c.collect();
    let (acc, oct) = if let Some(r) = rest.strip_prefix('#') {
        (1, r)
    } else if let Some(r) = rest.strip_prefix('b') {
        (-1, r)
    } else {
        (0, rest.as_str())
    };
    Some((oct.parse::<i32>().ok()? + 1) * 12 + base + acc)
}

// ---------------------------------------------------------------------------------------------
// Naked Drums

fn naked_name(define: &str) -> String {
    let n = define.trim_start_matches("KEY_");
    let named = match n {
        "KICK" => "Kick",
        "SIDE" => "Sidestick",
        "SNR1" => "Snare",
        "SNR2" => "Snare Rimshot",
        "TOM1" => "Tom 1",
        "TOM2" => "Tom 2",
        "TOM3" => "Tom 3",
        "TOM4" => "Tom 4",
        "TOM5" => "Tom 5",
        "RD_BOW" => "Ride",
        "RD_BEL" => "Ride Bell",
        "CRS1_EDG" => "Crash 1",
        "CRS1_BEL" => "Crash 1 Bell",
        "CRS2_EDG" => "Crash 2",
        "CRS2_BEL" => "Crash 2 Bell",
        "SPL1" => "Splash 1",
        "SPL2" => "Splash 2",
        "CHN1" => "China 1",
        "CHN2" => "China 2",
        "HH_PDL" => "Hihat Pedal",
        "HH_TGH" => "Hihat Tight",
        "HH_CLS" => "Hihat Closed",
        "HH_HLF" => "Hihat Half Open",
        "HH_OPN" => "Hihat Open",
        "HH_BOW" => "Hihat Bow",
        "HH_EDG" => "Hihat Edge",
        other => return super::pretty(other),
    };
    named.to_owned()
}

fn naked_mic(sample: &str) -> Mic {
    let first = file_name(sample).trim_start_matches('-').split('_').next().unwrap_or("").to_lowercase();
    match first.as_str() {
        "topone" | "toptwo" | "bottom" | "hatmic" | "ridemic" | "in" | "sub" => Mic::Close,
        "oh" | "china" => Mic::Overhead,
        _ => Mic::Room,
    }
}

pub fn naked_drums(ctx: &mut Ctx) -> Result<(), String> {
    let names = ctx.archive.names();
    let program = names.iter().find(|n| n.ends_with("Stereo/Naked Drums.sfz")).cloned().ok_or("Naked Drums: the stereo program is missing from the download")?;
    ctx.say("Reading the Naked Drums mappings");
    let prog = load(&mut ctx.archive, &program)?;
    let dir = parent(&program).to_owned();
    // Note number -> name, from the keymap's defines (the first name for a note wins)
    let mut keys: Vec<(&String, &String)> = prog.defines.iter().filter(|(k, _)| k.starts_with("KEY_")).collect();
    keys.sort();
    let mut names_by_key: HashMap<i32, String> = HashMap::new();
    for (k, v) in keys {
        if let Some(n) = note_number(v) {
            names_by_key.entry(n).or_insert_with(|| naked_name(k));
        }
    }
    // Archive names by their lower case (SFZ files don't always match the case)
    let present: HashMap<String, &String> = names.iter().map(|n| (n.to_lowercase(), n)).collect();
    let mut takes = Takes::new();
    for r in prog.regions.iter().filter(|r| prog.plays(r)) {
        let (Some(key), Some(sample)) = (prog.key(r), prog.sample(r, &dir)) else { continue };
        let Some(real) = present.get(&sample.to_lowercase()) else { continue };
        let Some(name) = names_by_key.get(&key) else { continue };
        let take = format!("{}-{}-{}", r.get("lovel").map_or("0", |v| v), r.get("hivel").map_or("127", |v| v), r.get("seq_position").map_or("1", |v| v));
        add_take(&mut takes, &format!("{key} {name}"), &take, naked_mic(real), real);
    }
    if takes.is_empty() {
        return Err("Naked Drums: no samples matched the program".into());
    }
    write_multi_mic(ctx, &takes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defines_and_values() {
        let mut d = HashMap::new();
        d.insert("MIC".to_owned(), "-TopOne".to_owned());
        d.insert("ART".to_owned(), "D2".to_owned());
        d.insert("CODE_01".to_owned(), "NDOX".to_owned());
        assert_eq!(substitute("sample=$MIC_$ART_10_one-$CODE_01.flac", &d), "sample=-TopOne_D2_10_one-NDOX.flac");
        let t = tokens("<region> key=36 sample=My Kick 1.wav lovel=1 <region>sample=b.wav");
        assert_eq!(t[0].0.as_deref(), Some("region"));
        assert_eq!(t[0].1, vec![("key".into(), "36".into()), ("sample".into(), "My Kick 1.wav".into()), ("lovel".into(), "1".into())]);
        assert_eq!(t[1].1, vec![("sample".into(), "b.wav".into())]);
        assert_eq!(join("a/Stereo", "../Samples/x.flac"), "a/Samples/x.flac");
        assert_eq!(note_number("c4"), Some(60));
        assert_eq!(note_number("d2"), Some(38));
        assert_eq!(note_number("f#2"), Some(42));
    }

    #[test]
    fn inheritance_and_gating() {
        let p = parse("<control> set_cc20=100 default_path=../S/\n<global> seq_length=2\n<master> locc20=1\n<group> key=36\n<region> sample=a.wav seq_position=1\n<master> locc21=1\n<group> key=38\n<region> sample=b.wav", HashMap::new());
        assert_eq!(p.regions.len(), 2);
        assert!(p.plays(&p.regions[0]));
        assert!(!p.plays(&p.regions[1]), "CC 21 is 0");
        assert_eq!(p.key(&p.regions[0]), Some(36));
        assert_eq!(p.sample(&p.regions[0], "kit/Programs").as_deref(), Some("kit/S/a.wav"));
    }
}
