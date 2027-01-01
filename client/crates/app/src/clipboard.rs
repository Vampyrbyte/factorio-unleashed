//! The system's clipboard, for the exchange strings the string windows copy and paste. It is the Wayland clipboard
//! (`smithay-clipboard`, on the window's own display); without a Wayland display there is none, and the string
//! windows keep to the script's clipboard.

use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use winit::window::Window;

/// The Wayland clipboard of the window's display. It runs on its own thread, and is dropped before the window.
pub struct Clipboard {
    inner: smithay_clipboard::Clipboard,
}

impl Clipboard {
    /// The clipboard of the window's Wayland display, or None (and a log line) when the window has no Wayland display.
    pub fn new(window: &Window) -> Option<Self> {
        let handle = match window.display_handle().map(|h| h.as_raw()) {
            Ok(RawDisplayHandle::Wayland(handle)) => handle,
            _ => {
                log::info!("clipboard: no Wayland display, the system clipboard is not used");
                return None;
            }
        };
        // SAFETY: the display pointer is the window's own `wl_display`, which winit keeps open for as long as the
        // window lives. The clipboard is dropped before the window (it is declared before it in `App`), so the
        // pointer stays valid while the clipboard lives.
        let inner = unsafe { smithay_clipboard::Clipboard::new(handle.display.as_ptr()) };
        Some(Self { inner })
    }

    /// The text on the clipboard, or None (and a log line) when it can't be read. The import window's Paste reads it (ST2b).
    #[allow(dead_code)]
    pub fn read(&self) -> Option<String> {
        match self.inner.load() {
            Ok(text) => Some(text),
            Err(e) => {
                log::warn!("clipboard: read failed: {e}");
                None
            }
        }
    }

    /// Puts `text` on the clipboard.
    pub fn write(&self, text: String) {
        self.inner.store(text);
    }
}
