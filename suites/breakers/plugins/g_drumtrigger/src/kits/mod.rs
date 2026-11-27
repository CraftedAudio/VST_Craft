//! Get Kits: free drum kits installed into the sample library with one click.
//!
//! Nothing is bundled with the plugin. Each kit is downloaded from its publisher, then
//! converted into folders G-DrumTrigger loads directly: `<library>/<kit>/<drum>/` holding one
//! WAV file per hit (velocity layers and round robins are worked out by the loader as for any
//! folder). Kits recorded with several microphones get two versions of each drum, as
//! articulations: **Close** (the drum's own mics) and **Mix** (close mics, overheads and room).
//!
//! The kit folder holds `Credits.txt` (the license and the credit line it asks for) and a
//! hidden `.gdt-kit.json` marking it as an installed kit. Archives are downloaded into
//! `<library>/.downloads` and resumed after a broken connection; they're deleted once the kit
//! is installed unless the user keeps them.

pub mod archive;
pub mod audio;
mod convert;
pub mod download;
mod drumgizmo;
pub mod presets;
mod sfz;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub const CANCELLED: &str = "Cancelled";
/// The hidden file that marks an installed kit folder.
pub const MARKER: &str = ".gdt-kit.json";
pub const DOWNLOADS: &str = ".downloads";
const INSTALLING: &str = ".installing";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recipe {
    DrumGizmo,
    NakedDrums,
    Virtuosity,
    BigRusty,
    SmDrums,
    OpenSource,
    Avl,
    Salamander,
    GrooveMidi,
}

pub struct Download {
    /// The name it's saved under in `.downloads`.
    pub file: &'static str,
    pub url: &'static str,
    /// Bytes (0 when the server doesn't say in advance).
    pub size: u64,
}

pub struct Kit {
    pub id: &'static str,
    pub name: &'static str,
    pub publisher: &'static str,
    pub version: &'static str,
    pub style: &'static str,
    pub description: &'static str,
    pub license: &'static str,
    pub license_url: &'static str,
    pub homepage: &'static str,
    /// What the license asks you to credit (or a courtesy line).
    pub credit: &'static str,
    pub downloads: &'static [Download],
    /// About how large the download is, and the installed kit (bytes).
    pub download_bytes: u64,
    pub installed_bytes: u64,
    /// The folder created in the library.
    pub folder: &'static str,
    pub recipe: Recipe,
}

impl Kit {
    /// Where the kit goes: the library, or (MIDI grooves) the plugin's documents folder.
    pub fn target(&self, library: &Path) -> Option<PathBuf> {
        match self.recipe {
            Recipe::GrooveMidi => crate::PLUGIN.dir().map(|d| d.join("Grooves").join(self.folder)),
            _ => Some(library.join(self.folder)),
        }
    }

    /// The installed version, when the kit is installed.
    pub fn installed(&self, library: &Path) -> Option<String> {
        let t = self.target(library)?;
        let text = std::fs::read_to_string(t.join(MARKER)).ok()?;
        let v: serde_json::Value = serde_json::from_str(&text).ok()?;
        Some(v.get("version").and_then(|v| v.as_str()).unwrap_or("").to_owned())
    }

    pub fn is_samples(&self) -> bool {
        self.recipe != Recipe::GrooveMidi
    }
}

const GB: u64 = 1_000_000_000;
const MB: u64 = 1_000_000;

