//! Workspace tasks.
//!
//! - `cargo run` from the workspace root, or `cargo xtask` with no arguments, lists the suites
//!   and their plugins (`cargo xtask suites` is the explicit form)
//! - `cargo xtask new <suite> "<Plugin Name>"` creates a plugin in a suite from the suite's
//!   template (`suites/<suite>/template`), with unique CLAP and VST3 IDs and a bundler entry
//! - `cargo xtask rename <plugin crate> "<New Name>"` renames an unreleased plugin (crate, folder,
//!   types, display name, IDs, bundle name)
//! - `cargo xtask bundle-suite <suite|all> [--universal] [--release ...]` bundles every plugin in
//!   a suite (or in every suite); `--universal` makes macOS universal (x86_64 + arm64) bundles
//! - anything else goes to nice-plug's xtask (`cargo xtask bundle -p <plugin> --release`, ...)
//!
//! Each suite folder has a `suite.toml` with the suite's name, kit crate, CLAP prefix and VST3
//! ID prefix.
//!
//! After any bundle command, the bundles are sorted into `target/bundled/<Suite>/<Series>/`: the
//! suite's name from `suite.toml`, and the series a plugin names in its `lib.rs`
//! (`series::VINTAGE`, looked up in the kit's `series.rs`) for suites that have series.

use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("suites") => {
            nice_plug_xtask::chdir_workspace_root()?;
            list_suites()
        }
        Some("new") => {
            nice_plug_xtask::chdir_workspace_root()?;
            let (Some(suite), Some(name)) = (args.get(1), args.get(2)) else {
                bail!("Usage: cargo xtask new <suite> \"<Plugin Name>\"");
            };
            new_plugin(suite, name)
        }
        Some("rename") => {
            nice_plug_xtask::chdir_workspace_root()?;
            let (Some(old), Some(name)) = (args.get(1), args.get(2)) else {
                bail!("Usage: cargo xtask rename <plugin crate> \"<New Name>\"");
            };
            rename_plugin(old, name)
        }
        Some("bundle-suite") => {
            nice_plug_xtask::chdir_workspace_root()?;
            let Some(suite) = args.get(1) else {
                bail!("Usage: cargo xtask bundle-suite <suite|all> [--universal] [--release ...]");
            };
            let packages = if suite == "all" {
                let mut all = Vec::new();
                for s in suites()? {
                    all.extend(suite_packages(&s)?);
                }
                all
            } else {
                suite_packages(suite)?
            };
            if packages.is_empty() {
                bail!("Suite '{suite}' has no plugins yet");
            }
            // --universal: one macOS bundle per plugin with both Intel and Apple Silicon code
            let universal = args[2..].iter().any(|a| a == "--universal");
            let mut bundle_args = vec![if universal { "bundle-universal" } else { "bundle" }.to_owned()];
            for p in packages {
                bundle_args.push("-p".to_owned());
                bundle_args.push(p);
            }
            bundle_args.extend(args[2..].iter().filter(|a| *a != "--universal").cloned());
            nice_plug_xtask::main_with_args("cargo xtask", bundle_args)?;
            organize_bundles()
        }
        Some("bundle" | "bundle-universal") => {
            nice_plug_xtask::main_with_args("cargo xtask", args)?;
            nice_plug_xtask::chdir_workspace_root()?;
            organize_bundles()
        }
        _ => nice_plug_xtask::main_with_args("cargo xtask", args),
    }
}

/// Where nice-plug's xtask writes bundles.
fn bundled_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("target")).join("bundled")
}

/// Bundle display names by crate, from `bundler.toml`.
fn bundle_names() -> Result<HashMap<String, String>> {
    let text = fs::read_to_string("bundler.toml").unwrap_or_default();
    let mut out = HashMap::new();
    let mut section = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = Some(name.to_owned());
        } else if let (Some(crate_name), Some(v)) = (&section, line.strip_prefix("name").map(str::trim).and_then(|r| r.strip_prefix('='))) {
            out.insert(crate_name.clone(), v.trim().trim_matches('"').to_owned());
        }
    }
    Ok(out)
}

