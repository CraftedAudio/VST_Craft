# Plugin user guides

`build.py` generates the PDF user guide for every plugin into one folder per suite under
`manuals/` (for example `manuals/Breakers/` and `manuals/Nucleon Audio/`). Each guide is laid
out the same way: cover, contents, introduction, what sets the plugin apart, quick start, an
annotated tour of the interface, control-by-control chapters with close-ups, the factory
presets, tips, the shared toolbar and mouse chapters, and specifications.

```
pip install reportlab pillow
python tools/manuals/build.py              # all guides
python tools/manuals/build.py b_delay      # one or more, by crate name
```

- **Content**: `content/<suite>/<crate>.py`, one `MANUAL` dictionary per plugin. Text supports
  `**bold**` and `` `values` ``. Section blocks are `("p", [...])`, `("h", title)`,
  `("img", {...})`, `("controls", [(name, range, text), ...])`, `("bullets", [...])`,
  `("kv", [...])`, `("steps", [...])`, `("tip", text)` and `("note", text)`.
- **Screenshots**: `screens/`, captured from the debug standalones with `FP_TEST_SIGNAL=1` so the
  meters and displays are live. Pictures can be cropped with `"crop": (x0, y0, x1, y1)` and
  annotated with `"callouts": [(number, x, y), ...]`, all as fractions of the screenshot.
  Exosphere's were taken with `FP_PRESET="<factory preset name>"`, which starts its debug
  standalone with that chain loaded. A sub-heading followed by a picture is kept on one page
  with it.
- **Presets**: read straight from each plugin's `src/factory.rs`, so the preset chapter and the
  count in the specifications always match the plugin.
- **Logos**: from `manuals/images/`. The Breakers series lockups are cropped from
  `Series lockups@2x.png`. Florence and Guild aren't on that sheet yet: a PNG in
  `manuals/images/Breakers/` with the series name in its name is used when there is one,
  otherwise a stand-in is drawn from the sheet (`drawn_lockup` in `build.py`). Delete
  `.cache/series_<name>*.png` after changing it.
- **Name guard**: the build fails if a guide (or a preset description it lists) uses a name from
  `banned_names.txt` (one per line, `#` for comments). That file is private and not in the
  repository; without it the guides build unchecked, with a warning.
- `.cache/` holds cropped images and can be deleted at any time.
- **Fonts**: Source Sans 3 for text, Source Code Pro for monospace, and Barlow for the drawn
  Breakers series lockups. They are bundled under `tools/manuals/fonts/` with their OFL
  licences, so the guides build the same on every machine. Sources and versions are in
  [ATTRIBUTION.md](../../ATTRIBUTION.md).