pub static CATALOG: &[Kit] = &[
    Kit {
        id: "drskit",
        name: "DRSKit",
        publisher: "DrumGizmo",
        version: "2.1",
        style: "Rock, jazz",
        description: "A full acoustic kit recorded with 13 microphones: kick, snare with rim, rest and brushes, three toms, hi-hat in many articulations, ride and two crashes.",
        license: "CC BY 4.0",
        license_url: "https://creativecommons.org/licenses/by/4.0/",
        homepage: "https://drumgizmo.org/wiki/doku.php?id=kits:drskit",
        credit: "Drum samples: DRSKit by DrumGizmo.org, licensed CC BY 4.0. Credit it wherever the other performers are credited.",
        downloads: &[Download { file: "drskit.zip", url: "https://drumgizmo.org/kits/DRSKit/DRSKit2_1.zip", size: 2_803_397_710 }],
        download_bytes: 2_803_397_710,
        installed_bytes: 800 * MB,
        folder: "DRSKit",
        recipe: Recipe::DrumGizmo,
    },
    Kit {
        id: "muldjordkit",
        name: "MuldjordKit",
        publisher: "DrumGizmo",
        version: "3",
        style: "Rock",
        description: "A rock kit recorded with 16 microphones: two kick mics, snare top and bottom, four toms, open and closed hi-hat, two rides, two crashes and a china.",
        license: "CC BY 4.0",
        license_url: "https://creativecommons.org/licenses/by/4.0/",
        homepage: "https://drumgizmo.org/wiki/doku.php?id=kits:muldjordkit",
        credit: "Drum samples provided by DrumGizmo.org (MuldjordKit, CC BY 4.0). The kit's authors ask for this line in album credits.",
        downloads: &[Download { file: "muldjordkit.zip", url: "https://drumgizmo.org/kits/MuldjordKit/MuldjordKit3.zip", size: 2_536_576_789 }],
        download_bytes: 2_536_576_789,
        installed_bytes: 750 * MB,
        folder: "MuldjordKit",
        recipe: Recipe::DrumGizmo,
    },
    Kit {
        id: "crocellkit",
        name: "CrocellKit",
        publisher: "DrumGizmo",
        version: "1.1",
        style: "Metal, rock",
        description: "A big metal and rock kit with 15 microphones: two kick mics, snare with rimshots, four toms, hi-hat with pedal, ride, crashes and chinas, up to 99 hits per drum.",
        license: "CC BY 4.0",
        license_url: "https://creativecommons.org/licenses/by/4.0/",
        homepage: "https://drumgizmo.org/wiki/doku.php?id=kits:crocellkit",
        credit: "Drum samples: CrocellKit by DrumGizmo.org, licensed CC BY 4.0.",
        downloads: &[Download { file: "crocellkit.zip", url: "https://drumgizmo.org/kits/CrocellKit/CrocellKit1_1.zip", size: 5_646_502_341 }],
        download_bytes: 5_646_502_341,
        installed_bytes: 1_700 * MB,
        folder: "CrocellKit",
        recipe: Recipe::DrumGizmo,
    },
    Kit {
        id: "naked-drums",
        name: "Naked Drums",
        publisher: "Wilkinson Audio",
        version: "2016",
        style: "Metal, hard rock",
        description: "A punchy kit with direct, overhead and room mics: kick, two snares with sidestick, five toms, hi-hat, ride, crashes, splashes and chinas.",
        license: "CC BY 4.0",
        license_url: "https://creativecommons.org/licenses/by/4.0/",
        homepage: "https://github.com/sfzinstruments/WilkinsonAudio.NakedDrums",
        credit: "Drum samples: Naked Drums by Wilkinson Audio, licensed CC BY 4.0.",
        downloads: &[Download { file: "naked-drums.zip", url: "https://github.com/sfzinstruments/WilkinsonAudio.NakedDrums/archive/refs/heads/master.zip", size: 0 }],
        download_bytes: 1_300 * MB,
        installed_bytes: 1_100 * MB,
        folder: "Naked Drums",
        recipe: Recipe::NakedDrums,
    },
    Kit {
        id: "virtuosity-drums",
        name: "Virtuosity Drums",
        publisher: "Versilian Studios",
        version: "0.925",
        style: "Jazz",
        description: "A contemporary jazz kit played with sticks: kick, snare with snares on and off, two toms, hi-hat, ride, flat ride and crash.",
        license: "CC0 (public domain)",
        license_url: "https://creativecommons.org/publicdomain/zero/1.0/",
        homepage: "https://versilian-studios.com/virtuosity-drums/",
        credit: "No credit is required. Courtesy line: Virtuosity Drums by Versilian Studios.",
        downloads: &[Download { file: "virtuosity-drums.zip", url: "https://github.com/sfzinstruments/virtuosity_drums/releases/download/v0.925/Virtuosity_Drums_v0.925.zip", size: 1_227_151_376 }],
        download_bytes: 1_227_151_376,
        installed_bytes: 1_200 * MB,
        folder: "Virtuosity Drums",
        recipe: Recipe::Virtuosity,
    },
    Kit {
        id: "big-rusty-drums",
        name: "Big Rusty Drums",
        publisher: "Karoryfer Samples",
        version: "1.100",
        style: "Vintage, rock",
        description: "An oversized vintage kit from 1980s Poland: 24-inch kick, snare with many strokes, four toms, hi-hat, rides, crashes and a china, with sticks, brushes and mallets.",
        license: "CC0 (public domain)",
        license_url: "https://creativecommons.org/publicdomain/zero/1.0/",
        homepage: "https://shop.karoryfer.com/pages/free-big-rusty-drums",
        credit: "No credit is required. Courtesy line: Big Rusty Drums by Karoryfer Samples.",
        downloads: &[Download { file: "big-rusty-drums.zip", url: "https://github.com/sfzinstruments/karoryfer.big-rusty-drums/releases/download/v1.100/Big_Rusty_Drums_1100.zip", size: 619_600_370 }],
        download_bytes: 619_600_370,
        installed_bytes: 3_400 * MB,
        folder: "Big Rusty Drums",
        recipe: Recipe::BigRusty,
    },
    Kit {
        id: "sm-drums",
        name: "SM Drums",
        publisher: "Scott McLean, Tod Stillwell, Suleiman Ali",
        version: "1.2",
        style: "Rock, pop",
        description: "A large stereo-mixed kit: kick, several snares with rimshots and sidestick, toms, hi-hats, ride and crash, with many velocity layers.",
        license: "Free to use in your music",
        license_url: "https://sfzinstruments.github.io/drums/sm_drums/",
        homepage: "https://sfzinstruments.github.io/drums/sm_drums/",
        credit: "Free to use in your productions (listed as public domain; the download has no license text). Courtesy line: SM Drums by Scott McLean, Tod Stillwell and Suleiman Ali.",
        downloads: &[Download { file: "sm-drums.zip", url: "https://drive.usercontent.google.com/download?id=1DHs_jQyNGfls6j3mvyO9F8DpK8vkySLa&export=download&confirm=t", size: 2_409_313_871 }],
        download_bytes: 2_409_313_871,
        installed_bytes: 3_600 * MB,
        folder: "SM Drums",
        recipe: Recipe::SmDrums,
    },
    Kit {
        id: "open-source-drumkit",
        name: "The Open Source Drum Kit",
        publisher: "Real Music Media",
        version: "1.0",
        style: "Acoustic",
        description: "Kick, snare, rimshot, sidestick, toms, hi-hat (closed, half-closed, half-open, foot), ride, crash and a gong.",
        license: "Public domain",
        license_url: "https://github.com/crabacus/the-open-source-drumkit",
        homepage: "https://github.com/crabacus/the-open-source-drumkit",
        credit: "Released into the public domain by Real Music Media; no credit is required.",
        downloads: &[Download { file: "open-source-drumkit.zip", url: "https://github.com/crabacus/the-open-source-drumkit/archive/refs/heads/master.zip", size: 0 }],
        download_bytes: 530 * MB,
        installed_bytes: 660 * MB,
        folder: "The Open Source Drum Kit",
        recipe: Recipe::OpenSource,
    },
    Kit {
        id: "avl-drumkits",
        name: "AVL Drumkits",
        publisher: "Glen MacArthur (AV Linux)",
        version: "2023",
        style: "Rock, jazz, percussion",
        description: "Five small kits: Black Pearl and Red Zeppelin (rock), Blonde Bop and Blonde Bop HR (jazz) and Buskman's Holiday (hand percussion), five velocity layers each.",
        license: "CC BY-SA 3.0",
        license_url: "https://creativecommons.org/licenses/by-sa/3.0/",
        homepage: "https://www.bandshed.net/avldrumkits/",
        credit: "AVL Drumkits by Glen MacArthur, CC BY-SA 3.0. Music made with them needs no credit; credit is only needed if you share changed samples.",
        downloads: &[
            Download { file: "avl-black-pearl.zip", url: "https://www.bandshed.net/sounds/AVLDrumkits_SFZ/BLACK_PEARL_2023_repack.zip", size: 14_176_289 },
            Download { file: "avl-red-zeppelin.zip", url: "https://www.bandshed.net/sounds/AVLDrumkits_SFZ/RED_ZEPPELIN_2023_repack.zip", size: 17_853_157 },
            Download { file: "avl-blonde-bop.zip", url: "https://www.bandshed.net/sounds/AVLDrumkits_SFZ/BLONDE_BOP_SFZ.zip", size: 18_894_879 },
            Download { file: "avl-blonde-bop-hr.zip", url: "https://www.bandshed.net/sounds/AVLDrumkits_SFZ/BLONDE_BOP_HR_SFZ.zip", size: 16_892_964 },
            Download { file: "avl-buskmans-holiday.zip", url: "https://www.bandshed.net/sounds/AVLDrumkits_SFZ/BUSKMANS_HOLIDAY_SFZ.zip", size: 21_738_818 },
        ],
        download_bytes: 90 * MB,
        installed_bytes: 150 * MB,
        folder: "AVL Drumkits",
        recipe: Recipe::Avl,
    },
    Kit {
        id: "salamander",
        name: "Salamander Drumkit",
        publisher: "Alexander Holm",
        version: "2012",
        style: "Rock, pop",
        description: "A complete kit recorded in stereo overheads: kick, snare (on and off, rimshot, stick), toms, hi-hat in five positions, rides, crashes, cowbell and more.",
        license: "CC BY-SA 3.0",
        license_url: "https://creativecommons.org/licenses/by-sa/3.0/",
        homepage: "https://archive.org/details/SalamanderDrumkit",
        credit: "Salamander Drumkit by Alexander Holm, CC BY-SA 3.0.",
        downloads: &[Download { file: "salamander.tar.bz2", url: "https://archive.org/download/SalamanderDrumkit/salamanderDrumkit.tar.bz2", size: 387_611_727 }],
        download_bytes: 387_611_727,
        installed_bytes: 500 * MB,
        folder: "Salamander Drumkit",
        recipe: Recipe::Salamander,
    },
    Kit {
        id: "groove-midi",
        name: "Groove MIDI Dataset",
        publisher: "Google Magenta",
        version: "1.0.0",
        style: "MIDI grooves",
        description: "Not samples: 1,150 MIDI files of real drummers' grooves and fills (13.6 hours, many styles), to drag into the host and play through a drum track.",
        license: "CC BY 4.0",
        license_url: "https://creativecommons.org/licenses/by/4.0/",
        homepage: "https://magenta.tensorflow.org/datasets/groove",
        credit: "Groove MIDI Dataset by Google LLC, licensed CC BY 4.0.",
        downloads: &[Download { file: "groove-midi.zip", url: "https://storage.googleapis.com/magentadata/datasets/groove/groove-v1.0.0-midionly.zip", size: 3_260_318 }],
        download_bytes: 3_260_318,
        installed_bytes: 4 * MB,
        folder: "Groove MIDI Dataset",
        recipe: Recipe::GrooveMidi,
    },
];

