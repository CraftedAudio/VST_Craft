LEFT = (0.0, 0.09, 0.265, 0.985)
STAGE = (0.262, 0.09, 0.738, 0.985)
STAGE_FLOOR = (0.275, 0.145, 0.725, 0.72)
LAYOUTS = (0.275, 0.715, 0.725, 0.97)
RIGHT = (0.735, 0.09, 1.0, 0.75)
HEADER = (0.0, 0.0, 1.0, 0.085)

MANUAL = {
    "name": "Chorale",
    "suite": "aldebaran",
    "subtitle": "Vocal Choir Effect",
    "cover": "chorale_hero.png",
    "tagline": "Turns one voice into a choir of 4, 8, 16 or 32 singers, each with their own pitch, timing, vibrato and voice, and lets you place every one of them on a stage.",
    "welcome": [
        "Thank you for choosing Chorale. It turns a single voice into a group of singers: a tight double, a vocal group, a chamber choir or a crowd. Every singer is their own person, a little sharp or flat, a little early or late, with their own vibrato and their own voice, and every singer stands somewhere on a stage you can rearrange.",
        "The Quick Start gets a choir singing in under a minute. The chapters after it explain the variation controls, the stage and its sections, the room, and how to build large, realistic ensembles from several instances.",
    ],
    "intro": [
        "Recording a choir takes a room full of singers. Stacking one singer's takes gets you part of the way, but every take costs time and the voices still sound like one person. Chorale makes the ensemble from a single performance.",
        "It analyzes the voice once, then sings it again as up to **32 singers**. Each singer lands on the note a little differently on every note and phrase, comes in a little early or late, has a vibrato of their own that blooms a moment into each held note, and has a different voice (their formants are moved slightly up or down). The variations are spread evenly over the singers rather than left to chance, so even a choir of four never ends up all sharp.",
        "Every singer stands on the **stage**: across it (left to right) and from the front to the back. Stereo Spread pans them as they stand; the further back a singer is, the quieter, later and duller they sound, and the more of the room you hear on them. Singers belong to three **sections**, Front, Middle and Back Row, each with its own level, mute and solo.",
        "The **room** puts the whole choir in one hall with early reflections and a short tail. Turn it off and Chorale keeps only the dry placement cues, ready for your own reverb.",
    ],
    "unique_title": "What Makes It Different",
    "unique": [
        ("Every singer placed", "Drag any singer anywhere on the stage, or move a whole row at once; four layouts arrange it for you."),
        ("Sections", "Front, Middle and Back Row, each with level, mute and solo."),
        ("Real depth", "Distance changes level, timing and brightness, and the room hears the back rows more."),
        ("Different people", "Timbre gives every singer their own voice, not a copy of yours."),
        ("Natural entries", "Pitch and timing are drawn again on every phrase and note, and timing only moves between phrases, so held notes never bend."),
        ("Room or dry", "A built-in stage room, or dry placement cues for your own reverb."),
        ("Re-roll", "A new choir of singers in one click, saved with the project."),
        ("Lights on the stage", "Every singer glows as they sing; hover to see who they are."),
    ],
    "quickstart": [
        "Insert Chorale on a vocal track (stereo, or mono-to-stereo for the stereo spread).",
        "Play the track. With the default settings you hear the voice and a choir of **8** singers in a small room.",
        "Choose a **Choir Size**: 4, 8, 16 or 32 singers.",
        "Turn up **Pitch**, **Timing**, **Vibrato** and **Timbre** for a looser, more human choir; turn them down for a tight, polished one.",
        "Set **Mix**: 50 % for the voice with the choir behind it, 100 % for the choir alone (for a choir track of its own).",
        "Pick a **Layout** under the stage, or drag singers where you want them. Try a few presets from the bar at the top.",
    ],
    "quickstart_tips": [
        "Chorale makes a choir of the notes that are sung. For harmony parts, record or create each part on its own track and put a Chorale on each: see Building a Large Ensemble.",
    ],
    "overview": {
        "image": "chorale_hero.png",
        "text": ["Choir size, the variations and the output are on the left; the stage and its sections fill the middle; placement and the room are on the right."],
        "callouts": [
            (1, 0.125, 0.116, "Choir Size", "4, 8, 16 or 32 singers."),
            (2, 0.135, 0.298, "Variation", "Vibrato, Pitch, Timing and Timbre."),
            (3, 0.252, 0.678, "Re-roll Singers", "A new choir of singers."),
            (4, 0.12, 0.758, "Output", "Low Cut, Mix and Output."),
            (5, 0.335, 0.128, "Stage", "Every singer, where they stand."),
            (6, 0.43, 0.128, "Drag moves", "One singer, or a whole section."),
            (7, 0.47, 0.6, "The singers", "Glowing as they sing; drag to move."),
            (8, 0.33, 0.715, "Layout", "Arc, Rows, Line or Cluster."),
            (9, 0.27, 0.82, "Sections", "Level, mute and solo per row."),
            (10, 0.87, 0.128, "Placement", "Stereo Spread and Depth."),
            (11, 0.82, 0.414, "Room", "On or off, Level and Size."),
            (12, 0.455, 0.04, "Presets", "Factory and your own."),
            (13, 0.87, 0.04, "Tooltips, Settings, Bypass", "Hints, settings, and bypass."),
        ],
    },
    "sections": [
        {
            "title": "Choir Size",
            "lead": "How many singers the voice becomes.",
            "blocks": [
                ("p", [
                    "Click **4**, **8**, **16** or **32**. Four singers sound like a vocal group or a thick double; eight like a small choir; sixteen and thirty-two like a full choir or a crowd. Changing the size fades the singers in or out, so you can automate it.",
                    "The sizes nest: the first four singers of the choir of eight are the choir of four, and so on. Each size keeps **its own stage arrangement**, so arranging the choir of 32 doesn't disturb the choir of 8.",
                    "Chorale keeps the choir at about the same loudness whatever its size: more singers sound bigger and wider, not louder.",
                ]),
            ],
        },
        {
            "title": "Variation",
            "lead": "What makes the singers different from the voice, and from one another. Each control sets how far the singers may stray; every singer has their own share of it.",
            "blocks": [
                ("img", {"image": "chorale_hero.png", "crop": LEFT, "max_height": 3.6, "width": 0.42}),
                ("kv", [
                    ("Vibrato", "How much each singer's vibrato differs in depth (they all differ in rate, too). A singer's vibrato starts a moment into each held note and grows in, as a trained singer's does, so short notes stay clean. The voice's own vibrato is kept in every singer."),
                    ("Pitch", "How far each singer lands from the note: up to about 20 cents at 100 %, plus a slow drift as they hold it. Each singer leans sharp or flat by character, and lands a little differently on every new note and phrase, gliding onto it like a real entry."),
                    ("Timing", "How late each singer comes in: up to 60 ms at 100 %. It's drawn again on every phrase, and only moves in the gaps between phrases, because moving it under a held note would bend the pitch. Turning the knob mid-phrase takes effect at the next breath."),
                    ("Timbre", "How different the singers' voices are. Each singer's formants (the resonances that make a voice sound like a person) move up or down by up to about 12 %, so they sound like different people rather than copies of the singer. At 0 every singer has the original voice."),
                    ("Re-roll Singers", "A new choir. Every singer gets another character: sharp or flat, early or late, a new vibrato and a new voice. The choir number is saved with the project, so it always sounds the same when you reopen it."),
                ]),
                ("note", "Hover over a singer on the stage to see who they are: whether they tend sharp or flat, come in early or late, and have a deeper or brighter voice."),
            ],
        },
        {
            "title": "The Stage",
            "lead": "Every singer is a light on the stage, seen from above: the back wall at the top, the audience at the bottom. Lights glow as the singers sing, in their section's color.",
            "blocks": [
                ("img", {"image": "chorale_hero.png", "crop": STAGE_FLOOR, "max_height": 3.0}),
                ("p", [
                    "**Across** the stage is left to right in the stereo field. **Front to back** is distance: a singer further back is quieter, arrives a few milliseconds later and loses some treble, like a singer further from the microphones; the room (when it's on) hears every singer about equally, so the back rows also sound more reverberant.",
                    "The faint outline shows how wide the choir is heard, from **L** to **R**. Stereo Spread scales it, and it narrows towards the back, as the back of a stage looks narrower from the audience.",
                ]),
                ("h", "Moving singers"),
                ("kv", [
                    ("Drag a singer", "With **Drag moves: a Singer** selected, dragging moves that one singer."),
                    ("Drag a section", "With **a Section** selected, dragging any singer moves their whole section (row) together, keeping its shape. A section stops at the edge of the stage when its outermost singer reaches it."),
                    ("Right-click a singer", "Opens a menu to move the singer to the Front, Middle or Back Row."),
                    ("Hover", "Shows the singer's number, section and character."),
                ]),
                ("p", ["Moving a singer front to back changes their pitch very slightly while they move, as walking would; it settles as soon as they stop."]),
            ],
        },
        {
            "title": "Layouts and Sections",
            "lead": "Layouts arrange the stage for you; sections let you balance its rows.",
            "blocks": [
                ("img", {"image": "chorale_hero.png", "crop": LAYOUTS, "max_height": 1.6}),
                ("kv", [
                    ("Arc", "Curved rows around the conductor, their ends brought forward: the classic choir. Four singers stand in one arc; 8 and 16 in a front and a back row; 32 in three rows."),
                    ("Rows", "Straight rows, each staggered behind the one in front."),
                    ("Line", "Every singer in one line across the front of the stage (all in the Front Row)."),
                    ("Cluster", "A loose crowd scattered over the stage; sections are given by depth."),
                ]),
                ("p", [
                    "A layout arranges the current choir size from scratch. Once you move a singer the layout shows **custom**; click a layout to start again.",
                ]),
                ("h", "Sections"),
                ("p", [
                    "Each singer belongs to the **Front Row** (orange), **Middle Row** (gold) or **Back Row** (blue). The strips under the stage show how many singers each section has, with its **level** (-24 to +6 dB), **M** (mute) and **S** (solo; several sections can be soloed). A muted section's lights show as rings.",
                    "Sections are useful to balance the depth of the choir (a little more back row for a bigger hall), to thin out a dense choir, or to hear one row at a time while you place it. Section levels are saved in presets; mutes and solos are not.",
                ]),
            ],
        },
        {
            "title": "Placement and the Room",
            "lead": "How wide and how deep the choir sounds, and the hall it sings in.",
            "blocks": [
                ("img", {"image": "chorale_hero.png", "crop": RIGHT, "max_height": 2.6, "width": 0.42}),
                ("kv", [
                    ("Stereo Spread", "How widely the singers are panned. At 0 every singer is in the center; at 100 they spread across the whole stereo field, as they stand on the stage. Stereo Spread needs a stereo or mono-to-stereo track; on a mono track it's off and the choir is mixed to mono."),
                    ("Depth", "How far back the stage reaches. At 0 everyone sings from the front, whatever their place; at 100 the back of the stage is about seven meters further away, 9 dB quieter and noticeably duller than the front."),
                    ("Room", "Puts the choir in one hall: early reflections off the walls and floor, then a short, diffuse tail. Click it off for **dry placement**: only level, timing and brightness tell the distance, and the choir is ready for your own reverb or a shared send."),
                    ("Level", "How much of the room is heard."),
                    ("Size", "From a small rehearsal room to a large hall: later reflections and a longer tail."),
                ]),
            ],
        },
        {
            "title": "Output",
            "blocks": [
                ("kv", [
                    ("Low Cut", "A high-pass filter on the choir only (the voice is left alone), from Off up to 1 kHz. Many voices pile up in the low mids; a low cut around 100 to 250 Hz keeps a big choir from muddying the mix."),
                    ("Mix", "The voice and the choir. 0 % is the voice alone, 50 % the voice with the choir, 100 % the choir alone. Use 100 % on a choir track of its own, or on a send."),
                    ("Output", "The level out, -24 to +12 dB."),
                ]),
                ("p", ["The voice comes out delayed by Chorale's latency (about 42 ms, reported to your host so it compensates), so the voice and the choir stay aligned."]),
            ],
        },
        {
            "title": "Building a Large Ensemble",
            "lead": "Chorale makes a choir of the notes that are sung. Real choirs sing in parts; build them from several instances.",
            "blocks": [
                ("steps", [
                    "Record (or create with a harmony plugin) each part on its own track: soprano, alto, tenor, bass, or a lead and two harmonies.",
                    "Insert Chorale on every part.",
                    "Give each part its own place: for example the sopranos on the left of the Front Row, the altos on the right, the men in the Back Row. Use **Line** or a section drag to move a whole part.",
                    "Use the same Room settings on every instance (or turn the room off and send all the parts to one reverb), so they share a hall.",
                    "Give each instance a different choir (**Re-roll Singers**), so no two parts have the same singers.",
                ]),
                ("p", ["Sixteen singers on four parts make a 64-voice choir, each part where it belongs."]),
            ],
        },
        {
            "title": "Settings and Bypass",
            "blocks": [
                ("img", {"image": "chorale_hero.png", "crop": HEADER, "max_height": 0.5}),
                ("kv", [
                    ("?", "Turns the tooltips on and off: hover over any control to see what it does."),
                    ("Gear", "Opens Settings: View Tooltips, Save All Settings As Default (new instances start with the current settings) and Reset Window Size."),
                    ("Power", "Lit while the choir sings. Bypassed, the voice passes alone, still delayed by the latency so it stays in time, and the singers stop using CPU."),
                ]),
            ],
        },
    ],
    "presets_lead": ["Presets hold the sound of the choir: its size, the variations, placement, the room, the output and the section levels. They don't change the stage (where each singer stands) or the choir number, which belong to the project, nor the sections' mutes and solos."],
    "presets_count": "{name} comes with {total} factory presets in three folders: Choirs, Doubles & Stacks, and Effects.",
    "tips": [
        ("Feed it a clean voice", ["Chorale follows the pitch of one voice. Put it before reverb and delay, and on a single sung part: a track with several voices or a lot of bleed confuses the pitch tracking."]),
        ("Tight or loose", ["Pros sing together: keep Pitch and Timing low (10 to 30 %) for a polished, modern stack. Raise them for a church choir, and push them high for a crowd singing along."]),
        ("Thin the low end", ["Thirty-two copies of a voice add up in the low mids. Use Low Cut (100 to 250 Hz) and let the original voice carry the body."]),
        ("Choir on a send", ["Put Chorale on an aux with Mix at 100 % and send the vocal to it: you can ride the choir's level with the send, and add your own reverb after it."]),
        ("Dry for your own reverb", ["Turn Room off to keep the placement cues dry, then use the same reverb as the rest of your mix, so the choir sits in the same space."]),
        ("Doubles", ["Four singers, little variation, Depth at 0 and the room off make a wide, natural double of a lead vocal."]),
    ],
    "toolbar_title": "Header, Presets and Files",
    "toolbar_intro": ["The header holds the preset bar, the tooltips, Settings and Bypass."],
    "toolbar_crop": HEADER,
    "toolbar_rows": [
        ("Presets", "Browser", "Loads, saves and organizes presets; the arrows step through them."),
        ("?", "On/off", "Tooltips on every control."),
        ("Gear", "Settings", "Tooltips, Save All Settings As Default, Reset Window Size and the version."),
        ("Power", "Bypass", "Lit while the choir sings; bypassed, the voice passes alone and in time."),
    ],
    "files_text": [
        "Presets are stored as small, readable files in your Documents folder, under `Aldebaran Audio\\Chorale\\Presets`. Each subfolder is a category; type `Folder/Name` in Save As to create one. Factory presets live in the `Factory` folder and can be restored at any time with Restore Factory.",
        "Projects saved in your host restore their own Chorale settings, including the stage arrangement of every choir size and the choir number.",
    ],
    "controls_rows": [
        ("Drag up or down", "Turns a knob. Hold **Shift** for fine adjustment."),
        ("Drag sideways", "Moves a section level slider."),
        ("Drag on the stage", "Moves a singer, or their whole section in Section mode."),
        ("Right-click a singer", "Moves the singer to another section."),
        ("Mouse wheel", "Nudges the control under the pointer."),
        ("Double-click", "Type a value for a knob or slider."),
        ("Ctrl + click", "Resets a knob or slider to its default."),
    ],
    "controls_extra": ["The window can be resized from its lower-right corner; the whole panel scales."],
    "specs": [
        ("Formats", "VST3 and CLAP, 64-bit, Windows."),
        ("Channels", "Stereo, mono-to-stereo, or mono (Stereo Spread off)."),
        ("Singers", "4, 8, 16 or 32."),
        ("Latency", "About 42 ms, reported to the host."),
        ("Voice range", "70 Hz to 1.1 kHz (bass to soprano)."),
        ("Variation at 100 %", "Pitch about 20 cents plus drift; vibrato up to 40 cents; timing up to 60 ms; formants about 12 % either way."),
        ("Sections", "Front, Middle and Back Row: level, mute, solo."),
        ("CPU", "About 3 % of one core for 8 singers, up to about 14 % for 32 with Timbre (a modern desktop processor)."),
    ],
}
