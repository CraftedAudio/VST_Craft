HEADER = (0.0, 0.0, 1.0, 0.145)
BANDS = (0.0, 0.145, 0.302, 0.388)
SETTINGS = (0.302, 0.145, 0.792, 0.388)
MIX = (0.79, 0.145, 1.0, 0.388)
LANES_LFO = (0.0, 0.388, 1.0, 0.468)
LANES = (0.0, 0.388, 0.33, 0.468)
LFO = (0.33, 0.388, 1.0, 0.468)
WAVE = (0.0, 0.462, 0.752, 0.817)
ENV = (0.752, 0.462, 1.0, 0.817)
BOTTOM = (0.0, 0.81, 1.0, 0.943)
PRESETS_PANEL = (0.0, 0.81, 0.545, 0.943)
PALETTE = (0.545, 0.81, 1.0, 0.943)
TOP_AND_CHAIN = (0.0, 0.0, 1.0, 0.145)
MAIN = (0.0, 0.145, 1.0, 0.943)

MANUAL = {
    "name": "SoundSculptor",
    "suite": "audiocrew",
    "subtitle": "Shaped Multi-Effect",
    "cover": "soundsculptor_hero.png",
    "tagline": "Twelve effects and two tools in a chain, each moved by waves you draw and by the music itself, in up to three bands.",
    "welcome": [
        "Thank you for choosing SoundSculptor, the first plugin from Audio Crew. It puts a chain of effects on your track, and lets you move their main controls over time with waves you draw: pumping, gating, stuttering, sweeping, panning, widening, crushing, pitching, all locked to the beat, retriggered by MIDI or by the transients of your audio.",
        "The Quick Start gets you going in a minute. The chapters after it explain the chain, the wave editor, LFO timing and triggers, the envelope followers, multiband processing and every module in turn.",
    ],
    "intro": [
        "SoundSculptor is an effects rack. You build a **chain** of modules (one of each) and the signal runs through them left to right. Every effect module has one or two **lanes**: the parameters that move, such as a filter's Cutoff and Resonance. Each lane has its own drawn **wave**, played by an **LFO** that loops in time with your song, runs freely, follows a MIDI note's pitch, or restarts on MIDI notes or audio transients.",
        "On top of the wave, most effects have an **envelope follower** that moves the same parameter with the level of the input (or of another track, through the side chain). And every module can split the signal into up to **three bands**, each with its own waves, envelopes, timing and mix.",
        "The effects: **Time** (stutters, half speed, reverse, tape stops), **Pitch** (four shifting algorithms with formants), **Drive** (twelve distortion styles), **Noise** (layered noise beds and textures), **Reverb** (convolution with built-in and your own responses), **Filter** (clean or warm, 6 to 24 dB), **Flow** (flanger and phaser), **Crush** (bits and sample rate), **Volume** (pumping, gating, trimming), **Pan**, **Width** and **Echo** (a shaped delay). The tools: **Compressor** and **Scope**.",
    ],
    "unique_title": "What Makes It Different",
    "unique": [
        ("Fourteen modules", "Twelve effects and two tools, in any order, each with its own color."),
        ("Draw any modulation", "Points, curves, soft and hard corners, line, arc and S-curve pens."),
        ("Three trigger modes", "Sync to the song, restart on MIDI notes, or on audio transients."),
        ("Up to three bands", "Every module can work on lows, mids and highs separately."),
        ("Envelope followers", "Parameters that follow, or duck under, the level of any band or a side chain."),
        ("Swing and chance", "Shuffle the grid, and let steps play only some of the time."),
        ("Wave palette", "Nine waves saved with the preset, switched by click, MIDI or automation."),
        ("Built-in content", "34 noises and 38 impulse responses, plus your own WAV files."),
    ],
    "quickstart": [
        "Insert SoundSculptor on a track. The selection screen opens: click **Volume** (or its **Sidechain** Quick Preset).",
        "Play your song. The wave in the middle sets the volume over one loop; with the Sidechain Quick Preset the track pumps on every beat.",
        "Click a **Wave Preset** at the bottom left to try another shape, or draw your own: click to add points, drag them, drag a line to bend it.",
        "Set the loop length in the LFO row (**1/4**, **1/2**, **1** bar, or the length menu).",
        "Click **+** in the module bar to add more effects, for example a **Filter** after the Volume. Drag the modules to change the order.",
        "Use **Mix** (per module and band) and **Master Mix** (everything) to blend the effect with the dry signal.",
    ],
    "quickstart_tips": [
        "Hover over any control: the help bar at the bottom says what it does.",
        "Try the factory presets with the arrows next to the preset name: each loads a complete chain.",
    ],
    "overview": {
        "image": "soundsculptor_hero.png",
        "text": ["The top bar and the module bar run across the top. Below them, the selected module: its bands, settings and mix; its lanes and LFO timing; the wave editor with the envelope follower on its right; and the wave presets and palette at the bottom."],
        "callouts": [
            (1, 0.27, 0.04, "Undo, Redo, A/B", "Step back, compare."),
            (2, 0.45, 0.04, "Presets", "Complete chains."),
            (3, 0.79, 0.04, "Master Mix, Bypass", "Overall strength."),
            (4, 0.965, 0.075, "Menu, guide", "Files and help."),
            (5, 0.215, 0.105, "Module bar", "The chain; + adds."),
            (6, 0.08, 0.31, "Bands", "Splits and band select."),
            (7, 0.45, 0.31, "Settings", "The module's own controls."),
            (8, 0.92, 0.33, "Mix", "Per band; module on."),
            (9, 0.12, 0.44, "Lanes", "The moving parameters."),
            (10, 0.58, 0.44, "LFO timing", "Mode, length, trigger."),
            (11, 0.025, 0.71, "Tools", "Pointer, snap, pens."),
            (12, 0.45, 0.6, "Wave editor", "Draw the modulation."),
            (13, 0.2, 0.795, "Control strip", "Edit the whole wave."),
            (14, 0.87, 0.73, "Envelope", "Follow the level."),
            (15, 0.25, 0.88, "Wave presets", "Shapes and favorites."),
            (16, 0.75, 0.88, "Wave palette", "Nine saved waves."),
            (17, 0.5, 0.97, "Help bar", "What's under the mouse."),
        ],
    },
    "sections": [
        {
            "title": "The Chain",
            "lead": "Which effects, and in what order.",
            "blocks": [
                ("img", {"image": "soundsculptor_select.png", "crop": MAIN, "max_height": 3.2, "caption": "The selection screen, with the Quick Presets under Time, Volume and Reverb."}),
                ("p", [
                    "The **module bar** under the top bar shows the chain, the signal flowing from left to right. Click a module to edit it; drag it left or right to move it in the chain: a filtered stutter (Filter after Time) sounds different from a stuttered filter (Time after Filter). Hover over a module for its **power** switch (on and off can be automated) and **remove** button.",
                    "Click **+** to open the **selection screen** and add a module after the selected one. Each module can be in the chain once. Time, Volume and Reverb offer **Quick Presets** under their names, set up for a common job: **Half-time**, **Sidechain**, **Trim** (an audio-triggered trimming envelope) and **Send** (a reverb send on the first beat).",
                    "A removed module keeps its settings while the plugin is open; adding it back from the selection screen starts it fresh.",
                ]),
            ],
        },
        {
            "title": "Lanes and Their Values",
            "lead": "The parameters that move.",
            "blocks": [
                ("img", {"image": "soundsculptor_hero.png", "crop": LANES, "max_height": 0.8, "width": 0.45}),
                ("p", [
                    "Each effect has one or two lanes, shown as tiles above the wave editor: Filter has Cutoff and Resonance, Pitch has Pitch and Formant, Reverb has Send and Volume, and so on. Click a tile to edit its wave and envelope.",
                    "The value on the tile is the **average** of the wave, in the lane's own units (Hz, semitones, dB, beats). The small knob on the tile moves the **whole wave** up or down: the quickest way to change how much an effect does without redrawing anything. Any part of the wave pushed past the edge of the graph is cut off there, and pushed all the way it turns into a flat line. This knob is a host parameter, so it can be automated.",
                    "The ring at the top right of a tile lights when the lane moves (its wave isn't flat, its envelope is on, or it has chance steps); the bar on the right shows its live value.",
                ]),
            ],
        },
        {
            "title": "The Wave Editor",
            "lead": "Draw the modulation: one loop of the LFO, left to right.",
            "blocks": [
                ("img", {"image": "soundsculptor_hero.png", "crop": WAVE, "max_height": 2.6}),
                ("p", [
                    "Across is time (one cycle of the LFO); up is the lane's value, labeled at the top and bottom left. Behind the wave runs an **oscilloscope** of the module's input (gray) and output (in the module's color), lined up with the cycle, and the **modulation trace**: the value the parameter actually gets, after the envelope, chance and smoothing. The vertical line is the playhead.",
                ]),
                ("h", "Points and lines"),
                ("kv", [
                    ("Add a point", "Click anywhere. Ctrl+click adds a soft point."),
                    ("Move", "Drag a point. The first and last points move up and down only. Alt while dragging locks to vertical movement, Alt+Ctrl to horizontal."),
                    ("Bend", "Drag a line to curve it."),
                    ("Line or curve", "Click a point to switch it between a hard corner and a soft curve. Shift+click gives a **medium** corner: rounded just enough that steps don't click."),
                    ("Delete", "Double-click a point."),
                    ("Weight", "Right-click a point: Hard, Medium or Soft, or Delete."),
                    ("Steps", "Two points at the same position make a vertical step. With hard points, steps are instant (and can click on some effects); medium points round them off."),
                ]),
                ("h", "Selecting"),
                ("p", [
                    "Drag in empty space to select points (or click **Select all** in the tool strip). Drag inside the box to move them together; drag its side **handles** to stretch or squash the selection (Alt: around the center). Ctrl with a side handle skews the selection. Stretching the whole wave vertically is the fastest way to change the depth of an effect.",
                ]),
                ("h", "Pens"),
                ("p", [
                    "The **Line**, **Arc** and **S-Curve** pens in the tool strip draw shapes that always snap to the grid. A white preview shows where the shape will go. Click to add it; click again without moving to add the same shape right after it, and again, to repeat it across the loop. Drag to change its length (sideways; drag far enough left and it flips) and its height (up and down). Hold **Shift** to use the pointer for a moment.",
                ]),
                ("h", "Snap and grid"),
                ("p", [
                    "With **Snap** on, new and moved points land on the grid; hold **Shift** for the opposite. Pitch has its own Snap setting, so its points can stay on semitones while the other modules draw freely. The grid's number of steps is in the control strip (12, 24 and 48 give triplets); the wave menu has a **Triplet** switch and the **Snap on by default** settings.",
                ]),
                ("h", "The control strip"),
                ("kv", [
                    ("Delete", "Removes the selected points, or all of them (back to a flat line at the lane's resting value)."),
                    ("Random", "New random positions and corner weights for the points (or the selection). Shift: up and down only, keeping the rhythm."),
                    ("2x", "Double time: the wave (or the selection) twice in the same space. Shift: three times."),
                    ("Left, Right", "Moves the wave one grid step (Shift: a sixteenth of a step). Tiny moves are great for fine-tuning when a duck or a gate hits."),
                    ("Undo, Redo", "The same as in the top bar."),
                    ("...", "The wave menu (also right-click on empty space): select all, move points to the grid, flip horizontally or vertically, copy and paste waves (Shift+paste keeps the current height), the grid settings and the oscilloscope view: Auto, Stereo (left above right), Combined or Magnitude."),
                    ("Grid", "Steps per cycle, for snapping, pens, swing and chance."),
                    ("Chance", "Shows the chance bars (see below)."),
                ]),
            ],
        },
        {
            "title": "Swing and Chance",
            "lead": "Groove and variation on the grid.",
            "blocks": [
                ("img", {"image": "soundsculptor_chance.png", "crop": WAVE, "max_height": 2.4, "caption": "A gate with swing, and chance bars along the bottom: the trace shows steps that rested this time."}),
                ("kv", [
                    ("Swing", "In the LFO row. Every second grid step starts later, by up to three quarters of a step, so straight patterns shuffle. The wave stays as you drew it; the trace shows the swung result."),
                    ("Chance", "Click **Chance** in the control strip and paint the bars along the bottom of the graph: each grid step plays its part of the wave with that probability. When a step doesn't play, the lane rests at its neutral value for that step (full volume, the center of pan, no time offset, and so on). **All 100** makes every step play again."),
                ]),
                ("note", "Chance is rolled fresh every time a step starts, so a pattern never repeats exactly: great for gates, stutters and glitches that stay alive."),
            ],
        },
        {
            "title": "LFO Timing and Triggers",
            "lead": "How fast the wave plays, and what restarts it.",
            "blocks": [
                ("img", {"image": "soundsculptor_hero.png", "crop": LFO, "max_height": 0.8}),
                ("kv", [
                    ("Beats", "The loop lasts a note value or a number of bars, from 1/128 to 32 bars, straight, triplet or dotted, in time with the host. Step through the lengths with the arrows; **1/4**, **1/2** and **1** are one click away."),
                    ("Hertz", "The loop runs freely at a rate from 0.02 Hz to 5.24 kHz. At audio rates the wave becomes a tone: ring-modulation, FM-like filter sounds and comb effects. When the host starts playing, the phase lines up with the song position, so playback always starts the same."),
                    ("Pitch", "The loop runs at the frequency of the MIDI note you play, transposed by up to three octaves: tuned, playable modulation. Pitch mode always restarts on MIDI notes."),
                    ("Sync", "The wave follows the host's play position: bar 1 of the song is the start of the wave. While the host is stopped, it keeps running at the tempo."),
                    ("MIDI", "Every MIDI note restarts the wave (only C notes while the palette's MIDI Switch is on)."),
                    ("Audio", "Transients in the input (or the side chain) restart the wave. The cog opens the Audio Trigger Setup."),
                    ("Loop / 1-Shot", "With MIDI and Audio triggers: Loop keeps cycling after a trigger; 1-Shot plays the wave once and holds at the **end marker**, which you can drag in the graph."),
                    ("Smooth", "Softens hard corners in the modulation, up to a quarter of the cycle. The trace shows the smoothed result. Time has no Smooth: it uses Smooth steps instead."),
                    ("Link LFO", "With more than one band: every band follows the Mid band's mode, length and trigger."),
                ]),
                ("h", "Audio Trigger Setup"),
                ("img", {"image": "soundsculptor_trigger.png", "crop": (0.27, 0.22, 0.73, 0.79), "max_height": 2.6, "width": 0.55}),
                ("kv", [
                    ("Threshold", "Transients quieter than this don't trigger."),
                    ("Side Chain", "Detect transients in the side chain input instead: a kick on another track restarting a bass's duck, for example."),
                    ("Monitor", "Hear what the detector hears (after the filters and the side chain switch)."),
                    ("Low / High Filter", "The range the detector listens to: cut the lows against bass mistriggers, or focus on 200 to 300 Hz for a snare."),
                    ("Algorithm", "Drums: tight, for percussion. General: any material. Complex: the most sensitive, for full mixes."),
                    ("Detail", "Higher catches finer detail such as rolls and ghost notes."),
                    ("Trigger Shift", "Moves every trigger up to 4 ms earlier or later."),
                    ("MIDI Out", "Sends a MIDI note on every transient, to trigger other plugins or record into a MIDI track."),
                ]),
                ("p", ["These settings are shared by every module set to Audio. The light in the top bar flashes on each detected transient. While any module uses the Audio trigger, SoundSculptor looks 10 ms ahead, so the wave restarts right on the transient; the host compensates for this latency."]),
                ("h", "MIDI"),
                ("p", ["Route a MIDI track to SoundSculptor in your host. The MIDI setup (the cog next to MIDI Switch) chooses the channel it listens to."]),
            ],
        },
        {
            "title": "The Envelope Follower",
            "lead": "Parameters that move with the level of the audio.",
            "blocks": [
                ("img", {"image": "soundsculptor_env.png", "crop": ENV, "max_height": 2.6, "width": 0.4}),
                ("p", [
                    "Every effect except Time and Volume has an envelope follower for each lane and band. Switch it on with the power button. It follows the peaks of the band (or another range, or the side chain) and moves the lane by **Amount**. A filter that opens with each snare hit, distortion only on the peaks, noise that breathes with the music, a reverb that ducks under the vocal.",
                ]),
                ("kv", [
                    ("Amount", "How far the envelope moves the parameter, up to +-200 %; negative moves it down."),
                    ("x2, x4, x8", "Depth: the Amount range, +-200, 400 or 800 %. Raise it when the envelope hears a quiet signal (a filtered range, a slow attack)."),
                    ("Add / Multiply", "Add: the envelope adds to the wave. Multiply: the wave sets how much the envelope moves the parameter (at the bottom of the graph, nothing happens; at the top, the full amount). A rising wave over four bars makes the envelope's effect grow."),
                    ("Follow / Duck", "Noise and Reverb: Follow rises with the input, Duck drops while the input plays and comes back in the gaps."),
                    ("Attack", "How fast the envelope rises to meet a peak."),
                    ("Hold", "How long it stays at the peak before releasing (0 = off). Around 250 ms at 120 BPM delays the release by half a beat for an off-beat bounce."),
                    ("Release", "How long it takes to fall back."),
                    ("A", "Adaptive release: short transients release faster, which reduces pumping."),
                    ("Threshold", "Only levels above it are followed: set it so the kick and snare count and the hi-hats don't."),
                    ("Shift", "Moves the whole envelope modulation up or down, without changing Amount."),
                    ("Band / Free", "Band: the envelope hears the band it works on. Free: set the range it hears with Low and High (only the detection is filtered, not the audio)."),
                    ("SC", "The envelope follows the side chain input instead: another track can move this one."),
                    ("Solo", "Hear what the envelope hears; the rest of the chain is bypassed meanwhile."),
                ]),
                ("note", "Add mode: if the wave sits at the top of the graph, the envelope has nowhere to go. Multiply mode: if the wave sits at the bottom, nothing moves. Keep the wave where the envelope has room."),
            ],
        },
        {
            "title": "Bands",
            "lead": "Shape the lows, the mids and the highs separately.",
            "blocks": [
                ("img", {"image": "soundsculptor_volume.png", "crop": BANDS, "max_height": 1.8, "width": 0.42, "caption": "Volume in three bands: a long duck in the lows, a medium one in the mids, a short one on top."}),
                ("p", [
                    "Each module starts with one band (Mid). Drag the handle at the left edge of the spectrum to the right to split off a **Low** band, and the one at the right edge to the left for a **High** band; drag them back to the edges to remove the bands. While the mouse is over the spectrum, the chips under the handles set each split's slope: 6, 12 or 24 dB per octave. The bands always add back up to the original sound.",
                    "Click a band (or its button) to edit it: each band has its own waves, envelope followers and mix, and (with Link LFO off) its own LFO timing. **S** solos a band, muting the module's other bands. The colored bar along the bottom of each band shows its live modulation.",
                    "Noise and Reverb can play a different noise or response in each band. The Compressor has a separate compressor and detector per band.",
                ]),
            ],
        },
        {
            "title": "Mix",
            "lead": "How much of each module you hear.",
            "blocks": [
                ("img", {"image": "soundsculptor_volume.png", "crop": MIX, "max_height": 1.6, "width": 0.34}),
                ("p", [
                    "Each band of each module has a **Mix**, a dry/wet balance. On Volume, Pan and Width it works like an amount: 50 % is the same as a wave half as tall. On the other effects it blends the processed and the dry sound, which can sound quite different from a shallower wave. The dry signal is delayed to match the module's latency, so mixing never smears.",
                    "**Master Mix** in the top bar scales every band's Mix in every module at once: with modules at 100, 50 and 20 %, a Master Mix of 50 % makes them 50, 25 and 10 %. Sweeping it morphs the whole chain between dry and fully processed.",
                    "**Bypass** switches to the untouched input smoothly, without clicks (it can be automated). **Module On** under the Mix knobs (and the power button on each module tile) turns one module on or off.",
                ]),
            ],
        },
        {
            "title": "Wave Presets, Favorites and the Palette",
            "lead": "Ready-made shapes, your own, and waves to switch between while playing.",
            "blocks": [
                ("img", {"image": "soundsculptor_volume.png", "crop": BOTTOM, "max_height": 1.2}),
                ("kv", [
                    ("Wave Presets", "Each module has its own shapes in categories: side chain ducks, trims and gates for Volume; stutters, speed changes and tape effects for Time; intervals and risers for Pitch; sweeps, wobbles and rhythms for the filters and the rest. Click one to load it into the lane. **Shift+click** fits it to the height of the current wave, so the depth of the effect stays the same."),
                    ("Favorites", "Eight slots per module for your own waves, kept for every instance and project. Hover over a slot: the arrow stores the current wave, the cross clears the slot."),
                    ("Wave Palette", "Nine slots saved with the preset. The arrow stores the current wave, along with where it came from (module, band and lane). Click a slot to load it back (Shift+click: keep the current height)."),
                    ("MIDI Switch", "With MIDI Switch on, the notes C# to A (any octave) load palette waves 1 to 9 into the lanes they came from, in time with the music: a playable bank of patterns. C still restarts LFOs set to MIDI."),
                    ("Automation", "Every lane of every band also has a **Wave** parameter (Palette 1 to 9, or Own): automate it to switch waves at any point of the song. Unlike MIDI Switch, it can load any palette wave into any lane."),
                ]),
            ],
        },
        {
            "title": "Time",
            "lead": "Scrub through a buffer of the input: stutters, half speed, reverse, scratches and tape stops.",
            "blocks": [
                ("img", {"image": "soundsculptor_time.png", "crop": (0.0, 0.145, 1.0, 0.817), "max_height": 3.2}),
                ("p", [
                    "The input is kept in a buffer, and the wave sets how far back playback reads: the top of the graph is now, the bottom is the Time Range back. A flat line plays the audio normally (delayed by that much); the **diagonal** from top left to bottom right is the start of the current cycle. A wave parallel to the diagonal holds playback still (a tape stop ends that way); a steeper slope plays in reverse; half the slope plays at half speed. A staircase that steps back replays slices: stutters and repeats.",
                    "The display on the right (also in the envelope's place) shows the recent input with the playback point: white is now, red is what plays.",
                ]),
                ("kv", [
                    ("Time Range", "**Linked**: the bottom of the graph is one LFO cycle back. **1, 2, 4, 8 Bars**: further back than the loop, or a finer vertical scale. **2.5, 10, 20 ms**: tiny offsets for tape wow, vibrato, chorus and flanging (with Mix)."),
                    ("Smooth / Instant", "Smooth crossfades every jump in 4 ms, so stutters don't click; Instant jumps at once."),
                ]),
                ("note", "Time keeps up to 16 seconds of audio."),
            ],
        },
        {
            "title": "Pitch",
            "lead": "Pitch and formant shifting, two octaves either way.",
            "blocks": [
                ("img", {"image": "soundsculptor_pitch.png", "crop": SETTINGS, "max_height": 1.6}),
                ("kv", [
                    ("Complex", "Overlapping grains, for anything: mixes, chords, loops. At exactly 0 semitones the input passes untouched. Grain size Short keeps transients tight; Medium and Long avoid roughness on deep bass. Latency 30, 60 or 105 ms."),
                    ("Vocals", "Pitch-synchronous shifting for one voice or a monophonic instrument, with a Formant lane. About 50 ms of latency."),
                    ("Drums", "The same, tracking lower fundamentals, for drums and percussive sources: Pitch tunes the drum, Formant moves its noise and character. About 90 ms of latency."),
                    ("Vintage", "Two rotating read heads with no latency: gritty and immediate. Its Grain control goes from raspy glitches (long) to flanging (short)."),
                    ("Pitch lane", "+-24 semitones. The grid marks fifths and octaves (+7, +12, +19, -5, -12, -17); Snap keeps the points on semitones."),
                    ("Formant lane", "Vocals and Drums: moves the resonances up or down, up to an octave, independently of the pitch."),
                    ("Formant Link", "Formant follows Pitch, like changing the speed of a tape."),
                    ("Density", "Fills the gaps that open when Formant sits above Pitch; lower it for a grittier sound."),
                ]),
            ],
        },
        {
            "title": "Drive",
            "lead": "Distortion whose drive the wave and the envelope move.",
            "blocks": [
                ("img", {"image": "soundsculptor_drive.png", "crop": SETTINGS, "max_height": 1.6}),
                ("kv", [
                    ("Drive lane", "From 0 to 48 dB of drive into the curve. The output is compensated, so more drive means more distortion rather than more level."),
                    ("Style", "Soft Clip, Smooth Clip, Hard Clip, Soft Square, Hard Square, Soft Rectify, Hard Rectify (octave-up), Skew Fold, Sine Fold, Triangle Fold, Saw Fold and Extreme Fold (three folding stages)."),
                    ("Input", "Gain into the drive, -12 to +36 dB. The red meter under the curve shows the input: full most (but not all) of the time is the sweet spot."),
                    ("Output", "Gain after the drive, -36 to +12 dB."),
                    ("Grip", "Quiet parts get quieter, so noise and room sound aren't boosted with the rest."),
                    ("Push", "An offset for asymmetric rectifying and folding (on Extreme Fold, the two sides move apart)."),
                    ("Accent", "Scales the compensation: positive makes driven peaks punchier, negative tames them."),
                    ("Tone", "A low-pass (left) or high-pass (right) mixed in as the drive rises."),
                ]),
                ("p", ["The display shows the transfer curve at the current drive, live. Drive runs at twice the sample rate to keep aliasing down (under 1 ms of latency)."]),
            ],
        },
        {
            "title": "Noise",
            "lead": "Layer noise into the sound, following or ducking the input.",
            "blocks": [
                ("img", {"image": "soundsculptor_noise.png", "crop": (0.0, 0.145, 1.0, 0.817), "max_height": 3.2}),
                ("p", ["Noise is the only module that makes its own sound: it adds a looping noise to the input. Its envelope follower is on by default, so the noise follows the music; switch the envelope to **Duck** to fill the gaps instead."]),
                ("kv", [
                    ("Type", "34 built-in noises in five categories. **Noise**: white, pink, brown, blue, violet, grey, velvet, dust. **Organic**: rain, wind, ocean, stream, fire, rustle, breath, steam. **Analogue**: tape hiss, cassette, vinyl crackle and dust, 50 and 60 Hz hum, radio static, tube hiss, ground buzz. **Cymbal**: ride and crash washes, hat sizzle, shaker bed. **Percussion**: snare and tom bodies, clap bed, brush swirl, tambourine. Each band can play its own noise."),
                    ("User noises", "Your own WAV loops: put them in `Documents\\Audio Crew\\SoundSculptor\\User Noises` (one level of subfolders), and they appear under **User** in the menu. Presets store the file's path; a missing file is marked in red. Clean, steady loops without rhythm or melody work best."),
                    ("Noise lane", "The level, from silence to 0 dB."),
                    ("Pitch lane", "Plays the noise up to two octaves higher or lower: tune the cymbal and percussion bodies to the song."),
                    ("Trim", "-48 to +12 dB after the lane."),
                    ("High-pass, Low-pass", "Band-limit the noise (only the noise). The high-pass starts at 120 Hz, as rumble is rarely wanted; lower it for the hum noises."),
                    ("Mono", "The left channel in the center."),
                    ("Noise Only", "Mutes the input: only the noise, for sound design or a separate track."),
                ]),
            ],
        },
        {
            "title": "Reverb",
            "lead": "Convolution reverb with a shaped send and return.",
            "blocks": [
                ("img", {"image": "soundsculptor_reverb.png", "crop": SETTINGS, "max_height": 1.6}),
                ("kv", [
                    ("Response", "38 built-in impulse responses. **Hall**, **Epic** (cathedrals, canyons, endless spaces), **Special** (reverse swells, shimmer, metal tunnels, grain clouds, underwater), **Mechanical** (plates, springs, tin can, pipe, steel sheet), **Room** and **Non-Linear** (gated, reverse, plateau, slapback). Your own WAV responses go in `User Reverbs` and appear under **User**."),
                    ("Send lane", "How much goes into the reverb: shape it to send only some beats, or only the ends of phrases."),
                    ("Volume lane", "The level of the reverb coming out: rhythmic gating of the tail, swells, spins."),
                    ("Pre-Delay", "Up to 500 ms before the reverb starts."),
                    ("Decay", "Shortens the tail (100 % = as recorded)."),
                    ("Gated", "The tail plays as recorded and then stops at the Decay point."),
                    ("Size", "Resamples the response: up to twice as long and darker, or half as long and brighter."),
                    ("Width", "From mono to extra wide."),
                    ("Dry, Wet", "The reverb is a send: dry and wet levels are set apart, so the reverb can rise without the dry sound falling."),
                    ("Clear Tails", "Clears the tail at hard points at zero in the Volume wave, so long tails don't run into the next chord."),
                ]),
                ("p", ["Changing the response, Decay, Size or Gated builds the new response in the background and crossfades to it, keeping the tail."]),
            ],
        },
        {
            "title": "Filter",
            "lead": "A multimode filter whose cutoff and resonance the waves move.",
            "blocks": [
                ("img", {"image": "soundsculptor_filter.png", "crop": SETTINGS, "max_height": 1.6}),
                ("kv", [
                    ("Type", "Low-pass, High-pass, Band-pass, Notch and Peak."),
                    ("Clean / Warm", "Clean is transparent. Warm saturates the resonance like an analog filter: thicker, smoother peaks."),
                    ("Slope", "6, 12 or 24 dB per octave (6 dB for low-pass and high-pass)."),
                    ("Cutoff lane", "20.6 Hz to 21.1 kHz. The filter retunes every sample, so even audio-rate LFOs sound clean."),
                    ("Resonance lane", "The peak at the cutoff (on Notch: a wider cut)."),
                    ("Stereo", "Moves the left cutoff up and the right down (or the reverse), up to 60 semitones: great on notches and peaks."),
                    ("Dist", "Warm: saturation in the resonance. Low whistles, high is smoother and fatter."),
                    ("Safe Res", "Warm: on by default, it keeps the resonance below self-oscillation. Off, the top of the Resonance graph (shown in orange) makes the filter ring by itself. Careful, it can be loud."),
                    ("Hard Dist", "Hard clipping in the resonance, more aggressive."),
                ]),
            ],
        },
        {
            "title": "Flow",
            "lead": "Flanger and phaser.",
            "blocks": [
                ("img", {"image": "soundsculptor_flow.png", "crop": SETTINGS, "max_height": 1.6}),
                ("kv", [
                    ("Type", "Off, Flanger (a very short modulated delay) or Phaser (allpass stages). Off is handy in multiband use, to leave a band clean."),
                    ("Mode", "+ gives rich, resonant peaks; - gives hollow notches."),
                    ("Stages", "Phaser: 4, 8, 12 or 16 stages; every two make one notch or peak."),
                    ("Center lane", "Where the comb sits: the flanger's first peak (+) or notch (-), the phaser's frequency. 40 Hz to about 18 kHz."),
                    ("Feedback lane", "Deepens the peaks and notches."),
                    ("Stereo", "Moves the left center up and the right down, up to 60 semitones."),
                ]),
            ],
        },
        {
            "title": "Crush",
            "lead": "Bit depth and sample rate reduction.",
            "blocks": [
                ("img", {"image": "soundsculptor_crush.png", "crop": SETTINGS, "max_height": 1.6}),
                ("kv", [
                    ("Bits lane", "From 16 bits at the top to 1 bit at the bottom. At the very top (Max) the bit stage is off."),
                    ("Resample lane", "From 44.1 kHz down to 8.82 Hz. At the very top, the signal passes at full resolution, whatever the project's rate."),
                    ("Push", "An offset before the bits are reduced: keeps quiet sustains and tails alive."),
                    ("Dither", "Smooths the steps at the cost of hiss."),
                    ("Jitter", "Random wobble of the sample rate, like old samplers."),
                    ("Pre-Filter", "A low-pass at half the new rate, against aliasing (off for harsher sounds)."),
                    ("Treble", "Softens the highs as the resolution drops; 100 % leaves them alone."),
                ]),
            ],
        },
        {
            "title": "Volume, Pan and Width",
            "lead": "The mixing effects.",
            "blocks": [
                ("img", {"image": "soundsculptor_pan.png", "crop": SETTINGS, "max_height": 1.6}),
                ("kv", [
                    ("Volume", "The graph is linear in level: 0 dB at the top, -6 dB in the middle, silence at the bottom. Side chain pumping, trance gates, tremolo, trimming sounds short, isolating hits in a loop. **Trim** (+-24 dB) leaves headroom above the top of the graph for boosting. **Show Side Chain** draws the side chain under the wave, to line a duck up with a kick on another track. A volume that follows the level is a compressor: use the Compressor tool."),
                    ("Pan", "The Pan lane moves the sound from left to right. **Pan Law**: Balance lowers one side and raises the other by 3, 4.5, 6 or 0 dB; Combined moves both channels together so hard-panned sounds don't vanish. **Pan/Haas** blends level panning with Haas panning (a short delay on the far side, up to **Haas Range**, 2 ms by default). Check Haas in mono: it can comb."),
                    ("Width", "The Width lane changes only the side signal: from mono at the bottom, through the original width in the middle, to twice as wide at the top. Mono compatibility is never touched. **Gain** balances the loudness change."),
                ]),
                ("p", ["Pan and Width show a vectorscope of the output: a vertical line is mono, dots outside the 90-degree wedge are out of phase."]),
            ],
        },
        {
            "title": "Echo",
            "lead": "A shaped stereo delay.",
            "blocks": [
                ("img", {"image": "soundsculptor_echo.png", "crop": SETTINGS, "max_height": 1.6}),
                ("kv", [
                    ("Send lane", "What goes into the delay: send only the last beat of a bar for dub throws, or only the ends of phrases."),
                    ("Feedback lane", "How much comes back around, up to 97 %: let the repeats build, then cut them."),
                    ("Sync / Time", "A note value at the song's tempo (1/64 to 2/1, triplet and dotted), or a time up to 2 s. Changing the time glides like tape."),
                    ("Ping-Pong", "The repeats bounce between left and right."),
                    ("Low Cut, High Cut", "Filters in the feedback: every repeat gets thinner or darker."),
                    ("Dry, Wet", "Set apart, like the Reverb."),
                ]),
            ],
        },
        {
            "title": "Compressor",
            "lead": "A compressor per band, with a filtered or side chain detector.",
            "blocks": [
                ("img", {"image": "soundsculptor_comp.png", "crop": MAIN, "max_height": 3.0}),
                ("kv", [
                    ("Threshold", "-60 to 0 dB: the level above which it works."),
                    ("Ratio", "1:1 to 100:1. 2:1 is natural, high ratios limit."),
                    ("Attack", "0.01 to 200 ms. Short catches transients; long lets them through for punch."),
                    ("Hold", "Keeps the reduction up to 500 ms before releasing."),
                    ("Release", "50 ms to 2 s; **Adaptive Rel** releases transients faster, with less pumping."),
                    ("Makeup", "Gain after compression; **Auto Makeup** adds what the threshold and ratio take away, so comparisons stay fair."),
                    ("Detector", "Band: hears its own band. Free: hears a range you set (5 to 9 kHz for de-essing; around 200 Hz to compress on the snare). Side Chain: hears another track. Solo: hear what it hears."),
                    ("Mix", "Parallel compression."),
                ]),
                ("p", ["The meter shows the gain reduction; the display shows the level before (gray) and after (colored) over a bar. Split the module into bands for multiband compression: each band has its own controls and detector."]),
            ],
        },
        {
            "title": "Scope",
            "lead": "An oscilloscope anywhere in the chain.",
            "blocks": [
                ("img", {"image": "soundsculptor_scope.png", "crop": MAIN, "max_height": 3.0}),
                ("p", [
                    "Put the Scope after any module to see the signal at that point. It doesn't change the sound. The length sets the time across the display, and it can follow the song (Sync), restart on MIDI notes, or on transients (Audio).",
                    "**Left**, **Right**, **Both** (overlaid) or **Split** (one above the other). **Zoom** scales it vertically for quiet signals; **Show SC** adds the side chain; **Freeze** holds the picture. Red marks at the top and bottom show where the signal goes above 0 dB.",
                ]),
            ],
        },
        {
            "title": "Automation and Latency",
            "lead": "What the host sees.",
            "blocks": [
                ("p", [
                    "Every module has these host parameters, named after the module: **On**; and per band, **Mix**, each lane's control (the knob on the lane tile) and each lane's **Wave** (the palette wave it plays). Then the module's settings (Filter Type, Drive Style, Reverb Decay and so on), the Compressor's controls per band, **Master Mix** and **Bypass**. The drawn waves, LFO timing, envelopes, bands and the chain are part of the preset and the project, not parameters.",
                    "Latency depends on the chain: Pitch adds 30 to 105 ms in Complex, Vocals and Drums (none in Vintage); Drive adds under 1 ms; any module on the Audio trigger adds 10 ms of look-ahead. The help bar shows the total; hosts compensate for it automatically.",
                ]),
            ],
        },
    ],
    "presets_lead": ["Presets hold the whole setup: the chain, every wave, timing, envelope, band and palette slot, and all the controls."],
    "presets_count": "{name} comes with {total} factory presets in seven folders, from side chain pumping to sound design.",
    "tips": [
        ("Pump only the bass", ["Volume with a low band around 150 Hz: draw the duck in the low band only, and the kick punches through while the top keeps its groove."]),
        ("Stutter, then filter", ["Order matters: Time then Filter gives a filtered stutter, Filter then Time a stuttered filter sweep. Drag the tiles to hear both."]),
        ("Duck the reverb", ["Reverb with its Volume lane's envelope on Duck: the tail blooms between the vocal phrases."]),
        ("Live wave switching", ["Store a few patterns in the palette, turn on MIDI Switch and play C# to A on a keyboard: a performance tool for gates, stutters and filters."]),
        ("Keep transients", ["Trigger Volume or Time from Audio and use 1-Shot: the effect starts exactly on every hit, whatever the timing of the part."]),
        ("Audio-rate tricks", ["Hertz mode above 50 Hz turns waves into tones: Volume becomes a ring modulator, Filter and Flow a metallic voice."]),
    ],
    "toolbar_title": "Top Bar, Presets and Files",
    "toolbar_intro": ["The top bar holds undo and A/B, the presets, Master Mix, Bypass, the main menu and the quick guide."],
    "toolbar_crop": HEADER,
    "toolbar_rows": [
        ("Undo / Redo", "Many steps", "Steps back and forward through every change: wave edits, controls, the chain, preset loads."),
        ("A/B", "A or B", "Keeps two complete setups and switches between them."),
        ("< and >", "Presets", "The previous or next preset."),
        ("Preset name", "Click", "The preset browser: search, folders, Save As, Save, Delete, Init, Save as Default, Open Folder and Restore Factory."),
        ("Master Mix", "0 to 100 %", "Scales every band's Mix in every module."),
        ("Bypass", "On / off", "The untouched input, switched smoothly."),
        ("Light", "Trigger", "Flashes on every transient the audio trigger detects."),
        ("Menu", "Click", "Init (empty chain, every control reset), Reset the selected module (or to a Quick Preset), Save as / Remove Startup Preset, and the User Noise, User Reverb and Presets folders."),
        ("?", "Click", "The wave editing quick guide."),
    ],
    "files_text": [
        "Presets are small, readable files in `Documents\\Audio Crew\\SoundSculptor\\Presets`; each subfolder is a category. Factory presets live in the `Factory` folder and can be restored at any time. **Save as Startup Preset** in the menu makes every new instance start with the current setup.",
        "Your own noises and impulse responses go in `User Noises` and `User Reverbs` next to it (WAV files, one level of subfolders). Favorite waves are kept in `Favorites.json`, and the snap and oscilloscope settings in `Settings.json`, so they're the same in every project.",
    ],
    "controls_rows": [
        ("Drag up or down", "Turns a knob; sliders drag sideways. Hold **Shift** for fine adjustment."),
        ("Mouse wheel", "Nudges the control under the pointer; hold **Shift** for finer steps."),
        ("Double-click", "On a parameter knob: type a value (`4k`, `-6 dB`, `250 ms`, `+7 st`). On other knobs and sliders: back to the default."),
        ("Ctrl + click", "Resets a control to its default."),
        ("Hover", "The help bar says what the control does; over a point in the wave, its position and value."),
    ],
    "controls_extra": ["The window can be resized from its lower-right corner; everything scales. Each instance remembers its size, and new instances open at the size you last chose."],
    "specs": [
        ("Formats", "VST3 and CLAP, 64-bit, Windows."),
        ("Channels", "Stereo or mono, with a side chain input; MIDI in and out."),
        ("Modules", "12 effects and 2 tools, up to 3 bands each."),
        ("LFO", "1/128 to 32 bars (straight, triplet, dotted), 0.02 Hz to 5.24 kHz, or the MIDI note's pitch."),
        ("Content", "34 noises and 38 impulse responses; WAV import for both."),
        ("Latency", "None, up to about 115 ms depending on the chain (see Automation and Latency)."),
        ("CPU", "A module takes 0.2 to 1.3 % of one core at 48 kHz (Reverb the most); all 14 at once about 7 %, or 20 % with three bands each."),
    ],
}