pub fn kit(id: &str) -> Option<&'static Kit> {
    CATALOG.iter().find(|k| k.id == id)
}

/// "2.8 GB", "620 MB".
pub fn size_text(bytes: u64) -> String {
    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else {
        format!("{} MB", (bytes as f64 / MB as f64).round().max(1.0))
    }
}

// ---------------------------------------------------------------------------------------------
// Installing

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Stage {
    Queued = 0,
    Downloading = 1,
    Unpacking = 2,
    Converting = 3,
    Done = 4,
    Failed = 5,
    Cancelled = 6,
}

impl Stage {
    fn from(v: u8) -> Self {
        match v {
            1 => Stage::Downloading,
            2 => Stage::Unpacking,
            3 => Stage::Converting,
            4 => Stage::Done,
            5 => Stage::Failed,
            6 => Stage::Cancelled,
            _ => Stage::Queued,
        }
    }

    pub fn running(self) -> bool {
        matches!(self, Stage::Queued | Stage::Downloading | Stage::Unpacking | Stage::Converting)
    }
}

/// An install's progress, shared with the window.
#[derive(Default)]
pub struct Progress {
    stage: AtomicU8,
    pub done: AtomicU64,
    pub total: AtomicU64,
    /// Download speed (bytes per second, smoothed), 0 until known.
    pub rate: AtomicU64,
    pub cancel: AtomicBool,
    pub message: Mutex<String>,
}

