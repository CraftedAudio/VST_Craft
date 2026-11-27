//! Dragging a file (the captured MIDI) out of the plugin window onto a host track.
//!
//! On Windows the drag is the system's own: the Shell makes the data object for the file (the
//! same one Explorer would) and runs the drag with its default drop source. The drag loop is
//! modal, so it can't start inside an egui frame (the window's event handler would be entered
//! again while it's busy drawing); [`start`] sets a one-shot thread timer instead, and the drag
//! begins from the host's message loop right after the frame, while the mouse button is still
//! down. When the drag ends, the window is told the button went up (the drag loop kept that
//! message from it).

use std::path::PathBuf;

/// Starts dragging `path`. Returns false where dragging out isn't available.
pub fn start(path: PathBuf) -> bool {
    imp::start(path)
}

#[cfg(windows)]
mod imp {
    use std::path::PathBuf;
    use std::sync::Mutex;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture};
    use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName, SHDoDragDrop};
    use windows::Win32::UI::WindowsAndMessaging::{KillTimer, PostMessageW, SetTimer, WM_LBUTTONUP};

    static PENDING: Mutex<Option<PathBuf>> = Mutex::new(None);

    pub fn start(path: PathBuf) -> bool {
        *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
        // SAFETY: a thread timer with a plain callback; it fires on this (the GUI) thread
        unsafe { SetTimer(None, 0, 1, Some(timer_proc)) != 0 }
    }

    unsafe extern "system" fn timer_proc(_hwnd: HWND, _msg: u32, id: usize, _time: u32) {
        // SAFETY: the timer this callback belongs to
        let _ = unsafe { KillTimer(None, id) };
        let Some(path) = PENDING.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        // SAFETY: plain Win32 / Shell calls on the GUI thread, which the window system has
        // already initialized for OLE (it accepts dropped files)
        unsafe {
            let window = GetCapture();
            // The plugin window holds the mouse since the button went down: hand it to the drag
            let _ = ReleaseCapture();
            let item: windows::core::Result<IShellItem> = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None);
            if let Ok(item) = item {
                let data: windows::core::Result<IDataObject> = item.BindToHandler(None, &BHID_DataObject);
                if let Ok(data) = data {
                    let owner = (!window.is_invalid()).then_some(window);
                    let _ = SHDoDragDrop(owner, &data, None, DROPEFFECT_COPY | DROPEFFECT_LINK);
                }
            }
            if !window.is_invalid() {
                let _ = PostMessageW(Some(window), WM_LBUTTONUP, WPARAM(0), LPARAM(0));
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn start(_path: std::path::PathBuf) -> bool {
        false
    }
}
