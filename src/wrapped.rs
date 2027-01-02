//! "Wrapped": how much music, typing, clicking and copying there was, and in
//! which apps. Off until turned on. Only numbers and names (of songs, artists
//! and programs) are kept, in `%APPDATA%\Ripple\wrapped.json`, and nothing is
//! sent anywhere. Never which keys, never what was copied.
//!
//! Ripple Island and Ripple Dock carry this same file: whichever of them holds
//! the mutex counts, so nothing is counted twice.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use serde_json::{Value, json};
use windows::Media::Control::{GlobalSystemMediaTransportControlsSessionManager as Sessions, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status};
use windows::Win32::Foundation::{CloseHandle, LPARAM, LRESULT, WAIT_ABANDONED, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::DataExchange::AddClipboardFormatListener;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, WaitForSingleObject};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HHOOK, HWND_MESSAGE, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, PostThreadMessageW,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLIPBOARDUPDATE, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
    WM_MBUTTONDOWN, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN,
};
use windows::core::{PWSTR, w};

/// Whether the Wrapped page is there to be seen. It waits for the day the
/// author names; counting is a separate matter, off until turned on.
pub const SHOWN: bool = false;

const STEP: Duration = Duration::from_secs(5);
/// A song counts once it has played this long.
const PLAYED_S: u64 = 30;
/// With no key or mouse for this long nobody is using the app in front.
const IDLE_MS: u32 = 5 * 60 * 1000;
/// No more names than this are kept in a list.
const MOST_NAMES: usize = 1000;
const HOOKS: u32 = WM_APP + 41;

static KEYS: AtomicU64 = AtomicU64::new(0);
static CLICKS: AtomicU64 = AtomicU64::new(0);
static COPIES: AtomicU64 = AtomicU64::new(0);
/// The keys now held, a bit each, so that a held key counts once.
static HELD: [AtomicU64; 4] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];

fn folder() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Ripple")
}

fn data_file() -> PathBuf {
    folder().join("wrapped.json")
}

pub fn on() -> bool {
    folder().join("wrapped.on").exists()
}

pub fn set_on(yes: bool) {
    let flag = folder().join("wrapped.on");
    if yes {
        let _ = std::fs::create_dir_all(folder());
        let _ = std::fs::write(flag, "");
    } else {
        let _ = std::fs::remove_file(flag);
    }
}

/// Forgets everything counted.
pub fn clear() {
    write(&data_file(), &Data { made: now_ms(), ..Data::default() });
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn today() -> (u16, String) {
    let t = unsafe { GetLocalTime() };
    (t.wYear, format!("{:02}.{:02}.{}", t.wDay, t.wMonth, t.wYear))
}

#[derive(Default, Clone, Debug, PartialEq)]
struct Year {
    since: String,
    music_s: u64,
    songs: u64,
    keys: u64,
    clicks: u64,
    copies: u64,
    artists: BTreeMap<String, u64>,
    titles: BTreeMap<String, u64>,
    apps: BTreeMap<String, u64>,
}

#[derive(Default, Clone, Debug, PartialEq)]
struct Data {
    /// When it was last emptied: what was counted before that is not added.
    made: u64,
    years: BTreeMap<u16, Year>,
}

fn add_names(to: &mut BTreeMap<String, u64>, from: &BTreeMap<String, u64>) {
    for (k, v) in from {
        *to.entry(k.clone()).or_default() += v;
    }
    if to.len() > MOST_NAMES {
        let mut all: Vec<_> = std::mem::take(to).into_iter().collect();
        all.sort_by_key(|(_, v)| std::cmp::Reverse(*v));
        to.extend(all.into_iter().take(MOST_NAMES * 3 / 4));
    }
}

impl Year {
    fn add(&mut self, more: &Year) {
        if self.since.is_empty() {
            self.since = more.since.clone();
        }
        self.music_s += more.music_s;
        self.songs += more.songs;
        self.keys += more.keys;
        self.clicks += more.clicks;
        self.copies += more.copies;
        add_names(&mut self.artists, &more.artists);
        add_names(&mut self.titles, &more.titles);
        add_names(&mut self.apps, &more.apps);
    }
}

fn names(v: &Value) -> BTreeMap<String, u64> {
    v.as_object().map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_u64()?))).collect()).unwrap_or_default()
}

