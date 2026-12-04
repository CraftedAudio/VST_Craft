MANUAL = {
    "name": "C-FET 76",
    "suite": "breakers",
    "series": "classic",
    "subtitle": "FET Limiting Amplifier",
    "cover": "c_fet_76_hero.png",
    "tagline": "Lightning-fast, bright and aggressive: the FET compressor for vocals that cut, drums that hit and rooms that explode.",
    "toolbar_crop": (0, 0, 0.58, 0.085),
    "welcome": [
        "Thank you for choosing C-FET 76. It recreates the sound and behavior of a classic FET limiting amplifier: incredibly fast, full of character, and famous for the all-buttons-in mode that turns a room mic into a monster.",
        "This guide covers its unusual controls (there's no threshold knob, and the timing knobs run backwards) and both revisions of the unit.",
    ],
    "intro": [
        "C-FET 76 is a peak limiter and compressor built around a field-effect transistor gain stage. It reacts in microseconds, adds harmonic bite that grows with gain reduction, and has a forward, exciting sound that makes vocals, drums, bass and guitars jump out of a mix.",
        "Like the original design, it has a fixed threshold: you drive the signal into it with the **Input** knob and set the level out with **Output**. Attack and Release run from 1 (slowest) to 7 (fastest). Four ratios from 4:1 to 20:1 set the strength, and **All** (all ratio buttons pressed together) gives the legendary over-compressed, distorted sound. Two revisions are included: the earlier, more colored version with a silver faceplate, and the later, lower-noise version in black.",
    ],
    "unique": [
        ("Extreme speed", "Attack from about 0.8 ms down to 20 microseconds: it catches peaks almost any other compressor misses."),
        ("Drive it in", "No threshold knob: Input pushes the signal into a fixed threshold, so more input means more compression, as on the hardware."),
        ("All-buttons mode", "Over-compression where louder input gives quieter output, with heavy distortion and pumping: the classic room-mic smash."),
        ("Two revisions", "Choose the earlier, more colored and slightly slower revision, or the later low-noise one. Each has its own faceplate."),
        ("Color with compression", "Harmonic distortion rises with gain reduction. Comp Off keeps the amplifier color with no compression at all."),
        ("Release that adapts", "A two-stage release: short hits recover quickly, while sustained notes let go slowly and smoothly, without pumping."),
    ],
    "quickstart": [
        "Insert C-FET 76 on a vocal, drum, bass or guitar track. Start from the defaults (Input -30, Output -18): the unit is at unity until it starts compressing.",
        "Choose a **RATIO**: 4 for compression, 8 or 12 for firmer control, 20 for limiting.",
        "Turn **INPUT** clockwise until the meter (on **GR**) shows the amount of gain reduction you want.",
        "Set **ATTACK** and **RELEASE** (remember: 7 is fastest). A medium attack (3) and fast release (7) is a classic vocal starting point.",
        "Turn **OUTPUT** to match the level with the plugin bypassed.",
    ],
    "quickstart_tips": ["Attack and release work backwards from most compressors: 1 is the slowest, 7 the fastest."],
    "overview": {
        "image": "c_fet_76_hero.png",
        "callouts": [
            (1, 0.04, 0.28, "Input", "Drive into the fixed threshold: more input, more compression."),
            (2, 0.25, 0.28, "Output", "Output level."),
            (3, 0.455, 0.27, "Attack", "1 (slowest) to 7 (fastest)."),
            (4, 0.455, 0.60, "Release", "1 (slowest) to 7 (fastest)."),
            (5, 0.57, 0.23, "Ratio", "4, 8, 12, 20 or All."),
            (6, 0.68, 0.25, "VU meter", "Gain reduction, input or output."),
            (7, 0.89, 0.25, "Meter", "GR, IN or OUT."),
            (8, 0.89, 0.66, "Comp Off", "Amplifier color only, no compression."),
            (9, 0.215, 0.907, "Analog", "50 Hz, 60 Hz or Off."),
            (10, 0.535, 0.907, "Revision", "The earlier or the later unit."),
        ],
    },
    "sections": [
        {
            "title": "Input, Output and Ratio",
            "blocks": [
                ("img", {"image": "c_fet_76_hero.png", "crop": (0.0, 0.12, 0.66, 0.82), "width": 0.8, "max_height": 2.8}),
                ("controls", [
                    ("Input", "Off to 0 dB", "Gain into the fixed threshold. Turning it up drives the unit harder, which is how you increase compression."),
                    ("Output", "Off to 0 dB", "The level out of the unit. At the defaults (Input -30, Output -18) the unit is at unity gain below the threshold."),
                    ("Ratio", "4:1, 8:1, 12:1, 20:1", "The strength of compression. As on the hardware, the side chain listens to the output: 4:1 starts gently with a soft knee, while 20:1 grabs fast and hard. The threshold rises a little with the ratio (about -18 dBFS at 4:1, -12 dBFS at 20:1), so near the threshold the ratios sound alike; drive the Input harder (10 dB or more of reduction) to hear them separate."),
                    ("All", "Button", "All ratio buttons pressed together: over-compression, where louder input actually gives quieter output, with extra distortion and dramatic pumping."),
                ]),
            ],
        },
        {
            "title": "Attack and Release",
            "blocks": [
                ("controls", [
                    ("Attack", "1-7", "About 0.8 ms at 1 down to 20 microseconds at 7. Slower settings let more of the transient through; the fastest settings catch everything and add bite."),
                    ("Release", "1-7", "About 1.1 s at 1 down to 50 ms at 7. The release has two stages: a fast one for transients and a slower one that builds up on sustained reduction, so drums snap back while held notes recover smoothly."),
                ]),
                ("tip", "Fast attack with fast release brings up room sound and sustain, and adds distortion on low notes. Back the release off toward 3-4 on bass to keep it clean."),
            ],
        },
        {
            "title": "Metering, Comp Off, Analog and Revision",
            "blocks": [
                ("img", {"image": "c_fet_76_bluey.png", "max_height": 2.6, "caption": "The earlier revision: silver faceplate with a blue stripe."}),
                ("controls", [
                    ("Meter", "GR, IN, OUT", "What the VU meter shows; 0 VU is -18 dBFS."),
                    ("Comp Off", "On / off", "Bypasses the compression but keeps the amplifier stages and their color."),
                    ("Analog", "50 Hz, 60 Hz, Off", "Mains hum and noise of the unit, or Off."),
                    ("Revision", "Bluey, Blacky", "Bluey: the earlier unit, with more color and noise and a slightly slower response. Blacky: the later, low-noise unit with a black faceplate."),
                ]),
            ],
        },
    ],
    "tips": [
        ("Vocal in your face", "Ratio 4, Attack 3, Release 7, Input for 5-8 dB of reduction. Follow an optical leveler for a classic chain."),
        ("Room mic smash", "All mode, Attack 7, Release 7, lots of Input. Blend the result under the close mics."),
        ("Parallel drums", "Ratio 20 or All on a parallel drum bus with heavy reduction, mixed in to taste."),
        ("Bass grip", "Ratio 4 or 8, Attack 2-3, Release 4-5: steady notes without distortion."),
        ("Just the color", "Comp Off and a bit of Input drive adds the amplifier's presence without any compression."),
    ],
    "specs": [
        ("Plugin formats", "VST3 and CLAP (64-bit Windows)."),
        ("Channels", "Mono and stereo (one detector for both channels)."),
        ("Attack / Release", "About 0.8 ms-20 microseconds / 1.1 s-50 ms (program-dependent)."),
        ("Ratios", "4:1, 8:1, 12:1, 20:1 and All."),
        ("Metering", "VU: gain reduction, input or output; 0 VU = -18 dBFS."),
        ("Latency", "None."),
        ("Factory presets", "16."),
    ],
}