impl Progress {
    pub fn stage(&self) -> Stage {
        Stage::from(self.stage.load(Ordering::Acquire))
    }

    fn set_stage(&self, s: Stage) {
        self.done.store(0, Ordering::Relaxed);
        self.total.store(0, Ordering::Relaxed);
        self.stage.store(s as u8, Ordering::Release);
    }

    pub fn fraction(&self) -> f32 {
        let t = self.total.load(Ordering::Relaxed);
        if t == 0 {
            0.0
        } else {
            (self.done.load(Ordering::Relaxed) as f64 / t as f64).clamp(0.0, 1.0) as f32
        }
    }

    pub fn message(&self) -> String {
        self.message.lock().map(|m| m.clone()).unwrap_or_default()
    }

    fn say(&self, m: impl Into<String>) {
        if let Ok(mut g) = self.message.lock() {
            *g = m.into();
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

struct Job {
    id: &'static str,
    library: PathBuf,
    keep_download: bool,
    /// Write a preset per drum once installed.
    make_presets: bool,
    progress: Arc<Progress>,
}

#[derive(Default)]
pub struct Manager {
    jobs: Mutex<Vec<(&'static str, Arc<Progress>)>>,
    queue: Mutex<VecDeque<Job>>,
    working: AtomicBool,
    /// Counts finished installs (windows refresh their browser when it changes).
    pub finished: AtomicU64,
}

pub fn manager() -> &'static Manager {
    static M: OnceLock<Manager> = OnceLock::new();
    M.get_or_init(Manager::default)
}

impl Manager {
    /// The latest install of a kit in this session (running or finished).
    pub fn job(&self, id: &str) -> Option<Arc<Progress>> {
        self.jobs.lock().ok()?.iter().rev().find(|(i, _)| *i == id).map(|(_, p)| p.clone())
    }

    /// Asks a queued or running install to stop.
    pub fn cancel(&self, id: &str) {
        if let Some(p) = self.job(id) {
            p.cancel.store(true, Ordering::Release);
        }
    }

    /// Whether any install is queued or running.
    pub fn busy(&self) -> bool {
        self.jobs.lock().map(|j| j.iter().any(|(_, p)| p.stage().running())).unwrap_or(false)
    }

    /// Queues a kit's install (one at a time, in order).
    pub fn install(&'static self, kit: &'static Kit, library: PathBuf, keep_download: bool, make_presets: bool) -> Arc<Progress> {
        if let Some(p) = self.job(kit.id).filter(|p| p.stage().running()) {
            return p;
        }
        let progress = Arc::new(Progress::default());
        progress.say("Waiting for the install before it");
        if let Ok(mut j) = self.jobs.lock() {
            j.push((kit.id, progress.clone()));
        }
        if let Ok(mut q) = self.queue.lock() {
            q.push_back(Job { id: kit.id, library, keep_download, make_presets, progress: progress.clone() });
        }
        if !self.working.swap(true, Ordering::AcqRel) {
            let spawned = std::thread::Builder::new().name("gdt-kits".into()).spawn(move || self.work());
            if spawned.is_err() {
                self.working.store(false, Ordering::Release);
            }
        }
        progress
    }

    fn work(&self) {
        loop {
            let job = self.queue.lock().ok().and_then(|mut q| q.pop_front());
            let Some(job) = job else {
                self.working.store(false, Ordering::Release);
                // A job queued while stopping: pick it up
                if self.queue.lock().map(|q| q.is_empty()).unwrap_or(true) || self.working.swap(true, Ordering::AcqRel) {
                    return;
                }
                continue;
            };
            let Some(kit) = kit(job.id) else { continue };
            let p = &job.progress;
            if p.cancelled() {
                p.set_stage(Stage::Cancelled);
                p.say(CANCELLED);
                continue;
            }
            match install(kit, &job.library, job.keep_download, p) {
                Ok(mut summary) => {
                    if job.make_presets && kit.is_samples() {
                        if let Some(dir) = kit.target(&job.library) {
                            match presets::make(kit, &dir) {
                                Ok(n) => summary.push_str(&format!(", and {n} presets (Presets > User > Kits)")),
                                Err(e) => summary.push_str(&format!(" (presets weren't made: {e})")),
                            }
                        }
                    }
                    p.set_stage(Stage::Done);
                    p.say(summary);
                    self.finished.fetch_add(1, Ordering::AcqRel);
                }
                Err(e) if e == CANCELLED || p.cancelled() => {
                    p.set_stage(Stage::Cancelled);
                    p.say("Cancelled. The part already downloaded is kept, and the next install carries on from it.");
                }
                Err(e) => {
                    p.set_stage(Stage::Failed);
                    p.say(e);
                }
            }
        }
    }
}

/// What a converter works with.
pub struct Ctx<'a> {
    pub archive: archive::Archive,
    /// The kit's folder being built.
    pub out: PathBuf,
    progress: &'a Progress,
    /// Hits written.
    pub hits: usize,
    /// Files that couldn't be read (left out).
    pub skipped: Vec<String>,
}

impl Ctx<'_> {
    pub fn check(&self) -> Result<(), String> {
        if self.progress.cancelled() {
            Err(CANCELLED.into())
        } else {
            Ok(())
        }
    }

    pub fn set_total(&self, n: usize) {
        self.progress.total.store(n as u64, Ordering::Relaxed);
    }

    pub fn step(&self) {
        self.progress.done.fetch_add(1, Ordering::Relaxed);
    }

    pub fn say(&self, m: impl Into<String>) {
        self.progress.say(m);
    }
}

/// Free bytes on the drive holding `path`.
pub fn free_space(path: &Path) -> Option<u64> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let mut p = path.to_path_buf();
        while !p.exists() {
            p = p.parent()?.to_path_buf();
        }
        let wide: Vec<u16> = p.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let mut free = 0u64;
        // SAFETY: a valid null-terminated path and an out pointer to a local
        let ok = unsafe { windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(windows::core::PCWSTR(wide.as_ptr()), Some(&mut free), None, None) };
        ok.is_ok().then_some(free)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

fn install(kit: &'static Kit, library: &Path, keep_download: bool, p: &Progress) -> Result<String, String> {
    let target = kit.target(library).ok_or("No documents folder to install into")?;
    let downloads = library.join(DOWNLOADS);
    let work = library.join(INSTALLING);
    // Room for the download and the converted kit (what's already downloaded counts)
    let have: u64 = kit.downloads.iter().filter_map(|d| std::fs::metadata(downloads.join(d.file)).ok()).map(|m| m.len()).sum();
    let need = kit.download_bytes.saturating_sub(have) + kit.installed_bytes + kit.installed_bytes / 5;
    if let Some(free) = free_space(library) {
        if free < need {
            return Err(format!("Not enough free space: {} needs about {} while installing, and the drive has {} free.", kit.name, size_text(need), size_text(free)));
        }
    }

    // Download
    p.set_stage(Stage::Downloading);
    let total: u64 = kit.downloads.iter().map(|d| d.size).sum::<u64>().max(kit.download_bytes);
    let mut before = 0u64;
    // The speed over the last moments: (time, bytes) sampled about twice a second
    let mut sample: Option<(std::time::Instant, u64)> = None;
    for (i, d) in kit.downloads.iter().enumerate() {
        p.say(if kit.downloads.len() > 1 { format!("Downloading {} ({} of {})", kit.name, i + 1, kit.downloads.len()) } else { format!("Downloading {} from {}", kit.name, host(d.url)) });
        let base = before;
        download::fetch(d.url, &downloads.join(d.file), d.size, &|| p.cancelled(), &mut |done, _| {
            let now_done = base + done;
            p.done.store(now_done, Ordering::Relaxed);
            p.total.store(total.max(now_done), Ordering::Relaxed);
            let now = std::time::Instant::now();
            match sample {
                Some((t, b)) if now.duration_since(t).as_secs_f64() >= 0.5 => {
                    let r = now_done.saturating_sub(b) as f64 / now.duration_since(t).as_secs_f64();
                    let old = p.rate.load(Ordering::Relaxed) as f64;
                    let smooth = if old == 0.0 { r } else { old * 0.8 + r * 0.2 };
                    p.rate.store(smooth as u64, Ordering::Relaxed);
                    sample = Some((now, now_done));
                }
                None => sample = Some((now, now_done)),
                _ => {}
            }
        })?;
        before += std::fs::metadata(downloads.join(d.file)).map(|m| m.len()).unwrap_or(d.size);
    }

    // Convert into a work folder, then swap it in
    let staging = work.join(kit.folder);
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| format!("{}: {e}", staging.display()))?;
    let result = convert_all(kit, &downloads, &work, &staging, p);
    let (hits, skipped) = match result {
        Ok(h) => h,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&work);
            return Err(e);
        }
    };
    write_credits(kit, &staging)?;
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(|e| format!("Couldn't replace {}: {e}", target.display()))?;
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if std::fs::rename(&staging, &target).is_err() {
        // Another drive (grooves in Documents): copy instead
        copy_dir(&staging, &target)?;
    }
    let _ = std::fs::remove_dir_all(&work);
    if !keep_download {
        for d in kit.downloads {
            let _ = std::fs::remove_file(downloads.join(d.file));
        }
        let _ = std::fs::remove_dir(&downloads);
    }
    let left_out = match skipped.len() {
        0 => String::new(),
        1 => format!(" (1 damaged file left out: {})", archive::file_name(&skipped[0].replace('\\', "/"))),
        n => format!(" ({n} damaged files left out)"),
    };
    Ok(if kit.is_samples() {
        format!("Installed: {hits} hits{left_out}")
    } else {
        format!("Installed: {hits} MIDI files{left_out}")
    })
}