fn read(path: &Path) -> Data {
    let v: Value = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let n = |y: &Value, k: &str| y[k].as_u64().unwrap_or(0);
    let years = v["years"]
        .as_object()
        .map(|m| {
            m.iter()
                .filter_map(|(k, y)| {
                    let year = Year {
                        since: y["since"].as_str().unwrap_or_default().to_string(),
                        music_s: n(y, "music_s"),
                        songs: n(y, "songs"),
                        keys: n(y, "keys"),
                        clicks: n(y, "clicks"),
                        copies: n(y, "copies"),
                        artists: names(&y["artists"]),
                        titles: names(&y["titles"]),
                        apps: names(&y["apps"]),
                    };
                    Some((k.parse().ok()?, year))
                })
                .collect()
        })
        .unwrap_or_default();
    Data { made: v["made"].as_u64().unwrap_or(0), years }
}

fn write(path: &Path, d: &Data) {
    let years: serde_json::Map<String, Value> = d
        .years
        .iter()
        .map(|(k, y)| {
            let v = json!({ "since": y.since, "music_s": y.music_s, "songs": y.songs, "keys": y.keys, "clicks": y.clicks, "copies": y.copies,
                "artists": y.artists, "titles": y.titles, "apps": y.apps });
            (k.to_string(), v)
        })
        .collect();
    let text = json!({ "made": d.made, "years": years }).to_string();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let new = path.with_extension("new");
    if std::fs::write(&new, text).is_ok() {
        let _ = std::fs::rename(new, path);
    }
}

/// This year, ready to show.
#[derive(Default)]
pub struct Summary {
    pub since: String,
    pub minutes: u64,
    pub songs: u64,
    pub keys: u64,
    pub clicks: u64,
    pub copies: u64,
    /// Name and minutes.
    pub artists: Vec<(String, u64)>,
    /// Song and times played.
    pub titles: Vec<(String, u64)>,
    /// Program and minutes.
    pub apps: Vec<(String, u64)>,
}

fn top(all: &BTreeMap<String, u64>, per: u64) -> Vec<(String, u64)> {
    let mut v: Vec<_> = all.iter().map(|(k, n)| (k.clone(), n / per)).filter(|(_, n)| *n > 0).collect();
    v.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    v.truncate(5);
    v
}

pub fn summary() -> Summary {
    let y = read(&data_file()).years.remove(&today().0).unwrap_or_default();
    Summary {
        minutes: y.music_s / 60,
        songs: y.songs,
        keys: y.keys,
        clicks: y.clicks,
        copies: y.copies,
        artists: top(&y.artists, 60),
        titles: top(&y.titles, 1),
        apps: top(&y.apps, 60),
        since: y.since,
    }
}

