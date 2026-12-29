HEADER = (0.0, 0.0, 1.0, 0.135)
LEFT = (0.0, 0.14, 0.308, 0.855)
DISPLAY = (0.112, 0.14, 0.308, 0.36)
DAMPING = (0.31, 0.14, 0.497, 0.855)
SHAPE_DIFF_MOD = (0.497, 0.14, 0.791, 0.855)
EQ_DUCK = (0.791, 0.14, 1.0, 0.855)
BOTTOM = (0.0, 0.86, 1.0, 1.0)

MANUAL = {
    "name": "EraVerb",
    "suite": "folkvang",
    "subtitle": "Vintage Algorithmic Reverb",
    "cover": "eraverb_hero.png",
    "tagline": "The halls, plates, rooms and gated sounds of the first digital reverbs, with the converters and modulation of their era, or perfectly clean.",
    "welcome": [
        "Thank you for choosing EraVerb, the first plugin from Folkvang Audio. It recreates the character of the digital reverbs of the 1970s and 1980s, the boxes that defined the sound of records from that time, and adds clean modern versions of the same spaces.",
        "The Quick Start gets a reverb on a track in under a minute. The chapters after it explain every control, the 22 reverb modes, the three era colors and the themes.",
    ],
    "intro": [
        "EraVerb is one reverb engine with many **modes**. Each mode is its own network of delays and diffusers, tuned for a character: halls whose echoes build from sparse to dense, bright and dense plates, dark rooms, transparent chambers, wide and deep spaces, ambience that's felt more than heard, and gated and reverse effects.",
        "Around the reverb sits the **Color** stage. **1970s** narrows the bandwidth, rounds the signal to the word length of early converters and steps the modulation the way a slow control processor did. **1980s** keeps the full bandwidth but darkens the top and adds 16-bit grain and noisy modulation. **Now** is clean.",
        "The controls are grouped the way you think about a space: how much and when (Mix, PreDelay, Decay), its size and build-up (Shape), its density (Diffusion), its movement (Mod), its tone (Damping and EQ), and how it gets out of the way of the dry signal (Ducking).",
    ],
    "unique_title": "What Makes It Different",
    "unique": [
        ("22 reverb modes", "Halls, plates, rooms, chambers, spaces, ambience and nonlinear shapes, each its own network."),
        ("Three eras", "1970s, 1980s or Now coloration: bandwidth, converter word length and modulation."),
        ("Four kinds of motion", "Chorused delays, wandering delays without pitch wobble, tape wow and flutter, or a wide ensemble."),
        ("Accurate decay", "The tail falls by 60 dB in the time you set, in every mode, at any size and sample rate."),
        ("Bass and treble decay", "Bass Mult and High Shelf set how long the lows and highs ring compared with the mids."),
        ("Built-in ducking", "The reverb steps back while the source plays and blooms in the gaps."),
        ("Envelope display", "Shows the build-up and decay of the current setting, with the live reverb level."),
        ("Era themes", "The panel takes on the colors of the era, or a plain light or dark theme."),
    ],
    "quickstart": [
        "Insert EraVerb on an effect return (set **Mix** to 100 %) or directly on a track (Mix 15 to 35 %).",
        "Open the **Mode** menu at the bottom left and choose a family and mode: Concert Hall, Plate or Room are good places to start. Hover over a mode to read what it does.",
        "Set **Decay** for how long the tail lasts, and **Size** for how big the space sounds.",
        "Add **PreDelay** (20 to 60 ms) to keep the source clear of its reverb.",
        "Shape the tone with **High Shelf** (darker tail) and **High Cut** / **Low Cut** (a cleaner reverb in the mix).",
        "Try the **Color** switch: 1970s and 1980s add the grain and modulation of the era.",
    ],
    "quickstart_tips": [
        "Browse the presets with the arrows next to the preset name: they're sorted in folders by mode family.",
    ],
    "overview": {
        "image": "eraverb_hero.png",
        "text": ["Mix, PreDelay and Output are on the left, then Decay with the envelope display above it. The groups across the middle shape the space; the bottom bar holds the mode, the era color and the presets."],
        "callouts": [
            (1, 0.022, 0.24, "Mix", "Dry/wet balance."),
            (2, 0.022, 0.48, "PreDelay", "Delay before the reverb."),
            (3, 0.022, 0.71, "Output", "Level of the reverb."),
            (4, 0.225, 0.315, "Envelope display", "Build-up, decay and live level."),
            (5, 0.155, 0.4, "Decay", "Reverb time (RT60)."),
            (6, 0.319, 0.85, "Damping", "Bass and treble decay."),
            (7, 0.506, 0.85, "Shape", "Size and Attack."),
            (8, 0.604, 0.85, "Diffusion", "Early and late density."),
            (9, 0.702, 0.85, "Mod", "Rate and Depth."),
            (10, 0.8, 0.85, "EQ", "High Cut and Low Cut."),
            (11, 0.892, 0.62, "Ducking", "Amount, Release, GR."),
            (12, 0.235, 0.92, "Mode", "22 reverb algorithms."),
            (13, 0.604, 0.92, "Color", "1970s, 1980s or Now."),
            (14, 0.977, 0.92, "Presets", "Factory and your own."),
            (15, 0.512, 0.075, "Undo, Redo, A/B", "Step back, compare."),
            (16, 0.745, 0.075, "Theme", "Era, Light or Dark."),
        ],
    },
    "sections": [
        {
            "title": "Mix, PreDelay, Output and Decay",
            "lead": "How much reverb, when it starts, how loud it is, and how long it lasts.",
            "blocks": [
                ("img", {"image": "eraverb_hero.png", "crop": LEFT, "max_height": 3.0, "width": 0.4}),
                ("kv", [
                    ("Mix", "The balance of the dry signal and the reverb, from 0 to 100 %. It's an equal-power crossfade, so the loudness stays even as you move it. At 0 % the input passes through untouched, bit for bit; at 100 % you hear only the reverb (the setting for an effect return)."),
                    ("PreDelay", "A delay of 0 to 500 ms before the reverb starts. A little pre-delay keeps a vocal or a snare clear of its own reverb; long settings turn the start of the reverb into a distinct slap. Moving it while audio plays glides smoothly."),
                    ("Output", "The level of the reverb signal, from -24 to +12 dB (0 dB by default). The dry signal is never changed, so on a track Output trims the reverb against the source, and on an effect return it sets the return's level. At 0 dB a steady signal comes back from the reverb at about the level it went in, in every mode."),
                    ("Decay", "The reverb time: how long the tail takes to fall by 60 dB, from 0.2 to 70 seconds. EraVerb holds this time in every mode, at every Size and sample rate: changing Size changes the space, not the length of the tail. In Nonlinear mode Decay isn't used (Size sets the length of the burst), so the knob is dimmed."),
                ]),
                ("note", "Decay is the time for the mids. Bass Mult and High Shelf (in Damping) make the lows and highs ring longer or shorter than that."),
            ],
        },
        {
            "title": "The Envelope Display",
            "lead": "What a short sound turns into with the current settings.",
            "blocks": [
                ("img", {"image": "eraverb_hero.png", "crop": DISPLAY, "max_height": 1.6, "width": 0.4}),
                ("p", [
                    "The curve shows the reverb's level over time after a short hit, from 0 dB at the top to -60 dB at the bottom: the gap of the PreDelay, the build-up set by Attack, and the straight fall of the Decay. The grid lines are one second apart (two on long settings, a tenth of a second on short ones), and the time at the right edge is the span shown.",
                    "In Nonlinear mode the display shows the burst: falling, flat or rising, and cut off at its length. In Ambience it shows the early reflections followed by the tail, balanced by Attack.",
                    "The mode name is in the top left and the decay time (or the burst length) in the top right. The bar on the right is the live level of the reverb.",
                ]),
            ],
        },
        {
            "title": "Damping",
            "lead": "How the lows and the highs decay compared with the mids.",
            "blocks": [
                ("img", {"image": "eraverb_hero.png", "crop": DAMPING, "max_height": 2.6, "width": 0.34}),
                ("kv", [
                    ("High Freq", "The frequency above which High Shelf works, from 1 to 20 kHz."),
                    ("High Shelf", "How much faster the highs decay, from 0 to -24 dB. At 0 dB the highs last as long as the mids (some modes still roll them off a little, as real spaces do). At -6 dB they decay in about 60 % of the time, at -24 dB in about a sixth. This is damping inside the reverb: the tail gets darker as it fades, as it does in a real room."),
                    ("Bass Freq", "The crossover between the lows and the mids for Bass Mult, from 50 to 1500 Hz."),
                    ("Bass Mult", "The decay time of the lows relative to Decay, from 0.25x to 4x. Above 1x the lows ring on after the mids (a warm, big space); below 1x they die away first (a tighter, clearer tail)."),
                ]),
                ("p", [
                    "Damping changes how the tail evolves; the EQ (High Cut and Low Cut) changes its tone from the start. Use damping to make a space sound natural, and the EQ to fit the reverb into a mix.",
                ]),
            ],
        },
        {
            "title": "Shape, Diffusion and Modulation",
            "lead": "The size and build-up of the space, its density, and its movement.",
            "blocks": [
                ("img", {"image": "eraverb_hero.png", "crop": SHAPE_DIFF_MOD, "max_height": 2.6, "width": 0.5}),
                ("kv", [
                    ("Size", "The size of the virtual space: it scales every delay in the network. Small sizes sound tight and close, large ones open and distant. At large sizes some modes let you hear the first echoes as separate repeats; that's part of their character. In Nonlinear mode Size sets the length of the burst, from about 30 ms to 1.2 s."),
                    ("Attack", "How the reverb builds up. Low settings start the tail at once; around 65 % it builds evenly; high settings swell in slowly, as a source heard from far away does. How long the build-up can be depends on the mode (halls and spaces build longest). In **Ambience**, Attack sets the balance of early reflections (low) and late tail (high). In **Nonlinear**, it morphs the burst from truncated (falling, then cut) through gated (flat) to reverse (rising)."),
                    ("Early", "Early diffusion: how much the input is smeared before it reaches the tail. Low settings keep the first echoes distinct; high settings blur them into a smooth onset."),
                    ("Late", "Late diffusion: the density of the tail itself. Low settings give a grainier, more echoey tail; high settings a thick, smooth one. Together, Early and Late at high settings give the dense texture of the classic hardware."),
                    ("Rate", "The speed of the reverb's internal movement, from 0.01 to 10 Hz."),
                    ("Depth", "The amount of movement. What moves depends on the mode: see Motion below."),
                ]),
                ("h", "Motion"),
                ("kv", [
                    ("Chorus", "Most modes sweep their delays with slow oscillators, which adds a gentle pitch movement: the lush, chorused tail of the classic halls and plates."),
                    ("Wandering", "Scatter Space and Silk Space move their delays to new random lengths by crossfading, so there is no pitch movement at all; the tail just never settles into a fixed ring."),
                    ("Tape", "The Warp modes drift like a worn tape loop: a slow random wow plus a faster flutter, with soft saturation."),
                    ("Ensemble", "Cathedral moves each delay with three slow oscillators at unrelated rates: wide and even."),
                ]),
                ("note", "Depth also feeds the era: in the 1970s color the movement is stepped, and at high depths that stepping is part of the old sound."),
            ],
        },
        {
            "title": "EQ and Ducking",
            "lead": "Fit the reverb into the mix.",
            "blocks": [
                ("img", {"image": "eraverb_hero.png", "crop": EQ_DUCK, "max_height": 2.6, "width": 0.38}),
                ("kv", [
                    ("High Cut", "A low-pass filter on the reverb (12 dB/octave), from 200 Hz to 20 kHz. Lower it to keep the reverb behind bright sources."),
                    ("Low Cut", "A high-pass filter on the reverb (12 dB/octave), from 10 Hz to 2 kHz. Raising it to 100 to 300 Hz keeps the low end of a mix clean."),
                    ("Amount", "Ducking: lowers the reverb while the input plays, by up to 30 dB at 100 %, and lets it come back in the gaps. A ducked reverb can be long and loud without washing out a vocal or a lead line. 0 % turns it off."),
                    ("Release", "How fast the reverb comes back after the input stops, from 20 ms to 2 s."),
                    ("GR", "The gain reduction meter under the Ducking knobs, like the one on a compressor: how far Ducking is lowering the reverb right now, from 0 to 30 dB. It stays empty while Amount is at 0 %."),
                ]),
                ("p", ["The EQ and Ducking act on the reverb only; the dry signal is never filtered."]),
            ],
        },
        {
            "title": "The Modes",
            "lead": "Choose a mode from the menu at the bottom left. Hover over a mode to read its description.",
            "blocks": [
                ("img", {"image": "eraverb_modes.png", "crop": (0.073, 0.333, 0.677, 0.86), "max_height": 2.8}),
                ("p", ["Changing the mode crossfades from the old reverb to the new one, so it never clicks, even while audio plays."]),
                ("h", "Halls"),
                ("kv", [
                    ("Concert Hall", "A late-70s / early-80s hall: a huge image whose echoes build from sparse to dense, with lush chorusing."),
                    ("Bright Hall", "Like Concert Hall with a brighter initial sound and deeper modulation."),
                    ("Cloister", "70s studio-hardware style: discrete early reflections, a fast-building dense tail, detuned modulation and 12-bit converters in every color."),
                    ("Grit Hall", "Concert Hall through early-80s fixed-point converters: warm and gritty."),
                    ("Warp Hall", "Concert Hall on a worn tape loop: wow, flutter and light saturation."),
                    ("Cathedral", "Big but clear: long open decays, ensemble modulation and a natural high frequency rolloff."),
                    ("Classic Hall", "A revised Concert Hall: less metallic, with better decay control, even modulation and an aperture filter in the 1970s and 1980s colors."),
                ]),
                ("h", "Plates"),
                ("kv", [
                    ("Plate", "An early-80s plate: highly diffuse, bright and dense, with chorusing."),
                    ("Grit Plate", "A plate with fixed-point artifacts: dense and wide with a metallic sheen."),
                    ("Silk Plate", "Smooth decay, lush chorus and no metallic ring: the most transparent mode."),
                ]),
                ("h", "Rooms"),
                ("kv", [
                    ("Room", "An early-80s room: medium diffusion, darker, chorused."),
                    ("Silk Room", "A transparent late-80s room or hall with low coloration."),
                    ("Grand Room", "80s room-simulator style, with strong early reflections, dense and open: from a drum room to a cathedral."),
                ]),
                ("h", "Chambers"),
                ("kv", [
                    ("Chamber", "Transparent, dense and highly diffuse; less colored than Plate or Room."),
                    ("Warp Chamber", "Smooth and dimensionless, with wow, flutter and light tape saturation. Works on anything."),
                    ("Warp Clear", "Chaotic modulation on a near-colorless network: the source stays itself, the space is added."),
                    ("Classic Chamber", "A late-70s chamber reworked: smoother modulation, short decays possible, less metallic, with a fixed aperture filter."),
                ]),
                ("h", "Spaces"),
                ("kv", [
                    ("Scatter Space", "Deep, wide and very diffuse with a slow attack. Its delays wander instead of chorusing, so there's no pitch wobble."),
                    ("Swirl Space", "Scatter Space with chorused modulation: deep, wide and swirling."),
                    ("Silk Space", "A wandering room or hall from tiny to huge, with a tighter attack and a smoother decay."),
                ]),
                ("h", "Ambience and Nonlinear"),
                ("kv", [
                    ("Ambience", "Wandering early reflections plus a short tail: felt more than heard. Attack sets the early/late balance; Rate and Depth set how the reflections wander."),
                    ("Nonlinear", "Gated, reverse and nonlinear shapes: a dense burst with no tail. Size sets its length, Attack its shape; Decay, Damping and Mod aren't used and are dimmed."),
                ]),
                ("img", {"image": "eraverb_nonlinear.png", "crop": (0.0, 0.14, 0.308, 0.855), "max_height": 2.4, "width": 0.36, "caption": "Nonlinear in the 1980s color: a gated burst, with the unused controls dimmed."}),
            ],
        },
        {
            "title": "Color: the Three Eras",
            "lead": "The converters and control processors around the reverb.",
            "blocks": [
                ("img", {"image": "eraverb_hero.png", "crop": (0.3, 0.86, 0.6, 1.0), "max_height": 0.55, "width": 0.4}),
                ("kv", [
                    ("1970s", "The reverb hears and plays through 12-bit converters with about 9 kHz of bandwidth, and an aperture filter that lifts the top of that band as the original designs did. The converters step finer as the sound gets quieter, so tails fade out cleanly while loud sounds keep their grain. Inside, the network runs with 16 bits, and its modulation moves in whole-sample steps, updated about 3,000 times a second: at high Mod Depth you hear the stepping."),
                    ("1980s", "Full bandwidth, gently darkened above 13 kHz, with 16-bit converters, an 18-bit network, a subtler aperture lift and slightly noisy modulation."),
                    ("Now", "Full bandwidth and full resolution, with smooth modulation and no artifacts."),
                ]),
                ("p", [
                    "Color only changes the reverb: the dry signal is never touched. The Grit modes and Cloister keep their 12-bit converters in every color; the color can make them coarser still, never cleaner. Switching the color crossfades like a mode change.",
                ]),
            ],
        },
        {
            "title": "Themes",
            "lead": "The look of the panel, independent of the sound.",
            "blocks": [
                ("img", {"image": "eraverb_light.png", "max_height": 2.4}),
                ("kv", [
                    ("Era", "The panel takes on the colors of the current Color setting: warm walnut and ember for the 1970s, neon pink and teal for the 1980s, cool slate for Now."),
                    ("Light", "A light panel; the accent still follows the era."),
                    ("Dark", "A plain dark panel; the accent still follows the era."),
                ]),
                ("p", ["The theme is saved with the project, and the last theme you chose is used by new instances."]),
            ],
        },
    ],
    "presets_lead": ["Presets hold every setting: the mode, the color and all the controls. They're sorted in folders by mode family."],
    "presets_count": "{name} comes with {total} factory presets in eight folders: one starting point and seven mode families.",
    "tips": [
        ("Return or insert", ["On an effect return, set Mix to 100 % and send as much of each track as you like. On a single track, a Mix of 15 to 35 % is usually plenty."]),
        ("Pre-delay for clarity", ["20 to 60 ms of PreDelay lets the attack of a vocal or a snare through before the reverb arrives, so the source stays upfront while the reverb adds size."]),
        ("Clean the low end", ["A Low Cut of 100 to 300 Hz on the reverb keeps a mix's low end tight; a High Cut of 6 to 10 kHz pushes the reverb behind the source."]),
        ("Duck long reverbs", ["Long halls and spaces on a vocal: raise Ducking to 30 to 60 % and the tail fills the gaps between phrases instead of the phrases themselves."]),
        ("Era on a bus", ["The 1970s color with a long hall turns a pad or a string part into a record from that decade. Try it on a send with High Shelf around -9 dB."]),
        ("Gated drums", ["Nonlinear with Attack at 50 %, Size around 60 % and the 1980s color gives the classic gated snare; raise Attack for a reverse swell into each hit."]),
    ],
    "toolbar_title": "Top Bar, Presets and Files",
    "toolbar_intro": ["The top bar holds Undo, Redo, A/B and the theme; the presets are at the right of the bottom bar."],
    "toolbar_crop": HEADER,
    "toolbar_rows": [
        ("Undo / Redo", "Many steps", "Steps back and forward through your changes: knob moves, mode and color changes and preset loads all count."),
        ("A/B", "A or B", "Keeps two complete settings and switches between them, so you can compare two approaches."),
        ("Theme", "Era, Light, Dark", "The look of the panel (see Themes)."),
        ("< and >", "Presets", "Step to the previous or next preset."),
        ("Preset name", "Click", "Opens the preset browser: search, folders, Save As, Save, Delete, Init, Save as Default, Open Folder and Restore Factory. A `*` after the name means you've changed the setting since loading it."),
    ],
    "files_text": [
        "Presets are stored as small, readable files in your Documents folder, under `Folkvang Audio\\EraVerb\\Presets`. Each subfolder is a category; type `Folder/Name` in Save As to create one. Factory presets live in the `Factory` folder and can be restored at any time with Restore Factory.",
        "The parameters are stored by readable names (Mix, PreDelay, Decay, ReverbMode, ColorMode and so on), so preset files are easy to share. **Save as Default** stores the current setting as the starting point for new instances; projects saved in your host always restore their own settings.",
    ],
    "controls_rows": [
        ("Drag up or down", "Turns a knob. Hold **Shift** for fine adjustment."),
        ("Mouse wheel", "Nudges the knob under the pointer; hold **Shift** for finer steps."),
        ("Double-click a knob", "Type a value: `2.5 s`, `800 ms`, `4k`, `-6 dB`, `1.5x` all work."),
        ("Ctrl + click", "Resets a knob to its default."),
        ("Hover", "Shows what the control does (and, on the Mode button, what the current mode does)."),
    ],
    "controls_extra": ["The window can be resized from its lower-right corner; the whole panel scales. Each instance remembers its size in your project, and a newly added instance opens at the size you last chose. Double-click the corner to return the window to its default size."],
    "specs": [
        ("Formats", "VST3 and CLAP, 64-bit, Windows."),
        ("Channels", "Stereo, mono-to-stereo, or mono. A mono input still gives a wide stereo tail."),
        ("Modes", "22, in seven families."),
        ("Decay", "0.2 to 70 s, held within 10 % in every mode at any Size; low band 0.25x to 4x."),
        ("Latency", "None."),
        ("Sample rates", "44.1 to 192 kHz; the sound is the same at every rate."),
        ("CPU", "About 1.5 to 2 % of one core at 48 kHz (a modern desktop processor)."),
    ],
}
