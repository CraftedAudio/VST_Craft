//! [egui](https://github.com/emilk/egui) editor support for nice-plug.
//!
//! TODO: Proper usage example, for now check out the gain_gui example

// See the comment in the main `nice-plug` crate
#![allow(clippy::type_complexity)]

use crossbeam::atomic::AtomicCell;
use egui_baseview::baseview::WindowSize;
use nice_plug_core::context::gui::GuiContext;
use nice_plug_core::editor::dpi::{LogicalSize, PhysicalSize, Size};
use nice_plug_core::plugin::TrackInfo;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

#[cfg(not(any(feature = "opengl", feature = "wgpu")))]
compile_error!("There's currently no software rendering support for egui");

/// Re-export for convenience.
pub use egui_baseview::*;

#[cfg(all(feature = "opengl", not(feature = "wgpu")))]
pub use baseview::gl::{GlConfig, Profile};

pub use crate::editor::{EguiEditor, EguiEditorHandle, EguiNiceSettings};

mod editor;
pub mod resizable_window;
pub mod widgets;

/// Create an [`Editor`](nice_plug_core::editor::Editor) instance using an [`egui`] GUI. Using the
/// user state parameter is optional, but it can be useful for keeping track of some temporary
/// GUI-only settings. See the `nice-plug_gain_egui` example for more information on how to use this.
/// The [`EguiEditorState`] passed to this function contains the GUI's intitial size, and this is kept in
/// sync whenever the GUI gets resized. You can also use this to know if the GUI is open, so you can
/// avoid performing potentially expensive calculations while the GUI is not open.
///
/// See [`EguiEditorState::from_size()`].
pub fn create_egui_editor<A: NiceEguiApp>(
    egui_state: Arc<EguiEditorState>,
    repaint_notifier: RepaintNotifier,
    settings: EguiNiceSettings,
    app: A,
) -> Option<EguiEditor<A>> {
    Some(EguiEditor {
        egui_state,
        user_app: Arc::new(Mutex::new(app)),
        settings: Arc::new(settings),
        repaint_notifier,
    })
}

/// Implement this trait to run an app with nice-plug-egui.
pub trait NiceEguiApp: Send + 'static {
    /// Called when a new editor is opened. Setup code such as `egui_ctx.set_fonts()`
    /// can be done here.
    ///
    /// This may be called again after a call to [`NiceEguiApp::editor_closed()`].
    ///
    /// If an error is returned, then the window will be closed.
    fn build(
        &mut self,
        egui_ctx: egui::Context,
        nice_gui_ctx: GuiContext,
        frame: &mut Frame,
    ) -> Result<(), baseview::HandlerError> {
        let _ = egui_ctx;
        let _ = nice_gui_ctx;
        let _ = frame;
        Ok(())
    }

    /// Called each time the UI needs repainting, which may be many times per second.
    ///
    /// This will only ever be called while an editor window is open.
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame);

    /// Called when the window has been resized.
    fn resized(&mut self, new_size: WindowSize) {
        let _ = new_size;
    }

    /// Called when the zoom factor has changed.
    fn zoom_factor_changed(&mut self, zoom_factor: f32) {
        let _ = zoom_factor;
    }

    /// Called when the editor is closed. This is needed because the plugin editor window
    /// can be opened and closed multiple times.
    ///
    /// If your app holds onto an `egui::Context` object, then it should be dropped here so that
    /// egui can probably be cleaned up.
    fn editor_closed(&mut self) {}

    /// Called when the track information has changed.
    fn track_info_changed(&mut self, info: TrackInfo) {
        let _ = info;
    }
}

/// State for an `nice-plug-egui` editor.
#[derive(Debug)]
pub struct EguiEditorState {
    size: AtomicCell<Size>,
    zoom_factor: AtomicCell<f32>,

    /// The scaling factor reported by the host, if any. On macOS this will never be set and we
    /// should use the system scaling factor instead.
    pub(crate) fallback_scale_factor: AtomicCell<Option<f32>>,

    pub(crate) system_scale_factor: AtomicCell<Option<f32>>,

    /// Whether the editor's window is currently open.
    open: AtomicBool,

    /// VST_Craft patch: the default size and zoom of a new window, if set. See PATCHED.md.
    open_at: Option<(Size, f32)>,

    /// VST_Craft patch: where the size a window opens at is remembered, if anywhere.
    memory: OnceLock<Arc<dyn WindowMemory>>,
}

/// VST_Craft patch: remembers window sizes for a state made with
/// [`EguiEditorState::reset_on_open()`]. Sizes are logical pixels. See PATCHED.md.
pub trait WindowMemory: Send + Sync + std::fmt::Debug {
    /// The size the next window should open at, or `None` for the default size.
    fn recall(&self) -> Option<(f32, f32)>;
    /// The user has given the open window this size.
    fn store(&self, width: f32, height: f32);
    /// The window that opened at this size has closed.
    fn closed(&self, width: f32, height: f32) {
        let _ = (width, height);
    }
}

