//! What the threads tell the window: a line in a channel and a message that says to look.

use std::sync::mpsc::{Receiver, Sender, channel};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::battery::Device;
use crate::discord::Call;
use crate::timeline::MediaSnapshot;

pub const WM_APP_EVENT: u32 = WM_APP + 1;
/// A second start: shows the settings of the one that runs.
pub const WM_APP_SHOW: u32 = WM_APP + 2;
/// The dock moved, came or went.
pub const WM_APP_DOCK: u32 = WM_APP + 3;

pub enum AppEvent {
    Media(Option<MediaSnapshot>),
    Devices(Vec<Device>),
    /// The lines of a song (title, artist); none when there are none.
    Lyrics { key: (String, String), lines: Vec<crate::lyrics::LyricLine> },
    Call(Call),
    /// A person's picture (their id, the file).
    Face(String, Vec<u8>),
}

#[derive(Clone)]
pub struct EventSender {
    tx: Sender<AppEvent>,
    hwnd: isize,
}

impl EventSender {
    pub fn new(hwnd: HWND) -> (EventSender, Receiver<AppEvent>) {
        let (tx, rx) = channel();
        (EventSender { tx, hwnd: hwnd.0 as isize }, rx)
    }

    pub fn send(&self, e: AppEvent) {
        if self.tx.send(e).is_ok() {
            unsafe {
                let _ = PostMessageW(Some(HWND(self.hwnd as *mut _)), WM_APP_EVENT, WPARAM(0), LPARAM(0));
            }
        }
    }
}
