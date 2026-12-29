# Audio Unit v2 (.component) bundles for Logic Pro and GarageBand on macOS

## Summary

Adds a macOS Audio Unit v2 (`.component`) build next to the existing VST3 and CLAP
bundles. Logic Pro, GarageBand, MainStage and other AU hosts can then load the same
plugins: same DSP, same parameters, same editors.

No plugin crate changes, no new plugin trait, no ID or DSP changes. The AU is a
wrapper around the VST3 plug-in this repo already builds.

## Plan

1. **Prototype one plug-in.** Use the VST 3 SDK's AUv2 wrapper (MIT since 3.8) to
   wrap the existing VST3 plug-in as a `.component`: a small per-plugin wrapper
   dylib, its `Info.plist` / `audiounitconfig.h`, and the existing `.vst3` bundle
   copied into `Contents/Resources/plugin.vst3`. Validate with `auval`, then load
   it in Logic Pro and GarageBand — audio, editor, automation, state restore.
   This is the go/no-go gate: if the wrapper does not fit nice-plug's VST3 layer,
   a native AU backend is a separate project.
2. **Identity.** AU needs a four-char manufacturer code and a unique four-char
   subtype per plug-in. Add them to the frozen identifiers, alongside `CLAP_ID`
   and `VST3_CLASS_ID`.
3. **Bundle.** On macOS, `cargo xtask bundle ...` also writes `<Name>.component`
   beside the `.vst3` / `.clap`. The xtask folder sorting, the macOS tar `find`,
   `manifest.py` formats and the suite zips learn `.component`.
4. **Install and docs.** README: copy to `/Library/Audio/Plug-Ins/Components`
   (or `~/Library/Audio/Plug-Ins/Components`); hosts list it as an Audio Unit.
   CHANGELOG under Unreleased. The installer's Components target is a follow-up
   in its own repo.
5. **Validation.** `auval`, Logic Pro and GarageBand on macOS; existing VST3/CLAP
   outputs unchanged; Windows and Linux unaffected.

## No signing

No Apple Developer account, Developer ID certificate or notarization is added.
The build keeps the ad-hoc `codesign -s -` it already applies to macOS bundles
(Apple Silicon will not load unsigned code), so first launch keeps today's
`xattr -dr com.apple.quarantine` step described in the README.
