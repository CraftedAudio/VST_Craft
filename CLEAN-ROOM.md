# Clean room, assets and fixtures

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are used as in RFC 2119 and RFC 8174.

These rules apply to every suite, plugin, shared crate, tool and user guide in this repository.
`CLAUDE.md` carries the short form for agents. A plugin that is modeled on another product is
called "the original design" everywhere below and everywhere in the project. Changing a rule
needs a commit that changes this file and says why.

The structure and much of the wording follow the clean-room standard of the
[Craft projects](https://github.com/storytold/craft-contrib/blob/main/standards/clean-room.md).

## Where knowledge comes from

1. You MUST learn only from:
   - the original design's **published user documentation**: its user manual, help pages,
     published screenshots and tutorial videos, read as documents (`Reference Docs/`, which is
     gitignored and never published);
   - **public standards**: ITU-R BS.1770, EBU R 128, ATSC A/85, the VST3 and CLAP
     specifications and SDK documentation, the WAV and SFZ formats;
   - **papers, textbooks and public talks** on DSP, psychoacoustics and circuit analysis;
   - for hardware-style plugins, **published hardware documentation** (owner's manuals, spec
     sheets, schematics in published service manuals), read as documents;
   - behaviour specifications written as "Observing a proprietary plugin" describes.

   You SHOULD cite the source in the module docs (manual section, standard and edition, paper).
   A statement that code is clean-room is not evidence; a reviewer who finds code shaped like
   another implementation SHOULD ask about it before it is committed.
2. You MUST learn behaviour and ideas only: what a control does, its range, its default, how the
   result sounds and looks. You MUST NOT copy another product's code, impulse responses,
   samples, presets or preset names, string tables, help text, UI wording, icons, artwork or
   pixels, in tests and fixtures too. User guides and tooltips MUST be written in our own words,
   not paraphrased sentence by sentence from the original's manual.
3. You MUST NOT use remembered knowledge of a proprietary product's internals (its code, class
   names, IDs, coefficient tables, preset files, persistence format), whether a person remembers
   it or an AI model does. A fact that no source in rule 1 shows MUST NOT go in.
4. You MUST NOT read, copy or link GPL, LGPL or AGPL code, and MUST NOT use a dependency that
   is only available under such a licence. A dependency offered under a choice of licences MAY
   be used under its permissive option. Copyleft tools MAY run as separate processes that
   check output in tests. You MUST NOT link, bundle or ship them.
5. You SHOULD write DSP from the sources in rule 1, not from another plugin's or library's
   source, whatever its licence. Permissively licensed crates MAY be dependencies; shared code
   lives in `crates/` and the suite kits.
6. You MAY follow the original design's layout, control set and workflow. Every knob, meter,
   panel, colour, icon and font MUST be drawn or chosen by us; you MUST NOT trace, sample or
   colour-pick anything from its screens or manual.

## Names

1. You MUST NOT name the original products or their makers in code, comments, type or
   parameter names, presets, UI, READMEs, user guides or commit messages. Say "the original
   design".
2. Product, model and feature names to avoid are kept in `tools/manuals/banned_names.txt`. That
   file is gitignored and MUST NOT be committed or quoted in a tracked file. New names go there.
   A plain word or a generic term that many products use (a mode called "Silk", an LFO shape
   called "Smooth Random") SHOULD NOT be listed: it identifies nobody.
3. `tools/manuals/build.py` fails a guide that uses a listed name. Every guide MUST pass it.
   Plugin, mode and preset names SHOULD pass the same check; a name that collides with a listed
   name only as an ordinary word (a constant, a pixel coordinate) is fine.
4. Released identifiers (plugin name, CLAP ID, VST3 class ID, parameter IDs, persist keys) are
   never changed. A name problem in one of them is recorded as an open item instead.

## Observing a proprietary plugin

The project works from published documentation. Running an original plugin is not needed and
SHOULD NOT be done. If the maintainer decides it is needed, two roles keep what is learned from
it apart from the code, and one person or agent session MUST NOT take both.

1. **Observer.** Operates the original. It MUST only write a behaviour specification of what a
   user sees, hears and does: screens, controls, ranges, results. It:
   - MUST run the original only with a licence the maintainer holds, on audio we generate or own;
   - SHOULD screenshot only the plugin's window and SHOULD NOT capture the rest of the desktop;
   - MUST NOT instrument the plugin: no debugging, tracing, memory or traffic inspection;
   - MUST NOT read, disassemble, decompile or copy anything inside its install or bundle, and
     MUST NOT copy its presets, impulse responses, samples, fonts or artwork.
2. **Implementer.** Writes code. It MUST NOT operate the original or read its install. It works
   from behaviour specifications, public documentation and the other sources in rule 1.