fn convert_all(kit: &'static Kit, downloads: &Path, work: &Path, out: &Path, p: &Progress) -> Result<(usize, Vec<String>), String> {
    let mut hits = 0;
    let mut skipped = Vec::new();
    for (i, d) in kit.downloads.iter().enumerate() {
        let file = downloads.join(d.file);
        let archive = if d.file.ends_with(".tar.bz2") {
            p.set_stage(Stage::Unpacking);
            p.say(format!("Unpacking {}", kit.name));
            let size = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
            p.total.store(size, Ordering::Relaxed);
            archive::Archive::unpack_tar_bz2(&file, &work.join(format!("{}-unpacked", kit.id)), &|| p.cancelled(), &mut |n| p.done.store(n, Ordering::Relaxed))?
        } else {
            archive::Archive::open_zip(&file)?
        };
        p.set_stage(Stage::Converting);
        p.say(format!("Converting {}{}", kit.name, if kit.downloads.len() > 1 { format!(" ({} of {})", i + 1, kit.downloads.len()) } else { String::new() }));
        let mut ctx = Ctx { archive, out: out.to_path_buf(), progress: p, hits: 0, skipped: Vec::new() };
        match kit.recipe {
            Recipe::DrumGizmo => drumgizmo::convert(&mut ctx)?,
            Recipe::NakedDrums => sfz::naked_drums(&mut ctx)?,
            Recipe::Virtuosity => convert::virtuosity(&mut ctx)?,
            Recipe::BigRusty => convert::big_rusty(&mut ctx)?,
            Recipe::SmDrums => convert::sm_drums(&mut ctx)?,
            Recipe::OpenSource => convert::open_source(&mut ctx)?,
            Recipe::Avl => convert::avl(&mut ctx, d.file)?,
            Recipe::Salamander => convert::salamander(&mut ctx)?,
            Recipe::GrooveMidi => convert::groove_midi(&mut ctx)?,
        }
        hits += ctx.hits;
        skipped.append(&mut ctx.skipped);
    }
    if hits == 0 {
        return Err(format!("{}: nothing usable was found in the download (its layout may have changed).", kit.name));
    }
    Ok((hits, skipped))
}