/// A suite's series display names by constant (`VINTAGE` -> "Vintage Series"), from
/// `<kit>/src/series.rs`. Empty for suites without series.
fn series_names(suite: &str, config: &SuiteConfig) -> HashMap<String, String> {
    let path = suite_dir(suite).join("crates").join(&config.kit).join("src").join("series.rs");
    let text = fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("pub const ")?;
            let (constant, rest) = rest.split_once(':')?;
            let name = rest.split("name:").nth(1)?.split('"').nth(1)?;
            Some((constant.trim().to_owned(), name.to_owned()))
        })
        .collect()
}

/// The series constant a plugin's `lib.rs` uses (`series::VINTAGE` -> "VINTAGE").
fn plugin_series(plugin_dir: &Path) -> Option<String> {
    let lib = fs::read_to_string(plugin_dir.join("src").join("lib.rs")).ok()?;
    let rest = lib.split("series::").nth(1)?;
    let constant: String = rest.chars().take_while(|c| c.is_ascii_uppercase() || *c == '_').collect();
    (!constant.is_empty()).then_some(constant)
}

/// Moves freshly built bundles from the top of `target/bundled` into
/// `<Suite>/<Series>/` (or `<Suite>/` for suites without series), replacing older copies there.
fn organize_bundles() -> Result<()> {
    let bundled = bundled_dir();
    let names = bundle_names()?;
    for suite in suites()? {
        let config = suite_config(&suite)?;
        let series = series_names(&suite, &config);
        let plugins = suite_dir(&suite).join("plugins");
        if !plugins.is_dir() {
            continue;
        }
        for entry in fs::read_dir(&plugins)? {
            let plugin_dir = entry?.path();
            let Some(crate_name) = package_name(&plugin_dir.join("Cargo.toml")).ok().flatten() else { continue };
            let Some(name) = names.get(&crate_name) else { continue };
            let mut dest_dir = bundled.join(&config.name);
            if let Some(series_name) = plugin_series(&plugin_dir).and_then(|c| series.get(&c)) {
                dest_dir = dest_dir.join(series_name);
            }
            for ext in ["vst3", "clap"] {
                let file = format!("{name}.{ext}");
                let src = bundled.join(&file);
                if !src.exists() {
                    continue;
                }
                fs::create_dir_all(&dest_dir)?;
                let dest = dest_dir.join(&file);
                if dest.is_dir() {
                    fs::remove_dir_all(&dest).with_context(|| format!("Could not replace {} (is a host using it?)", dest.display()))?;
                } else if dest.exists() {
                    fs::remove_file(&dest).with_context(|| format!("Could not replace {} (is a host using it?)", dest.display()))?;
                }
                fs::rename(&src, &dest).with_context(|| format!("Could not move {} to {}", src.display(), dest.display()))?;
                println!("Sorted {}", dest.display());
            }
        }
    }
    Ok(())
}

/// A suite's `suite.toml`.
struct SuiteConfig {
    name: String,
    kit: String,
    clap_prefix: String,
    vst3_prefix: String,
}

fn suite_dir(suite: &str) -> PathBuf {
    Path::new("suites").join(suite)
}

fn suites() -> Result<Vec<String>> {
    let mut out: Vec<String> = fs::read_dir("suites")?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().join("suite.toml").is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    Ok(out)
}

/// `key = "value"` lines (all `suite.toml` needs).
fn read_simple_toml(path: &Path) -> Result<HashMap<String, String>> {
    let text = fs::read_to_string(path).with_context(|| format!("Could not read {}", path.display()))?;
    Ok(text
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.starts_with('#') {
                return None;
            }
            let (k, v) = line.split_once('=')?;
            Some((k.trim().to_owned(), v.trim().trim_matches('"').to_owned()))
        })
        .collect())
}

