MANUAL = {
    "name": "C-Opto 2A",
    "suite": "breakers",
    "series": "classic",
    "subtitle": "Tube Optical Leveling Amplifier",
    "cover": "c_opto_2a_hero.png",
    "tagline": "Two knobs, a meter and a light inside: the smooth, musical leveling that makes vocals and bass sit just right.",
    "toolbar_crop": (0, 0, 0.55, 0.085),
    "welcome": [
        "Thank you for choosing C-Opto 2A. This is a leveling amplifier in the classic optical tradition: a light, a light-sensitive cell and a tube output stage. It has almost no controls because the cell itself decides how fast to react and recover, and it does so in a way that sounds natural on almost anything.",
        "This guide explains the two main knobs, what the optical cell does, and how to use the HiFreq control to shape what it responds to.",
    ],
    "intro": [
        "Inside an optical compressor, the audio drives a small light. A light-dependent cell watches it and turns the gain down as the light gets brighter. Because the cell responds and recovers at its own pace, the compression is smooth and program-dependent: it reacts in about 10 ms, lets go of part of the reduction quickly and the rest slowly, and holds on longer after sustained, heavy compression. C-Opto 2A models that behavior, including the cell's memory: a passage can sound slightly different the second time through, just like on the hardware.",
        "You set the amount of compression with **Peak Reduction** and the output with **Gain**. **Compress** gives a gentle, soft ratio of about 3:1; **Limit** clamps peaks at about 100:1. A tube output stage adds a touch of warmth and second-harmonic color, and **HiFreq** reshapes what the detector hears so the low end pumps less.",
    ],
    "unique": [
        ("Program-dependent timing", "There are no attack or release knobs: the optical cell reacts in about 10 ms and recovers in two stages, fast and then slow, following the music."),
        ("A cell with a memory", "Sustained heavy compression makes the cell recover more slowly afterwards, just like the hardware. Leveling feels natural rather than mechanical."),
        ("Tube warmth", "A tube output stage adds second-harmonic color, kept under 0.5 % distortion at normal levels."),
        ("HiFreq", "Turn it down and low frequencies count less in the detector, so bass-heavy material pumps less, and bright sounds can push the compression like a de-esser."),
        ("Analog character", "Mains hum and noise at 50 or 60 Hz, or Off for a clean background."),
        ("Classic metering", "A VU meter showing gain reduction, input or output level."),
    ],
    "quickstart": [
        "Insert C-Opto 2A on a vocal, bass or any track that needs leveling.",
        "With the **VU DISPLAY** switch on **GR**, turn **PEAK REDUCTION** up until the needle shows 3-6 dB of reduction on the louder phrases.",
        "Switch the meter to **OUTPUT** and turn **GAIN** up to bring the level back; compare with the plugin bypassed.",
        "Leave the switch on **COMPRESS** for smooth leveling; use **LIMIT** to control peaks more firmly.",
        "If the low end pumps, turn **HIFREQ** down from Flat.",
    ],
    "overview": {
        "image": "c_opto_2a_hero.png",
        "text": ["A simple front panel: gain on the left, peak reduction on the right, the meter in the middle, and the analog options on the strip below."],
        "callouts": [
            (1, 0.06, 0.47, "Compress / Limit", "Gentle compression or firm limiting."),
            (2, 0.17, 0.30, "Gain", "Output level (makeup), 0-100."),
            (3, 0.39, 0.25, "VU meter", "Gain reduction, input or output."),
            (4, 0.63, 0.30, "Peak Reduction", "The amount of compression, 0-100."),
            (5, 0.88, 0.35, "VU Display", "Input, GR or Output."),
            (6, 0.255, 0.907, "Analog", "50 Hz, 60 Hz or Off."),
            (7, 0.555, 0.907, "HiFreq", "Shapes what the detector hears; Flat is fully clockwise."),
        ],
    },
    "sections": [
        {
            "title": "Peak Reduction and Gain",
            "lead": "Peak Reduction sets how hard the cell is driven; Gain sets the output level.",
            "blocks": [
                ("img", {"image": "c_opto_2a_hero.png", "crop": (0.0, 0.12, 1.0, 0.8), "max_height": 2.7}),
                ("controls", [
                    ("Peak Reduction", "0-100", "Drives the optical cell. The scale isn't linear, just like the hardware: the first half of the knob does little on quiet material, and the action comes in around the middle."),
                    ("Gain", "0-100", "Makeup gain at the output. At about 32 the unit is at unity gain when no compression is happening."),
                    ("Compress / Limit", "Switch", "Compress: a soft knee and about 3:1, for leveling. Limit: about 100:1, for holding peaks in place."),
                ]),
                ("h", "How the optical cell responds"),
                ("bullets", [
                    "**Attack** is about 10 ms: fast enough to catch phrases, slow enough to keep the start of each note.",
                    "**Release** happens in two stages: about half the reduction recovers within tens of milliseconds, the rest over half a second to several seconds.",
                    "**Memory**: after long, heavy compression the slow stage takes longer to recover, as the real cell does. Leveling stays steady through dense passages.",
                ]),
            ],
        },
        {
            "title": "HiFreq, Metering and Analog",
            "blocks": [
                ("img", {"image": "c_opto_2a_hero.png", "crop": (0.25, 0.8, 0.8, 1.0), "max_height": 1.1}),
                ("controls", [
                    ("HiFreq", "0-100 (Flat at 100)", "Reshapes the detector above about 1 kHz. Turned down, low frequencies count less, so the compressor reacts more to the upper range: the low end pumps less, and bright, sibilant sounds trigger more compression. Fully clockwise is flat."),
                    ("VU Display", "Input, GR, Output", "What the meter shows. 0 VU is -18 dBFS."),
                    ("Analog", "50 Hz, 60 Hz, Off", "The unit's mains hum and noise, at the power frequency of your choice, or Off."),
                ]),
                ("tip", "On a bright, sibilant vocal, turn HiFreq down to around 30: hard esses push the compression and come down with it, like a gentle de-esser built in."),
            ],
        },
    ],
    "tips": [
        ("Smooth lead vocal", "Compress, Peak Reduction for 4-6 dB on the loudest phrases, HiFreq Flat. Follow with a faster compressor if you need peak control."),
        ("Bass that sits still", "Peak Reduction a little higher (5-8 dB), HiFreq around 60 so the lows don't pump."),
        ("Two in a row", "A light setting on C-Opto 2A followed by a faster compressor is a classic vocal chain: each one only has to work a little."),
        ("Mix bus warmth", "Barely touching the meter (1-2 dB) with the tube stage adds glue and tone without obvious compression."),
    ],
    "specs": [
        ("Plugin formats", "VST3 and CLAP (64-bit Windows)."),
        ("Channels", "Mono and stereo (one detector for both channels)."),
        ("Compression", "Optical cell, about 10 ms attack, two-stage program-dependent release with memory."),
        ("Ratio", "About 3:1 (Compress) or 100:1 (Limit)."),
        ("Metering", "VU: gain reduction, input or output; 0 VU = -18 dBFS."),
        ("Latency", "None."),
        ("Factory presets", "12."),
    ],
}
