HEADER = (0.0, 0.0, 1.0, 0.07)
MAIN = (0.0, 0.07, 0.19, 0.92)
GRAPH = (0.19, 0.12, 1.0, 0.93)
STRIP = (0.19, 0.072, 1.0, 0.122)
PANEL = (0.34, 0.765, 0.845, 0.918)
BOTTOM = (0.0, 0.93, 1.0, 1.0)

MANUAL = {
    "name": "Crisper",
    "suite": "birchsound",
    "subtitle": "Adaptive Transient Processor",
    "cover": "crisper_hero.png",
    "tagline": "Finds clicks and hits as they happen and turns them down or up, only at the frequencies they are made of.",
    "welcome": [
        "Thank you for choosing Crisper by birchsound. It takes mouth clicks out of a vocal, puts the snap back into a drum, softens a hard pick or brings life to a flat mix. Everything between the transients stays as it was.",
        "The Quick Start gets you going in a minute. The chapters after it explain every control, the graph, and the settings for speed and quality.",
    ],
    "intro": [
        "A usual transient shaper turns the whole sound up or down at every hit. Crisper looks at each frequency on its own. When one suddenly becomes louder than it has been in the last moments, that's a transient, and only that part is changed.",
        "So a boost on a kick drum raises the beater without the boxy tone below it, and a cut takes a lip click out of a held note while the note goes on. Steady sounds, vibrato and slides are left alone.",
        "Crisper compares the sound only with itself, so its level makes no difference. You can put it anywhere in a chain without adjusting it again.",
    ],
    "unique_title": "What Makes It Different",
    "unique": [
        ("Per frequency", "Changes only what makes up the transient. No crossovers and no fixed bands."),
        ("Cut and boost at once", "Each band can work against the main direction: more snap, less click."),
        ("Ignore Notes", "Tells clicks and hits from the start of sung and played notes."),
        ("Sensitivity curve", "Five nodes set where Crisper works more, less or not at all."),
        ("Three windows", "From very fast for clicks to smooth and fine for piano and full mixes."),
        ("Clip Safe", "Raised hits are rounded off before they clip."),
        ("Fair comparison", "Auto Gain keeps the loudness equal while you try settings."),
        ("No-latency mode", "Adds no latency at all, at any sample rate, for recording and live use."),
    ],
    "quickstart": [
        "Insert Crisper, choose **Cut** or **Boost**, and play the track.",
        "Turn on **Delta** and raise **Depth**. You now hear only what Crisper changes.",
        "Set **Sensitivity** and **Decay** until you hear just the part of the hits you want to work on.",
        "Drag the **nodes** in the graph: up where Crisper should do more, down where it should do less. The outer two, L and H, leave out the lows or the highs.",
        "Turn Delta off and set **Depth** again by ear.",
        "Compare with **Bypass**. Match the level with **Trim**, or turn on Auto Gain.",
    ],
    "quickstart_tips": [
        "When cutting, place Crisper last on the track. When boosting, place it early, before compressors and saturation.",
        "If notes lose their start, raise Ignore Notes or lower Sensitivity.",
    ],
    "overview": {
        "image": "crisper_cut.png",
        "text": ["The main controls are on the left, the graph with its nodes on the right. The stereo controls are above the graph, and monitoring, levels and quality along the bottom. The panel in the graph belongs to the selected node."],
        "callouts": [
            (1, 0.02, 0.17, "Cut / Boost", "The main direction."),
            (2, 0.022, 0.3, "Depth", "How strong the change is."),
            (3, 0.02, 0.6, "Sensitivity, Sharpness", "What is found, and how narrow changes are."),
            (4, 0.02, 0.77, "Decay, Decay L/H", "How long a change lasts."),
            (5, 0.095, 0.875, "Ignore Notes", "Spares the start of notes."),
            (6, 0.575, 0.097, "Stereo", "L/R or M/S, Link and Focus."),
            (7, 0.24, 0.5, "Low Cut, High Cut", "Nodes L and H."),
            (8, 0.84, 0.4, "Bands 1 to 3", "Raise or lower the effect."),
            (9, 0.26, 0.65, "The change", "Cuts brown, boosts green."),
            (10, 0.33, 0.83, "Node panel", "The selected node's settings."),
            (11, 0.85, 0.83, "In this range", "Cut or boost, per band."),
            (12, 0.84, 0.175, "Display", "Spectrum and scale."),
            (13, 0.076, 0.99, "Bypass, Delta", "Compare, or hear the change."),
            (14, 0.35, 0.99, "Levels", "Auto Gain, Trim, Mix, Out."),
            (15, 0.6, 0.963, "Clip Safe", "Catches peaks."),
            (16, 0.77, 0.99, "Window, quality", "Speed, phase and latency."),
        ],
    },
    "sections": [
        {
            "title": "The Main Controls",
            "lead": "What counts as a transient, and what happens to it.",
            "blocks": [
                ("img", {"image": "crisper_hero.png", "crop": MAIN, "max_height": 4.0, "width": 0.3}),
                ("kv", [
                    ("Cut / Boost", "Turns transients down or up."),
                    ("Depth", "How strong the change is. In Cut, about 8 takes a small click back to the level around it; large hits keep a part of their height. In Boost, 5 adds up to 9 dB, and small transients get less than large ones."),
                    ("Sensitivity", "How small a transient may be to count. Higher values find more; at low values only clear hits remain."),
                    ("Sharpness", "How narrow the changes are. Low values change broad areas and sound natural on drums. High values reach between the notes of a piano or a voice."),
                    ("Decay", "How long a change lasts. At 0, only the very start of a transient is changed. Higher values reach into what follows. Below 5 sounds natural; above it, the effect becomes audible as such."),
                    ("Decay L/H", "Makes changes last longer in the lows (turn left) or in the highs (turn right). A little to the left suits most sounds, as low hits last longer by nature."),
                    ("Ignore Notes", "Leaves the start of notes alone and keeps to clicks and hits. It goes by how suddenly a sound begins and whether it has harmonics, so a sharply plucked note can still count as a hit. Works best with the Short and Medium windows."),
                ]),
            ],
        },
        {
            "title": "The Graph",
            "lead": "Where Crisper works, and what it is doing.",
            "blocks": [
                ("img", {"image": "crisper_hero.png", "crop": GRAPH, "max_height": 3.4}),
                ("p", [
                    "The colored areas show the change: **green** above the center is boosted, **brown** below it is cut. They fall back slowly in the display, since many changes are too short to see. The largest boost and cut are written in the upper left corner.",
                    "Behind them is the **spectrum**: the gray area is the sound that comes in, the thin line the sound after the processing. The button in the upper right corner changes the scale.",
                    "The dark line is the **sensitivity curve**. It isn't an EQ: it sets how strongly transients are processed at each frequency. The sound itself stays untouched where there is no transient.",
                ]),
                ("h", "Nodes"),
                ("kv", [
                    ("Drag", "Moves a node: up or down for more or less processing, left or right for the frequency. **Shift** makes it finer."),
                    ("Ctrl + drag", "Up or down: changes the width of a band. The mouse wheel does the same, and changes the slope of L and H."),
                    ("Double-click", "Turns a node on or off. A node that's off is hollow."),
                    ("Alt + drag", "Plays only the range of the node while you drag it."),
                    ("L and H", "Low Cut and High Cut: Crisper ignores everything outside. They are off at first; dragging one turns it on."),
                ]),
                ("p", ["Click a node to open its panel."]),
                ("img", {"image": "crisper_flip.png", "crop": PANEL, "max_height": 1.2, "width": 0.8}),
                ("p", ["It has the shape of the band (bell, low shelf, high shelf or tilt), frequency, depth and Q. **Listen** plays the change in the node's range. In the Settings menu you can choose to hear the sound itself there instead."]),
            ],
        },
        {
            "title": "Cutting and Boosting at Once",
            "lead": "One instance, two directions.",
            "blocks": [
                ("img", {"image": "crisper_flip.png", "crop": GRAPH, "max_height": 3.3, "caption": "Attack raised below 7 kHz, clicks cut above it."}),
                ("p", [
                    "Under **In this range**, each of the three bands can do the opposite of the main switch. In Boost it then cuts, and in Cut it boosts, as far as the band reaches. The graph shades this area and names what happens there.",
                    "The band works that way even at a depth of 0 dB. Raise or lower its depth for a stronger or weaker effect than in the rest.",
                    "Typical uses are more snap from a snare with less hi-hat bleed, or clearer consonants without lip noise.",
                ]),
            ],
        },
        {
            "title": "Stereo",
            "lead": "Treat the channels together or apart.",
            "blocks": [
                ("img", {"image": "crisper_hero.png", "crop": STRIP, "max_height": 0.5}),
                ("kv", [
                    ("L/R, M/S", "Processes left and right, or the middle and the sides."),
                    ("Link", "At 100 %, both channels are measured together and get the same change, so the stereo image stays still. At 0 %, each is on its own."),
                    ("Focus", "Moves the processing toward one channel: down for left or mid, up for right or side. At the ends, only that channel is processed."),
                ]),
                ("p", ["When the two channels change differently, the graph shows the second one as a thin line."]),
            ],
        },
        {
            "title": "Monitoring and Levels",
            "lead": "The left half of the bottom bar.",
            "blocks": [
                ("img", {"image": "crisper_hero.png", "crop": BOTTOM, "max_height": 0.8}),
                ("kv", [
                    ("Bypass", "Plays the unprocessed sound, lined up in time and without clicks."),
                    ("Delta", "Plays only the change: what is taken away, or what is added. Mix blends the dry sound in."),
                    ("Auto Gain", "Keeps the processed sound as loud as the input, by up to 12 dB either way. The button shows the gain. Useful at high Decay settings, which change the loudness most."),
                    ("Trim", "The level of the processed sound before Mix."),
                    ("Mix", "The balance of processed and unprocessed sound."),
                    ("Out", "The final level."),
                    ("Clip Safe", "Rounds off peaks at the output, so that raised hits never clip. It starts at -3 dB and lets nothing above -0.3 dB through. The button shows how much it takes off. Below -3 dB it does nothing at all."),
                ]),
                ("note", "If Clip Safe takes off more than 2 or 3 dB, turn Trim down. Otherwise you lose the hits you have just raised."),
            ],
        },
        {
            "title": "Window, Quality and Latency",
            "lead": "The right half of the bottom bar.",
            "blocks": [
                ("kv", [
                    ("Short", "The fastest window. Best for clicks and other very short sounds. It can't tell low frequencies apart."),
                    ("Medium", "For most sounds. When in doubt, use this one."),
                    ("Long", "Smoother and finer in frequency, for piano, chords and full mixes. It rings a little more around a hit."),
                    ("Normal, High, Ultra", "How often the filters are updated. High and Ultra follow hits more exactly and need about two and four times the CPU. Normal is fine for single tracks."),
                    ("Linear", "Filters without phase shift. Best for precise cuts together with the Short window. With low hits and longer windows it can be heard just before the hit, so leave it off there."),
                    ("Low Latency", "Adds no latency, for recording and live use. Without a look ahead, the very start of a hit passes before the change arrives. It works best with the Short window."),
                ]),
                ("p", ["The lock keeps all of these as they are when you load a preset. The number at the far right is the current latency; your host makes up for it on its own."]),
                ("h", "Settings menu"),
                ("p", ["These apply to every Crisper in your projects: tooltips, Ultra quality while rendering, low latency everywhere, listening to a node while dragging it, what Listen plays, and the frequency at the mouse pointer."]),
            ],
        },
    ],
    "presets_lead": ["Presets hold every setting except Bypass and Delta. Set Depth and Sensitivity for your own track after loading one."],
    "presets_count": "{name} comes with {total} factory presets: a starting point, and folders for vocals, drums, instruments, mixes and sound design.",
    "tips": [
        ("Mouth clicks", ["Cut, Short window, Linear on, Decay under 2, Ignore Notes up. Set Low Cut around 1 kHz, and lower Sensitivity until Delta plays clicks but no words."]),
        ("Drums", ["Keep Sharpness low. Boost with a short Decay for snap, or with Decay at 5 to 6 for size. Cut to move drums back in the mix."]),
        ("Piano and guitar", ["Long window and Sharpness at 6 or more. Cut to soften hard playing, boost to bring out the touch."]),
        ("Mix bus", ["Depth 1 to 2 is plenty. High quality, and Clip Safe on when boosting."]),
        ("Gentler results", ["Set Depth a little too high and turn Mix down. The dry hit stays in, and the change becomes harder to notice."]),
    ],
    "toolbar_title": "Top Bar, Presets and Files",
    "toolbar_intro": ["The top bar holds Undo, Redo, A/B, the presets and the settings."],
    "toolbar_crop": HEADER,
    "toolbar_rows": [
        ("Undo / Redo", "Many steps", "Steps back and forward through your changes, including preset loads."),
        ("A/B", "A or B", "Keeps two complete settings and switches between them."),
        ("Copy", "Click", "Copies the current settings to the other one of A and B."),
        ("< and >", "Presets", "Step to the previous or next preset."),
        ("Preset name", "Click", "Opens the preset browser: search, folders, Save As, Save, Delete, Init, Save as Default, Open Folder and Restore Factory. A `*` after the name means you've changed the setting since loading it."),
        ("Settings", "Click", "See Window, Quality and Latency."),
    ],
    "files_text": [
        "Presets are stored as small, readable files in your Documents folder, under `birchsound\\Crisper\\Presets`. Each subfolder is a category; type `Folder/Name` in Save As to create one. Factory presets live in the `Factory` folder and can be restored at any time with Restore Factory.",
        "**Save as Default** stores the current setting as the starting point for new instances; projects saved in your host always restore their own settings.",
    ],
    "controls_rows": [
        ("Drag up or down", "Changes a knob or a value field. Hold **Shift** for fine adjustment."),
        ("Mouse wheel", "Nudges the control under the pointer; hold **Shift** for finer steps."),
        ("Double-click a control", "Type a value: `2.5k`, `2k5` and `-3 dB` all work."),
        ("Ctrl + click", "Resets a control to its default."),
        ("Hover", "Shows what the control does."),
    ],
    "controls_extra": ["The window can be resized from its lower-right corner; everything scales. Each instance remembers its size in your project, and a newly added instance opens at the size you last chose. Double-click the corner to return the window to its default size."],
    "specs": [
        ("Formats", "VST3 and CLAP, 64-bit."),
        ("Channels", "Stereo or mono."),
        ("Change", "Up to 40 dB of cut and 24 dB of boost, 20 Hz to 20 kHz."),
        ("Latency at 48 kHz", "Short 2.7 ms, Medium 5.3 ms, Long 10.7 ms. With Linear: 5.3, 16 and 32 ms. None with Low Latency."),
        ("Sample rates", "44.1 to 192 kHz."),
        ("CPU", "At 48 kHz, 3 to 4 % of one core at Normal, 6 % at High and 11 to 13 % at Ultra (a modern desktop processor)."),
    ],
}