3. **Measurements.** Numbers measured from the original's output (frequency responses, impulse
   responses, null tests, curves fitted to them) need the maintainer's recorded decision before
   any work uses them.
4. **Captures.** Screenshots, recordings and observation notes stay in a gitignored folder. You
   MUST NOT commit, publish or embed them.

## Assets

1. An asset is any non-code material the project includes, ships, embeds, downloads for the
   user or shows in its documentation: images, logos, skins, filmstrip knobs, screenshots,
   fonts, presets, impulse responses, samples, MIDI files, wavetables, sounds and sample
   sessions. It includes bytes embedded in code (`include_bytes!`, base64) and data hard-coded
   to reproduce someone else's work (traced curves, copied tables).
2. Every asset MUST be one of:
   - original work by a contributor who owns it and licenses it under the repository's licence;
   - the maintainer's brand art (below);
   - under an open licence (CC0, CC BY, CC BY-SA, OFL, MIT, Apache-2.0 or similar), taken from
     its original source, with the exact version recorded.
3. You MUST NOT use an asset from a proprietary product, its installer, website or manual:
   panels, knobs, icons, fonts, presets, impulse responses, samples. This includes traced,
   redrawn, recoloured or lookalike copies, also as a placeholder or a reference file.
4. Also excluded: system fonts that are not openly licensed (the guides use the OFL fonts in
   `tools/manuals/fonts/`, not the fonts installed with the OS), stock photos, "free for
   personal use" material, and anything whose licence you cannot show from its original source.
5. Panels, knobs and meters drawn in code, synthesized sounds and impulse responses, and
   generated demo content are original work; you SHOULD record them as such.
6. The suite names and logos in `Manuals/Images/` and the suite kits' `art/` folders are the
   maintainer's brand art, all rights reserved, not covered by the code licences. Forks SHOULD
   remove them.

## Content downloaded for the user

A plugin MAY offer to download third-party content (such as G-DrumTrigger's free drum kits)
when it is never bundled or committed and:

1. each item is fetched from its publisher or the publisher's own repository, by a fixed URL
   (a release or tag where the publisher offers one, otherwise their published download link);
2. its licence or terms of use are shown to the user with the credit line they ask for, before
   or while it downloads, and written next to the installed files;
3. its licence is open (rule 2 of Assets). An item the publisher offers free for use without
   licence text MAY be offered when the maintainer approves it; its terms are quoted from the
   publisher's page and the approval is recorded in `ATTRIBUTION.md`;
4. each item has a row in `ATTRIBUTION.md`.

## Fixtures and test signals

A fixture is a file tests read. A fixture MUST be one of:

1. A signal or file generated by committed code from our own inputs (the `FP_TEST_SIGNAL=1`
   test signal, synthesized tones, noise and drum hits).
2. A file others made and published under an open licence, obtained from its original source.
   It MAY be committed only when its licence allows; otherwise tests fetch it or skip cleanly.
3. A file the maintainer owns and supplies locally to an ignored test (for example a vocal for
   a listening test). It MUST NOT be committed.

You MUST NOT commit audio from anyone's disk that is not one of these. Fixture provenance MUST
be recorded in `ATTRIBUTION.md`.

## Attribution

1. Every asset and committed fixture MUST be recorded in `ATTRIBUTION.md` in the same change
   that adds it: path, title, author, source with version, licence, and how it was made.
   Vendored and patched crates (`vendor/`), fonts and downloadable content get a row too.
   Original work of the same kind MAY share one row (all drawn panels, all screenshots).
2. You MUST keep the licence text next to a vendored or third-party item when its licence
   requires it (the fonts in `tools/manuals/fonts/`, the crates in `vendor/`).
3. Ordinary crates.io dependencies are recorded by `Cargo.lock` and need no row. They MUST
   follow rule 4 of "Where knowledge comes from".

## Screenshots, demo and test media

1. Screenshots in the repository and the guides MUST show our own plugins, captured from the
   debug standalone, with content these rules allow.
2. Demo media SHOULD be generated in code or be public domain or openly licensed with its source
   recorded. It SHOULD NOT contain anything from anyone's disk or screen, or personal details.

## When something is wrong

1. If an asset's or fixture's origin or licence is unclear, you SHOULD leave it out and draw,
   generate or compose a replacement.
2. If you find something that breaks these rules, you SHOULD remove it from the repository and
   every output (plugins, guides, screenshots) in one change and say in the commit what it was
   and where it came from. Where a released identifier is involved, record it instead (Names,
   rule 4).
3. If code was written after seeing material it should not have seen, stop and tell the
   maintainer. The maintainer decides whether that part is rewritten by someone else, or
   dropped. Never quietly continue.
