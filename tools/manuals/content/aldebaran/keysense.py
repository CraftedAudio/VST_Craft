MODES = (0.01, 0.1, 0.99, 0.3)
DISPLAY = (0.01, 0.31, 0.99, 0.7)
KEYBOARD = (0.01, 0.71, 0.99, 0.89)
FOOTER = (0.01, 0.89, 0.99, 0.99)
HEADER = (0.0, 0.0, 1.0, 0.09)

MANUAL = {
    "name": "KeySense",
    "suite": "aldebaran",
    "subtitle": "Key, Scale, Tuning and Tempo Detection",
    "cover": "keysense_hero.png",
    "tagline": "Finds the key, scale, reference tuning and tempo of your song, and sends the key to every Aldebaran tuner in the project with one click.",
    "no_presets": True,
    "welcome": [
        "Thank you for choosing KeySense. It listens to your song (or reads an audio file) and tells you its key and scale, the tuning it was played at and its tempo. With one click it sets the Key and Scale of every VocalPitch RT and VocalPitch Pro in your project.",
        "The Quick Start gets a key to your tuners in under a minute. The chapters after it explain the three ways of finding the key, everything the display shows, and how to automate key changes for songs that modulate.",
    ],
    "intro": [
        "A pitch corrector is only as good as its scale: tuned to the wrong key, it pulls a singer onto notes the song doesn't use. KeySense takes the guesswork out of setting it up, and saves you setting the same key in every tuner one by one.",
        "KeySense analyzes **polyphonic** audio: the whole mix, with its chords, bass and melody. That's why it belongs on the **master bus** (or a mix bus) rather than on the vocal you're tuning; a single voice or instrument carries too few notes to show the key reliably.",
        "It finds the key with three methods, side by side at the top of the window. **Listen** analyzes the song as it plays. **Use File** analyzes an audio file from disk. **Manual** is for when you already know the key and just want to send it.",
        "**Send to Tuners** sets the key and scale of every VocalPitch RT and VocalPitch Pro with **Receive Key** on, in this project and in any other host running on the computer. Send to Tuners is also a parameter your host can automate, so a song's key changes can be sent as it plays.",
        "KeySense doesn't change the sound: the audio passes through untouched.",
    ],
    "unique_title": "What Makes It Different",
    "unique": [
        ("One click for every tuner", "Send to Tuners sets the key and scale of all your VocalPitch instances at once, even ones whose window was never opened."),
        ("Listens to the whole mix", "Built for chords, bass and melody together, not a single voice."),
        ("Reference tuning", "Measures the tuning the song was played at (A = 440 Hz or not) and can send it along as the tuners' Detune."),
        ("Tempo too", "Detects the tempo from 60 to 240 BPM, with /2 and x2 for half-time and double-time readings."),
        ("Three ways in", "Live from playback, from any WAV, AIFF, FLAC or MP3 file, or chosen by hand."),
        ("Relative Key Swap", "Major and minor keys that share their notes are easy to mix up; one click swaps to the other."),
        ("Notes Heard", "Shows how much of each note the analysis found, so you can see how clear the key is."),
        ("Automatable key changes", "Record Key / Scale and Send to Tuners as automation, and the tuners follow the song's modulations."),
    ],
    "quickstart": [
        "Insert VocalPitch RT or VocalPitch Pro on your vocal tracks as usual. **Receive Key** is on by default in their Settings.",
        "Insert KeySense on the **master bus**. It shows **Waiting for transport**.",
        "Play the song, ideally a part that has its main chord progression. After about **5 seconds** the key and scale appear; the tempo follows once the beat is clear, usually within 6 to 10 seconds. KeySense keeps refining for 30 seconds of music.",
        "If the key looks like the relative major or minor of what you expected (A minor instead of C major, say), click **Swap**.",
        "Click **Send to Tuners**. Every tuner with Receive Key on now has that key and scale. Bypass KeySense (the power button) to save CPU; leave it in the slot in case you need it again.",
    ],
    "quickstart_tips": [
        "Already know the key? Choose it from the **Manual** list and click Send to Tuners. No listening needed.",
    ],
    "overview": {
        "image": "keysense_hero.png",
        "text": ["The three detection methods run along the top. The central display shows the result; the keyboard below it shows the scale. Send to Tuners is at the bottom."],
        "callouts": [
            (1, 0.28, 0.21, "Listen", "Analyzes the song as it plays."),
            (2, 0.62, 0.15, "Use File", "Analyzes an audio file."),
            (3, 0.93, 0.15, "Manual", "Choose the key yourself."),
            (4, 0.13, 0.42, "Key / Scale", "The key that will be sent."),
            (5, 0.43, 0.505, "Relative and Swap", "The relative key, and the swap between the two."),
            (6, 0.15, 0.548, "Notes Heard", "How much of each note was found."),
            (7, 0.95, 0.36, "Reference", "The tuning the song was played at."),
            (8, 0.72, 0.545, "Tempo", "With /2 and x2."),
            (9, 0.42, 0.79, "Keyboard", "The scale's notes; click to hear one."),
            (10, 0.045, 0.94, "Send to Tuners", "Sets the tuners' key and scale."),
            (11, 0.378, 0.94, "Include Tuning", "Sends the reference tuning too."),
            (12, 0.94, 0.045, "Tooltips, Settings, Bypass", "Hints, settings, and turning the analysis off."),
        ],
    },
    "sections": [
        {
            "title": "Detection Methods",
            "lead": "Three ways to get a key into KeySense. The method in use is outlined in orange; click another to switch.",
            "blocks": [
                ("img", {"image": "keysense_hero.png", "crop": MODES, "max_height": 1.6}),
                ("h", "Listen"),
                ("p", [
                    "Listen is the default when you insert KeySense. It analyzes the audio coming in, but only while your host's transport plays: until then it shows **Waiting for transport**. While it listens, the bar fills and the light at the right of the card glows with the input.",
                    "The key and scale appear after **5 seconds** of music with notes in it (silence doesn't count) and the tempo once the beat is clear, usually within 6 to 10 seconds. Once found, the tempo stays on screen through quieter passages, and changes only if a different tempo is clearly stronger for a couple of seconds. KeySense keeps refining the result until it has heard **30 seconds**, then shows **Done**; if it hasn't found a tempo by then, it keeps listening for up to a minute (**finding the tempo**). For the best result, play a part of the song with its main chord progression: a chorus is often better than a sparse intro.",
                    "Click the Listen card at any time to start again, on a different part of the song for instance. A project saved with a Listen result reopens showing it, without listening again.",
                ]),
                ("h", "Use File"),
                ("p", [
                    "Click the Use File card and choose a file, or drag an audio file from Explorer onto the KeySense window. KeySense reads the whole file and shows its key, scale, reference tuning and tempo; the file's name appears in the card. It reads **WAV**, **AIFF**, **FLAC** and **MP3** files.",
                    "Use File is handy for a reference track, a stem bounce, or a song you're about to record a vocal over. The transport doesn't need to play.",
                ]),
                ("h", "Manual"),
                ("p", [
                    "If you already know the key, choose it from the **Key / Scale** list: any of the 12 major keys, the 12 minor keys, or **Chromatic** (all twelve notes: the tuners tune to the nearest semitone). Choosing a key switches to Manual mode. Clicking the Manual card's title switches to Manual with Chromatic selected.",
                    "Manual mode doesn't detect anything, so the reference shows the standard A = 440 Hz and the tempo shows ---.",
                ]),
            ],
        },
        {
            "title": "The Central Display",
            "lead": "Everything KeySense found, in one place.",
            "blocks": [
                ("img", {"image": "keysense_hero.png", "crop": DISPLAY, "max_height": 2.8}),
                ("kv", [
                    ("Key / Scale", "The key and scale detected, or chosen in Manual mode. This is what Send to Tuners sends."),
                    ("Relative and Swap", "Every major key shares its notes with a minor key, its **relative** (C major and A minor, for example), and music in one often lingers on the other's chords. KeySense can pick the wrong one of the pair. **Swap** switches to the other; click it again to switch back. When the two are a close call, a note appears next to the button. In Manual mode, Swap chooses the relative key from the list."),
                    ("Notes Heard", "How much of each of the twelve notes the analysis found, the key's notes in orange and its root in gold. A clear key shows its seven notes standing well above the other five."),
                    ("Reference", "The tuning the song was played at, as the frequency of the A above middle C. Most music is tuned to A = 440 Hz; anything 2 cents or more away shows in **orange**, with the difference in cents. Turn on **Include Tuning** to send it to the tuners, or set their Detune by hand."),
                    ("Tempo", "The tempo in beats per minute, detected from 60 to 240 BPM. Tempo is shown only: the tuners don't use it."),
                ]),
                ("h", "/2 and x2"),
                ("p", [
                    "Tempo detection reads tempos between 80 and 160 BPM as they are; slower or faster songs may read as double or half (a 170 BPM song as 85, say), as can half-time grooves. **/2** halves the tempo shown and **x2** doubles it; click the same button again for the tempo detected.",
                    "Tempo detection works best with at least 10 seconds of music with clear downbeats. Rubato playing, noise and long silences make it less reliable.",
                ]),
            ],
        },
        {
            "title": "The Keyboard",
            "lead": "The key's scale on two octaves of piano keys.",
            "blocks": [
                ("img", {"image": "keysense_hero.png", "crop": KEYBOARD, "max_height": 1.2}),
                ("p", [
                    "Notes outside the scale are greyed out; every note in it is labeled, and the root is in bold orange. It's a quick way to learn a scale and to check which notes a singer should land on.",
                    "Click any key to light it blue and hear the note. Some hosts only play it while the transport runs.",
                ]),
            ],
        },
        {
            "title": "Sending to the Tuners",
            "lead": "One click sets the key of every tuner.",
            "blocks": [
                ("img", {"image": "keysense_hero.png", "crop": FOOTER, "max_height": 0.7}),
                ("p", [
                    "**Send to Tuners** sets the **Key** and **Scale** of every VocalPitch RT and VocalPitch Pro whose **Receive Key** setting is on. VocalPitch RT also resets its Target Notes keyboard to the new key, as when you choose a key by hand. The button names the key it will send; it's dim until there's a key to send.",
                    "It reaches tuners in this project and in any other host open on the same computer, including tuners whose windows have never been opened. Each tuner shows a short note when a key arrives. The line beside Include Tuning shows what was sent last and when.",
                ]),
                ("kv", [
                    ("Include Tuning", "Sends also set the tuners' **Detune** to the reference tuning detected (Listen and File modes). Off by default, because most songs are at A = 440 Hz."),
                    ("Receive Key", "In VocalPitch RT's and VocalPitch Pro's Settings: on by default. Turn it off for any tuner that should keep its own key, such as a harmony part in another key or a tuner set to Chromatic for a rap verse."),
                ]),
                ("note", "A tuner with MIDI Targets on still takes the key and scale, but keeps tuning to its MIDI notes until MIDI Targets is turned off."),
            ],
        },
        {
            "title": "Automating Key Changes",
            "lead": "For songs that change key, record the key changes as automation; KeySense then sends each new key as the song plays.",
            "blocks": [
                ("p", ["**Key / Scale** and **Send to Tuners** are parameters your host can record. How you put a track into automation write mode depends on your host; see its manual."]),
                ("steps", [
                    "Move the transport to the start of the song.",
                    "Put the track with KeySense into automation **write** mode.",
                    "In the **Manual** list, choose the key the song starts in.",
                    "Click **Send to Tuners**.",
                    "Move the transport to the key change.",
                    "Choose the new key from the Manual list.",
                    "Click **Send to Tuners** again. Repeat steps 5 to 7 for every key change.",
                    "Put the track into automation **read** mode.",
                ]),
                ("p", ["From then on, KeySense switches to the song's first key at the start and sends it to the tuners, then switches and sends again at each key change. A Key / Scale move from automation switches KeySense to Manual mode, and each rise of Send to Tuners sends."]),
            ],
        },
        {
            "title": "Settings and Bypass",
            "blocks": [
                ("p", ["The header holds three buttons:"]),
                ("img", {"image": "keysense_hero.png", "crop": HEADER, "max_height": 0.5}),
                ("kv", [
                    ("?", "Turns the tooltips on and off: hover over any control to see what it does."),
                    ("Gear", "Opens Settings (below)."),
                    ("Power", "Lit while KeySense analyzes. Once the key is sent, bypass KeySense to save CPU; it can stay in the slot for later. The audio passes unchanged either way. Clicking the Listen card turns it back on."),
                ]),
                ("h", "Settings"),
                ("kv", [
                    ("View Tooltips", "The same as the ? button."),
                    ("Save All Settings As Default", "New instances of KeySense start with the current tooltip and Include Tuning settings."),
                    ("Reset Window Size", "Returns the window to its default size. The window can be resized from its lower-right corner; the whole panel scales."),
                ]),
                ("p", ["The bottom of the Settings panel shows the KeySense version, which is useful when reporting a problem."]),
            ],
        },
    ],
    "tips": [
        ("Put it on the master bus", ["KeySense needs the harmony: chords, bass and melody. On a solo vocal or a single instrument there are too few notes to tell the key reliably. For the same reason, the tuner's own Detect button (made for a single voice) and KeySense can disagree; for a whole song, trust KeySense."]),
        ("Pick the right part", ["Intros and breakdowns can sit on one chord or borrow from other keys. Listen to a chorus or a verse with the full chord progression, or analyze the whole song as a file."]),
        ("Relative keys", ["If the scale is right but the root seems off (A minor instead of C major), the notes are the same and the tuners will behave almost the same. Swap mainly matters for the root shown and for scales with a raised seventh."]),
        ("Off-standard tuning", ["Older recordings, orchestral music and some genres are tuned away from A = 440 Hz. When the reference shows orange, turn on Include Tuning before sending, so the tuners pull the voice onto the song's notes rather than onto standard pitch."]),
        ("Save CPU after sending", ["KeySense only needs to listen until the key is found. Bypass it after sending; the result stays on the display and is saved with the project."]),
    ],
    "toolbar_title": "Header and Files",
    "toolbar_intro": ["KeySense has no presets: it detects a key rather than setting a sound. Its header holds the tooltips, Settings and Bypass."],
    "toolbar_crop": HEADER,
    "toolbar_rows": [
        ("?", "On/off", "Tooltips on every control."),
        ("Gear", "Settings", "Tooltips, Save All Settings As Default, Reset Window Size and the version."),
        ("Power", "Bypass", "Lit while KeySense analyzes; bypassed, the analysis stops."),
    ],
    "files_text": [
        "**Save All Settings As Default** writes to your Documents folder, under `Aldebaran Audio\\KeySense`. Projects saved in your host always restore their own KeySense state: the method in use, the last Listen and File results, the Manual key, Swap and the tempo view.",
    ],
    "controls_rows": [
        ("Click", "Chooses a detection method, opens the Manual list, swaps the key, sends, or plays a keyboard note."),
        ("Drag and drop", "An audio file onto the window analyzes it (File mode)."),
        ("Hover", "With tooltips on, shows what the control does."),
    ],
    "controls_extra": ["The window can be resized from its lower-right corner; the whole panel scales."],
    "specs": [
        ("Formats", "VST3 and CLAP, 64-bit, Windows."),
        ("Channels", "Mono or stereo. The audio passes through unchanged."),
        ("Latency", "None."),
        ("Keys", "12 major, 12 minor; Chromatic in Manual mode."),
        ("Reference tuning", "Measured to a tenth of a hertz; flagged when 2 cents or more from A = 440 Hz."),
        ("Tempo", "60 to 240 BPM."),
        ("Listen", "Key after 5 seconds of music, tempo usually within 6 to 10, done after 30 (up to 60 while finding the tempo)."),
        ("Files", "WAV, AIFF, FLAC and MP3."),
        ("Receivers", "VocalPitch RT and VocalPitch Pro with Receive Key on, in any host on the computer."),
    ],
}
