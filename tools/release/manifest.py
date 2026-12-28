"""Writes manifest.json for a release: every suite in it, with its plugins, user guides and the
zip to download per platform (name, size, SHA-256, URL). An installer reads it from the latest
release to show what's installed, what has an update and which suites are new.

Run by the Release workflow after the suite zips are packed:

    python3 tools/release/manifest.py --version v0.2.0 --commit <sha> --repo CraftedAudio/VST_Craft \
        --windows <sorted Windows bundles> --macos <sorted macOS bundles> \
        --linux <sorted Linux bundles> --dist dist

The bundle folders hold one folder per suite (its display name), sorted like a local build:
<Suite>/<Series>/<Plugin>.vst3|.clap, plus <Suite>/User Guides/*.pdf. Suite IDs and
descriptions come from suites/*/suite.toml. Each plugin's "id" is the CLAP_ID in its source
(suites/<suite>/plugins/<package>/src), matched to its bundle name through bundler.toml. The
installer checks a plugin's binary for this ID before removing a copy it didn't install, so a
missing ID stops the release.

Format (schema 1):
{
  "schema": 1, "version": "0.2.0", "tag": "v0.2.0", "commit": "...", "date": "...Z",
  "repository": "CraftedAudio/VST_Craft",
  "suites": [{
    "id": "breakers", "name": "Breakers Audio", "description": "...",
    "plugins": [{"name": "V-Tape 37", "series": "Vintage Series", "id": "com.breakersaudio.v-tape-37",
                 "formats": ["clap", "vst3"], "platforms": ["linux", "macos", "windows"]}],
    "guides": ["V-Tape 37 User Guide.pdf"],
    "downloads": {"windows": {"asset": "Breakers-Audio-Windows-v0.2.0.zip", "size": 123,
                              "sha256": "...", "url": "https://github.com/.../download/v0.2.0/..."},
                  "macos": {...}, "linux": {...}}
  }]
}
Fields may be added in later schema-1 manifests; a change that breaks readers raises "schema".
"""

import argparse
import datetime
import hashlib
import json
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PLATFORMS = {"windows": "Windows", "macos": "macOS", "linux": "Linux"}
FORMATS = (".vst3", ".clap")
# `const CLAP_ID: &'static str = "com.breakersaudio.c-fet-76";` in a plugin's src/lib.rs
CLAP_ID = re.compile(r"const\s+CLAP_ID\s*:\s*&'static\s+str\s*=\s*\"([^\"]+)\"")


def suite_configs():
    """Suite display name -> (id, description), from suites/*/suite.toml."""
    out = {}
    for toml in sorted((ROOT / "suites").glob("*/suite.toml")):
        data = tomllib.loads(toml.read_text(encoding="utf-8"))
        out[data["name"]] = (toml.parent.name, data.get("description", ""))
    return out


def plugin_ids(suite_id):
    """Bundle display name -> CLAP ID for the plugins in suites/<suite_id>/plugins/.

    A package's bundle name comes from its bundler.toml section, as in `cargo xtask bundle`.
    Packages without a section or without exactly one CLAP_ID are left out, so their plugins
    are reported as having no ID.
    """
    bundler = tomllib.loads((ROOT / "bundler.toml").read_text(encoding="utf-8"))
    out = {}
    for cargo in sorted((ROOT / "suites" / suite_id / "plugins").glob("*/Cargo.toml")):
        package = tomllib.loads(cargo.read_text(encoding="utf-8"))["package"]["name"]
        name = bundler.get(package, {}).get("name")
        ids = {
            m.group(1)
            for src in sorted((cargo.parent / "src").rglob("*.rs"))
            for m in CLAP_ID.finditer(src.read_text(encoding="utf-8"))
        }
        if name and len(ids) == 1:
            out[name] = ids.pop()
    return out


def scan_suite(folder):
    """Plugins {(series, name): {formats}} and guide file names in one suite folder."""
    plugins, guides = {}, []
    for path in sorted(folder.rglob("*")):
        rel = path.relative_to(folder)
        if path.suffix in FORMATS and not any(p.suffix in FORMATS for p in rel.parents if p != Path(".")):
            series = rel.parts[0] if len(rel.parts) > 1 else None
            plugins.setdefault((series, path.stem), set()).add(path.suffix[1:])
        elif path.suffix == ".pdf" and rel.parts[0] == "User Guides":
            guides.append(path.name)
    return plugins, guides


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--version", required=True, help="release tag, e.g. v0.2.0")
    ap.add_argument("--commit", default="")
    ap.add_argument("--repo", required=True, help="owner/name on GitHub")
    ap.add_argument("--windows", type=Path, required=True)
    ap.add_argument("--macos", type=Path, required=True)
    ap.add_argument("--linux", type=Path, required=True)
    ap.add_argument("--dist", type=Path, required=True, help="folder with the suite zips")
    ap.add_argument("--out", type=Path, help="default: <dist>/manifest.json")
    args = ap.parse_args()

    configs = suite_configs()
    roots = {"windows": args.windows, "macos": args.macos, "linux": args.linux}
    names = sorted({d.name for r in roots.values() for d in r.iterdir() if d.is_dir()})
    suites, problems = [], []
    for name in names:
        if name not in configs:
            problems.append(f"'{name}' has no suites/*/suite.toml with that name")
            continue
        suite_id, description = configs[name]
        ids = plugin_ids(suite_id)
        plugins, guides, downloads = {}, set(), {}
        for platform, label in PLATFORMS.items():
            folder = roots[platform] / name
            if not folder.is_dir():
                problems.append(f"{name}: no {label} build")
                continue
            found, found_guides = scan_suite(folder)
            for key, formats in found.items():
                entry = plugins.setdefault(key, {"formats": set(), "platforms": set()})
                entry["formats"] |= formats
                entry["platforms"].add(platform)
            guides |= set(found_guides)
            asset = f"{name.replace(' ', '-')}-{label}-{args.version}.zip"
            zip_path = args.dist / asset
            if not zip_path.is_file():
                problems.append(f"{name}: {asset} is missing from {args.dist}")
                continue
            downloads[platform] = {
                "asset": asset,
                "size": zip_path.stat().st_size,
                "sha256": sha256(zip_path),
                "url": f"https://github.com/{args.repo}/releases/download/{args.version}/{asset}",
            }
        for _, plugin in sorted(plugins):
            if plugin not in ids:
                problems.append(
                    f"{name}: no CLAP_ID found for {plugin} (in suites/{suite_id}/plugins/*/src, "
                    "with its bundle name in bundler.toml)"
                )
        suites.append({
            "id": suite_id,
            "name": name,
            "description": description,
            "plugins": [
                {"name": plugin, "series": series, "id": ids.get(plugin),
                 "formats": sorted(e["formats"]), "platforms": sorted(e["platforms"])}
                for (series, plugin), e in sorted(plugins.items(), key=lambda kv: (kv[0][0] or "", kv[0][1]))
            ],
            "guides": sorted(guides),
            "downloads": downloads,
        })

    if problems:
        for p in problems:
            print(f"error: {p}", file=sys.stderr)
        sys.exit(1)

    manifest = {
        "schema": 1,
        "version": args.version.removeprefix("v"),
        "tag": args.version,
        "commit": args.commit,
        "date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "repository": args.repo,
        "suites": suites,
    }
    out = args.out or args.dist / "manifest.json"
    out.write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"wrote {out}: {len(suites)} suites, {sum(len(s['plugins']) for s in suites)} plugins")


if __name__ == "__main__":
    main()