fn write_credits(kit: &Kit, dir: &Path) -> Result<(), String> {
    let text = format!(
        "{name} {version}\r\nby {publisher}\r\n{homepage}\r\n\r\nLicense: {license}\r\n{license_url}\r\n\r\n{credit}\r\n\r\nInstalled by G-DrumTrigger's Get Kits page from the publisher's download. The\r\nsamples were converted (multi-mic hits mixed, one WAV file per hit); the\r\nsounds themselves are the publisher's.\r\n",
        name = kit.name,
        version = kit.version,
        publisher = kit.publisher,
        homepage = kit.homepage,
        license = kit.license,
        license_url = kit.license_url,
        credit = kit.credit
    );
    std::fs::write(dir.join("Credits.txt"), text).map_err(|e| e.to_string())?;
    let marker = serde_json::json!({ "id": kit.id, "version": kit.version, "name": kit.name, "license": kit.license });
    std::fs::write(dir.join(MARKER), marker.to_string()).map_err(|e| e.to_string())
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for e in std::fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let p = e.path();
        let dest = to.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &dest)?;
        } else {
            std::fs::copy(&p, &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        }
    }
    Ok(())
}

fn host(url: &str) -> &str {
    url.split("//").nth(1).and_then(|r| r.split('/').next()).unwrap_or(url)
}

/// Removes an installed kit, and its presets.
pub fn remove(kit: &Kit, library: &Path) -> Result<(), String> {
    let t = kit.target(library).ok_or("No folder")?;
    presets::remove(kit);
    if t.join(MARKER).exists() {
        std::fs::remove_dir_all(&t).map_err(|e| format!("{}: {e}", t.display()))
    } else {
        Err(format!("{} isn't an installed kit folder", t.display()))
    }
}

/// Folder and file names made safe and readable: "Hihat_closed" -> "Hihat Closed".
pub fn pretty(name: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = name.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let c = if matches!(c, '_' | '-') { ' ' } else { c };
        // Split camel case: "HihatClosed" -> "Hihat Closed"
        if i > 0 && c.is_uppercase() && chars[i - 1].is_lowercase() {
            out.push(' ');
        }
        if !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            out.push(c);
        }
    }
    let words: Vec<String> = out
        .split_whitespace()
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect();
    words.join(" ")
}

/// Writes numbered hits into one folder: `<dir>/hit 001.wav`, ...
pub struct Hits {
    dir: PathBuf,
    n: usize,
    /// The hits written as float (converted or mixed), rewritten by [`Hits::finish`].
    floats: Vec<usize>,
    /// Their loudest sample (mixes of several mics can pass full scale).
    peak: f32,
}