unsafe extern "system" fn on_key(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let k = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
        let (word, bit) = ((k.vkCode as usize / 64) & 3, 1u64 << (k.vkCode % 64));
        match wp.0 as u32 {
            WM_KEYDOWN | WM_SYSKEYDOWN if !k.flags.contains(LLKHF_INJECTED) => {
                if HELD[word].fetch_or(bit, Relaxed) & bit == 0 {
                    KEYS.fetch_add(1, Relaxed);
                }
            }
            WM_KEYUP | WM_SYSKEYUP => {
                HELD[word].fetch_and(!bit, Relaxed);
            }
            _ => {}
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

unsafe extern "system" fn on_mouse(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && matches!(wp.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN) {
        CLICKS.fetch_add(1, Relaxed);
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

/// The thread that hears keys, clicks and copies. It does nothing else, as
/// Windows waits for it at every key.
fn listen(ready: std::sync::mpsc::Sender<u32>) {
    unsafe {
        let mut hooks: Vec<HHOOK> = Vec::new();
        let window = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None);
        let mut msg = MSG::default();
        let mut listening = false;
        // (the queue exists from here on, so nothing posted is lost)
        let _ = windows::Win32::UI::WindowsAndMessaging::PeekMessageW(&mut msg, None, 0, 0, windows::Win32::UI::WindowsAndMessaging::PM_NOREMOVE);
        if let Ok(h) = window {
            listening = AddClipboardFormatListener(h).is_ok();
        }
        let _ = ready.send(GetCurrentThreadId());
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == HOOKS {
                if msg.wParam.0 != 0 && hooks.is_empty() {
                    for (id, f) in [(WH_KEYBOARD_LL, on_key as unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT), (WH_MOUSE_LL, on_mouse)] {
                        hooks.extend(SetWindowsHookExW(id, Some(f), None, 0));
                    }
                } else if msg.wParam.0 == 0 {
                    for h in hooks.drain(..) {
                        let _ = UnhookWindowsHookEx(h);
                    }
                }
            } else if msg.message == WM_CLIPBOARDUPDATE && listening && !hooks.is_empty() {
                COPIES.fetch_add(1, Relaxed);
            }
        }
    }
}

/// The artist and title now playing.
fn playing(sessions: &Sessions) -> Option<(String, String)> {
    let s = sessions.GetCurrentSession().ok()?;
    if s.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? != Status::Playing {
        return None;
    }
    let p = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let (artist, title) = (p.Artist().ok()?.to_string_lossy(), p.Title().ok()?.to_string_lossy());
    // (a video with no artist is not music)
    (!artist.is_empty() && !title.is_empty()).then_some((artist, title))
}

/// The program in front, by its file's name, when somebody is there.
fn in_front() -> Option<String> {
    unsafe {
        let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if !GetLastInputInfo(&mut last).as_bool() || GetTickCount().wrapping_sub(last.dwTime) > IDLE_MS {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut name = [0u16; 520];
        let mut n = name.len() as u32;
        let got = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut n);
        let _ = CloseHandle(process);
        got.ok()?;
        let path = String::from_utf16_lossy(&name[..n as usize]);
        let stem = Path::new(&path).file_stem()?.to_string_lossy().into_owned();
        (!stem.eq_ignore_ascii_case("LockApp")).then_some(stem)
    }
}

fn count() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || listen(tx));
    let Ok(ears) = rx.recv() else { return };
    let Ok(mutex) = (unsafe { CreateMutexW(None, false, w!("Local\\RippleWrapped")) }) else { return };
    let mut mine = false;
    let mut counting = false;
    let mut delta = Year::default();
    let mut made = read(&data_file()).made;
    let mut sessions: Option<Sessions> = None;
    // The song now heard, and for how long.
    let mut heard: Option<((String, String), u64)> = None;
    let mut steps = 0u32;
    loop {
        std::thread::sleep(STEP);
        let want = on();
        if want && !mine {
            let w = unsafe { WaitForSingleObject(mutex, 0) };
            mine = w == WAIT_OBJECT_0 || w == WAIT_ABANDONED;
        }
        let now = want && mine;
        if now != counting {
            counting = now;
            unsafe {
                let _ = PostThreadMessageW(ears, HOOKS, WPARAM(usize::from(now)), LPARAM(0));
            }
            for c in [&KEYS, &CLICKS, &COPIES] {
                c.store(0, Relaxed);
            }
            for h in &HELD {
                h.store(0, Relaxed);
            }
            delta = Year::default();
            heard = None;
        }
        if !counting {
            continue;
        }
        let secs = STEP.as_secs();
        if sessions.is_none() {
            sessions = Sessions::RequestAsync().ok().and_then(|a| a.join().ok());
        }
        match sessions.as_ref().and_then(playing) {
            Some(song) => {
                let before = match &heard {
                    Some((s, t)) if *s == song => *t,
                    _ => 0,
                };
                let time = before + secs;
                delta.music_s += secs;
                *delta.artists.entry(song.0.clone()).or_default() += secs;
                if before < PLAYED_S && time >= PLAYED_S {
                    delta.songs += 1;
                    *delta.titles.entry(format!("{} – {}", song.0, song.1)).or_default() += 1;
                }
                heard = Some((song, time));
            }
            // (a pause keeps the place in the song)
            None => {}
        }
        if let Some(app) = in_front() {
            *delta.apps.entry(app).or_default() += secs;
        }
        steps += 1;
        if steps >= 6 {
            steps = 0;
            delta.keys = KEYS.swap(0, Relaxed);
            delta.clicks = CLICKS.swap(0, Relaxed);
            delta.copies = COPIES.swap(0, Relaxed);
            let mut all = read(&data_file());
            if all.made == made {
                let (year, date) = today();
                delta.since = date;
                all.years.entry(year).or_default().add(&delta);
                write(&data_file(), &all);
            }
            made = all.made;
            delta = Year::default();
        }
    }
}

/// Starts the counting thread; it does nothing until Wrapped is turned on.
pub fn start() {
    std::thread::spawn(count);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_counted_is_added_and_read_back() {
        let path = std::env::temp_dir().join(format!("wrapped-{}.json", std::process::id()));
        let mut y = Year { since: "02.01.2027".into(), music_s: 130, songs: 1, keys: 5, ..Year::default() };
        y.artists.insert("A".into(), 130);
        let mut d = Data { made: 7, years: BTreeMap::new() };
        d.years.entry(2027).or_default().add(&y);
        d.years.entry(2027).or_default().add(&y);
        write(&path, &d);
        let back = read(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(back, d);
        let y = &back.years[&2027];
        assert_eq!((y.music_s, y.songs, y.keys, y.artists["A"]), (260, 2, 10, 260));
        assert_eq!(top(&y.artists, 60), [("A".to_string(), 4)]);
    }
}