fn suite_config(suite: &str) -> Result<SuiteConfig> {
    let path = suite_dir(suite).join("suite.toml");
    if !path.is_file() {
        bail!("Unknown suite '{suite}'. Suites: {}", suites()?.join(", "));
    }
    let mut map = read_simple_toml(&path)?;
    let mut take = |key: &str| map.remove(key).with_context(|| format!("{} is missing '{key}'", path.display()));
    Ok(SuiteConfig { name: take("name")?, kit: take("kit")?, clap_prefix: take("clap_prefix")?, vst3_prefix: take("vst3_prefix")? })
}

/// Package names of a suite's plugins.
fn suite_packages(suite: &str) -> Result<Vec<String>> {
    suite_config(suite)?;
    let dir = suite_dir(suite).join("plugins");
    let mut out = Vec::new();
    if dir.is_dir() {
        for entry in fs::read_dir(&dir)? {
            let manifest = entry?.path().join("Cargo.toml");
            if manifest.is_file() {
                if let Some(name) = package_name(&manifest)? {
                    out.push(name);
                }
            }
        }
    }
    out.sort();
    Ok(out)
}

fn package_name(manifest: &Path) -> Result<Option<String>> {
    let text = fs::read_to_string(manifest)?;
    let mut in_package = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
        } else if in_package {
            if let Some(v) = line.strip_prefix("name").map(str::trim).and_then(|r| r.strip_prefix('=')) {
                return Ok(Some(v.trim().trim_matches('"').to_owned()));
            }
        }
    }
    Ok(None)
}

fn list_suites() -> Result<()> {
    for suite in suites()? {
        let config = suite_config(&suite)?;
        let plugins = suite_packages(&suite)?;
        println!("{suite} ({}): {}", config.name, if plugins.is_empty() { "no plugins yet".to_owned() } else { plugins.join(", ") });
    }
    Ok(())
}

/// "Tape Echo 201" -> ("tape_echo_201", "TapeEcho201")
fn names_for(display: &str) -> Result<(String, String)> {
    let words: Vec<&str> = display.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if words.is_empty() || !words[0].starts_with(|c: char| c.is_ascii_alphabetic()) {
        bail!("The plugin name must start with a letter: '{display}'");
    }
    let crate_name = words.iter().map(|w| w.to_ascii_lowercase()).collect::<Vec<_>>().join("_");
    let type_name = words
        .iter()
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
        })
        .collect();
    Ok((crate_name, type_name))
}

/// Every VST3 class ID and CLAP ID already used in the workspace.
fn used_ids() -> Result<Vec<String>> {
    let mut out = Vec::new();
    for suite in suites()? {
        let dir = suite_dir(&suite).join("plugins");
        if !dir.is_dir() {
            continue;
        }
        for entry in fs::read_dir(dir)? {
            let lib = entry?.path().join("src").join("lib.rs");
            if let Ok(text) = fs::read_to_string(lib) {
                for line in text.lines() {
                    if let Some(rest) = line.split("*b\"").nth(1) {
                        out.extend(rest.split('"').next().map(str::to_owned));
                    }
                    if line.contains("CLAP_ID") {
                        out.extend(line.split('"').nth(1).map(str::to_owned));
                    }
                }
            }
        }
    }
    Ok(out)
}

/// A 16-byte ASCII VST3 class ID: suite prefix + plugin name, then digits (or a short hash when
/// the name is long), bumped until it's unique.
fn vst3_id(prefix: &str, type_name: &str, used: &[String]) -> String {
    let base = format!("{prefix}{type_name}");
    for n in 1u32.. {
        let id = if base.len() + 2 <= 16 {
            let width = 16 - base.len();
            format!("{base}{n:0width$}")
        } else {
            let mut h: u32 = 0x811C_9DC5;
            for b in base.bytes().chain(n.to_le_bytes()) {
                h = (h ^ b as u32).wrapping_mul(0x0100_0193);
            }
            format!("{}{:04X}", &base[..12], h & 0xFFFF)
        };
        if !used.contains(&id) {
            return id;
        }
    }
    unreachable!()
}