impl Hits {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, n: 0, floats: Vec::new(), peak: 0.0 }
    }

    pub fn write(&mut self, ctx: &mut Ctx, mix: &audio::Mix) -> Result<(), String> {
        if mix.is_silent() {
            return Ok(());
        }
        self.n += 1;
        self.peak = mix.left.iter().chain(mix.right.iter()).fold(self.peak, |m, v| m.max(v.abs()));
        audio::write_wav(&self.dir.join(format!("hit {:03}.wav", self.n)), mix.rate, &mix.left, &mix.right)?;
        self.floats.push(self.n);
        ctx.hits += 1;
        Ok(())
    }

    /// Rewrites the folder's mixed hits as 24-bit files, a quarter smaller. When the mixes went
    /// past full scale they're all turned down by one gain, so they keep their levels against
    /// each other.
    pub fn finish(&self) -> Result<(), String> {
        let g = if self.peak > 0.98 { 0.9 / self.peak } else { 1.0 };
        for &i in &self.floats {
            let p = self.dir.join(format!("hit {i:03}.wav"));
            let Ok(bytes) = std::fs::read(&p) else { continue };
            let a = audio::decode(&bytes, "hit.wav")?;
            let scale = |c: &Vec<f32>| c.iter().map(|v| v * g).collect::<Vec<f32>>();
            let l = scale(&a.channels[0]);
            let r = a.channels.get(1).map(scale).unwrap_or_else(|| l.clone());
            audio::write_wav_as(&p, a.rate, &l, &r, true)?;
        }
        Ok(())
    }

    /// Copies a file that's already a WAV, as it is.
    pub fn copy(&mut self, ctx: &mut Ctx, bytes: &[u8]) -> Result<(), String> {
        self.n += 1;
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        std::fs::write(self.dir.join(format!("hit {:03}.wav", self.n)), bytes).map_err(|e| e.to_string())?;
        ctx.hits += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_readable() {
        assert_eq!(pretty("Hihat_closed_shank"), "Hihat Closed Shank");
        assert_eq!(pretty("HihatClosedNoPedal"), "Hihat Closed No Pedal");
        assert_eq!(pretty("KDrumL"), "KDrum L");
        assert_eq!(pretty("crash_17"), "Crash 17");
    }

    /// Installs real kits: `GDT_KIT_LIB=<library> GDT_KIT_IDS=a,b cargo test ... -- --ignored`.
    /// Archives already in `<library>/.downloads` aren't downloaded again, and are kept.
    #[test]
    #[ignore]
    fn install_real_kits() {
        let lib = PathBuf::from(std::env::var("GDT_KIT_LIB").expect("GDT_KIT_LIB"));
        let ids = std::env::var("GDT_KIT_IDS").unwrap_or_default();
        for id in ids.split(',').filter(|s| !s.is_empty()) {
            let kit = kit(id).unwrap_or_else(|| panic!("no kit {id}"));
            let p = Progress::default();
            let t = std::time::Instant::now();
            let r = install(kit, &lib, true, &p);
            println!("{id}: {r:?} in {:.1} s", t.elapsed().as_secs_f32());
            assert!(r.is_ok(), "{id}: {r:?}");
            assert_eq!(kit.installed(&lib).as_deref(), Some(kit.version));
        }
    }

    /// Converts a local archive with a kit's recipe, skipping the download:
    /// `GDT_KIT_ZIP=<zip> GDT_KIT_IDS=<kit id> GDT_KIT_OUT=<folder>`.
    #[test]
    #[ignore]
    fn convert_local_archive() {
        let zip = PathBuf::from(std::env::var("GDT_KIT_ZIP").expect("GDT_KIT_ZIP"));
        let out = PathBuf::from(std::env::var("GDT_KIT_OUT").expect("GDT_KIT_OUT"));
        let kit = kit(&std::env::var("GDT_KIT_IDS").expect("GDT_KIT_IDS")).unwrap();
        let p = Progress::default();
        let _ = std::fs::remove_dir_all(&out);
        let mut ctx = Ctx { archive: archive::Archive::open_zip(&zip).unwrap(), out: out.clone(), progress: &p, hits: 0, skipped: Vec::new() };
        let t = std::time::Instant::now();
        match kit.recipe {
            Recipe::DrumGizmo => drumgizmo::convert(&mut ctx).unwrap(),
            _ => panic!("add the recipe here"),
        }
        println!("{}: {} hits, {} skipped, {:.1} s", kit.id, ctx.hits, ctx.skipped.len(), t.elapsed().as_secs_f32());
        assert!(ctx.hits > 0);
    }

    /// Downloads and installs the small AVL kits through the manager (needs the internet).
    #[test]
    #[ignore]
    fn download_through_the_manager() {
        let lib = std::env::temp_dir().join(format!("gdt_kits_{}", std::process::id()));
        let kit = kit("avl-drumkits").unwrap();
        let p = manager().install(kit, lib.clone(), false, true);
        let t = std::time::Instant::now();
        let mut last = Stage::Queued;
        while p.stage().running() {
            if p.stage() != last {
                last = p.stage();
                println!("{:.1} s: {last:?} {}", t.elapsed().as_secs_f32(), p.message());
            }
            assert!(t.elapsed().as_secs() < 300, "too slow");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        println!("{:?}: {}", p.stage(), p.message());
        assert_eq!(p.stage(), Stage::Done);
        assert_eq!(kit.installed(&lib).as_deref(), Some(kit.version));
        // The downloads were removed
        assert!(!lib.join(DOWNLOADS).exists());
        assert!(!lib.join(INSTALLING).exists());
        // A preset per drum, pointing at the installed samples
        let pdir = presets::dir(kit).unwrap();
        let mut files = Vec::new();
        fn walk(d: &Path, out: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                if e.path().is_dir() {
                    walk(&e.path(), out);
                } else {
                    out.push(e.path());
                }
            }
        }
        walk(&pdir, &mut files);
        println!("{} presets, e.g. {}", files.len(), files[0].display());
        assert!(files.len() > 100);
        let pf = crate::presets::load_file(&files[0], None).unwrap();
        let crate::model::Source::Folder { path } = &pf.channel.slots[0].source else { panic!("not a folder") };
        assert!(Path::new(path).starts_with(&lib), "{path}");
        assert!(crate::library::load_folder(Path::new(path)).is_ok());
        // Removing the kit removes its presets
        remove(kit, &lib).unwrap();
        assert!(!pdir.exists());
        assert!(kit.installed(&lib).is_none());
        // A cancelled install stops and keeps nothing half-made
        let p = manager().install(kit, lib.join("other"), false, false);
        manager().cancel(kit.id);
        while p.stage().running() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(p.stage(), Stage::Cancelled);
        assert!(kit.installed(&lib.join("other")).is_none());
        let _ = std::fs::remove_dir_all(&lib);
    }

    /// A download stopped partway carries on from where it was (needs the internet, and a
    /// complete copy in `GDT_KIT_LIB/.downloads` to compare with).
    #[test]
    #[ignore]
    fn downloads_resume() {
        let lib = PathBuf::from(std::env::var("GDT_KIT_LIB").expect("GDT_KIT_LIB"));
        let k = kit("big-rusty-drums").unwrap();
        let d = &k.downloads[0];
        let dest = std::env::temp_dir().join(format!("gdt_resume_{}.zip", std::process::id()));
        let stop = AtomicBool::new(false);
        let r = download::fetch(d.url, &dest, d.size, &|| stop.load(Ordering::Relaxed), &mut |done, _| {
            if done > 80_000_000 {
                stop.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!(r, Err(CANCELLED.to_owned()));
        let part = dest.with_extension("zip.part");
        let had = std::fs::metadata(&part).unwrap().len();
        println!("stopped at {had}");
        let mut first = None;
        download::fetch(d.url, &dest, d.size, &|| false, &mut |done, _| {
            first.get_or_insert(done);
        })
        .unwrap();
        assert!(first.unwrap() >= had, "started over instead of resuming");
        let a = std::fs::read(&dest).unwrap();
        let b = std::fs::read(lib.join(DOWNLOADS).join(d.file)).unwrap();
        assert!(a == b, "the resumed file differs");
        let _ = std::fs::remove_file(&dest);
    }

    /// Loads every installed instrument folder with the plugin's loader and prints a summary.
    #[test]
    #[ignore]
    fn load_installed_kits() {
        let lib = PathBuf::from(std::env::var("GDT_KIT_LIB").expect("GDT_KIT_LIB"));
        let only = std::env::var("GDT_KIT_IDS").unwrap_or_default();
        for k in CATALOG.iter().filter(|k| k.is_samples() && (only.is_empty() || only.split(',').any(|i| i == k.id))) {
            let Some(root) = k.target(&lib).filter(|t| t.exists()) else { continue };
            // Instrument folders: those holding WAV files (or Close/Mix folders of them)
            let mut dirs = Vec::new();
            fn walk(d: &Path, out: &mut Vec<PathBuf>) {
                let Ok(rd) = std::fs::read_dir(d) else { return };
                let mut subs = Vec::new();
                let mut wavs = false;
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        subs.push(p);
                    } else if crate::library::is_wav(&p) {
                        wavs = true;
                    }
                }
                let close_mix = subs.iter().any(|s| s.file_name().is_some_and(|n| n == "Close"));
                if wavs || close_mix {
                    out.push(d.to_path_buf());
                } else {
                    for s in subs {
                        walk(&s, out);
                    }
                }
            }
            walk(&root, &mut dirs);
            let mut ok = 0;
            for d in &dirs {
                match crate::library::load_folder(d) {
                    Ok(inst) => {
                        ok += 1;
                        if ok <= 3 || d.to_string_lossy().contains("Snare") && ok <= 40 {
                            let a: Vec<String> = inst
                                .articulations
                                .iter()
                                .map(|a| {
                                    let peak = a.layers.iter().flat_map(|l| l.takes.iter()).map(|s| s.left.iter().fold(0.0f32, |m, v| m.max(v.abs()))).fold(0.0f32, f32::max);
                                    format!("{} {}L/{}RR peak {:.2}", a.name, a.layers.len(), a.layers.iter().map(|l| l.takes.len()).max().unwrap_or(0), peak)
                                })
                                .collect();
                            println!("  {}: {}", d.strip_prefix(&lib).unwrap_or(d).display(), a.join(" | "));
                        }
                    }
                    Err(e) => println!("  FAILED {}: {e}", d.display()),
                }
            }
            println!("{}: {ok} of {} instruments load", k.name, dirs.len());
            assert_eq!(ok, dirs.len());
        }
    }

    #[test]
    fn the_catalog_is_consistent() {
        let mut ids = std::collections::HashSet::new();
        for k in CATALOG {
            assert!(ids.insert(k.id), "{} twice", k.id);
            assert!(!k.downloads.is_empty());
            assert!(k.downloads.iter().all(|d| d.url.starts_with("https://")));
        }
    }
}
