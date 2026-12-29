//! Where rustyfiles' dock is, and the room in it: its islands are windows of `rustyfiles.exe`, at rest at the screen's bottom.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, MONITORINFOF_PRIMARY, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};
use windows::core::{BOOL, PWSTR};

/// Left, top, right, bottom (px).
pub type Rect = [i32; 4];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub rect: Rect,
    pub work: Rect,
    pub scale: f32,
    pub primary: bool,
}

/// Where a pill goes: its right end and its height are the dock's, it grows to the left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub screen: Rect,
    pub right: i32,
    pub top: i32,
    pub height: i32,
    /// The widest it may be.
    pub room: i32,
    /// Device px per unit of the dock's design.
    pub unit: f32,
}

/// An island's height in the dock's units, and its window's: 4 above it, 12.5 around.
pub const HEIGHT: f32 = 48.0;
const WINDOW: f32 = 64.5;
const ABOVE: f32 = 4.0;
const AROUND: f32 = 12.8;
/// Between two pills.
const GAP: f32 = 8.0;

/// The place in the dock of `s`, from the dock's windows there; `None` where there are not both the middle and the right one.
pub fn slot(s: &Screen, windows: &[Rect]) -> Option<Slot> {
    // At rest every island reaches the screen's bottom; the dock's menus and panels stand above.
    let mut on: Vec<&Rect> = windows
        .iter()
        .filter(|w| w[0] >= s.rect[0] - 40 && w[2] <= s.rect[2] + 40 && w[3] >= s.rect[3] - 2 && w[1] > s.rect[3] - (200.0 * s.scale) as i32 && w[1] < s.rect[3] - 4)
        .collect();
    on.sort_by_key(|w| w[0]);
    let (&&right, rest) = on.split_last()?;
    let &&middle = rest.last()?;
    let unit = (right[3] - right[1]) as f32 / WINDOW;
    let px = |u: f32| (u * unit).round() as i32;
    let end = right[0] + px(AROUND) - px(GAP);
    let room = end - middle[2];
    (right[2] >= s.rect[2] - px(24.0) && room > 0).then(|| Slot { screen: s.rect, right: end, top: right[1] + px(ABOVE), height: px(HEIGHT), room, unit })
}

impl Slot {
    /// Moved `side` to the left and `lift` up from its place, as far as the settings' sliders go.
    pub fn moved(self, side: i32, lift: i32) -> Slot {
        let px = |u: i32| (u as f32 * self.unit).round() as i32;
        let side = px(side.clamp(-12, 400));
        Slot { right: self.right + -side, top: self.top - px(lift.clamp(-40, 80)), room: (self.room - side).max(0), ..self }
    }

    /// The pill at `percent` of its usual size. It stays at its right end and on the middle of its row; in the corner (`low`) on its
    /// bottom, so that it doesn't reach into the taskbar.
    pub fn sized(self, percent: u32, low: bool) -> Slot {
        let z = percent.clamp(70, 150) as f32 / 100.0;
        let height = (self.height as f32 * z).round() as i32;
        let more = height - self.height;
        Slot { height, unit: self.unit * z, top: self.top - if low { more } else { more / 2 }, ..self }
    }
}

/// Without rustyfiles' dock: above the corner of the first screen.
pub fn corner(s: &Screen) -> Slot {
    let unit = s.scale * 0.9;
    let px = |u: f32| (u * unit).round() as i32;
    Slot { screen: s.rect, right: s.work[2] - px(12.0), top: s.work[3] - px(HEIGHT + 8.0), height: px(HEIGHT), room: px(620.0), unit }
}

/// Pinned to the bottom right corner of `s`: above the dock's islands where one stands in it.
pub fn pinned(s: &Screen, windows: &[Rect]) -> Slot {
    let c = corner(s);
    let gap = (4.0 * c.unit).round() as i32;
    let under = windows
        .iter()
        .filter(|w| w[2] > c.right - c.room && w[0] < c.right && w[3] >= s.rect[3] - 2 && w[3] <= s.rect[3] + 2 && w[1] > s.rect[3] - (200.0 * s.scale) as i32 && w[1] < s.rect[3] - 4)
        .map(|w| w[1])
        .min();
    Slot { top: under.map_or(c.top, |t| c.top.min(t - c.height - gap)), ..c }
}

fn rect(r: RECT) -> Rect {
    [r.left, r.top, r.right, r.bottom]
}

pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        // SAFETY: the list below, alive for the call.
        let list = unsafe { &mut *(l.0 as *mut Vec<Screen>) };
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut x, mut y) = (96, 96);
        unsafe {
            if GetMonitorInfoW(m, &mut i).as_bool() {
                let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
                list.push(Screen { rect: rect(i.rcMonitor), work: rect(i.rcWork), scale: x as f32 / 96.0, primary: i.dwFlags & MONITORINFOF_PRIMARY != 0 });
            }
        }
        BOOL(1)
    }
    let mut list: Vec<Screen> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut list as isize));
    }
    list
}

thread_local! {
    /// Whether a process is rustyfiles.
    static OURS: RefCell<HashMap<u32, bool>> = RefCell::default();
}

