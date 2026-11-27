MANUAL = {
    "name": "G-TubeMini",
    "suite": "breakers",
    "series": "guild",
    "subtitle": "Tube Saturator",
    "cover": "g_tubemini_hero.png",
    "tagline": "One tube, two knobs: from a little life to a ragged tube amp.",
    "toolbar_crop": (0, 0, 0.8, 0.075),
    "welcome": [
        "Thank you for choosing G-TubeMini. It is a simple tube saturator: with a switch and two knobs it gives you a warm, authentic tube sound that ranges from subtle to aggressive.",
        "There's not much you need to know to get a good tube sound from it. This guide explains its few controls and some ways to use them.",
    ],
    "intro": [
        "G-TubeMini runs your signal through one tube stage, a triode biased off center. At low settings it adds mostly even harmonics, which make a sound warmer and fuller. As the drive goes up the tube compresses, its harmonics grow, and at the top of the knob odd harmonics join in for a ragged, distorted tube-amp sound. A transformer after the tube adds a little extra color.",
    ],
    "unique": [
        ("Add life", "A little harmonic distortion wakes up a dull track."),
        ("Sit in the mix", "Helps one or more tracks settle more comfortably among the others."),
        ("Separate instruments", "Different amounts of mild saturation on different tracks pull them apart."),
        ("Rich and fat", "Significant amounts of saturation thicken any instrument."),
        ("Ragged amp", "Drive all the way up for a raw, distorted tube amp."),
        ("Always a tube", "The tube is always in circuit, even with Drive at 0."),
    ],
    "quickstart": [
        "Insert G-TubeMini on a track or bus.",
        "Play the loudest section of the source and choose a **SENSITIVITY** position: Soft for hot sources, Normal for most, High for quiet ones. The light grows brighter as the level into the tube rises.",
        "Turn **DRIVE** up until you like the amount of saturation. The jewel light glows brighter as the tube saturates more.",
        "More drive also means more level: set **OUT** to the level you want (use BYPASS to compare at matched loudness).",
    ],
    "overview": {
        "image": "g_tubemini_hero.png",
        "callouts": [
            (1, 0.32, 0.565, "Sensitivity", "Soft, Normal or High: the level into the tube, compensated at the output."),
            (2, 0.235, 0.7, "Sensitivity light", "Brighter means a higher level into the tube."),
            (3, 0.61, 0.83, "Drive", "The amount of tube saturation, 0-10."),
            (4, 0.75, 0.28, "Drive light", "Brighter means more saturation."),
            (5, 0.89, 0.45, "Out", "Output level, -18 to +18 dB."),
            (6, 0.765, 0.89, "Bypass", "Compares with the dry signal."),
        ],
    },
    "sections": [
        {
            "title": "The Controls",
            "blocks": [
                ("controls", [
                    ("Sensitivity", "Soft, Normal, High", "A three-position switch for the input gain (-6, 0 or +6 dB), which changes how hard the tube is driven. It is compensated at the end of the chain, so the output level stays the same and only the saturation changes. For best results, choose it on the loudest section of the source (or its highest peak)."),
                    ("Sensitivity light", "Display", "Shows the level going into the tube: the brighter it is, the higher the level."),
                    ("Drive", "0-10", "The amount of tube saturation. Even with Drive at its minimum, G-TubeMini adds a small amount of harmonic distortion: the tube is always in circuit. Bypass the plugin if you don't want any of this effect. Low settings add mostly even harmonics; toward 10 the tube compresses harder and odd harmonics join in, up to a ragged tube-amp distortion."),
                    ("Drive light", "Display", "Shows the amount of saturation, which depends on both the Drive setting and the signal coming in. The more the tube saturates, the brighter it glows."),
                    ("Out", "-18 to +18 dB", "The output level. Changing Drive inevitably changes the level too (at the reference level, about 5 dB louder from 0 to 10, and louder still for quiet material). Use Out to set the level you want."),
                    ("Bypass", "On, Off", "Switches the processing out with a short crossfade (the dry signal is delayed to match, so the timing doesn't shift)."),
                ]),
                ("tip", "Compare with Bypass at matched loudness: louder almost always sounds better, so bring Out down until the level matches before deciding how much Drive you want."),
            ],
        },
    ],
    "tips": [
        ("A little life", "Drive 1-3 on a track that sounds flat or sterile."),
        ("Separating instruments", "Use different amounts of mild saturation on instruments that share a range (for example Drive 1 on one guitar and 3 on the other) to tell them apart."),
        ("Thickening", "Drive 5-7 makes bass, synths and drums rich and fat; bring Out down to match."),
        ("Ragged amp", "Drive 10 with Sensitivity on High turns a clean guitar or keyboard into a distorted tube amp."),
        ("Hot sources", "If a loud source saturates too much even at low Drive, switch Sensitivity to Soft."),
    ],
    "specs": [
        ("Plugin formats", "VST3 and CLAP (64-bit Windows)."),
        ("Channels", "Mono and stereo."),
        ("Sensitivity", "-6, 0 or +6 dB, compensated at the output."),
        ("Drive", "0-10; the tube is always in circuit."),
        ("Output", "+/-18 dB."),
        ("Oversampling", "2x, always on."),
        ("Latency", "31 samples."),
        ("Factory presets", "12."),
    ],
}
