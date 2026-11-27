LEFT = (0.0, 0.09, 0.265, 0.985)
INPUT = (0.0, 0.09, 0.265, 0.37)
DOUBLES = (0.0, 0.365, 0.265, 0.665)
TONE = (0.0, 0.66, 0.265, 0.985)
SCOPE = (0.262, 0.09, 0.738, 0.735)
STEREO = (0.262, 0.73, 0.738, 0.985)
VARIATION = (0.735, 0.09, 1.0, 0.56)
LEVELS = (0.735, 0.565, 1.0, 0.985)
HEADER = (0.0, 0.0, 1.0, 0.085)

MANUAL = {
    "name": "Tandem",
    "suite": "aldebaran",
    "subtitle": "Vocal Doubler",
    "cover": "tandem_hero.png",
    "tagline": "Double tracking from one take: a second voice, or a pair, with its own pitch, timing, vibrato and timbre, in unison or an octave away.",
    "welcome": [
        "Thank you for choosing Tandem. It sings your vocal again, the way a second take would: a little sharp or flat on each note, a little early or late on each word, with its own vibrato and, if you like, its own throat. Put it on a lead vocal and you have a double without a second take.",
        "The Quick Start gets a double going in under a minute. The chapters after it explain the variation controls, single doubles and pairs, octave doubles, the tone and sibilance controls, and the levels and pans.",
    ],
    "intro": [
        "Doubling is one of the oldest ways to make a lead vocal bigger: the singer sings the part twice and both takes play together. The two takes never quite agree, and those small differences in pitch and timing are what make a double sound thick rather than like an echo or a chorus effect.",
        "Tandem makes the second take from the first. It follows the voice's pitch, then sings it again with a **pitch** offset drawn on every note and glided onto, a **timing** offset drawn on every word, the voice's own **vibrato** made deeper or flatter, and the **timbre** of a longer or shorter vocal tract. The timing only moves between words, so held notes never bend.",
        "A **Pair** makes two doubles, each its own take, panned as mirror images either side of the voice: the classic stacked lead. Each double can sing in **unison** or an **octave** down or up. The **Sibilance Tamer** keeps the doubles' S and T sounds from piling up, and Low Cut and High Cut tuck the doubles behind the voice.",
        "The **scope** shows the last three seconds: the voice with each double drawn where and when it sings, and how far each double is from the voice in pitch and time.",
    ],
    "unique_title": "What Makes It Different",
    "unique": [
        ("A real second take", "Pitch is drawn on every note, timing on every word, so the double never settles into a fixed detune or delay."),
        ("Early as well as late", "A double can come in before the voice, as a real one does, not only after it."),
        ("Single or Pair", "One double, or two mirrored either side of the voice."),
        ("Octave doubles", "Unison, an octave down or an octave up for each double, with the formants kept natural."),
        ("Sibilance Tamer", "Ducks the doubles on S, T and breath sounds, the usual giveaway of a double."),
        ("See the performance", "A live scope of the voice and its doubles in pitch and time."),
        ("Drag the stereo field", "Drag the voice and the doubles left and right."),
        ("Low Latency", "A 2 ms mode for recording and live monitoring."),
    ],
    "quickstart": [
        "Insert Tandem on a lead vocal track (stereo, or mono-to-stereo for the pans).",
        "Choose the **Vocal Range** that fits the singer: Soprano, Alto/Tenor, Baritone/Bass, or Instrument.",
        "Play the track. With the default settings you hear the voice and one natural double in the middle, a little quieter.",
        "Adjust **Pitch** and **Timing**: lower for a tight, practiced double, higher for a loose one. Try **Timbre** and **Vibrato** to make the double sound like someone else.",
        "Click **Pair** for two doubles, then drag a double in the **Stereo Field** to spread them.",
        "Balance the **Original** and **Double** levels. Try a few presets from the bar at the top.",
    ],
    "quickstart_tips": [
        "Tandem follows one voice. Put it on a single sung part, before reverb and delay.",
    ],
    "overview": {
        "image": "tandem_hero.png",
        "text": ["The input and the doubles are on the left; the scope and the stereo field fill the middle; variation, levels and pans are on the right."],
        "callouts": [
            (1, 0.165, 0.112, "Vocal Range", "The track's range."),
            (2, 0.255, 0.278, "Low Latency", "For recording and monitoring."),
            (3, 0.12, 0.395, "Doubles", "Single or Pair."),
            (4, 0.025, 0.535, "Interval", "Unison, 8vb or 8va per double."),
            (5, 0.2, 0.7, "Double Tone", "Sibilance Tamer, Low Cut, High Cut."),
            (6, 0.44, 0.128, "Scope", "The voice and its doubles."),
            (7, 0.6, 0.435, "Pitch against the voice", "Each double's offset in cents."),
            (8, 0.6, 0.575, "Timing against the voice", "Early or late, in ms."),
            (9, 0.3, 0.695, "Sibilance", "Lit while the doubles are ducked."),
            (10, 0.42, 0.772, "Stereo Field", "Drag the voice and the doubles."),
            (11, 0.84, 0.128, "Variation", "Pitch, Timing, Timbre, Vibrato."),
            (12, 0.85, 0.575, "Level & Pan", "Levels and pans."),
            (13, 0.455, 0.04, "Presets", "Factory and your own."),
            (14, 0.87, 0.04, "Tooltips, Settings, Bypass", "Hints, settings, and bypass."),
        ],
    },
    "sections": [
        {
            "title": "Vocal Range and Latency",
            "lead": "Tell Tandem what it's following, and how far it may look ahead.",
            "blocks": [
                ("img", {"image": "tandem_hero.png", "crop": INPUT, "max_height": 1.9, "width": 0.42}),
                ("kv", [
                    ("Vocal Range", "Choose the range of the track so the pitch tracking works best: **Soprano** (100 Hz to 1.2 kHz), **Alto/Tenor** (85 to 800 Hz), **Baritone/Bass** (53 to 600 Hz) or **Instrument** (52 Hz to 2 kHz, for solo instruments of any range). Lower ranges need to look further ahead, so they have more latency."),
                    ("Low Latency", "Off (for mixing), Tandem looks far enough ahead for clean grains at the range's lowest note, and a double can come in up to 15 ms before the voice. On (for recording and live monitoring), it looks only about 2 ms ahead: the doubles only come in late, and their sound is a little less clean."),
                ]),
                ("p", [
                    "The latency is shown under the switch and reported to your host, which compensates for it: the voice and its doubles stay in time with the rest of the mix. The voice is delayed by the same amount, so it stays aligned with its doubles. Changing the range or the latency fades out for a moment and back in.",
                ]),
            ],
        },
        {
            "title": "Doubles and Intervals",
            "lead": "One double, or a pair, each in unison or an octave away.",
            "blocks": [
                ("img", {"image": "tandem_hero.png", "crop": DOUBLES, "max_height": 2.0, "width": 0.42}),
                ("kv", [
                    ("Single", "One double. **Double Pan** places it anywhere from left to right."),
                    ("Pair", "Two doubles, each its own take (they never sing exactly alike). They are panned as **mirror images**: Double Pan at L 60 puts the first double at L 60 and the second at R 60. Each has its own level."),
                    ("Unison", "The double sings the same notes as the voice."),
                    ("8vb", "The double sings an octave below the voice."),
                    ("8va", "The double sings an octave above."),
                ]),
                ("p", [
                    "Octave doubles keep the voice's formants where they are, so an octave down sounds like a deeper voice rather than a slowed-down tape, and an octave up like a lighter one. Combine them with Timbre for a different singer, and with High Cut or Low Cut to tuck them under the lead.",
                    "In a Pair, the first double can be in unison and the second an octave down (or any other combination): see the **Unison and Octave** preset.",
                ]),
            ],
        },
        {
            "title": "Variation",
            "lead": "What makes the double a second take rather than a copy.",
            "blocks": [
                ("img", {"image": "tandem_hero.png", "crop": VARIATION, "max_height": 2.6, "width": 0.42}),
                ("kv", [
                    ("Pitch", "How far the double lands from the voice's pitch: up to about 25 cents at 100 %, plus a slow drift as it holds a note. A new offset is drawn on every note and phrase, and the double glides onto it the way a singer finds a note. In a pair, one double leans sharp and the other flat."),
                    ("Timing", "How early or late the double comes in: up to 15 ms early and 35 ms late at 100 %. A new timing is drawn on every word. It only moves while the double isn't singing a note, between words and on consonants, because moving it under a held note would bend the pitch."),
                    ("Timbre", "The double's vocal tract. Positive values lengthen it: lower formants, a deeper, darker voice. Negative values shorten it: higher formants, a lighter voice. At 0 the double has the singer's own voice; at ±100 the formants move by about 19 %."),
                    ("Vibrato", "The double's vibrato depth against the voice's. Positive values deepen it, up to 2.5 times at +100. Negative values flatten it: at -100 the double holds every note steady while the voice keeps its vibrato. At 0 the double has the voice's own vibrato."),
                ]),
                ("note", "A natural double is quieter than you'd think, and only a little different. Start with Pitch and Timing around 20 to 40 % and the double 3 to 6 dB under the voice."),
            ],
        },
        {
            "title": "Double Tone",
            "lead": "Three controls that act on the doubles only; the voice is left alone.",
            "blocks": [
                ("img", {"image": "tandem_hero.png", "crop": TONE, "max_height": 1.9, "width": 0.42}),
                ("kv", [
                    ("Sibilance", "The Sibilance Tamer. A double's S, T and breath sounds are a copy of the voice's, a few milliseconds off, and stacked sibilants are what gives a double away; engineers usually de-ess doubles hard. The tamer listens for sibilance in the voice and ducks the doubles while it lasts, by up to 30 dB at 100 %. It hears the voice ahead of time, so the duck is in place as the S arrives. 0 leaves the doubles alone."),
                    ("Low Cut", "A high-pass filter on the doubles, from Off up to 1 kHz. Thinning a double below 150 to 400 Hz keeps it behind the voice and out of the low mids."),
                    ("High Cut", "A low-pass filter on the doubles, from 1 kHz up to Off. Darkening an octave-down double (around 5 to 8 kHz) makes it sit under the lead."),
                ]),
            ],
        },
        {
            "title": "Level and Pan",
            "lead": "The mix of the voice and its doubles.",
            "blocks": [
                ("img", {"image": "tandem_hero.png", "crop": LEVELS, "max_height": 2.0, "width": 0.42}),
                ("kv", [
                    ("Original", "The voice's level, from Off to +6 dB. Off leaves only the doubles (for a doubles track of its own)."),
                    ("Double", "The first double's level, from Off to +6 dB."),
                    ("Double 2", "The second double's level (Pair only)."),
                    ("Original Pan", "Where the voice sits, from L 100 to R 100. On a stereo source, the center keeps the source's own stereo image; panning moves its center and narrows it."),
                    ("Double Pan", "Where the double sits. With a pair, the second double sits at the mirror image."),
                ]),
                ("p", [
                    "Pans keep the level constant as they move: a voice in the center is at its own level, and hard left or right it's at the same loudness on one side. The pans need a stereo or mono-to-stereo track; on a mono track they are off and everything plays in the middle.",
                ]),
            ],
        },
        {
            "title": "The Scope and the Stereo Field",
            "lead": "See what the variation controls do, and place the voices by hand.",
            "blocks": [
                ("img", {"image": "tandem_hero.png", "crop": SCOPE, "max_height": 3.4}),
                ("kv", [
                    ("Pitch lane", "The last three seconds of the voice's pitch (blue), with each double drawn where and when it sings: higher or lower by its pitch offset, and to the right when it's late (to the left when early). Octave doubles are drawn at unison so they share the lane; the legend marks them 8vb or 8va."),
                    ("Pitch against the voice", "Each double's pitch offset in cents. The center line is the voice. Steps show a new note's offset being drawn; the curve onto it is the glide."),
                    ("Timing against the voice", "Each double's timing in milliseconds, late upwards. It steps between words and holds steady through each note."),
                    ("S", "The gold strip lights while the Sibilance Tamer ducks the doubles; brighter is a deeper duck."),
                ]),
                ("img", {"image": "tandem_hero.png", "crop": STEREO, "max_height": 1.4}),
                ("p", [
                    "The **Stereo Field** shows the voice (**V**) and the doubles (**1** and **2**) from left to right; the halo around each grows with its level. Drag a dot to pan it: dragging either double of a pair moves both, mirrored. Double-click a dot to center it.",
                ]),
            ],
        },
        {
            "title": "Settings and Bypass",
            "blocks": [
                ("img", {"image": "tandem_hero.png", "crop": HEADER, "max_height": 0.5}),
                ("kv", [
                    ("?", "Turns the tooltips on and off: hover over any control to see what it does."),
                    ("Gear", "Opens Settings: View Tooltips, Save All Settings As Default (new instances start with the current settings) and Reset Window Size."),
                    ("Power", "Lit while the doubles sing. Bypassed, the voice passes alone, in the middle and at its own level, still delayed by the latency so it stays in time, and the doubles stop using CPU."),
                ]),
            ],
        },
    ],
    "presets_lead": ["Presets hold the sound: single or pair, the intervals, the variation, the tone, the levels and the pans. They don't change the Vocal Range or Low Latency, which belong to the track and the session."],
    "presets_count": "{name} comes with {total} factory presets in four folders: Doubles, Pairs, Octaves and Effects.",
    "tips": [
        ("Feed it a clean voice", ["Tandem follows the pitch of one voice. Put it before reverb and delay, and on a single sung part: a track with several voices or a lot of bleed confuses the pitch tracking."]),
        ("Under, not beside", ["A double works best a few dB under the voice. If you can clearly hear it as a second singer, turn it down until you miss it when it's muted."]),
        ("Tame the S sounds", ["If the doubled vocal sounds lispy or splashy, raise Sibilance. Most doubles want 50 to 80 %."]),
        ("Wide pairs", ["For a big chorus, use a Pair panned 60 to 100, a little Low Cut on the doubles, and keep the voice in the middle."]),
        ("Different singer", ["Timbre around +30 to +50 and Vibrato around -40 make the double sound like someone else singing along."]),
        ("Record with Low Latency", ["Turn Low Latency on while the singer records with Tandem in their headphones, and off again for mixing."]),
    ],
    "toolbar_title": "Header, Presets and Files",
    "toolbar_intro": ["The header holds the preset bar, the tooltips, Settings and Bypass."],
    "toolbar_crop": HEADER,
    "toolbar_rows": [
        ("Presets", "Browser", "Loads, saves and organizes presets; the arrows step through them."),
        ("?", "On/off", "Tooltips on every control."),
        ("Gear", "Settings", "Tooltips, Save All Settings As Default, Reset Window Size and the version."),
        ("Power", "Bypass", "Lit while the doubles sing; bypassed, the voice passes alone and in time."),
    ],
    "files_text": [
        "Presets are stored as small, readable files in your Documents folder, under `Aldebaran Audio\\Tandem\\Presets`. Each subfolder is a category; type `Folder/Name` in Save As to create one. Factory presets live in the `Factory` folder and can be restored at any time with Restore Factory.",
        "Projects saved in your host restore their own Tandem settings.",
    ],
    "controls_rows": [
        ("Drag up or down", "Turns a knob. Hold **Shift** for fine adjustment."),
        ("Drag a dot", "Pans the voice or the doubles in the Stereo Field."),
        ("Double-click a dot", "Centers it."),
        ("Mouse wheel", "Nudges the knob under the pointer."),
        ("Double-click a knob", "Type a value."),
        ("Ctrl + click", "Resets a knob to its default."),
    ],
    "controls_extra": ["The window can be resized from its lower-right corner; the whole panel scales."],
    "specs": [
        ("Formats", "VST3 and CLAP, 64-bit, Windows."),
        ("Channels", "Stereo, mono-to-stereo, or mono (pans off)."),
        ("Doubles", "1 or 2 (a mirrored pair), each in unison or an octave down or up."),
        ("Latency", "Soprano about 45 ms, Alto/Tenor about 50 ms, Baritone/Bass and Instrument about 71 ms; Low Latency about 2.3 ms. Reported to the host."),
        ("Variation at 100 %", "Pitch about 25 cents plus drift; timing 15 ms early to 35 ms late; formants about 19 % either way; vibrato from none to 2.5 times the voice's."),
        ("Sibilance Tamer", "Up to 30 dB of ducking on the doubles."),
        ("CPU", "About 1.5 % of one core for one double, about 2.5 % for a pair with Timbre (a modern desktop processor)."),
    ],
}