/// VST_Craft patch: the egui memory key of the window's default logical size.
fn default_size_id() -> egui::Id {
    egui::Id::unique("vst_craft_default_window_size")
}

/// VST_Craft patch: the default (first opening) logical size of this plugin window, if known.
pub fn default_window_size(ctx: &egui::Context) -> Option<egui::Vec2> {
    ctx.data(|d| d.get_temp(default_size_id()))
}

/// VST_Craft patch: puts the window back to its default size, and remembers that.
pub fn reset_window_size(ctx: &egui::Context) {
    if let Some(size) = default_window_size(ctx) {
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        remember_window_size(ctx, size);
    }
}

fn user_size_id() -> egui::Id {
    egui::Id::unique("vst_craft_user_window_size")
}

/// VST_Craft patch: the user has given the window this logical size (by its resize corner, or a
/// reset), so new windows should open at it. Only sizes reported here are remembered: resizes made
/// by the host aren't, since some hosts resize plugin windows by their own scale and would make
/// them grow every time they open.
pub fn remember_window_size(ctx: &egui::Context, size: egui::Vec2) {
    ctx.data_mut(|d| d.insert_temp(user_size_id(), size));
}

fn settle_id() -> egui::Id {
    egui::Id::unique("vst_craft_remember_settled_size")
}

/// VST_Craft patch: the user has just resized the window; remember its size once it has settled
/// (a few frames later, after panels that keep their proportions have adjusted it).
pub fn remember_window_size_when_settled(ctx: &egui::Context) {
    let at = ctx.cumulative_frame_nr() + 8;
    ctx.data_mut(|d| d.insert_temp(settle_id(), at));
    ctx.request_repaint();
}

/// The size passed to [`remember_window_size()`], or the settled size after
/// [`remember_window_size_when_settled()`], if one is due now.
pub(crate) fn take_user_size(ctx: &egui::Context) -> Option<egui::Vec2> {
    let exact = ctx.data_mut(|d| {
        let size = d.get_temp::<egui::Vec2>(user_size_id());
        d.remove_temp::<egui::Vec2>(user_size_id());
        size
    });
    if exact.is_some() {
        ctx.data_mut(|d| d.remove_temp::<u64>(settle_id()));
        return exact;
    }
    let due = ctx.data(|d| d.get_temp::<u64>(settle_id()))?;
    if ctx.cumulative_frame_nr() < due {
        ctx.request_repaint();
        return None;
    }
    ctx.data_mut(|d| d.remove_temp::<u64>(settle_id()));
    Some(ctx.content_rect().size())
}

impl EguiEditorState {
    /// Create a new state for egui's editor.
    pub fn from_size(size: impl Into<Size>, zoom_factor: f32) -> Arc<Self> {
        assert!(zoom_factor > 0.0);

        Arc::new(Self {
            size: AtomicCell::new(size.into()),
            zoom_factor: AtomicCell::new(zoom_factor),
            open: AtomicBool::new(false),
            fallback_scale_factor: AtomicCell::new(None),
            system_scale_factor: AtomicCell::new(None),
            open_at: None,
            memory: OnceLock::new(),
        })
    }

    /// VST_Craft patch: like [`from_size()`](Self::from_size), but every time the window opens
    /// it starts again at `size` and `zoom_factor` instead of the size it last had.
    pub fn reset_on_open(size: impl Into<Size>, zoom_factor: f32) -> Arc<Self> {
        assert!(zoom_factor > 0.0);

        let size = size.into();
        Arc::new(Self {
            size: AtomicCell::new(size),
            zoom_factor: AtomicCell::new(zoom_factor),
            open: AtomicBool::new(false),
            fallback_scale_factor: AtomicCell::new(None),
            system_scale_factor: AtomicCell::new(None),
            open_at: Some((size, zoom_factor)),
            memory: OnceLock::new(),
        })
    }

    /// VST_Craft patch: new windows open at the size `memory` recalls instead of the default,
    /// and tell it about every resize. Only for states made with
    /// [`reset_on_open()`](Self::reset_on_open); only the first call counts.
    pub fn remember_with(&self, memory: Arc<dyn WindowMemory>) {
        let _ = self.memory.set(memory);
    }

    /// VST_Craft patch: the default logical size, for states made with
    /// [`reset_on_open()`](Self::reset_on_open).
    pub(crate) fn default_logical(&self) -> Option<egui::Vec2> {
        let (size, _) = self.open_at?;
        let s = size.to_logical::<f64>(self.system_scale_factor() as f64);
        Some(egui::vec2(s.width as f32, s.height as f32))
    }