fn new_plugin(suite: &str, display: &str) -> Result<()> {
    let config = suite_config(suite)?;
    let (crate_name, type_name) = names_for(display)?;
    let template = suite_dir(suite).join("template");
    if !template.is_dir() {
        bail!("Suite '{suite}' has no template folder ({})", template.display());
    }
    for other in suites()? {
        if suite_dir(&other).join("plugins").join(&crate_name).exists() {
            bail!("A plugin crate named '{crate_name}' already exists in suite '{other}'");
        }
    }
    let used = used_ids()?;
    let clap_id = format!("{}.{}", config.clap_prefix, crate_name.replace('_', "-"));
    if used.contains(&clap_id) {
        bail!("The CLAP ID {clap_id} is already used");
    }
    let vst3 = vst3_id(&config.vst3_prefix, &type_name, &used);

    let vars = [
        ("{{name}}", display.trim().to_owned()),
        ("{{crate}}", crate_name.clone()),
        ("{{type}}", type_name.clone()),
        ("{{suite}}", config.name.clone()),
        ("{{kit}}", config.kit.clone()),
        ("{{clap_id}}", clap_id.clone()),
        ("{{vst3_id}}", vst3.clone()),
    ];
    let dest = suite_dir(suite).join("plugins").join(&crate_name);
    copy_template(&template, &dest, &vars)?;

    // Bundle display name
    let bundler = Path::new("bundler.toml");
    let mut text = fs::read_to_string(bundler).unwrap_or_default();
    if !text.contains(&format!("[{crate_name}]")) {
        if !text.ends_with('\n') && !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&format!("\n[{crate_name}]\nname = \"{}\"\n", display.trim()));
        fs::write(bundler, text)?;
    }

    println!("Created {} ({})", dest.display(), config.name);
    println!("  CLAP ID:  {clap_id}");
    println!("  VST3 ID:  {vst3}");
    println!();
    println!("Next:");
    println!("  cargo run -p {crate_name} --features standalone --release -- --backend dummy");
    println!("  cargo xtask bundle -p {crate_name} --release");
    Ok(())
}

/// Finds a plugin crate's folder and suite.
fn find_plugin(crate_name: &str) -> Result<(String, PathBuf)> {
    for suite in suites()? {
        let dir = suite_dir(&suite).join("plugins").join(crate_name);
        if dir.join("Cargo.toml").is_file() {
            return Ok((suite, dir));
        }
    }
    bail!("No plugin crate named '{crate_name}' in any suite")
}

/// The string literal assigned to `const <name>` in Rust source.
fn const_str(source: &str, name: &str) -> Option<String> {
    let line = source.lines().find(|l| l.contains(&format!("const {name}:")))?;
    line.split('"').nth(1).map(str::to_owned)
}

fn text_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            text_files(&path, out)?;
        } else if matches!(path.extension().and_then(|e| e.to_str()), Some("rs" | "toml" | "md")) {
            out.push(path);
        }
    }
    Ok(())
}

