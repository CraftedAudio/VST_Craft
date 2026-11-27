MANUAL = {
    "name": "V-Mu 670",
    "suite": "breakers",
    "series": "vintage",
    "subtitle": "Variable-Mu Tube Limiter",
    "cover": "v_mu_670_hero.png",
    "tagline": "Tubes doing the compressing: the gentlest knee, a rich tone, and leveling that holds a mix together.",
    "toolbar_crop": (0, 0, 0.5, 0.055),
    "welcome": [
        "Thank you for choosing V-Mu 670. It recreates a stereo variable-mu tube limiter, a design in which the tubes themselves reduce the gain. It is known for its smooth, almost invisible compression and the warmth it adds to everything that passes through it.",
        "This guide explains its controls, the six time constants and the three ways to link the channels, including the classic mid/side mode.",
    ],
    "intro": [
        "In a variable-mu limiter, the gain of the tubes changes with the level of the signal. The result is an extremely soft knee: the ratio starts near 1:1 and keeps rising the harder the signal pushes, so compression eases in and stays musical even at high amounts. As the tubes work harder their color grows, and four transformers gently roll off the extremes of the frequency range.",
        "V-Mu 670 has two complete channels, each with Input, Threshold, Time Constant and Output controls, and a Link selector that runs them as two independent compressors, as one linked stereo compressor, or on the sum and difference of the stereo signal (center and sides).",
    ],
    "unique": [
        ("The softest knee", "The ratio grows with level: light passages are barely touched, loud ones are held firmly."),
        ("Tube color", "Harmonic richness that grows as the tubes compress, plus the gentle roll-off of four transformers."),
        ("Six time constants", "Four fixed release times from 0.3 to 5 seconds, and two automatic settings that adapt to the music."),
        ("Center and sides", "Lat/Vert mode compresses the center and the sides of a stereo mix separately."),
        ("Two GR meters", "One gain-reduction meter per channel."),
        ("Analog character", "Mains hum at 50 or 60 Hz, or Off; On switches the compression off but keeps the tubes."),
    ],
    "quickstart": [
        "Insert V-Mu 670 on a mix bus, a group, or a vocal or bass track. The Link selector starts on LINKED: the upper controls set both channels.",
        "Leave **INPUT GAIN** at its unity position (15 on the dial) to start.",
        "Turn **THRESHOLD** up until the meters show 2-4 dB on a mix, more on a single track.",
        "Choose a **TIME CONSTANT**: 1-2 for faster recovery, 3-4 for slow, smooth leveling, 5-6 for automatic release.",
        "Set **OUTPUT GAIN** to match the level with the compression off (use the ON switch to compare).",
    ],
    "overview": {
        "image": "v_mu_670_hero.png",
        "callouts": [
            (1, 0.03, 0.18, "On", "Compression on; off keeps the tube stages."),
            (2, 0.025, 0.66, "Mains", "50 Hz, 60 Hz or Off."),
            (3, 0.13, 0.15, "GR meters", "Gain reduction of each channel."),
            (4, 0.42, 0.20, "Input Gain", "Level into the limiter (unity at 15)."),
            (5, 0.57, 0.20, "Threshold", "0-10: where compression starts."),
            (6, 0.705, 0.22, "Time Constant", "1-4 fixed, 5-6 automatic."),
            (7, 0.86, 0.20, "Output Gain", "Plus or minus 18 dB."),
            (8, 0.72, 0.49, "Link", "Left/Right, Linked or Lat/Vert."),
            (9, 0.42, 0.62, "Lower channel", "Right (or sides) channel controls; dimmed when Linked."),
        ],
    },
    "sections": [
        {
            "title": "The Controls",
            "blocks": [
                ("img", {"image": "v_mu_670_hero.png", "crop": (0.4, 0.13, 0.995, 0.45), "max_height": 2.0}),
                ("controls", [
                    ("Input Gain", "-20 to 0 (unity at 15 on the dial)", "The level into the limiter. More input means more compression and more tube color."),
                    ("Threshold", "0-10", "Where compression begins. Not linear, like the hardware: 0 leaves program material alone unless the input drives it hard, the middle gives a few dB on a mix peaking around -6 dBFS, and 10 is heavy limiting."),
                    ("Time Constant", "1-6", "1-4: fixed releases from 0.3 to 5 seconds. 5 and 6: automatic, quick after single peaks and much slower after repeated peaks (up to 10 s) or sustained level (6: up to 25 s)."),
                    ("Output Gain", "-18 to +18 dB", "The output level."),
                ]),
                ("tip", "Time constants 5 and 6 are ideal for a whole mix: occasional peaks recover quickly, while sustained loud sections are held steadily, without pumping."),
            ],
        },
        {
            "title": "Linking the Channels",
            "blocks": [
                ("controls", [
                    ("Left/Right", "Link", "Two independent compressors, one per channel, each with its own controls."),
                    ("Linked", "Link", "One detector for both channels; the upper controls set both and the lower row is dimmed. The stereo image never shifts."),
                    ("Lat/Vert", "Link", "The signal is split into its sum (center) and difference (sides) by a matrix. The upper channel compresses the center, the lower the sides, and the two are recombined."),
                ]),
                ("p", ["In mono, V-Mu 670 uses the upper channel."]),
                ("tip", "Lat/Vert on a mix: compress the center (vocal, bass, kick) a little more than the sides to keep the width open, or compress the sides to steady a wide stereo image."),
            ],
        },
        {
            "title": "Meters, On and Mains",
            "blocks": [
                ("img", {"image": "v_mu_670_hero.png", "crop": (0.0, 0.12, 0.38, 0.95), "width": 0.42, "max_height": 3.2}),
                ("controls", [
                    ("GR meters", "0-20 dB", "Gain reduction of the upper and lower channels."),
                    ("On", "On / off", "Switches the compression; when off, the signal still passes through the tube stages and transformers."),
                    ("Mains", "50 Hz, 60 Hz, Off", "The unit's mains hum and noise, or Off."),
                ]),
            ],
        },
    ],
    "tips": [
        ("Mix bus", "Linked, Threshold for 1-3 dB of reduction, Time Constant 5 or 6, Output to match. The mix gains warmth and cohesion."),
        ("Vocals", "Threshold for 4-6 dB, Time Constant 2-3."),
        ("Drum bus", "Time Constant 1 with a higher Input Gain for denser, more colored drums."),
        ("Just the tubes", "Switch On off and use Input and Output to drive the tube stages for color without compression."),
    ],
    "specs": [
        ("Plugin formats", "VST3 and CLAP (64-bit Windows)."),
        ("Channels", "Stereo (Left/Right, Linked, Lat/Vert) and mono."),
        ("Threshold", "0-10, non-linear."),
        ("Time constants", "0.3 s to 5 s fixed; two automatic settings (up to 10 s and 25 s)."),
        ("Output", "+/-18 dB."),
        ("Latency", "None."),
        ("Factory presets", "12."),
    ],
}