    /// VST_Craft patch: the size and zoom the next window opens at: the remembered size if there
    /// is one (kept within the screen), otherwise the default.
    pub(crate) fn opening(&self) -> Option<(Size, f32)> {
        let (default, zoom) = self.open_at?;
        let Some((w, h)) = self.memory.get().and_then(|m| m.recall()) else {
            return Some((default, zoom));
        };
        if !(w.is_finite() && h.is_finite() && w >= 100.0 && h >= 100.0) {
            return Some((default, zoom));
        }
        let (max_w, max_h) = screen_logical(self.system_scale_factor());
        let (w, h) = (w.min(max_w).round(), h.min(max_h).round());
        Some((Size::Logical(LogicalSize::new(w as f64, h as f64)), zoom))
    }

    /// VST_Craft patch: the logical size the user gave the open window.
    pub(crate) fn remember(&self, width: f32, height: f32) {
        if self.open_at.is_some()
            && let Some(m) = self.memory.get()
        {
            m.store(width, height);
        }
    }

    /// VST_Craft patch: the window that opened at `opened` (logical) has closed.
    pub(crate) fn forget_window(&self, opened: Size) {
        if self.open_at.is_some()
            && let Some(m) = self.memory.get()
        {
            let s = opened.to_logical::<f64>(self.system_scale_factor() as f64);
            m.closed(s.width as f32, s.height as f32);
        }
    }

    pub fn size(&self) -> Size {
        self.size.load()
    }

    fn system_scale_factor(&self) -> f32 {
        let scale_factor = self.system_scale_factor.load();
        let fallback_scale_factor = self.fallback_scale_factor.load();

        // VST_Craft patch: guess the display scale until a window has reported it (upstream
        // uses 1.0), so hosts that ask for the size before opening get the scaled size.
        scale_factor.unwrap_or_else(|| fallback_scale_factor.unwrap_or_else(guess_scale_factor))
    }

    pub fn logical_size(&self) -> LogicalSize<f32> {
        let size = self.size.load();
        let scale_factor = self.system_scale_factor();

        size.to_logical(scale_factor as f64)
    }

    pub fn physical_size(&self) -> PhysicalSize<u32> {
        let size = self.size.load();
        let scale_factor = self.system_scale_factor();

        size.to_physical(scale_factor as f64)
    }

    /// The current user zoom (scale) factor. This is applied on top of the
    /// system's scale factor.
    pub fn user_scale_factor(&self) -> f32 {
        self.zoom_factor.load()
    }

    /// Whether the GUI is currently visible.
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }
}

/// VST_Craft patch: the display scale a window opened now would get, before one exists. On
/// Windows that's 1.0 if the calling (host) thread isn't DPI aware, otherwise the DPI of the
/// host's foreground window, or the system DPI. Elsewhere 1.0, as upstream.
#[cfg(target_os = "windows")]
fn guess_scale_factor() -> f32 {
    use windows_sys::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, LOGPIXELSX, ReleaseDC};
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_UNAWARE, GetAwarenessFromDpiAwarenessContext, GetDpiForWindow,
        GetThreadDpiAwarenessContext,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    unsafe {
        if GetAwarenessFromDpiAwarenessContext(GetThreadDpiAwarenessContext())
            == DPI_AWARENESS_UNAWARE
        {
            return 1.0;
        }

        let foreground = GetForegroundWindow();
        let mut dpi = if foreground.is_null() { 0 } else { GetDpiForWindow(foreground) };
        if dpi == 0 {
            let screen = GetDC(std::ptr::null_mut());
            if !screen.is_null() {
                dpi = GetDeviceCaps(screen, LOGPIXELSX as _).max(0) as u32;
                ReleaseDC(std::ptr::null_mut(), screen);
            }
        }

        if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
    }
}

#[cfg(not(target_os = "windows"))]
fn guess_scale_factor() -> f32 {
    1.0
}

/// VST_Craft patch: the largest logical window that fits the screen the host is on, leaving
/// room for the host's window frame. Remembered sizes are kept within it.
#[cfg(target_os = "windows")]
fn screen_logical(scale: f32) -> (f32, f32) {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    let ok = unsafe {
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        !monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0
    };
    if !ok {
        return (f32::MAX, f32::MAX);
    }
    let r = info.rcWork;
    let scale = scale.max(0.5);
    (((r.right - r.left) as f32 / scale - 16.0).max(400.0), ((r.bottom - r.top) as f32 / scale - 48.0).max(300.0))
}

#[cfg(not(target_os = "windows"))]
fn screen_logical(_scale: f32) -> (f32, f32) {
    (f32::MAX, f32::MAX)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_scale_guess_is_a_plausible_display_scale() {
        let scale = super::guess_scale_factor();
        println!("guessed scale: {scale}");
        assert!((1.0..=4.0).contains(&scale));
    }

    /// Hosts are DPI aware, unlike the test runner; this one asks as a per-monitor aware host.
    #[cfg(target_os = "windows")]
    #[test]
    fn the_scale_guess_for_a_dpi_aware_host() {
        use windows_sys::Win32::UI::HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
        };

        let previous =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let scale = super::guess_scale_factor();
        unsafe { SetThreadDpiAwarenessContext(previous) };
        println!("guessed scale (per-monitor aware): {scale}");
        assert!((1.0..=4.0).contains(&scale));
    }
}