/// Renames an unreleased plugin: crate, folder, type names, display name, CLAP and VST3 IDs,
/// preset folder name and bundle name.
fn rename_plugin(old_crate: &str, display: &str) -> Result<()> {
    let (suite, dir) = find_plugin(old_crate)?;
    let config = suite_config(&suite)?;
    let lib_path = dir.join("src").join("lib.rs");
    let lib = fs::read_to_string(&lib_path)?;
    let old_name = const_str(&lib, "NAME").context("lib.rs has no `const NAME`")?;
    let old_type = lib
        .lines()
        .find_map(|l| l.trim().strip_prefix("impl Plugin for ").map(|r| r.trim_end_matches('{').trim().to_owned()))
        .context("lib.rs has no `impl Plugin for`")?;
    let old_vst3 = lib.split("*b\"").nth(1).and_then(|r| r.split('"').next()).context("lib.rs has no VST3 class ID")?.to_owned();
    let (new_crate, new_type) = names_for(display)?;
    let display = display.trim();
    for other in suites()? {
        if new_crate != old_crate && suite_dir(&other).join("plugins").join(&new_crate).exists() {
            bail!("A plugin crate named '{new_crate}' already exists in suite '{other}'");
        }
    }
    let used: Vec<String> = used_ids()?.into_iter().filter(|id| *id != old_vst3).collect();
    let new_vst3 = vst3_id(&config.vst3_prefix, &new_type, &used);
    let old_slug = old_crate.replace('_', "-");
    let new_slug = new_crate.replace('_', "-");

    let replacements = [
        (format!("*b\"{old_vst3}\""), format!("*b\"{new_vst3}\"")),
        (old_type.clone(), new_type.clone()),
        (format!("{}.{old_slug}", config.clap_prefix), format!("{}.{new_slug}", config.clap_prefix)),
        (old_crate.to_owned(), new_crate.clone()),
        (old_name.to_uppercase(), display.to_uppercase()),
        (old_name.clone(), display.to_owned()),
    ];
    let mut files = Vec::new();
    text_files(&dir, &mut files)?;
    for path in files {
        let text = fs::read_to_string(&path)?;
        let mut new = text.clone();
        for (from, to) in &replacements {
            new = new.replace(from.as_str(), to.as_str());
        }
        if new != text {
            fs::write(&path, new)?;
        }
    }
    let new_dir = dir.with_file_name(&new_crate);
    if new_dir != dir {
        fs::rename(&dir, &new_dir).with_context(|| format!("Could not rename {} (is it open somewhere?)", dir.display()))?;
    }

    let bundler = Path::new("bundler.toml");
    let text = fs::read_to_string(bundler).unwrap_or_default();
    let old_section = format!("[{old_crate}]\nname = \"{old_name}\"");
    let new_section = format!("[{new_crate}]\nname = \"{display}\"");
    let normalized = text.replace("\r\n", "\n");
    if normalized.contains(&old_section) {
        fs::write(bundler, normalized.replace(&old_section, &new_section))?;
    } else {
        println!("Note: no [{old_crate}] section found in bundler.toml; add one for {new_crate}");
    }

    println!("Renamed {old_name} ({old_crate}) to {display} ({new_crate}) in {}", new_dir.display());
    println!("  Type:     {old_type} -> {new_type}");
    println!("  CLAP ID:  {}.{new_slug}", config.clap_prefix);
    println!("  VST3 ID:  {new_vst3}");
    println!("User files for the old name (Documents\\{}\\{old_name}) are left in place.", config.name);
    println!("Remove the old bundles from target/bundled/{}/ and rebuild: cargo xtask bundle -p {new_crate} --release", config.name);
    Ok(())
}

/// Copies `from` to `to`, replacing the variables in every file and dropping `.tmpl`.
fn copy_template(from: &Path, to: &Path, vars: &[(&str, String)]) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let target = to.join(name.strip_suffix(".tmpl").unwrap_or(&name));
        if path.is_dir() {
            copy_template(&path, &target, vars)?;
        } else if let Ok(mut text) = fs::read_to_string(&path) {
            for (k, v) in vars {
                text = text.replace(k, v);
            }
            fs::write(&target, text)?;
        } else {
            // Binary files (skin artwork) are copied as they are
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(names_for("Tape Echo 201").unwrap(), ("tape_echo_201".to_owned(), "TapeEcho201".to_owned()));
        assert_eq!(names_for("LA-2").unwrap(), ("la_2".to_owned(), "LA2".to_owned()));
        assert!(names_for("2 Bus").is_err());
    }

    #[test]
    fn vst3_ids_are_16_bytes_and_unique() {
        assert_eq!(vst3_id("Fantastic", "Latch", &[]), "FantasticLatch01");
        assert_eq!(vst3_id("Fantastic", "Latch", &["FantasticLatch01".to_owned()]), "FantasticLatch02");
        assert_eq!(vst3_id("Breakers", "Comp", &[]), "BreakersComp0001");
        let long = vst3_id("Breakers", "OptoLevelingAmp", &[]);
        assert_eq!(long.len(), 16);
        assert!(long.starts_with("BreakersOpto"));
        assert_ne!(long, vst3_id("Breakers", "OptoLevelingAmp", std::slice::from_ref(&long)));
    }
}
