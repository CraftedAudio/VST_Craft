HEADER = (0.0, 0.0, 1.0, 0.067)
MAIN = (0.0, 0.07, 0.205, 0.855)
PADS = (0.205, 0.065, 1.0, 0.382)
GRAPH = (0.205, 0.38, 1.0, 0.92)
STRIP = (0.205, 0.382, 1.0, 0.422)
BOTTOM = (0.0, 0.92, 1.0, 1.0)

MANUAL = {
    "name": "Fuller",
    "suite": "birchsound",
    "subtitle": "Adaptive Tone Shaper",
    "cover": "fuller_hero.png",
    "tagline": "Balances the tone of a sound as it changes: turns down what sticks out, fills in what is missing, and keeps its character.",
    "welcome": [
        "Thank you for choosing Fuller by birchsound. It listens to the tone of your track and keeps correcting it: a boxy phrase gets less box, a thin one more body, and a dull one more presence. You decide how far it goes, and in which direction the result should lean.",
        "The Quick Start gets you going in a minute. The chapters after it explain every control, the graph, squashing, and the stereo modes.",
    ],
    "intro": [
        "Fuller measures the spectrum many times a second and draws an imaginary line through it: the overall level and slope of the sound. What rises above that line is turned down, what falls below it is turned up. The line comes from the sound itself, so a dark sound stays dark and a bright one stays bright. Only the unevenness goes.",
        "The four **tone controls** bend that line. Raise Highs, and Fuller aims for more highs than the sound has by nature. It raises them when they're missing and leaves them alone when they're already there, which a fixed EQ can't do.",
        "Up to an **Amount** of 7, only the balance of the sound matters, not its level, so the dynamics stay as they are. Above 7, Fuller also **squashes**: it holds loud parts down and lifts quiet ones, separately across the spectrum.",
    ],
    "unique_title": "What Makes It Different",
    "unique": [
        ("Follows the sound", "The target comes from the input's own level and slope, not from a stored curve."),
        ("Four tone controls", "Lows, lo-mids, hi-mids and highs set where the balance should lean."),
        ("Squash range", "The top of the Amount knob adds compression that follows the ear's sensitivity."),
        ("Noise Guard", "Boosts stay away from hiss, room noise and bleed."),
        ("Max Boost and Max Cut", "Separate limits, for safe use on a mix or a master."),
        ("Protect Transients", "Hits keep their punch while the sound around them is evened out."),
        ("Learn and Freeze", "Turns the average correction into a fixed EQ curve."),
        ("No-latency mode", "Adds no latency at all, at any sample rate, for recording and live use."),
    ],
    "quickstart": [
        "Insert Fuller on a track, play it, and turn **Amount** up to 7. The graph shows what is being boosted (green) and cut (brown).",
        "Lean the result with the four **tone controls**: drag a handle up for more of that area, down for less, left or right to move it.",
        "Click **Set** under Wet Trim while the track plays. Processed and unprocessed sound are now equally loud, so you can compare them fairly.",
        "Compare with **Bypass**, then turn Amount down to where it still helps.",
        "For a denser, closer sound, go above 7. Click **Set** under Squash Cal during the loudest part first.",
        "If the sound pumps or loses its attack, raise **Attack** and **Release**, or **Transients**.",
    ],
    "quickstart_tips": [
        "Below 3 the Amount knob moves in finer steps. That's the range for mixes and masters.",
        "Moving one tone control changes the others' areas slightly: Fuller keeps the whole in balance.",
    ],
    "overview": {
        "image": "fuller_hero.png",
        "text": ["The main controls are on the left. The tone pads are at the top, with the processing graph below them and the range and stereo controls in between. Monitoring, levels and quality are along the bottom."],
        "callouts": [
            (1, 0.03, 0.18, "Amount", "How far the tone is corrected."),
            (2, 0.187, 0.3, "Squash meter", "Compression above 7."),
            (3, 0.018, 0.5, "Attack, Release", "How quickly it reacts."),
            (4, 0.018, 0.677, "Limits", "Max Boost and Max Cut."),
            (5, 0.018, 0.8, "Protect", "Noise Guard and Transients."),
            (6, 0.36, 0.155, "Tone pads", "Where the balance should lean."),
            (7, 0.222, 0.402, "Range", "Which part is processed."),
            (8, 0.53, 0.402, "Stereo", "Linked, or split L/R or M/S."),
            (9, 0.27, 0.62, "Range handle", "One at each edge."),
            (10, 0.52, 0.76, "Correction", "Boosts and cuts right now."),
            (11, 0.42, 0.9, "Low Cut, High Cut", "Filters on the output."),
            (12, 0.02, 0.985, "Bypass, Delta", "Compare, or hear the change."),
            (13, 0.147, 0.985, "Learn, Freeze", "Hold an average curve."),
            (14, 0.35, 0.985, "Levels", "Squash Cal, trim, Mix, Out."),
            (15, 0.82, 0.985, "Quality", "Resolution and latency."),
            (16, 0.8, 0.015, "Side Chain", "React to another track."),
        ],
    },
    "sections": [
        {
            "title": "The Main Controls",
            "lead": "How far, how fast, and within which limits.",
            "blocks": [
                ("img", {"image": "fuller_hero.png", "crop": MAIN, "max_height": 4.3, "width": 0.3}),
                ("kv", [
                    ("Amount", "How far the sound is moved toward balance, from 0 (nothing) to 10. At 7, about three quarters of the way. Up to there, the level of the input makes no difference. Above 7, squashing sets in as well."),
                    ("Attack", "How quickly Fuller reacts when a part of the sound gets louder. At low settings cuts arrive at once; higher ones let the start of a note through."),
                    ("Release", "How quickly it reacts when a part gets quieter. At low settings the gap is filled at once; higher ones are calmer."),
                    ("Max Boost", "The highest boost allowed anywhere. Turned all the way up, it's off."),
                    ("Max Cut", "The deepest cut allowed anywhere. Turned all the way up, it's off."),
                    ("Noise Guard", "Anything that boosts quiet parts can also lift noise. Noise Guard keeps boosts away from whatever lies far below the level of the music. Higher values protect louder noise. At 0 % it's off."),
                    ("Transients", "Eases the correction off for a moment on every hit, then lets it return."),
                ]),
                ("note", "Fast Attack and Release at a high Amount follow every syllable and can sound restless. Around 4 to 6 suits most sounds; on a whole mix, go higher."),
            ],
        },
        {
            "title": "The Tone Controls",
            "lead": "What the balance should lean toward.",
            "blocks": [
                ("img", {"image": "fuller_hero.png", "crop": PADS, "max_height": 2.6}),
                ("p", [
                    "Each pad covers one area: **Lows**, **Lo-Mids**, **Hi-Mids** and **Highs**. Drag its handle up to ask for more of that area, down for less, and left or right to move its center. The lines on the pad mark half of the range.",
                    "A tone control is a wish, not a gain. The level runs from -10 to +10 and isn't in decibels; how much is really boosted depends on what the sound already has, and on Amount. The areas are wide and overlap, so the frequency is a reference point and not an exact center.",
                    "When you raise one area, the others give way a little. The balance changes and the loudness stays about the same.",
                ]),
                ("kv", [
                    ("Name", "Click it, or the circle beside it, to turn the control on or off."),
                    ("Listen", "Plays only the area this control affects most. Holding **Alt** while dragging the handle does the same."),
                    ("Double-click", "On the pad: sets the level back to 0."),
                    ("Shift", "Hold it while dragging for fine steps."),
                    ("Mouse wheel", "Over a pad: changes its level."),
                ]),
            ],
        },
        {
            "title": "The Graph",
            "lead": "What Fuller is doing right now.",
            "blocks": [
                ("img", {"image": "fuller_hero.png", "crop": GRAPH, "max_height": 3.3}),
                ("p", [
                    "The thick line is the correction: **green** above the center is boosted, **brown** below it is cut. The largest boost and cut are written in the upper left corner. The button in the upper right corner changes the scale.",
                    "Behind it is the **spectrum**: the gray area is the sound that comes in, the thin line is the sound after the correction. The **dashed line** is the tone Fuller aims for: the trend of the input, bent by the tone controls. The Spectrum button hides all three.",
                    "Hold the pointer over a tone pad to see its share of the correction in its color.",
                ]),
                ("h", "Processing Range"),
                ("p", ["Drag the handles at the left and right edges to limit what is processed. With **Inside**, Fuller works between the handles; with **Outside**, below the lower and above the upper one. The rest is shaded and passes unchanged. The edges are gentle, and get steeper as the handles come closer together."]),
                ("img", {"image": "fuller_range.png", "crop": GRAPH, "max_height": 3.0, "caption": "Outside, with both output filters on: only the lows and highs are balanced."}),
                ("h", "Low Cut and High Cut"),
                ("p", ["The two tabs at the bottom are filters on the output, after Mix, with 18 dB per octave. Drag them inward to turn them on. The green line shows their effect. Double-click a handle or a tab to reset it."]),
            ],
        },
        {
            "title": "Squashing",
            "lead": "The upper part of the Amount knob.",
            "blocks": [
                ("img", {"image": "fuller_split.png", "crop": (0.0, 0.14, 0.205, 0.43), "max_height": 2.2, "width": 0.36}),
                ("p", [
                    "Between 7 and 10, Fuller also compresses in both directions, separately across the spectrum. Loud parts are held down and quiet ones raised, so the sound becomes dense and close. The outer arc around the knob shows by how much, on average.",
                    "The threshold follows the ear. Where hearing is most sensitive, squashing starts earlier and more gently; in the deep lows and the top highs it starts later and more firmly.",
                    "Squashing depends on the level of the input, and **Squash Cal** matches the two. Play the loudest part and click **Set**, or hold it down while the music plays. Raise the value from there to squash more, lower it to squash less. The lock keeps it when you change presets.",
                ]),
                ("note", "Hard squashing with Mix at 30 to 50 % gives you density and keeps the dynamics of the dry sound: parallel compression in one plugin."),
            ],
        },
        {
            "title": "Stereo",
            "lead": "Treat the channels together or apart.",
            "blocks": [
                ("img", {"image": "fuller_split.png", "crop": STRIP, "max_height": 0.5}),
                ("p", ["**Linked** measures both channels together and gives them the same correction, so the stereo image stays still. **L/R Split** and **M/S Split** treat left and right, or the middle and the sides, separately. Each tone pad then has two handles."]),
                ("img", {"image": "fuller_split.png", "crop": PADS, "max_height": 2.4, "caption": "M/S Split: warm lows in the middle, and brighter highs at the sides."}),
                ("kv", [
                    ("Link", "How much the two channels are measured together. At 0 % each is on its own, at 100 % both get the same measurement and differ only by their tone controls."),
                    ("Focus", "Moves the processing toward one channel: down for left or mid, up for right or side."),
                    ("Move Together", "The two handles of a pad keep their distance when you drag one. Hold **Ctrl** while dragging to do the opposite for a moment."),
                    ("Show", "The channel the graph shows. The other one appears as a thin line."),
                ]),
            ],
        },
        {
            "title": "Learn and Freeze",
            "lead": "From a moving correction to a fixed one.",
            "blocks": [
                ("img", {"image": "fuller_frozen.png", "crop": GRAPH, "max_height": 3.2}),
                ("p", [
                    "Click **Learn**, play a typical passage of ten seconds or more, and click again. The average correction becomes a fixed curve and **Freeze** turns on: Fuller is now an EQ that set itself. A frozen curve is drawn in blue.",
                    "While frozen, **Amount** scales the curve, and the limits, the output filters, Mix and the levels still work. Everything that only affects the measurement is dimmed. Turn Freeze off to return to the moving correction. The curve is saved with your project, but not in presets.",
                ]),
            ],
        },
        {
            "title": "Levels and Quality",
            "lead": "The bottom bar.",
            "blocks": [
                ("img", {"image": "fuller_hero.png", "crop": BOTTOM, "max_height": 0.8}),
                ("kv", [
                    ("Bypass", "Plays the unprocessed sound, lined up in time and without clicks."),
                    ("Delta", "Plays only the change that Fuller makes. As boosts and cuts are mixed in it, it tells you where Fuller works, not how good the result is."),
                    ("Squash Cal", "The level into the squash range (see Squashing)."),
                    ("Wet Trim", "The level of the processed sound before Mix. **Set** matches it to the input; click it, or hold it while the music plays."),
                    ("Auto Gain", "Keeps the processed sound as loud as the input all the time, by up to 12 dB either way. The button shows the gain. Use it to compare settings, or leave it on for steady material."),
                    ("Mix", "The balance of processed and unprocessed sound."),
                    ("Out", "The final level."),
                    ("Quality", "**Normal** suits most sounds. **High** resolves more detail and reacts more smoothly, for pianos, buses and whole mixes. **Low Latency** adds no delay at all, for recording and live use; it reacts a little later."),
                ]),
                ("p", ["The lock beside Quality keeps it as it is when you load a preset. The number at the far right is the current latency; your host makes up for it on its own."]),
            ],
        },
        {
            "title": "Side Chain and Settings",
            "lead": "Reacting to another track, and choices for every Fuller.",
            "blocks": [
                ("p", ["Turn on **Side Chain** and route another track to Fuller's side chain input in your host. The correction then follows that track and is applied to this one. That's useful for bouncing stems: feed the full mix to each stem's side chain, and every stem gets the correction the mix would get. **Listen** plays the side chain input."]),
                ("p", ["The **Settings** menu applies to every Fuller in your projects:"]),
                ("kv", [
                    ("Show tooltips", "Explanations when you hold the pointer over a control."),
                    ("Use High quality when rendering", "Works at High instead of Normal while your host exports."),
                    ("Low latency everywhere", "Puts every Fuller in low latency mode at once, for example while recording."),
                ]),
            ],
        },
    ],
    "presets_lead": ["Presets hold every setting except Bypass, Delta, Freeze and the side chain Listen button. They're starting points: set Amount for your own track after loading one, and Squash Cal if the preset squashes."],
    "presets_count": "{name} comes with {total} factory presets: a starting point, and folders for vocals, instruments, drums, mixes and sound design.",
    "tips": [
        ("Match the level first", ["Louder nearly always sounds better. Click Set under Wet Trim before you judge a setting."]),
        ("Vocals", ["Amount 5 to 7, Highs up a little, Lo-Mids down a little. Turn on Low Cut around 80 Hz, and raise Noise Guard if the room can be heard between phrases."]),
        ("Drums", ["Raise Transients to 50 % or more, so that Fuller shapes the ring and the room and not the hits."]),
        ("Mix bus and master", ["Amount 2 to 4, High quality, Attack and Release at 6 or more, and Max Boost and Max Cut at 1.5 to 2 dB."]),
        ("Together with a resonance suppressor", ["Fuller works on broad balance. Single ringing notes are better handled by Smoother, placed before it."]),
        ("One area only", ["Set the range handles around the part that needs help. The rest of the sound stays untouched."]),
    ],
    "toolbar_title": "Top Bar, Presets and Files",
    "toolbar_intro": ["The top bar holds Undo, Redo, A/B, the presets, the side chain and the settings."],
    "toolbar_crop": HEADER,
    "toolbar_rows": [
        ("Undo / Redo", "Many steps", "Steps back and forward through your changes, including preset loads."),
        ("A/B", "A or B", "Keeps two complete settings and switches between them."),
        ("Copy", "Click", "Copies the current settings to the other one of A and B."),
        ("< and >", "Presets", "Step to the previous or next preset."),
        ("Preset name", "Click", "Opens the preset browser: search, folders, Save As, Save, Delete, Init, Save as Default, Open Folder and Restore Factory. A `*` after the name means you've changed the setting since loading it."),
        ("Side Chain, Listen", "On/off", "See Side Chain and Settings."),
        ("Settings", "Click", "See Side Chain and Settings."),
    ],
    "files_text": [
        "Presets are stored as small, readable files in your Documents folder, under `birchsound\\Fuller\\Presets`. Each subfolder is a category; type `Folder/Name` in Save As to create one. Factory presets live in the `Factory` folder and can be restored at any time with Restore Factory.",
        "**Save as Default** stores the current setting as the starting point for new instances; projects saved in your host always restore their own settings.",
    ],
    "controls_rows": [
        ("Drag up or down", "Changes a knob or a value field. Hold **Shift** for fine adjustment."),
        ("Mouse wheel", "Nudges the control under the pointer; hold **Shift** for finer steps."),
        ("Double-click a control", "Type a value: `2.5k`, `2k5`, `-3 dB` and `off` (for the limits) all work."),
        ("Ctrl + click", "Resets a control to its default."),
        ("Hover", "Shows what the control does."),
    ],
    "controls_extra": ["The window can be resized from its lower-right corner; everything scales. Each instance remembers its size in your project, and a newly added instance opens at the size you last chose. Double-click the corner to return the window to its default size."],
    "specs": [
        ("Formats", "VST3 and CLAP, 64-bit."),
        ("Channels", "Stereo or mono, with an optional side chain."),
        ("Correction", "Up to 24 dB either way, 20 Hz to 20 kHz."),
        ("Latency at 48 kHz", "42.7 ms (2048 samples) at Normal and High; none with Low Latency. About the same time at other sample rates."),
        ("Sample rates", "44.1 to 192 kHz."),
        ("CPU", "At 48 kHz, about 3 % of one core at Normal and 5 % at High (a modern desktop processor). About twice that at 96 kHz."),
    ],
}
