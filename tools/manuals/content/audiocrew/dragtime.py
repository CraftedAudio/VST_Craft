HEADER = (0.0, 0.0, 1.0, 0.105)
LEFT = (0.0, 0.11, 0.33, 0.585)
CENTER = (0.33, 0.11, 0.67, 0.585)
RIGHT = (0.67, 0.11, 1.0, 0.585)
DISPLAY = (0.0, 0.585, 1.0, 0.74)
BAND = (0.0, 0.74, 1.0, 0.835)
FADES = (0.0, 0.835, 1.0, 0.95)

MANUAL = {
    "name": "DragTime",
    "suite": "audiocrew",
    "subtitle": "Tape-Style Slowdown",
    "cover": "dragtime_hero.png",
    "tagline": "Half-speed, third-speed and slower: the slowed-tape sound, locked to your song.",
    "welcome": [
        "Thank you for choosing DragTime from Audio Crew. It slows audio down the way tape, vinyl or an old sampler does, and keeps it in time with your song by restarting every loop.",
        "The Quick Start gets you there in a minute; the chapters after it explain every control.",
    ],
    "intro": [
        "DragTime plays your audio back slower, like a tape running at a lower speed: it stretches in time and drops in pitch together, with none of the artifacts of time-stretching. At **2x** it plays at half speed, an octave down.",
        "A track played at half speed would drift out of time with the song, so DragTime restarts every **Loop**: at the default of one bar, it takes the first half of each bar and plays it slowly over the whole bar. The second half of the bar is skipped. Long loops slow whole phrases; short ones rearrange the groove, or just pitch a sound down.",
        "Around that core: **Smooth** for clean (or deliberately washed) loop points, a **Band Split** to slow only part of the spectrum, **Fade In** and **Fade Out** for the Power switch, **Power Quantize** to switch on the beat or bar, **Mix**, and **Tape** for the wow and darkening of a slowed tape.",
    ],
    "unique_title": "What Makes It Different",
    "unique": [
        ("Five speeds", "1.5x, 2x, 3x, 4x and 8x: from a fifth down to an eighth of the speed."),
        ("In time with the song", "Loops from 1/16 to 8 bars restart on the grid."),
        ("Clean or creative loop points", "Smooth crossfades them, keeps transients, or makes swells and flutters."),
        ("Band Split", "Slow only the bass, the mids or the highs."),
        ("Fades and quantized Power", "Punch the effect in and out smoothly, on the beat or bar."),
        ("Tape character", "Wow and a darkening that grows with the slowdown."),
        ("Loop display", "Shows what each loop captures and what it plays."),
        ("No latency", "It never needs to look ahead."),
    ],
    "quickstart": [
        "Insert DragTime on a track or bus and start playback: the default (1 Bar, 2x) gives the classic half-speed sound.",
        "Click the big **Power** button to switch it off and on; automate Power to punch it in for a section.",
        "Pick a **Loop**: double the length of a phrase to slow the whole phrase; 1/4 or 1/8 to rearrange the groove; 1/16 to pitch down without changing the timing.",
        "Pick a **Mode**: 2x for half speed, 1.5x for a triplet feel and a fifth down, 4x or 8x for slow atmospheres.",
        "Use **Mix** to blend in the original, and **Smooth** if the loop points click or the drums lose their punch.",
    ],
    "quickstart_tips": ["DragTime only works while your host plays; when it's stopped, the audio passes through untouched."],
    "overview": {
        "image": "dragtime_hero.png",
        "text": ["Loop and Mode are on the left, Power in the middle, Smooth, Mix and Tape on the right. Below them: the loop display, the Band Split and the fades."],
        "callouts": [
            (1, 0.16, 0.2, "Loop", "How often it restarts."),
            (2, 0.16, 0.5, "Mode", "How slow."),
            (3, 0.5, 0.32, "Power", "On and off, with fades."),
            (4, 0.5, 0.55, "Quantize", "On the beat or bar."),
            (5, 0.74, 0.34, "Smooth", "The loop points."),
            (6, 0.83, 0.34, "Mix", "Dry and slowed."),
            (7, 0.92, 0.34, "Tape", "Wow and darkening."),
            (8, 0.5, 0.66, "Loop display", "Captured and played."),
            (9, 0.5, 0.79, "Band Split", "Which range is slowed."),
            (10, 0.25, 0.9, "Fade In", "Power on."),
            (11, 0.75, 0.9, "Fade Out", "Power off."),
            (12, 0.53, 0.055, "Presets", "Factory and your own."),
            (13, 0.96, 0.055, "Help", "Explains every control."),
        ],
    },
    "sections": [
        {
            "title": "Power",
            "lead": "Switch the effect on and off.",
            "blocks": [
                ("img", {"image": "dragtime_hero.png", "crop": CENTER, "max_height": 2.4, "width": 0.4}),
                ("p", [
                    "The big button in the middle turns DragTime on and off. It isn't quite a bypass: switching uses the **Fade In** and **Fade Out** times. The text under it tells you what's happening: On, Off, Fading in or out, waiting for the next beat or bar, or **Bypassed while playback is stopped**.",
                    "Automate Power to punch the effect in and out for sections. It's the one control presets don't change, so loading a preset never switches the effect.",
                ]),
                ("kv", [
                    ("Off / Beat / Bar", "Power Quantize. Off switches at once; Beat and Bar wait for the next beat or bar line, so a click by hand still lands on the grid."),
                ]),
            ],
        },
        {
            "title": "Loop and Mode",
            "lead": "How often it restarts, and how slow it plays.",
            "blocks": [
                ("img", {"image": "dragtime_hero.png", "crop": LEFT, "max_height": 2.4, "width": 0.4}),
                ("kv", [
                    ("2, 4, 8 Bars", "The closest to a slowed tape or record: whole phrases play slowly. To slow a passage completely, use a loop twice its length (a 2-bar loop needs 4 Bars)."),
                    ("1/4, 1/2, 1 Bar", "Rearranges the groove: each loop plays its first part slowly and skips the rest. Unpredictable and inspiring."),
                    ("1/16, 1/8 T, 1/8", "So short that the rhythm stays, and the sound just drops in pitch, like a pitch shifter."),
                    ("1.5x", "Two thirds of the speed, five semitones down. Straight rhythms become triplets, and with Mix it adds a fifth below. On 1/4 or 1/8 loops it swings."),
                    ("2x", "Half speed, an octave down: the classic sound."),
                    ("3x", "A third of the speed, 19 semitones down: a heavy, triplet-feel drag."),
                    ("4x", "Quarter speed, two octaves down: trippy atmospheres and effects."),
                    ("8x", "An eighth of the speed, three octaves down: drones and textures from anything."),
                ]),
                ("p", ["Automate Loop and Mode to jump between grooves."]),
            ],
        },
        {
            "title": "The Loop Display",
            "lead": "What each loop takes, and what it plays.",
            "blocks": [
                ("img", {"image": "dragtime_hero.png", "crop": DISPLAY, "max_height": 1.0}),
                ("p", ["The input of the current loop is drawn in gray; its bright first part (half of the loop at 2x, a quarter at 4x) is what the loop plays. The slowed output is drawn in color over the whole loop. The white line is the present, the red line the point being played."]),
            ],
        },
        {
            "title": "Smooth",
            "lead": "Clean, punchy or creative loop points.",
            "blocks": [
                ("img", {"image": "dragtime_hero.png", "crop": RIGHT, "max_height": 2.4, "width": 0.4}),
                ("p", ["Each loop restarts the playback, which can click. Smooth fixes that, in two different ways on either side of its center, shown by its label:"]),
                ("kv", [
                    ("Off", "The center: no smoothing; you may hear clicks at the loop points."),
                    ("Sust.", "Slightly clockwise: short crossfades at the start of each loop. The default, 4.4 ms, suits most material."),
                    ("Swell", "Further clockwise (above 25 ms): the crossfades become audible, washing out the transients at the loop points."),
                    ("Perc.", "Anticlockwise: the dry signal fades in just before each loop starts, so drums keep their attack at the loop points."),
                    ("FX", "Further anticlockwise: the effect flutters rhythmically between dry and slowed."),
                ]),
                ("note", "If drums lose their punch at the loop points, turn Smooth anticlockwise into Perc."),
                ("h", "Mix and Tape"),
                ("kv", [
                    ("Mix", "The blend of the original and the slowed signal. Short loops at about 50 % thicken a sound with an octave below, even on drums."),
                    ("Tape", "Adds the character of a slowed tape: a gentle, random wow, a low-pass that gets darker the slower the Mode, and a little saturation. At 0 % the slowdown is perfectly clean."),
                ]),
            ],
        },
        {
            "title": "Band Split",
            "lead": "Slow only part of the spectrum.",
            "blocks": [
                ("img", {"image": "dragtime_bands.png", "crop": BAND, "max_height": 0.7}),
                ("p", [
                    "Only the frequencies between the two handles are slowed; everything outside passes untouched and stays in time. Drag a handle to move one edge, or the bar between them to move both. Hold **Shift** for fine moves, and double-click to reset to the full range. Slow just the bass, the mids, or the highs.",
                    "**Solo** plays only the slowed band; Mix then blends it with the full original, a creative tool of its own.",
                ]),
            ],
        },
        {
            "title": "Fade In and Fade Out",
            "lead": "Bring the effect in and out with Power.",
            "blocks": [
                ("img", {"image": "dragtime_hero.png", "crop": FADES, "max_height": 0.8}),
                ("kv", [
                    ("Instant", "No fade: the switch is immediate (keeps transients, can click)."),
                    ("Fast", "A few milliseconds, enough to avoid clicks."),
                    ("1/16 to 16 Bars", "A fade in musical time, for builds and breakdowns."),
                ]),
                ("p", [
                    "The white playhead runs along the ramp while a fade is in progress, and the controls light up from gray (dry) to teal (wet) as the effect comes in. Switching Power during a fade reverses it from the same level, jumping to the matching point on the other ramp, so there is never a jump in level.",
                ]),
            ],
        },
        {
            "title": "Help",
            "lead": "Every control explained on the panel.",
            "blocks": [
                ("img", {"image": "dragtime_help.png", "max_height": 3.0}),
                ("p", ["Click **?** at the top right to lay short explanations over the panel; click it again to hide them. Hovering over any control also explains it in the line at the bottom."]),
            ],
        },
    ],
    "presets_lead": ["Presets hold every setting except Power."],
    "presets_count": "{name} comes with {total} factory presets in six folders.",
    "tips": [
        ("Slow a whole phrase", ["Use a Loop twice as long as the phrase: a 2-bar riff needs 4 Bars."]),
        ("Thicker hits", ["1/16 or 1/8 T loops at 2x with Mix around 50 % add an octave below claps, snares and synths."]),
        ("Triplet swing", ["1.5x on 1/4 or 1/8 loops turns straight grooves into a shuffle."]),
        ("Just the bass", ["Band Split up to about 200 Hz slows the bass and kick while the drums on top keep running."]),
        ("Builds", ["A Fade In of 4 or 8 bars with Power Quantize on Bar makes a transition that starts exactly on the downbeat."]),
    ],
    "toolbar_title": "Top Bar, Presets and Files",
    "toolbar_intro": ["The top bar holds Undo, Redo and A/B, the presets, and the help switch."],
    "toolbar_crop": HEADER,
    "toolbar_rows": [
        ("Undo / Redo", "Many steps", "Steps back and forward through your changes."),
        ("A/B", "A or B", "Keeps two complete settings and switches between them."),
        ("< and >", "Presets", "The previous or next preset."),
        ("Preset name", "Click", "The preset browser: search, folders, Save As, Save, Delete, Init, Save as Default, Open Folder and Restore Factory."),
        ("?", "Help", "Explanations over the panel."),
    ],
    "files_text": ["Presets are small, readable files in `Documents\\Audio Crew\\DragTime\\Presets`; each subfolder is a category. **Save as Default** sets the starting point of new instances; projects always restore their own settings."],
    "controls_rows": [
        ("Drag up or down", "Turns a knob. Hold **Shift** for fine adjustment."),
        ("Mouse wheel", "Nudges the knob under the pointer."),
        ("Double-click a knob", "Type a value: `250 ms`, `50 %`, `perc 10`."),
        ("Ctrl + click", "Resets a knob to its default."),
    ],
    "controls_extra": ["The window can be resized from its lower-right corner; the whole panel scales."],
    "specs": [
        ("Formats", "VST3 and CLAP, 64-bit, Windows."),
        ("Channels", "Stereo or mono."),
        ("Loops", "1/16, 1/8 T, 1/8, 1/4, 1/2, 1, 2, 4 and 8 bars; up to 48 seconds."),
        ("Modes", "1.5x, 2x, 3x, 4x and 8x."),
        ("Latency", "None."),
        ("CPU", "Well under 1 % of one core at 48 kHz."),
    ],
}