fn is_rustyfiles(pid: u32) -> bool {
    OURS.with_borrow_mut(|m| {
        // Numbers are used again.
        if m.len() > 400 {
            m.clear();
        }
        *m.entry(pid).or_insert_with(|| unsafe {
            let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
            let (mut b, mut n) = ([0u16; 600], 600);
            let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
            let _ = CloseHandle(p);
            ok && String::from_utf16_lossy(&b[..n as usize]).to_lowercase().ends_with("\\rustyfiles.exe")
        })
    })
}

#[derive(Default, Debug)]
pub struct Found {
    /// The seen windows that can be islands.
    pub windows: Vec<Rect>,
    /// The dock's process, also while its windows are hidden.
    pub pid: Option<u32>,
}

pub fn find() -> Found {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        // SAFETY: the one below, alive for the call.
        let found = unsafe { &mut *(l.0 as *mut Found) };
        const STYLE: u32 = WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0;
        unsafe {
            if GetWindowLongW(h, GWL_EXSTYLE) as u32 & STYLE != STYLE {
                return BOOL(1);
            }
            let mut c = [0u16; 40];
            let n = GetClassNameW(h, &mut c) as usize;
            if String::from_utf16_lossy(&c[..n]) != "GPUI::Window" {
                return BOOL(1);
            }
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if is_rustyfiles(pid) {
                found.pid = Some(pid);
                let mut r = RECT::default();
                if IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() {
                    found.windows.push(rect(r));
                }
            }
        }
        BOOL(1)
    }
    let mut found = Found::default();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&raw mut found as isize));
    }
    found
}

/// The window in front covers all of its screen (a film, a game): that screen.
pub fn covered() -> Option<Rect> {
    unsafe {
        let h = GetForegroundWindow();
        let (mut r, mut c) = (RECT::default(), [0u16; 40]);
        let n = GetClassNameW(h, &mut c) as usize;
        let class = String::from_utf16_lossy(&c[..n]);
        if h.is_invalid() || matches!(class.as_str(), "Progman" | "WorkerW" | "XamlExplorerHostIslandWindow") || GetWindowRect(h, &mut r).is_err() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        // (rustyfiles draws the desktop too, as large as the screen)
        let ours = is_rustyfiles(pid) && GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
        let r = rect(r);
        (!ours).then(|| screens().into_iter().map(|s| s.rect).find(|s| r[0] <= s[0] && r[1] <= s[1] && r[2] >= s[2] && r[3] >= s[3]))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Screen = Screen { rect: [0, 0, 2560, 1440], work: [0, 0, 2560, 1392], scale: 1.0, primary: true };
    /// As measured on a real dock, "small".
    const LEFT: Rect = [-1, 1393, 256, 1448];
    const MIDDLE: Rect = [857, 1347, 1703, 1448];
    const RIGHT: Rect = [2291, 1393, 2561, 1448];

    #[test]
    fn it_can_be_moved_from_its_place() {
        let c = corner(&SCREEN);
        assert_eq!(c.moved(0, 0), c);
        let m = c.moved(100, -8);
        assert!(m.right < c.right && m.top > c.top && m.room < c.room && m.height == c.height, "{m:?}");
        assert_eq!(c.moved(-12, 0).right, SCREEN.work[2], "down to the edge");
        assert_eq!(c.moved(9999, 9999), c.moved(400, 80));
    }

    #[test]
    fn pinned_to_the_corner_it_stands_above_the_docks_island_there() {
        let alone = pinned(&SCREEN, &[]);
        assert_eq!(alone, corner(&SCREEN));
        let p = pinned(&SCREEN, &[LEFT, MIDDLE, RIGHT]);
        assert_eq!((p.right, p.height), (alone.right, alone.height));
        assert!(p.top + p.height < RIGHT[1], "{p:?}");
        assert_eq!(pinned(&SCREEN, &[LEFT]), alone, "an island on the other side is not in the way");
    }

    #[test]
    fn the_place_is_between_the_apps_and_the_clock_and_as_high() {
        let s = slot(&SCREEN, &[RIGHT, LEFT, MIDDLE]).unwrap();
        // The dock's own right pill is seen from (2302, 1396), 41 high.
        assert_eq!((s.top, s.height), (1396, 41));
        assert_eq!(s.right, 2302 - 7);
        assert_eq!(s.room, s.right - 1703);
    }

    #[test]
    fn menus_other_screens_and_a_dock_in_one_piece_give_no_place() {
        let menu = [2200, 900, 2540, 1380];
        assert_eq!(slot(&SCREEN, &[RIGHT, LEFT, MIDDLE, menu]), slot(&SCREEN, &[RIGHT, LEFT, MIDDLE]));
        assert_eq!(slot(&SCREEN, &[]), None);
        assert_eq!(slot(&SCREEN, &[RIGHT]), None);
        let beside = Screen { rect: [2560, 0, 4480, 1440], ..SCREEN };
        assert_eq!(slot(&beside, &[RIGHT, LEFT, MIDDLE]), None);
        // No clock at the right: what is there are the apps.
        assert_eq!(slot(&SCREEN, &[LEFT, MIDDLE]), None);
        // Full of apps up to the clock.
        assert_eq!(slot(&SCREEN, &[RIGHT, LEFT, [300, 1347, 2300, 1448]]), None);
    }
}
