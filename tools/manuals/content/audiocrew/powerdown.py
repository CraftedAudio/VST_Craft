HEADER = (0.0, 0.0, 1.0, 0.105)
LEFT = (0.0, 0.11, 0.33, 0.76)
CENTER = (0.33, 0.11, 0.67, 0.76)
RIGHT = (0.67, 0.11, 1.0, 0.76)
LENGTHS = (0.0, 0.76, 0.5, 0.95)
SPIN = (0.5, 0.76, 1.0, 0.95)

MANUAL = {
    "name": "PowerDown",
    "suite": "audiocrew",
    "subtitle": "Tape Stops, Dives and Spins",
    "cover": "powerdown_hero.png",
    "tagline": "Stop the tape, drop the pitch, stutter, spin it back, all in time with your song.",
    "welcome": [
        "Thank you for choosing PowerDown from Audio Crew. It is built for one family of sounds: tape stops, power-downs, pitch dives, stutters and rewinds.",
        "The Quick Start gets you there in a minute; the chapters after it explain every control.",
    ],
    "intro": [
        "PowerDown plays your audio back at a variable speed, like a tape reel or a turntable whose motor you control. Turn the big **Pitch** knob down and the sound slows and drops; at 0 % it stops completely. Let go and it springs back to full speed, ready for the next stop.",
        "Three **Modes** use that speed in different ways: **Classic** slows pitch and time together, **Modern** drops the pitch but keeps the timing, and **Loop** repeats a slice of the input as it drops. The **Stop** button turns the knob for you over a musical length, **Shape** bends the curve of every stop, and **Backspin** runs the audio backwards like a record pulled back.",
        "Everything the Pitch knob does is sent to your host as automation, including the moves the Stop button makes, so you can record stops and edit them afterwards like any automation curve.",
    ],
    "unique_title": "What Makes It Different",
    "unique": [
        ("Three modes", "Classic tape stops, Modern repitching that stays in time, and Loop stutters."),
        ("Stop button in musical time", "From 1/32 to 8 bars, with dotted and triplet lengths."),
        ("Recorded as automation", "Every stop lands in your host as an editable curve."),
        ("Shape", "Reshape every stop without touching the automation."),
        ("Backspin", "A held rewind with its own length and speed."),
        ("Tape and Low Cut", "Darker and wobblier as it slows; a low end that clears as it drops."),
        ("Beat ring and scope", "See the bar, the looped slice and the slowed waveform."),
    ],
    "quickstart": [
        "Insert PowerDown on a track, bus or the master and start playback. You're in **Classic** mode.",
        "Turn **Pitch** down and the playback slows, falling in pitch as it goes. Let go and it snaps back to full speed.",
        "Hold **Stop** instead: Pitch turns down to 0 % over a quarter note. Let go and it comes back. Change the time under **Stop | Start**.",
        "Put your host's automation in write or latch mode and do it again: the stop is recorded as Pitch automation, ready to edit.",
        "Try **Modern** on vocals or a drum loop (the pitch drops but the timing holds), and **Loop** for stutters: at 100 %, click and hold the knob without moving.",
    ],
    "quickstart_tips": ["PowerDown only works while your host plays; when it's stopped, the audio passes through untouched."],
    "overview": {
        "image": "powerdown_hero.png",
        "text": ["Mode is on the left, the Pitch knob with Lock and Stop in the middle, Shape, Mix, Tape and Low Cut on the right. Below them: the Stop and Start lengths and Backspin."],
        "callouts": [
            (1, 0.29, 0.2, "Mode", "Classic, Modern or Loop."),
            (2, 0.25, 0.72, "Reserve latency", "Click-free mode switches."),
            (3, 0.5, 0.17, "Pitch", "The playback speed."),
            (4, 0.5, 0.35, "Scope", "The slowed output."),
            (5, 0.59, 0.49, "Readout", "Actual speed and semitones."),
            (6, 0.39, 0.7, "Lock", "Stay where you leave it."),
            (7, 0.6, 0.7, "Stop", "Hold for a stop."),
            (8, 0.83, 0.3, "Shape", "The curve of a stop."),
            (9, 0.83, 0.62, "Mix, Tape, Low Cut", "The sound of the stop."),
            (10, 0.33, 0.8, "Stop | Start", "How long each takes."),
            (11, 0.67, 0.79, "Backspin", "Hold to rewind."),
            (12, 0.53, 0.055, "Presets", "Factory and your own."),
            (13, 0.96, 0.055, "Help", "Explains every control."),
        ],
    },
    "sections": [
        {
            "title": "Pitch",
            "lead": "The playback speed, from full to stopped.",
            "blocks": [
                ("img", {"image": "powerdown_hero.png", "crop": CENTER, "max_height": 2.8, "width": 0.4}),
                ("p", [
                    "The big knob sets the speed: 100 % is normal playback (the effect is bypassed), 50 % is half speed and an octave down, 0 % is fully stopped. The readout inside shows the speed actually playing and how many semitones it is below the original; with Shape it can differ from the knob position. Double-click the readout to type a value.",
                    "Drag the knob up and down (hold **Shift** for fine moves). When you let go it springs back to 100 % over the **Start Length**, instantly by default. However far you turned it and however long you held it, the return always takes the full Start Length.",
                ]),
                ("kv", [
                    ("Beat ring", "The ring inside the knob shows where the song is in the bar, at normal speed, so you can time the start and end of a stop. In Loop mode an orange arc shows the slice being looped."),
                    ("Scope", "The output waveform, scrolling. As Pitch falls you can see the waveform slow down. Green lines mark the cut points in Modern mode and the slice restarts in Loop mode."),
                ]),
                ("note", "If Pitch is held low for a long time (with Lock, or by automation), the audio falls further and further behind. After about 40 seconds of delay the buffer runs out: the sound fades to silence and a message appears until Pitch returns to 100 %."),
            ],
        },
        {
            "title": "Lock and Stop",
            "lead": "Static repitching, and stops at the press of a button.",
            "blocks": [
                ("kv", [
                    ("Lock", "Turns off the spring-back: Pitch stays where you leave it, like a normal knob. Use it for static or automated repitching. With Lock on, Stop returns to the value you set instead of 100 %."),
                    ("Stop", "Hold it to turn Pitch down to 0 % over the **Stop Length**; let go and Pitch comes back over the **Start Length**. The time to 0 % is the Stop Length whatever value Pitch starts from."),
                ]),
                ("p", [
                    "Release Stop early and the return is scaled down to match the part of the stop you used. With both lengths at 1 Bar, holding Stop for a quarter of a bar and releasing gives a return of a quarter of a bar.",
                    "The Stop button isn't a parameter of its own: it turns the Pitch knob for you, exactly as if you did it by hand, and the host records the result as Pitch automation. That gives you more freedom than an on/off switch, because every stop can be reshaped afterwards.",
                ]),
            ],
        },
        {
            "title": "Stop and Start Lengths",
            "lead": "How long the Stop button takes, and the way back.",
            "blocks": [
                ("img", {"image": "powerdown_hero.png", "crop": LENGTHS, "max_height": 1.2, "width": 0.55}),
                ("kv", [
                    ("Stop", "Instant, or 1/32 note up to 8 bars, including dotted (D) and triplet (T) values. Instant sets Pitch straight to 0 %."),
                    ("Start", "The same choices. Instant (the default) snaps back to full speed, the conventional tape stop. Longer values wind the tape back up."),
                ]),
                ("p", [
                    "Click a value to step to the next one, right-click for the previous one, or use the arrows. The summary at the top shows **Stop | Start**; with only one of them active it shows just that one, with a play symbol for a start-only setup. The graph draws the speed through a whole stop and start at these lengths and the current Shape.",
                ]),
                ("note", "For simple tape starts, set Stop to Instant: pressing Stop drops straight to silence, and releasing it winds back up over the Start Length."),
            ],
        },
        {
            "title": "Shape",
            "lead": "The acceleration of every stop.",
            "blocks": [
                ("img", {"image": "powerdown_hero.png", "crop": RIGHT, "max_height": 2.6, "width": 0.4}),
                ("p", [
                    "At Off (the center), the speed follows the Pitch knob in a straight line. Negative values make stops sharper: the speed holds up and drops late, like a brake. Positive values make them more gradual: the speed falls early and creeps to a stop.",
                    "Shape changes how the knob position turns into speed, so it reshapes recorded automation without editing it. While the pointer is over Shape, tick marks round the Pitch knob show where each tenth of the speed falls: they bunch up and spread out as you turn it. Shape can be automated as well.",
                ]),
                ("h", "Mix, Tape and Low Cut"),
                ("kv", [
                    ("Mix", "The blend of the original and the effect. At 50 % the original keeps playing under the stop."),
                    ("Tape", "Gets darker the slower it plays, with a gentle wow and a little saturation, like a real tape or turntable slowing down. At 0 % the slowdown is perfectly clean."),
                    ("Low Cut", "A high-pass filter that rises as the speed falls, so deep stops don't fill the mix with rumble. At 0 % it's off."),
                ]),
                ("p", ["All three only act while the effect is engaged: at 100 % Pitch the signal is untouched."]),
            ],
        },
        {
            "title": "Modes",
            "lead": "Three ways to use the speed.",
            "blocks": [
                ("h", "Classic"),
                ("p", ["The input simply plays at the speed the Pitch knob sets, so pitch and time fall as one: tape stops and vinyl spin-downs. When Pitch returns to 100 %, playback jumps back (with a short crossfade) to where the song is now."]),
                ("h", "Modern"),
                ("img", {"image": "powerdown_modern.png", "crop": LEFT, "max_height": 2.4, "width": 0.4}),
                ("p", [
                    "The pitch drops but the timing holds. The signal is cut into segments, and each segment is slowed on its own but starts at its place on the timeline, so vocals stay on the beat and a dropped mix keeps its groove.",
                    "Choose where to cut: a note value from 1/32 to 1 Bar, or **Auto**, which cuts at the transients of the input. The green lines in the scope show the cuts. Short segments keep the rhythm tight; longer ones let more of each sound slide down.",
                ]),
                ("h", "Loop"),
                ("img", {"image": "powerdown_loop.png", "crop": CENTER, "max_height": 2.4, "width": 0.4}),
                ("p", [
                    "When Pitch drops below 100 %, a slice of the input is captured and repeated, dropping in pitch as the knob turns: decelerating stutters, vocal chops and fills. **Loop Length** sets the slice, from 1/32 to 1 Bar.",
                    "At 100 %, click and hold the knob without moving it to loop a slice at full pitch; tap it in time for quick stutters. For the same thing in automation, write 99 %: the loop engages while the pitch stays where it is.",
                ]),
                ("kv", [
                    ("Synced", "The default: every slice restarts in time, like a sample retriggered with lower and lower notes. The start of each slice stays on the grid."),
                    ("Free", "Each slice plays all the way through before it repeats, like a looping sample with pitch bend. The timing drifts as the pitch drops, for a more organic, obviously slowed feel."),
                ]),
            ],
        },
        {
            "title": "Backspin",
            "lead": "Pull the record back.",
            "blocks": [
                ("img", {"image": "powerdown_hero.png", "crop": SPIN, "max_height": 1.2, "width": 0.55}),
                ("p", [
                    "Hold **Backspin** and the audio slows, stops and runs backwards, like a DJ pulling a record back; let go and the song drops back in where it is now. **Length** is the time it takes to reach full backwards speed (Instant to 8 bars, shaped by Shape), and **Speed** how fast it runs backwards (1x to 4x).",
                    "Unlike Stop, Backspin is a parameter of its own, so you can automate it or record your presses. Presets don't change it.",
                ]),
            ],
        },
        {
            "title": "Latency",
            "lead": "Why the modes report a delay, and how to avoid clicks.",
            "blocks": [
                ("p", ["Modern and Loop look a few milliseconds ahead so their cuts land cleanly; your host compensates for it automatically."]),
                ("kv", [
                    ("Classic", "0 ms."),
                    ("Modern, note values", "2 ms."),
                    ("Modern, Auto", "12 ms."),
                    ("Loop", "2 ms."),
                    ("Reserve 12 ms", "Always uses 12 ms, so switching modes while the song plays doesn't click. The current latency is shown next to the button."),
                ]),
            ],
        },
        {
            "title": "Help",
            "lead": "Every control explained on the panel.",
            "blocks": [
                ("img", {"image": "powerdown_help.png", "max_height": 3.0}),
                ("p", ["Click **?** at the top right to lay short explanations over the panel; click it again to hide them. Hovering over any control also explains it in the line at the bottom."]),
            ],
        },
    ],
    "presets_lead": ["Presets hold every setting except Pitch and Backspin, so loading one never starts a stop."],
    "presets_count": "{name} comes with {total} factory presets in six folders.",
    "tips": [
        ("Record, then edit", ["Hold Stop with automation in write mode, then fine-tune the curve in your host. Change Shape later to restyle every stop at once."]),
        ("Drops that stay in time", ["Use Modern with Auto on vocals, or 1/16 on drums, for a pitch dive that never drifts off the beat."]),
        ("Stutter fills", ["In Loop mode, click the knob in rhythm at 100 %, or draw 99 % steps in automation."]),
        ("Clean master drops", ["Low Cut around 50 % keeps a full-mix stop from turning into rumble."]),
        ("Tape start", ["Set Stop to Instant and Start to 1 Bar: press Stop for silence, release to wind back up."]),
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
    "files_text": ["Presets are small, readable files in `Documents\\Audio Crew\\PowerDown\\Presets`; each subfolder is a category. **Save as Default** sets the starting point of new instances; projects always restore their own settings."],
    "controls_rows": [
        ("Drag up or down", "Turns a knob. Hold **Shift** for fine adjustment."),
        ("Mouse wheel", "Nudges the knob under the pointer (not Pitch)."),
        ("Double-click", "Type a value on a knob or the Pitch readout: `50 %`, `-30`."),
        ("Ctrl + click", "Resets a knob to its default."),
    ],
    "controls_extra": ["The window can be resized from its lower-right corner; the whole panel scales."],
    "specs": [
        ("Formats", "VST3 and CLAP, 64-bit, Windows."),
        ("Channels", "Stereo or mono."),
        ("Modes", "Classic, Modern (1/32 to 1 Bar or Auto), Loop (1/32 to 1 Bar, synced or free)."),
        ("Lengths", "Instant, 1/32 to 8 bars with dotted and triplet values."),
        ("Latency", "0, 2 or 12 ms depending on the mode, or always 12 ms."),
        ("Buffer", "About 40 seconds of delay."),
        ("CPU", "Well under 1 % of one core at 48 kHz."),
    ],
}
