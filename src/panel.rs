//! The settings' window, in Ripple's silver: pages at the left, the pill as it will be at the top, and rows under it. Every change is
//! kept and shown at once.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::COLORREF;
use windows::Win32::UI::Controls::Dialogs::{CC_ANYCOLOR, CC_FULLOPEN, CHOOSECOLORW, ChooseColorW, GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OPENFILENAMEW};
use windows::core::PWSTR;
use windows::Foundation::Numerics::Vector2;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{CompositionDrawingSurface, CompositionStretch, SpriteVisual};
use windows::Win32::Foundation::{HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, Result, w};

use crate::ideas;
use crate::songmove;
use crate::colours;
use crate::guide;
use crate::app::{self, Shown};
use crate::device::RenderDevice;
use crate::draw::{self, Fonts, Painter, R, r};
use crate::look::{Look, Rgba};
use crate::settings::{self, Keys, Settings};
use crate::words::{W, w as word};
use crate::plan;
use crate::wrapped;

const CLASS: PCWSTR = w!("RippleDockSettings");
const WM_REFRESH: u32 = WM_APP + 9;
const MOVES: usize = 1;

/// The window's size and its parts (units).
// (the size and the sidebar of Ripple Island's window)
const WIDE: f32 = 940.0;
const HIGH: f32 = 660.0;
const SIDE: f32 = 236.0;
const LEFT: f32 = SIDE + 28.0;
/// The search field.
const SEARCH_W: f32 = 220.0;
const INNER: f32 = WIDE - LEFT - 28.0;
const NAV_TOP: f32 = 92.0;
const NAV_STEP: f32 = 42.0;
const NAV_H: f32 = 36.0;
const STAGE_TOP: f32 = 96.0;
const STAGE_H: f32 = 112.0;
const ROW: f32 = 60.0;
/// The window's own buttons, and how far down it can be moved by.
const TOP: f32 = 40.0;
const TOP_BUTTON: f32 = 46.0;

const SLIDES: Duration = Duration::from_millis(150);
const COMES: Duration = Duration::from_millis(220);

/// The colours beyond the look's: a sheet of steel, and the wall behind the preview, as on ripplerust.dev.
struct Steel {
    sheet: [(f32, Rgba); 4],
    wall: [(f32, Rgba); 2],
    card: Rgba,
    on: Rgba,
}

const fn c(rgb: u32) -> Rgba {
    Rgba((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255)
}

fn steel(dark: bool) -> Steel {
    if dark {
        Steel {
            sheet: [(0.0, c(0x0F1114)), (0.38, c(0x2B3037)), (0.58, c(0x15181C)), (1.0, c(0x343A42))],
            wall: [(0.0, c(0x59616C)), (0.88, c(0x1D2126))],
            card: Rgba(255, 255, 255, 18),
            on: c(0x14161A),
        }
    } else {
        Steel {
            sheet: [(0.0, c(0xFBFCFD)), (0.38, c(0xCFD4DB)), (0.58, c(0xF3F5F7)), (1.0, c(0xBCC3CD))],
            wall: [(0.0, c(0xF4F6F8)), (0.88, c(0x9AA3B0))],
            card: Rgba(255, 255, 255, 150),
            on: c(0xFFFFFF),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Key {
    AllScreens,
    Size,
    Spacing,
    Corner,
    Side,
    Lift,
    Start,
    Lyrics,
    Theme,
    MusicColour,
    Glass,
    WithIsland,
    ChargeSound,
    Small,
    Music,
    Buttons,
    Spin,
    Call,
    People,
    Batteries,
    Output,
    Mic,
    Low,
    /// A device, by its name: shown or not.
    Device(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    /// The next animation of a change of songs.
    SongMove,
    /// GitHub with the written suggestion; one of the approved ones there; ask for them anew.
    Refresh,
    Counting(bool),
    Forget,
    SendIdea,
    Idea(u32),
    Quit,
    Connect,
    Disconnect,
    Folder,
    Web(PCWSTR),
    /// The tour from its start.
    Tour,
    /// The Client ID from the clipboard.
    Paste,
    /// Asks Discord with the pasted ID.
    Link,
    /// The secret from the clipboard.
    PasteSecret,
    /// This section of the pill, one to the left.
    Up(usize),
    /// To this step of the tour.
    Step(usize),
    Done,
    /// The custom theme's background (false) or accent (true).
    Colour(bool),
    /// The user's sound for a cable put in (true) or taken out, or back to Windows'.
    Sound(bool),
    /// Typing a hex colour: the background (false) or the accent (true).
    Hex(bool),
    /// The style sheet, made if it isn't there, in Notepad.
    Css,
}

#[derive(Clone, Debug, PartialEq)]
enum Hit {
    Page(usize),
    /// The suggestion's field: typing goes there once it is clicked.
    Field,
    /// The search field (typing goes there anyway), and its ×.
    Search,
    NoSearch,
    /// Sets it to this.
    Set(Key, f32),
    /// The track, and what its ends are.
    Slide(Key, R, f32, f32),
    Do(Act),
    Minimise,
    Close,
}

enum Control {
    Switch(Key, bool),
    /// Value, least, most, and what stands after the number.
    Slider(Key, f32, f32, f32, &'static str),
    /// Two or more of which one is chosen.
    Button(Act, W),
    Nothing,
    /// The themes as dots of their colours; which one is taken.
    Swatches(Key, usize),
    /// A section of the pill: on or off, and its place (by the arrow one to the left).
    Part(Key, bool, usize),
    /// A field for a #hex colour, with Windows' colour window beside it.
    Hex(bool, String),
}

struct Row {
    icon: char,
    title: String,
    says: String,
    control: Control,
}


const PAGES: [(char, W, W); 10] = [
    ('\u{E713}', W::General, W::GeneralSays),
    ('\u{E790}', W::Looks, W::LooksSays),
    ('\u{E8D6}', W::Music, W::MusicSays),
    ('\u{E8BD}', W::Account, W::CallSays),
    ('\u{E83F}', W::Batteries, W::BatteriesSays),
    ('\u{E8FD}', W::Layout, W::LayoutSays),
    ('\u{E9D2}', W::Wrapped, W::WrappedSays),
    ('\u{EA80}', W::Ideas, W::IdeasSays),
    ('\u{E895}', W::News, W::NewsSays),
    ('\u{E946}', W::About, W::AboutSays),
];
/// Has no preview.
const ABOUT: usize = 9;
const NEWS: usize = 8;
const IDEAS: usize = 7;
const WRAPPED: usize = 6;
/// Whether the sidebar has a line for the page.
fn listed(page: usize) -> bool {
    wrapped::SHOWN || page != WRAPPED
}

const IDEA_TOP: f32 = 172.0;
const IDEA_ROW: f32 = 44.0;


/// A page of the web, in the browser.
fn open_web(h: HWND, url: &str) {
    unsafe { ShellExecuteW(Some(h), w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL) };
}

/// The Version history, the newest first: a file's `## ` and `- ` lines.
fn news(lang: &str) -> Vec<(&'static str, &'static str)> {
    let text = if lang == "pl" { include_str!("../CHANGELOG.pl.md") } else { include_str!("../CHANGELOG.md") };
    let mut version = "";
    let mut all = Vec::new();
    for l in text.lines() {
        if let Some(v) = l.strip_prefix("## ") {
            version = v.trim();
        } else if let Some(item) = l.strip_prefix("- ") {
            all.push((version, item.trim()));
        }
    }
    all
}

/// Lower case, without the Polish marks over letters.
fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'ą' => 'a',
            'ć' => 'c',
            'ę' => 'e',
            'ł' => 'l',
            'ń' => 'n',
            'ó' => 'o',
            'ś' => 's',
            'ź' | 'ż' => 'z',
            c => c,
        })
        .collect::<String>()
        .replace("colour", "color")
}

/// Every word of `query` is in `hay`; a longer word may end otherwise.
fn found(query: &str, hay: &str) -> bool {
    let hay = fold(hay);
    fold(query).split_whitespace().all(|w| {
        let n = w.chars().count();
        hay.contains(&w.chars().take(if n >= 4 { n - 1 } else { n }).collect::<String>())
    })
}

/// The settings of every page that `query` finds, each saying its page.
fn search_rows(query: &str, s: &Shown) -> Vec<Row> {
    let mut all = Vec::new();
    for (page, (_, name, _)) in PAGES.iter().enumerate().filter(|(p, _)| *p != NEWS && *p != IDEAS && *p != WRAPPED) {
        let name = word(&s.look.lang, *name);
        for mut row in rows(page, s) {
            if found(query, &format!("{} {} {name}", row.title, row.says)) {
                row.says = format!("{name} · {}", row.says);
                all.push(row);
            }
        }
    }
    all
}

/// What the first start shows: how to use it, how to make a Discord app, and where its ID goes.
const TOUR: [(W, W); 3] = [(W::TourUse, W::TourUseSays), (W::TourApp, W::TourAppSays), (W::TourId, W::TourIdSays)];
const PORTAL: PCWSTR = w!("https://discord.com/developers/applications");

/// A Client ID is a long number and nothing else.
fn client_id(text: &str) -> Option<String> {
    let t = text.trim();
    ((17..=20).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit())).then(|| t.to_string())
}

/// What a Client Secret can be.
fn client_secret(text: &str) -> Option<String> {
    let t = text.trim();
    ((24..=64).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')).then(|| t.to_string())
}

/// The secret's icon in the tour: its row stays grey until the ID alone was refused.
const LOCK: char = '\u{E72E}';

fn tour_rows(step: usize, s: &Shown, id: &str, secret: bool, refused: bool, note: Option<W>) -> Vec<Row> {
    let t = |k: W| word(&s.look.lang, k).to_string();
    let row = |icon, title: W, says: W, control| Row { icon, title: t(title), says: t(says), control };
    let say = |icon, title, says| row(icon, title, says, Control::Nothing);
    match step {
        0 => vec![
            say('\u{E8D6}', W::Music, W::UseMusic),
            say('\u{E8BD}', W::Account, W::UseCall),
            say('\u{E83F}', W::Batteries, W::UseBatteries),
            say('\u{E73F}', W::Small, W::UseSmall),
            say('\u{E713}', W::SettingsPlain, W::UseSettings),
        ],
        // (the moving guide is drawn in their place)
        1 => Vec::new(),
        _ => {
            let pasted = Row {
                icon: '\u{E77F}',
                title: if id.is_empty() { t(W::NoId) } else { id.to_string() },
                says: t(note.unwrap_or(W::PasteSays)),
                control: Control::Button(Act::Paste, W::Paste),
            };
            let mut all = vec![pasted];
            if s.linked {
                all.push(say('\u{E73E}', W::Linked, W::LinkedSays));
            } else if !id.is_empty() {
                all.push(row('\u{E8F2}', W::Account, W::LinkSays, Control::Button(Act::Link, W::Connect)));
            }
            if !s.linked {
                all.push(if refused {
                    let title = if secret { "\u{2022}".repeat(24) } else { t(W::Secret) };
                    Row { icon: LOCK, title, says: t(W::SecretSays), control: Control::Button(Act::PasteSecret, W::Paste) }
                } else {
                    say(LOCK, W::Secret, W::SecretLater)
                });
            }
            all
        }
    }
}

/// One of the custom theme's colours is given: it is kept, and that theme is the one in use.
fn own_colour(s: &mut Settings, accent: bool, hex: String) {
    *(if accent { &mut s.own_accent } else { &mut s.own_card }) = hex;
    s.theme = "custom".into();
}

/// The custom theme's colour as it is now.
fn own_hex(s: &Settings, accent: bool) -> String {
    let (own, usual) = if accent { (&s.own_accent, colours::THEMES[colours::CUSTOM].2) } else { (&s.own_card, colours::THEMES[colours::CUSTOM].1) };
    if own.is_empty() { colours::hex(usual) } else { own.clone() }
}

fn move_word(name: &str) -> W {
    const ALL: [W; 8] = [W::MoveAuto, W::MoveRandom, W::MoveUp, W::MoveSide, W::MoveFade, W::MovePop, W::MoveBounce, W::MoveIsland];
    ALL[songmove::NAMES.iter().position(|n| *n == name).unwrap_or(0)]
}

/// The name after this one, and from the last the first.
fn next_move(name: &str) -> String {
    let at = songmove::NAMES.iter().position(|n| *n == name).unwrap_or(0);
    songmove::NAMES[(at + 1) % songmove::NAMES.len()].to_string()
}

/// The page's rows: what can be changed there, and how it is now.
fn rows(page: usize, s: &Shown) -> Vec<Row> {
    let set = &s.settings;
    let t = |k: W| word(&s.look.lang, k).to_string();
    let row = |icon, title: W, says: W, control| Row { icon, title: t(title), says: t(says), control };
    let switch = |icon, title, says, key, on| row(icon, title, says, Control::Switch(key, on));
    match page {
        // (drawn by the window itself: `ideas_page`)
        IDEAS | WRAPPED => Vec::new(),
        NEWS => news(&s.look.lang).into_iter().map(|(version, item)| Row { icon: '\u{E73E}', title: item.to_string(), says: version.to_string(), control: Control::Nothing }).collect(),
        0 => vec![
            switch('\u{E7F4}', W::AllScreens, W::AllScreensSays, Key::AllScreens, set.all_screens),
            switch('\u{E7E8}', W::StartWithWindows, W::StartSays, Key::Start, set.start_with_windows),
            switch('\u{E718}', W::Corner, W::CornerSays, Key::Corner, set.corner),
            row('\u{E76B}', W::Side, W::SideSays, Control::Slider(Key::Side, set.side as f32, -12.0, 400.0, "")),
            row('\u{E74A}', W::Lift, W::LiftSays, Control::Slider(Key::Lift, set.lift as f32, -40.0, 80.0, "")),
            row('\u{E740}', W::Size, W::SizeSays, Control::Slider(Key::Size, set.size as f32, 70.0, 150.0, "%")),
            row('\u{E76F}', W::Spacing, W::SpacingSays, Control::Slider(Key::Spacing, set.spacing as f32, 0.0, 24.0, "")),
            row('\u{E8BB}', W::Quit, W::QuitSays, Control::Button(Act::Quit, W::QuitGo)),
        ],
        1 => vec![
            Row { icon: '\u{E790}', title: t(W::Theme), says: colours::THEMES[colours::index(set.theme_name())].0.to_string(), control: Control::Swatches(Key::Theme, colours::index(set.theme_name())) },
            switch('\u{E7F4}', W::Glass, W::GlassSays, Key::Glass, set.glass),
            switch('\u{E8D6}', W::MusicColour, W::MusicColourSays, Key::MusicColour, set.music_colour),
            switch('\u{E895}', W::WithIsland, W::WithIslandSays, Key::WithIsland, set.with_island),
            switch('\u{E73F}', W::Small, W::SmallSays, Key::Small, set.small),
        ]
        .into_iter()
        // (always there: a colour given here turns the custom theme on by itself)
        .chain([
                row('\u{E771}', W::OwnCard, W::OwnCardSays, Control::Hex(false, own_hex(set, false))),
                row('\u{E771}', W::OwnAccent, W::OwnAccentSays, Control::Hex(true, own_hex(set, true))),
                row('\u{E943}', W::CssFile, W::CssFileSays, Control::Button(Act::Css, W::Open)),
        ])
        .collect(),
        2 => vec![
            switch('\u{E8D6}', W::ShowMusic, W::ShowMusicSays, Key::Music, set.music),
            switch('\u{E893}', W::Buttons, W::ButtonsSays, Key::Buttons, set.buttons),
            switch('\u{E7F0}', W::Lyrics, W::LyricsSays, Key::Lyrics, set.lyrics),
            switch('\u{E958}', W::Spin, W::SpinSays, Key::Spin, set.spin),
            row('\u{E8AB}', W::SongMove, W::SongMoveSays, Control::Button(Act::SongMove, move_word(&set.song_move))),
        ],
        3 => {
            let how = if s.in_call {
                W::InCall
            } else if s.linked {
                W::Linked
            } else if s.known {
                W::Away
            } else {
                W::Unlinked
            };
            let go = if s.known { Control::Button(Act::Disconnect, W::DisconnectGo) } else { Control::Button(Act::Connect, W::ConnectGo) };
            vec![
                row('\u{E8F2}', W::Account, how, go),
                switch('\u{E717}', W::ShowCall, W::ShowCallSays, Key::Call, set.call),
                row('\u{E716}', W::People, W::PeopleSays, Control::Slider(Key::People, set.people as f32, 1.0, 6.0, "")),
            ]
        }
        4 => {
            let mut all = vec![
                switch('\u{E83F}', W::ShowBatteries, W::ShowBatteriesSays, Key::Batteries, set.batteries),
                row('\u{E7BA}', W::LowAt, W::LowAtSays, Control::Slider(Key::Low, set.low as f32, 5.0, 50.0, "%")),
                switch('\u{E767}', W::ChargeSound, W::ChargeSoundSays, Key::ChargeSound, set.charge_sound),
            ];
            for (on, title, file) in [(true, W::PlugSound, &set.plug_file), (false, W::UnplugSound, &set.unplug_file)] {
                let says = std::path::Path::new(file).file_name().map_or_else(|| t(W::WindowsSound), |n| n.to_string_lossy().into_owned());
                let go = if file.is_empty() { W::ChooseFile } else { W::UseWindows };
                all.push(Row { icon: '\u{E8D6}', title: t(title), says, control: Control::Button(Act::Sound(on), go) });
            }
            all.extend(s.devices.iter().map(|d| Row {
                icon: plan::glyph(d.kind),
                title: d.name.clone(),
                says: plan::percent(d),
                control: Control::Switch(Key::Device(d.name.clone()), !set.hidden.contains(&d.name)),
            }));
            all
        }
        5 => set
            .sections()
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                let (icon, title, says, key, on) = match name {
                    "music" => ('\u{E8D6}', W::Music, W::ShowMusicSays, Key::Music, set.music),
                    "call" => ('\u{E8BD}', W::Account, W::ShowCallSays, Key::Call, set.call),
                    "batteries" => ('\u{E83F}', W::Batteries, W::ShowBatteriesSays, Key::Batteries, set.batteries),
                    "output" => ('\u{E7F5}', W::OutputButton, W::OutputButtonSays, Key::Output, set.output_button),
                    _ => ('\u{E720}', W::MicButton, W::MicButtonSays, Key::Mic, set.mic_button),
                };
                row(icon, title, says, Control::Part(key, on, i))
            })
            .collect(),
        _ => vec![
            Row { icon: '\u{E946}', title: format!("Ripple Dock {}", env!("CARGO_PKG_VERSION")), says: t(W::SiteSays), control: Control::Button(Act::Web(w!("https://ripplerust.dev")), W::Site) },
            row('\u{E897}', W::Tour, W::TourSays, Control::Button(Act::Tour, W::Open)),
            row('\u{E8B7}', W::DataFolder, W::DataFolderSays, Control::Button(Act::Folder, W::Open)),
            row('\u{EB51}', W::Support, W::SupportSays, Control::Button(Act::Web(w!("https://buymeacoffee.com/drqwerciak")), W::Open)),
        ],
    }
}

fn set(s: &mut Settings, key: &Key, v: f32) {
    let on = v > 0.5;
    match key {
        Key::AllScreens => s.all_screens = on,
        Key::Start => s.start_with_windows = on,
        Key::Theme => s.theme = colours::THEMES[(v.round() as usize).min(colours::CUSTOM)].0.to_string(),
        Key::MusicColour => s.music_colour = on,
        Key::Glass => s.glass = on,
        Key::WithIsland => s.with_island = on,
        Key::ChargeSound => s.charge_sound = on,
        Key::Small => s.small = on,
        Key::Music => s.music = on,
        Key::Buttons => s.buttons = on,
        Key::Lyrics => s.lyrics = on,
        Key::Spin => s.spin = on,
        Key::Call => s.call = on,
        Key::People => s.people = v.round() as usize,
        Key::Batteries => s.batteries = on,
        Key::Output => s.output_button = on,
        Key::Mic => s.mic_button = on,
        Key::Low => s.low = v.round() as u8,
        Key::Size => s.size = v.round() as u32,
        Key::Side => s.side = v.round() as i32,
        Key::Lift => s.lift = v.round() as i32,
        Key::Corner => s.corner = on,
        Key::Spacing => s.spacing = v.round() as u32,
        Key::Device(name) => {
            s.hidden.retain(|n| n != name);
            if !on {
                s.hidden.push(name.clone());
            }
        }
    }
}

/// The value under the pointer on a track from `least` to `most`, in whole steps.
fn slid(track: R, x: f32, least: f32, most: f32) -> f32 {
    (least + (most - least) * ((x - track.x) / track.w).clamp(0.0, 1.0)).round()
}

struct Panel {
    hwnd: HWND,
    dev: RenderDevice,
    fonts: Fonts,
    look: Look,
    _target: DesktopWindowTarget,
    sprite: SpriteVisual,
    surface: Option<(CompositionDrawingSurface, i32, i32)>,
    scale: f32,
    page: usize,
    hits: Vec<(R, Hit)>,
    mouse: Option<(f32, f32)>,
    /// The slider in the hand.
    held: Option<(Key, R, f32, f32)>,
    /// By Tab: which of `hits`.
    focus: Option<usize>,
    scroll: f32,
    /// How far it can be scrolled.
    over: f32,
    /// The switch flipped last, and when.
    flip: Option<(Key, Instant)>,
    came: Instant,
    /// The first start's step, while the tour is shown.
    tour: Option<usize>,
    /// The Client ID pasted in the tour, and what was last said about it.
    id: String,
    note: Option<W>,
    /// The hex colour being typed: whose, and so far.
    typing: Option<(bool, String)>,
    /// What is searched for; nothing: the page is shown.
    query: String,
    /// The suggestion being written, and whether its field was clicked.
    idea: String,
    writing: bool,
    /// "Delete the data" was pressed once.
    sure: bool,
    /// The search field was clicked: it shows that typing goes there.
    looking: bool,
    /// The secret, when Discord wants one: kept only until it is sent.
    secret: String,
    /// The ID alone was not let in.
    refused: bool,
}

thread_local! {
    static OPEN: Cell<isize> = const { Cell::new(0) };
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

fn opened() -> Option<HWND> {
    Some(HWND(OPEN.get() as *mut _)).filter(|h| !h.is_invalid())
}

fn with<T>(f: impl FnOnce(&mut Panel) -> T) -> Option<T> {
    PANEL.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.as_mut().map(f)))
}

/// Something it shows has changed. Drawn later: whoever says so may hold the app.
pub fn refresh() {
    if let Some(h) = opened() {
        let _ = unsafe { PostMessageW(Some(h), WM_REFRESH, WPARAM(0), LPARAM(0)) };
    }
}

pub fn show() {
    if let Some(h) = opened() {
        unsafe {
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            let _ = SetForegroundWindow(h);
        }
    } else if let Err(e) = open() {
        crate::log::debug(&format!("no settings window: {e}"));
    }
}

/// The first start's window: the settings' one, showing the tour.
pub fn welcome() {
    show();
    // (a test says at which step)
    #[cfg(feature = "demo")]
    if let Some(n) = std::env::var("RIPPLEDOCK_WELCOME").ok().and_then(|v| v.parse().ok()) {
        with(|a| a.step(n));
        return;
    }
    with(|a| a.step(0));
}

/// The step where the ID goes in.
pub fn link() {
    show();
    with(|a| a.step(TOUR.len() - 1));
}

/// What became of the connection asked for in the tour.
pub fn told(note: Option<W>) {
    let said = with(|a| {
        a.note = note;
        a.refused |= note == Some(W::Refused);
    });
    if said.is_some() {
        refresh();
    }
}

/// The text in the clipboard, if it is one.
fn clipboard(h: HWND) -> Option<String> {
    // (a test leaves the user's clipboard alone)
    #[cfg(feature = "demo")]
    if let Ok(made_up) = std::env::var("RIPPLEDOCK_CLIPBOARD") {
        return Some(made_up);
    }
    unsafe {
        OpenClipboard(Some(h)).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT.0 as u32).ok().and_then(|d| {
            let m = HGLOBAL(d.0);
            let p = GlobalLock(m) as *const u16;
            if p.is_null() {
                return None;
            }
            let room = (GlobalSize(m) / 2).min(100);
            let all = std::slice::from_raw_parts(p, room);
            let n = all.iter().position(|c| *c == 0).unwrap_or(room);
            let s = String::from_utf16_lossy(&all[..n]);
            let _ = GlobalUnlock(m);
            Some(s)
        });
        let _ = CloseClipboard();
        text
    }
}

/// Where a picture of it is taken (`demo`): "left,top,scale".
fn staged() -> Option<(i32, i32, f32)> {
    app::stage()?;
    let v = std::env::var("RIPPLEDOCK_PANEL").ok()?;
    let n: Vec<f32> = v.split(',').filter_map(|n| n.parse().ok()).collect();
    (n.len() == 3).then(|| (n[0] as i32, n[1] as i32, n[2]))
}

fn open() -> Result<()> {
    let (Some(dev), Some(now)) = (app::device(), app::shown()) else { return Ok(()) };
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let icon = LoadIconW(Some(instance.into()), PCWSTR(1 as *const u16)).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: icon,
            hIconSm: icon,
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let title = HSTRING::from(format!("Ripple Dock: {}", word(&now.look.lang, W::SettingsPlain)));
        // On the screen where the pointer is, in its middle.
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let screens = crate::dock::screens();
        let on = screens.iter().find(|s| p.x >= s.rect[0] && p.x < s.rect[2] && p.y >= s.rect[1] && p.y < s.rect[3]).or(screens.first());
        let (mut x, mut y, mut scale) = (100, 100, 1.0);
        if let Some(s) = on {
            // No higher than the screen has room for.
            scale = s.scale.min((s.work[3] - s.work[1]) as f32 / (HIGH + 20.0));
            x = (s.work[0] + s.work[2] - (WIDE * scale) as i32) / 2;
            y = (s.work[1] + s.work[3] - (HIGH * scale) as i32) / 2;
        }
        if let Some(s) = staged() {
            (x, y, scale) = s;
        }
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let (w, h) = ((WIDE * scale).round() as i32, (HIGH * scale).round() as i32);
        let hwnd = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW, CLASS, &title, style, x, y, w, h, None, None, Some(instance.into()), None)?;
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const corner).cast(), size_of_val(&corner) as u32);
        let made = (|| -> Result<Panel> {
            let target = dev.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)?;
            let sprite = dev.compositor.CreateSpriteVisual()?;
            target.SetRoot(&sprite)?;
            Ok(Panel {
                hwnd,
                fonts: Fonts::new(&dev.dwrite, &now.look.font),
                look: now.look.clone(),
                dev,
                _target: target,
                sprite,
                surface: None,
                scale,
                page: 0,
                hits: Vec::new(),
                mouse: None,
                held: None,
                focus: None,
                scroll: 0.0,
                over: 0.0,
                flip: None,
                came: Instant::now(),
                tour: None,
                id: String::new(),
                note: None,
                secret: String::new(),
                refused: false,
                typing: None,
                query: String::new(),
                idea: String::new(),
                writing: false,
                sure: false,
                looking: false,
            })
        })();
        let panel = match made {
            Ok(p) => p,
            Err(e) => {
                let _ = DestroyWindow(hwnd);
                return Err(e);
            }
        };
        OPEN.set(hwnd.0 as isize);
        PANEL.set(Some(panel));
        // The frame is ours from here on (WM_NCCALCSIZE).
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        with(Panel::draw);
        let _ = ShowWindow(hwnd, if staged().is_some() { SW_SHOWNOACTIVATE } else { SW_SHOW });
        if staged().is_none() {
            let _ = SetForegroundWindow(hwnd);
        }
        SetTimer(Some(hwnd), MOVES, 10, None);
    }
    Ok(())
}

/// What a click asks for that must not happen while the panel is held.
enum Then {
    Set(Key, f32),
    Do(Act),
    Minimise,
    Close,
}

fn then(h: HWND, t: Option<Then>) {
    match t {
        None => {}
        Some(Then::Set(k, v)) => app::change(|s| set(s, &k, v)),
        Some(Then::Minimise) => drop(unsafe { ShowWindow(h, SW_MINIMIZE) }),
        Some(Then::Close) => drop(unsafe { DestroyWindow(h) }),
        Some(Then::Do(a)) => match a {
            Act::Quit => app::quit(),
            Act::SendIdea => drop(with(|a| {
                a.send_idea();
                a.draw();
            })),
            Act::Idea(n) => open_web(h, &ideas::page(n)),
            Act::Counting(yes) => {
                wrapped::set_on(yes);
                refresh();
            }
            Act::Forget => drop(with(|a| {
                // Deleting asks twice.
                if std::mem::replace(&mut a.sure, true) {
                    wrapped::clear();
                    a.sure = false;
                }
                a.draw();
            })),
            Act::Refresh => {
                ideas::again(refresh);
                refresh();
            }
            Act::SongMove => app::change(|s| s.song_move = next_move(&s.song_move)),
            Act::Connect => drop(with(|a| a.step(TOUR.len() - 1))),
            Act::Disconnect => app::disconnect(),
            Act::Folder => {
                let dir = settings::folder();
                let _ = std::fs::create_dir_all(&dir);
                unsafe { ShellExecuteW(Some(h), w!("open"), &HSTRING::from(dir.as_os_str()), None, None, SW_SHOWNORMAL) };
            }
            Act::Web(url) => {
                unsafe { ShellExecuteW(Some(h), w!("open"), url, None, None, SW_SHOWNORMAL) };
            }
            Act::Tour => drop(with(|a| a.step(0))),
            Act::Step(n) => drop(with(|a| a.step(n))),
            Act::Done => drop(unsafe { DestroyWindow(h) }),
            Act::Paste => paste(h),
            Act::Up(i) => app::change(|s| s.move_left(i)),
            Act::Hex(accent) => drop(with(|a| {
                a.typing = Some((accent, String::new()));
                a.draw();
            })),
            Act::Css => {
                let file = app::css_file();
                if !file.exists()
                    && let Some(now) = app::shown()
                {
                    let _ = std::fs::create_dir_all(settings::folder());
                    let of = |v: &str, or| Rgba::parse(v).unwrap_or(or);
                    let usual = colours::THEMES[colours::CUSTOM];
                    let _ = std::fs::write(&file, colours::template(of(&now.settings.own_card, usual.1), of(&now.settings.own_accent, usual.2)));
                }
                app::change(|s| s.theme = "custom".into());
                unsafe { ShellExecuteW(Some(h), w!("open"), w!("notepad.exe"), &HSTRING::from(format!("\"{}\"", file.display())), None, SW_SHOWNORMAL) };
            }
            Act::PasteSecret => paste_secret(h),
            Act::Colour(accent) => {
                if let Some(c) = pick_colour(h) {
                    app::change(|s| own_colour(s, accent, colours::hex(c)));
                }
            }
            Act::Sound(plugged) => {
                let has = app::shown().is_some_and(|n| !(if plugged { n.settings.plug_file } else { n.settings.unplug_file }).is_empty());
                let file = if has { Some(String::new()) } else { pick_sound(h) };
                if let Some(f) = file {
                    if !f.is_empty() {
                        crate::sound::cable(plugged, &f);
                    }
                    app::change(|s| *(if plugged { &mut s.plug_file } else { &mut s.unplug_file }) = f);
                }
            }
            Act::Link => {
                let keys = with(|a| Keys::typed(a.id.clone(), a.secret.clone())).flatten();
                if let Some(k) = keys {
                    told(Some(W::Waiting));
                    app::connect_with(k);
                }
            }
        },
    }
}

/// Windows' own colour window.
fn pick_colour(h: HWND) -> Option<Rgba> {
    let mut kept = [COLORREF(0x00FF_FFFF); 16];
    let mut c = CHOOSECOLORW { lStructSize: size_of::<CHOOSECOLORW>() as u32, hwndOwner: h, lpCustColors: kept.as_mut_ptr(), Flags: CC_FULLOPEN | CC_ANYCOLOR, ..Default::default() };
    unsafe { ChooseColorW(&mut c) }.as_bool().then(|| {
        let v = c.rgbResult.0;
        Rgba(v as u8, (v >> 8) as u8, (v >> 16) as u8, 255)
    })
}

fn pick_sound(h: HWND) -> Option<String> {
    let mut name = [0u16; 520];
    let filter: Vec<u16> = "WAV\0*.wav\0\0".encode_utf16().collect();
    let mut o = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: h,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(name.as_mut_ptr()),
        nMaxFile: name.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    unsafe { GetOpenFileNameW(&mut o) }.as_bool().then(|| String::from_utf16_lossy(&name[..name.iter().position(|c| *c == 0).unwrap_or(0)]))
}

/// A key or a whole colour into the field. Six digits are a colour: kept at once.
fn type_hex(text: &str) {
    let done = with(|a| {
        let (accent, so_far) = a.typing.as_mut()?;
        for c in text.chars() {
            match c {
                '\u{8}' => drop(so_far.pop()),
                c if c.is_ascii_hexdigit() && so_far.len() < 6 => so_far.push(c.to_ascii_uppercase()),
                _ => {}
            }
        }
        let done = (so_far.len() == 6).then(|| (*accent, format!("#{so_far}")));
        if done.is_some() || text.contains(['\r', '\u{1b}']) {
            a.typing = None;
        }
        a.draw();
        done
    })
    .flatten();
    if let Some((accent, hex)) = done {
        app::change(|s| own_colour(s, accent, hex));
    }
}

fn paste_secret(h: HWND) {
    let got = clipboard(h).and_then(|t| client_secret(&t));
    with(|a| {
        a.note = got.is_none().then_some(W::NotASecret);
        if let Some(s) = got {
            a.secret = s;
        }
        a.draw();
    });
}

fn paste(h: HWND) {
    let got = clipboard(h).and_then(|t| client_id(&t));
    with(|a| {
        a.note = got.is_none().then_some(W::NotAnId);
        if let Some(id) = got {
            a.id = id;
        }
        a.draw();
    });
}

impl Panel {
    fn step(&mut self, n: usize) {
        (self.tour, self.scroll, self.focus, self.came) = (Some(n.min(TOUR.len() - 1)), 0.0, None, Instant::now());
        // The guide's picture needs no more than thirty a second.
        unsafe { SetTimer(Some(self.hwnd), MOVES, if n == 1 { 33 } else { 10 }, None) };
        self.draw();
    }

    fn moves(&self) -> bool {
        self.tour == Some(1) || self.came.elapsed() < COMES || self.flip.as_ref().is_some_and(|f| f.1.elapsed() < SLIDES)
    }

    fn at(&self, l: LPARAM) -> (f32, f32) {
        ((l.0 as i16) as f32 / self.scale, ((l.0 >> 16) as i16) as f32 / self.scale)
    }

    fn hit(&self, (x, y): (f32, f32)) -> Option<usize> {
        self.hits.iter().position(|(r, _)| r.has(x, y))
    }

    /// Searches for `q`, from the top.
    fn search(&mut self, q: String) {
        if q != self.query {
            (self.query, self.scroll, self.focus) = (q, 0.0, None);
            self.draw();
        }
    }

    /// A key typed while no colour is: it goes to the search.
    fn typed(&mut self, c: char) {
        // On the suggestions' page it writes one.
        if self.page == IDEAS && self.writing {
            match c {
                '\r' => self.send_idea(),
                '\u{8}' => drop(self.idea.pop()),
                '\u{1b}' => self.idea.clear(),
                c if !c.is_control() && self.idea.chars().count() < ideas::MOST_LETTERS => self.idea.push(c),
                _ => {}
            }
            self.draw();
            return;
        }
        let mut q = self.query.clone();
        match c {
            '\u{8}' => drop(q.pop()),
            c if !c.is_control() && q.chars().count() < 40 && !(q.is_empty() && c == ' ') => q.push(c),
            _ => {}
        }
        self.search(q);
    }

    /// GitHub's page with the words written here; they are sent from there.
    fn send_idea(&mut self) {
        if !self.idea.trim().is_empty() {
            open_web(self.hwnd, &ideas::new_url(&self.idea));
            self.idea.clear();
        }
    }

    fn turn(&mut self, page: usize) {
        self.writing = false;
        self.sure = false;
        if page == IDEAS {
            ideas::look(refresh);
        }
        if page != self.page || !self.query.is_empty() {
            self.query.clear();
            (self.page, self.scroll, self.came) = (page, 0.0, Instant::now());
            unsafe { SetTimer(Some(self.hwnd), MOVES, 10, None) };
        }
    }

    fn press(&mut self, i: usize, x: Option<f32>) -> Option<Then> {
        let hit = self.hits.get(i)?.1.clone();
        match hit {
            Hit::Search => None,
            Hit::Field => None,
            Hit::NoSearch => {
                self.search(String::new());
                None
            }
            Hit::Page(p) => {
                self.turn(p);
                self.draw();
                None
            }
            Hit::Set(k, v) => {
                self.flip = Some((k.clone(), Instant::now()));
                unsafe { SetTimer(Some(self.hwnd), MOVES, 10, None) };
                Some(Then::Set(k, v))
            }
            Hit::Slide(k, track, least, most) => {
                let v = slid(track, x?, least, most);
                self.held = Some((k.clone(), track, least, most));
                unsafe { SetCapture(self.hwnd) };
                Some(Then::Set(k, v))
            }
            Hit::Do(a) => Some(Then::Do(a)),
            Hit::Minimise => Some(Then::Minimise),
            Hit::Close => Some(Then::Close),
        }
    }

    fn key(&mut self, k: u16, now: Option<&Shown>) -> Option<Then> {
        let n = self.hits.len();
        if n == 0 {
            return None;
        }
        // While writing a suggestion, Esc, space and Enter are its own.
        if self.page == IDEAS && self.writing && [VK_ESCAPE.0, VK_SPACE.0, VK_RETURN.0].contains(&k) {
            return None;
        }
        // While searching, Esc ends the search and a space is a letter of it.
        if !self.query.is_empty() && (k == VK_ESCAPE.0 || k == VK_SPACE.0) {
            if k == VK_ESCAPE.0 {
                self.search(String::new());
            }
            return None;
        }
        if k == VK_ESCAPE.0 {
            return Some(Then::Close);
        } else if k == VK_TAB.0 {
            let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            self.focus = Some(match self.focus {
                None => 0,
                Some(i) if back => (i + n - 1) % n,
                Some(i) => (i + 1) % n,
            });
        } else if k == VK_SPACE.0 || k == VK_RETURN.0 {
            return self.focus.filter(|i| *i < n && !matches!(self.hits[*i].1, Hit::Slide(..))).and_then(|i| self.press(i, None));
        } else if [VK_LEFT.0, VK_RIGHT.0].contains(&k) {
            let step = if k == VK_RIGHT.0 { 1.0 } else { -1.0 };
            if let (Some((_, Hit::Slide(key, _, least, most))), Some(now)) = (self.focus.and_then(|i| self.hits.get(i)), now) {
                let is = match key {
                    Key::Low => now.settings.low as f32,
                    Key::Size => now.settings.size as f32,
                    Key::Side => now.settings.side as f32,
                    Key::Lift => now.settings.lift as f32,
                    Key::Spacing => now.settings.spacing as f32,
                    _ => now.settings.people as f32,
                };
                return Some(Then::Set(key.clone(), (is + step).clamp(*least, *most)));
            }
        } else if [VK_UP.0, VK_DOWN.0].contains(&k) && self.tour.is_none() {
            let step = if k == VK_DOWN.0 { 1 } else { PAGES.len() - 1 };
            let mut p = (self.page + step) % PAGES.len();
            if !listed(p) {
                p = (p + step) % PAGES.len();
            }
            self.turn(p);
        }
        self.draw();
        None
    }

    fn draw(&mut self) {
        // (the app is busy: a little later)
        let Some(now) = app::shown() else { return refresh() };
        if let Err(e) = self.paint(&now) {
            crate::log::debug(&format!("settings not drawn: {e}"));
        }
    }

    fn paint(&mut self, now: &Shown) -> Result<()> {
        let dark = BOOL(now.look.dark as i32);
        let _ = unsafe { DwmSetWindowAttribute(self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4) };
        if now.look.font != self.look.font {
            self.fonts = Fonts::new(&self.dev.dwrite, &now.look.font);
        }
        self.look = now.look.clone();
        let mut at = RECT::default();
        unsafe { GetClientRect(self.hwnd, &mut at)? };
        let (w, h) = (at.right.max(1), at.bottom.max(1));
        if !self.surface.as_ref().is_some_and(|s| (s.1, s.2) == (w, h)) {
            let s = self.dev.create_surface(w as f32, h as f32)?;
            let brush = self.dev.compositor.CreateSurfaceBrushWithSurface(&s)?;
            brush.SetStretch(CompositionStretch::None)?;
            self.sprite.SetBrush(&brush)?;
            self.sprite.SetSize(Vector2 { x: w as f32, y: h as f32 })?;
            self.surface = Some((s, w, h));
        }
        let Some((surface, ..)) = self.surface.clone() else { return Ok(()) };
        let mut hits = Vec::new();
        let mut over = 0.0;
        draw::draw_on(&surface, &self.fonts, self.scale, |p| over = self.everything(p, now, &mut hits))?;
        self.hits = hits;
        self.over = over;
        if self.scroll > over {
            self.scroll = over;
            refresh();
        }
        Ok(())
    }

    fn lit(&self, at: R) -> bool {
        self.held.is_none() && self.mouse.is_some_and(|(x, y)| at.has(x, y))
    }

    /// Draws the window and notes what can be clicked. Gives how far the page goes on below.
    fn everything(&self, p: &mut Painter, now: &Shown, hits: &mut Vec<(R, Hit)>) -> f32 {
        let l = now.look.silver();
        let s = steel(l.dark);
        let t = |k: W| word(&l.lang, k);
        let size = l.text_scale;
        // Brushed from the upper left, 112 degrees as on the site.
        p.sheen(r(0.0, 0.0, WIDE, HIGH), 0.0, &s.sheet, (0.0, 120.0), (WIDE, HIGH - 120.0));
        if let Some(step) = self.tour {
            self.tour(p, now, &l, &s, step, hits);
            self.window_buttons(p, &l, hits);
            return 0.0;
        }
        p.fill(r(SIDE, 0.0, 1.0, HIGH), 0.0, l.line.alpha(0.6));

        mark(p, r(22.0, 26.0, 40.0, 40.0));
        p.text("Ripple Dock", r(74.0, 25.0, SIDE - 80.0, 22.0), 15.5, true, false, l.text);
        p.text(t(W::SettingsPlain), r(74.0, 46.0, SIDE - 80.0, 18.0), 12.5, false, false, l.faint);
        for (line, (i, (icon, name, _))) in PAGES.iter().enumerate().filter(|(i, _)| listed(*i)).enumerate() {
            let at = r(12.0, NAV_TOP + line as f32 * NAV_STEP, SIDE - 24.0, NAV_H);
            let on = i == self.page && self.query.is_empty();
            if on {
                p.fill(at, NAV_H / 2.0, l.accent);
            } else if self.lit(at) {
                p.fill(at, NAV_H / 2.0, l.hover.alpha(1.4));
            }
            let ink = if on { s.on } else { l.text };
            p.icon(*icon, r(at.x + 12.0, at.y, 20.0, at.h), 16.0, ink);
            p.text(t(*name), r(at.x + 42.0, at.y - 1.0, at.w - 50.0, at.h), 14.0 * size, on, false, ink);
            hits.push((at, Hit::Page(i)));
        }

        let gone = (self.came.elapsed().as_secs_f32() / COMES.as_secs_f32()).min(1.0);
        let slip = 14.0 * (1.0 - gone).powi(3);
        let searching = !self.query.is_empty();
        let (name, says) = if searching { (W::Search, W::SearchSays) } else { (PAGES[self.page].1, PAGES[self.page].2) };
        let field = r(LEFT + INNER - SEARCH_W, 34.0, SEARCH_W, 32.0);
        p.text(t(name), r(LEFT, 26.0, INNER - SEARCH_W - 12.0, 38.0), 28.0 * size, true, false, l.text);
        p.text(t(says), r(LEFT, 62.0, INNER - SEARCH_W - 12.0, 20.0), 13.5 * size, false, false, l.faint);
        p.fill(field, 16.0, s.card);
        let lit = searching || self.looking;
        p.edge(field, 16.0, if lit { 2.0 } else { 1.0 }, if lit { l.accent } else { l.line });
        p.icon('\u{E721}', r(field.x + 12.0, field.y, 14.0, field.h), 13.0, l.faint);
        let words = if searching {
            format!("{}|", self.query)
        } else if self.looking {
            format!("|  {}", t(W::SearchHere))
        } else {
            t(W::SearchHere).to_string()
        };
        p.text(&words, r(field.x + 34.0, field.y + 7.0, field.w - 62.0, 18.0), 13.0, false, false, if searching { l.text } else { l.faint });
        hits.push((field, Hit::Search));
        if searching {
            let x = r(field.x + field.w - 28.0, field.y + 6.0, 20.0, 20.0);
            p.icon('\u{E711}', x, 10.0, l.faint);
            // (before the field's, which lies under it)
            hits.insert(hits.len() - 1, (x, Hit::NoSearch));
        }
        let mut top = STAGE_TOP;
        if self.page == WRAPPED && !searching {
            let over = self.wrapped_page(p, &l, &s, slip, hits);
            self.window_buttons(p, &l, hits);
            return over;
        }
        if self.page == IDEAS && !searching {
            let over = self.ideas_page(p, &l, &s, slip, hits);
            self.window_buttons(p, &l, hits);
            return over;
        }
        if self.page != ABOUT && self.page != NEWS && !searching {
            let at = r(LEFT, STAGE_TOP, INNER, STAGE_H);
            stage(p, at, &s);
            app::preview(p, r(at.x + 14.0, at.y, at.w - 28.0, at.h));
            top += STAGE_H + 16.0;
        }

        let rows = if searching { search_rows(&self.query, now) } else { rows(self.page, now) };
        let high = rows.len() as f32 * ROW;
        let seen = r(LEFT, top, INNER, HIGH - top);
        let over = (high + 24.0 - seen.h).max(0.0);
        p.clip(seen, |p| {
            let card = r(LEFT, top + slip - self.scroll, INNER, high);
            p.fill(card, 16.0, s.card);
            p.edge(card, 16.0, 1.0, l.line.alpha(0.6));
            for (i, row) in rows.iter().enumerate() {
                let at = r(card.x, card.y + i as f32 * ROW, card.w, ROW);
                if i > 0 {
                    p.fill(r(at.x + 56.0, at.y, at.w - 72.0, 1.0), 0.0, l.line.alpha(0.6));
                }
                let mut own = Vec::new();
                let room = self.control(p, &row.control, at, &l, &s, &mut own);
                p.icon(row.icon, r(at.x + 16.0, at.y, 24.0, at.h), 18.0, l.text);
                p.text(&row.title, r(at.x + 56.0, at.y + 10.0, room - 12.0, 21.0), 14.0 * size, true, false, l.text);
                p.text(&row.says, r(at.x + 56.0, at.y + 30.0, room - 12.0, 19.0), 12.5 * size, false, false, l.faint);
                // Only what is seen can be clicked.
                hits.extend(own.into_iter().filter(|(h, _)| h.y + h.h / 2.0 > seen.y && h.y + h.h / 2.0 < HIGH));
            }
            if searching && rows.is_empty() {
                p.text(t(W::NotFound), r(LEFT + 4.0, top + 12.0, INNER, 20.0), 13.0 * size, false, false, l.faint);
            }
            if !searching && self.page == 4 && now.devices.is_empty() {
                p.text(t(W::NoDevices), r(LEFT + 4.0, card.y + high + 12.0, INNER, 20.0), 13.0 * size, false, false, l.faint);
            }
        });

        self.window_buttons(p, &l, hits);
        over
    }

    /// The counting's switch and this year's numbers, laid out as Ripple Island lays them out.
    fn wrapped_page(&self, p: &mut Painter, l: &Look, s: &Steel, slip: f32, hits: &mut Vec<(R, Hit)>) -> f32 {
        let t = |k: W| word(&l.lang, k);
        let size = l.text_scale;
        let on = wrapped::on();
        let sum = wrapped::summary();
        let high = 330.0;
        let seen = r(LEFT, STAGE_TOP, INNER, HIGH - STAGE_TOP);
        let mut own = Vec::new();
        p.clip(seen, |p| {
            let y = STAGE_TOP + slip - self.scroll;
            let card = r(LEFT, y, INNER, high);
            p.fill(card, 16.0, s.card);
            p.edge(card, 16.0, 1.0, l.line.alpha(0.6));
            let (x, w) = (LEFT + 18.0, INNER - 36.0);
            let mut button = |p: &mut Painter, x: f32, words: &str, act: Act| {
                let at = r(x, y + 16.0, p.width(words, 13.0, false).ceil() + 32.0, 30.0);
                if self.lit(at) {
                    p.fill(at, 15.0, l.hover.alpha(1.6));
                }
                p.edge(at, 15.0, 1.5, l.text.alpha(0.44));
                p.text(words, at, 13.0, false, true, l.text);
                own.push((at, Hit::Do(act)));
                x + at.w + 10.0
            };
            let next = button(p, x, t(if on { W::CountOff } else { W::CountOn }), Act::Counting(!on));
            button(p, next, t(if self.sure { W::ForgetSure } else { W::Forget }), Act::Forget);
            let said = t(if on { W::CountSays } else { W::CountIsOff });
            let said = if sum.since.is_empty() { said.to_string() } else { format!("{said} ({})", sum.since) };
            p.text(&said, r(x, y + 56.0, w, 18.0), 12.0 * size, false, false, l.faint);
            let numbers = [(W::Minutes, sum.minutes), (W::Songs, sum.songs), (W::KeyPresses, sum.keys), (W::Clicks, sum.clicks), (W::Copies, sum.copies)];
            let col = w / numbers.len() as f32;
            for (i, (label, n)) in numbers.into_iter().enumerate() {
                let at = x + i as f32 * col;
                p.text(&n.to_string(), r(at, y + 88.0, col - 8.0, 30.0), 22.0 * size, true, false, l.text);
                p.text(t(label), r(at, y + 120.0, col - 8.0, 18.0), 12.0 * size, false, false, l.faint);
            }
            p.fill(r(x, y + 152.0, w, 1.0), 0.0, l.line.alpha(0.6));
            let min = t(W::Min);
            let lists = [
                (W::TopArtists, sum.artists.iter().map(|(k, n)| format!("{k} · {n} {min}")).collect::<Vec<_>>()),
                (W::TopSongs, sum.titles.iter().map(|(k, n)| format!("{k} · {n}×")).collect()),
                (W::TopApps, sum.apps.iter().map(|(k, n)| format!("{k} · {n} {min}")).collect()),
            ];
            let col = w / 3.0;
            for (i, (label, rows)) in lists.into_iter().enumerate() {
                let at = x + i as f32 * col;
                p.text(t(label), r(at, y + 164.0, col - 12.0, 20.0), 13.0 * size, true, false, l.text);
                if rows.is_empty() {
                    p.text(t(W::NothingYet), r(at, y + 192.0, col - 12.0, 18.0), 12.0 * size, false, false, l.faint);
                }
                for (n, row) in rows.iter().enumerate() {
                    p.text(row, r(at, y + 192.0 + n as f32 * 25.0, col - 12.0, 18.0), 12.0 * size, false, false, l.text);
                }
            }
        });
        hits.extend(own.into_iter().filter(|(h, _)| h.y + h.h / 2.0 > seen.y && h.y + h.h / 2.0 < HIGH));
        (high + 24.0 - seen.h).max(0.0)
    }

    /// The suggestions, laid out as Ripple Island lays them out.
    #[allow(clippy::too_many_arguments)]
    fn ideas_page(&self, p: &mut Painter, l: &Look, s: &Steel, slip: f32, hits: &mut Vec<(R, Hit)>) -> f32 {
        let t = |k: W| word(&l.lang, k);
        let size = l.text_scale;
        let list = ideas::list();
        let n = match &list {
            ideas::List::Got(all) => all.len().max(1),
            _ => 1,
        };
        let high = IDEA_TOP + n as f32 * IDEA_ROW + 10.0;
        let seen = r(LEFT, STAGE_TOP, INNER, HIGH - STAGE_TOP);
        let mut own = Vec::new();
        p.clip(seen, |p| {
            let y = STAGE_TOP + slip - self.scroll;
            let card = r(LEFT, y, INNER, high);
            p.fill(card, 16.0, s.card);
            p.edge(card, 16.0, 1.0, l.line.alpha(0.6));
            let (x, w) = (LEFT + 18.0, INNER - 36.0);
            let field = r(x, y + 16.0, w, 38.0);
            p.fill(field, 10.0, s.card);
            p.edge(field, 10.0, if self.writing { 2.0 } else { 1.0 }, if self.writing { l.accent } else { l.line });
            // A long one shows its end, where it is being written.
            let count = self.idea.chars().count();
            let tail: String = self.idea.chars().skip(count.saturating_sub((w / 8.0) as usize)).collect();
            let (words, ink) = match (self.writing, self.idea.is_empty()) {
                (true, true) => (format!("|  {}", t(W::YourIdea)), l.faint),
                (true, false) => (format!("{tail}|"), l.text),
                (false, true) => (t(W::YourIdea).to_string(), l.faint),
                (false, false) => (tail, l.text),
            };
            p.text(&words, r(field.x + 14.0, field.y + 10.0, field.w - 28.0, 18.0), 13.0 * size, false, false, ink);
            own.push((field, Hit::Field));
            let mut button = |p: &mut Painter, x: f32, y: f32, words: &str, act: Act| {
                let at = r(x, y, p.width(words, 13.0, false).ceil() + 32.0, 30.0);
                if self.lit(at) {
                    p.fill(at, 15.0, l.hover.alpha(1.6));
                }
                p.edge(at, 15.0, 1.5, l.text.alpha(0.44));
                p.text(words, at, 13.0, false, true, l.text);
                own.push((at, Hit::Do(act)));
            };
            button(p, x, y + 66.0, t(W::Send), Act::SendIdea);
            p.text(t(W::IdeaHow), r(x, y + 104.0, w, 18.0), 12.0 * size, false, false, l.faint);
            p.text(t(W::ApprovedIdeas), r(x, y + 142.0, w - 140.0, 20.0), 14.0 * size, true, false, l.text);
            let again = t(W::Refresh);
            button(p, x + w - p.width(again, 13.0, false).ceil() - 32.0, y + 136.0, again, Act::Refresh);
            let mut at = y + IDEA_TOP;
            match &list {
                ideas::List::Loading => p.text(t(W::Loading), r(x, at + 6.0, w, 18.0), 12.0 * size, false, false, l.faint),
                ideas::List::Failed => p.text(t(W::LoadFailed), r(x, at + 6.0, w, 18.0), 12.0 * size, false, false, l.faint),
                ideas::List::Got(all) if all.is_empty() => p.text(t(W::NoIdeas), r(x, at + 6.0, w, 18.0), 12.0 * size, false, false, l.faint),
                ideas::List::Got(all) => {
                    for i in all {
                        p.fill(r(x, at, w, 1.0), 0.0, l.line.alpha(0.6));
                        p.text(&format!("\u{1F44D} {}", i.likes), r(x, at + 13.0, 56.0, 18.0), 13.0 * size, false, false, l.text);
                        let title = if i.done { format!("\u{2713} {}", i.title) } else { i.title.clone() };
                        p.text(&title, r(x + 60.0, at + 13.0, w - 160.0, 18.0), 13.0 * size, false, false, l.text);
                        button(p, x + w - 88.0, at + 7.0, t(W::OpenIdea), Act::Idea(i.number));
                        at += IDEA_ROW;
                    }
                }
            }
        });
        // Only what is seen can be clicked.
        hits.extend(own.into_iter().filter(|(h, _)| h.y + h.h / 2.0 > seen.y && h.y + h.h / 2.0 < HIGH));
        (high + 24.0 - seen.h).max(0.0)
    }

    /// Close and minimise, and the ring round what Tab chose.
    fn window_buttons(&self, p: &mut Painter, l: &Look, hits: &mut Vec<(R, Hit)>) {
        for (i, icon, hit) in [(1.0, '\u{E8BB}', Hit::Close), (2.0, '\u{E921}', Hit::Minimise)] {
            let at = r(WIDE - i * TOP_BUTTON, 0.0, TOP_BUTTON, 32.0);
            if self.lit(at) {
                p.fill(at, 0.0, if hit == Hit::Close { c(0xC42B1C) } else { l.hover.alpha(1.6) });
            }
            p.icon(icon, at, 10.0, if self.lit(at) && hit == Hit::Close { c(0xFFFFFF) } else { l.text });
            hits.push((at, hit));
        }
        if let Some((at, _)) = self.focus.and_then(|i| hits.get(i)) {
            p.edge(r(at.x - 3.0, at.y - 3.0, at.w + 6.0, at.h + 6.0), (at.h / 2.0 + 3.0).min(22.0), 2.0, l.accent);
        }
    }

    /// The first start: one step of three, with Back and Next below.
    fn tour(&self, p: &mut Painter, now: &Shown, l: &Look, s: &Steel, step: usize, hits: &mut Vec<(R, Hit)>) {
        let t = |k: W| word(&l.lang, k);
        let size = l.text_scale;
        let (left, inner) = (110.0, WIDE - 220.0);
        mark(p, r(left, 26.0, 52.0, 52.0));
        let (name, says) = TOUR[step];
        p.text(t(name), r(left + 68.0, 24.0, inner - 68.0, 36.0), 26.0 * size, true, false, l.text);
        p.text(t(says), r(left + 68.0, 60.0, inner - 68.0, 20.0), 13.5 * size, false, false, l.faint);
        let mut top = STAGE_TOP;
        if step == 0 {
            let at = r(left, top, inner, STAGE_H);
            stage(p, at, s);
            app::preview(p, r(at.x + 14.0, at.y, at.w - 28.0, at.h));
            top += STAGE_H + 16.0;
        }
        let rows = if step == 1 { Vec::new() } else { tour_rows(step, now, &self.id, !self.secret.is_empty(), self.refused, self.note) };
        if step == 1 {
            let at = r(left, top, inner, 340.0);
            let past = self.came.elapsed().as_secs_f32();
            guide::draw(p, at, past, l);
            let (title, says) = guide::SCENES[guide::scene(past).0];
            let under = at.y + at.h + 26.0;
            p.text(t(title), r(left, under, inner - 180.0, 24.0), 16.0 * size, true, false, l.text);
            p.text(t(says), r(left, under + 26.0, inner - 180.0, 20.0), 13.0 * size, false, false, l.faint);
            let open = r(left + inner - 170.0, under + 6.0, 170.0, 34.0);
            if self.lit(open) {
                p.fill(open, 17.0, l.hover.alpha(1.6));
            }
            p.edge(open, 17.0, 1.5, l.text.alpha(0.55));
            p.text(t(W::OpenPortal), open, 13.0, true, true, l.text);
            hits.push((open, Hit::Do(Act::Web(PORTAL))));
        }
        let card = r(left, top, inner, rows.len() as f32 * ROW);
        if !rows.is_empty() {
            p.fill(card, 16.0, s.card);
            p.edge(card, 16.0, 1.0, l.line.alpha(0.6));
        }
        for (i, row) in rows.iter().enumerate() {
            let at = r(card.x, card.y + i as f32 * ROW, card.w, ROW);
            let lock = step == 2 && row.icon == LOCK;
            let dim = if lock && matches!(row.control, Control::Nothing) { 0.4 } else { 1.0 };
            if lock && dim == 1.0 {
                p.fill(r(at.x + 4.0, at.y + 4.0, at.w - 8.0, at.h - 8.0), 12.0, l.accent.alpha(0.12));
                p.edge(r(at.x + 4.0, at.y + 4.0, at.w - 8.0, at.h - 8.0), 12.0, 1.5, l.accent);
            }
            if i > 0 {
                p.fill(r(at.x + 56.0, at.y, at.w - 72.0, 1.0), 0.0, l.line.alpha(0.6));
            }
            let room = self.control(p, &row.control, at, l, s, hits);
            p.icon(row.icon, r(at.x + 16.0, at.y, 24.0, at.h), 18.0, l.text.alpha(dim));
            p.text(&row.title, r(at.x + 56.0, at.y + 10.0, room - 12.0, 21.0), 14.0 * size, true, false, l.text.alpha(dim));
            p.text(&row.says, r(at.x + 56.0, at.y + 30.0, room - 12.0, 19.0), 12.5 * size, false, false, l.faint.alpha(dim));
        }
        let mid = HIGH - 46.0;
        for i in 0..TOUR.len() {
            let x = WIDE / 2.0 - 22.0 + i as f32 * 18.0;
            p.fill(r(x, mid + 12.0, 8.0, 8.0), 4.0, if i == step { l.accent } else { l.line });
        }
        let mut button = |p: &mut Painter, at: R, text: W, act: Act, main: bool| {
            if main {
                p.fill(at, 17.0, l.accent);
            } else {
                if self.lit(at) {
                    p.fill(at, 17.0, l.hover.alpha(1.6));
                }
                p.edge(at, 17.0, 1.5, l.text.alpha(0.55));
            }
            p.text(t(text), at, 13.5, true, true, if main { s.on } else { l.text });
            hits.push((at, Hit::Do(act)));
        };
        if step > 0 {
            button(p, r(left, mid, 120.0, 34.0), W::Back, Act::Step(step - 1), false);
        }
        let next = r(left + inner - 140.0, mid, 140.0, 34.0);
        if step + 1 < TOUR.len() {
            button(p, next, W::Next, Act::Step(step + 1), true);
        } else {
            button(p, next, W::Done, Act::Done, now.linked);
        }
    }

    /// The control at the row's right end. Gives how wide the text before it may be.
    fn control(&self, p: &mut Painter, control: &Control, row: R, l: &Look, s: &Steel, hits: &mut Vec<(R, Hit)>) -> f32 {
        let (end, mid) = (row.x + row.w - 18.0, row.y + row.h / 2.0);
        let left = match control {
            Control::Switch(key, on) => {
                let at = r(end - 46.0, mid - 13.0, 46.0, 26.0);
                let t = match &self.flip {
                    Some((k, since)) if k == key => (since.elapsed().as_secs_f32() / SLIDES.as_secs_f32()).min(1.0),
                    _ => 1.0,
                };
                let t = 1.0 - (1.0 - t).powi(3);
                let x = if *on { t } else { 1.0 - t };
                p.fill(at, 13.0, l.line);
                p.fill(at, 13.0, l.accent.alpha(x));
                if !on {
                    p.edge(at, 13.0, 1.5, l.faint.alpha(1.0 - x));
                }
                let d = 16.0 + 2.0 * x;
                p.fill(r(at.x + 5.0 + x * 19.0, mid - d / 2.0, d, d), d / 2.0, if *on { s.on } else { l.faint });
                // The whole row flips it.
                hits.push((r(row.x, row.y + 2.0, row.w, row.h - 4.0), Hit::Set(key.clone(), f32::from(!on))));
                at.x
            }
            Control::Slider(key, v, least, most, unit) => {
                let number = r(end - 44.0, mid - 12.0, 44.0, 24.0);
                p.text(&format!("{v}{unit}"), number, 14.0, true, true, l.text);
                let track = r(number.x - 196.0, mid - 2.0, 184.0, 4.0);
                let f = (v - least) / (most - least);
                p.fill(track, 2.0, l.line);
                p.fill(r(track.x, track.y, (track.w * f).max(4.0), track.h), 2.0, l.accent);
                let held = self.held.as_ref().is_some_and(|h| h.0 == *key);
                let area = r(track.x - 10.0, mid - 14.0, track.w + 20.0, 28.0);
                let d = if held || self.lit(area) { 20.0 } else { 17.0 };
                p.fill(r(track.x + track.w * f - d / 2.0, mid - d / 2.0, d, d), d / 2.0, l.accent);
                hits.push((area, Hit::Slide(key.clone(), track, *least, *most)));
                area.x
            }
            Control::Button(act, w) => {
                let text = word(&l.lang, *w);
                let wide = p.width(text, 13.0, true).ceil() + 32.0;
                let at = r(end - wide, mid - 16.0, wide, 32.0);
                let main = matches!(act, Act::Connect | Act::Link);
                if main {
                    p.fill(at, 16.0, l.accent);
                } else {
                    if self.lit(at) {
                        p.fill(at, 16.0, l.hover.alpha(1.6));
                    }
                    p.edge(at, 16.0, 1.5, l.text.alpha(0.55));
                }
                p.text(text, at, 13.0, true, true, if main { s.on } else { l.text });
                hits.push((at, Hit::Do(*act)));
                at.x
            }
            Control::Swatches(key, chosen) => {
                let mut x = end - colours::THEMES.len() as f32 * 30.0;
                let start = x;
                for (i, (_, card, accent)) in colours::THEMES.iter().enumerate() {
                    let at = r(x + 3.0, mid - 12.0, 24.0, 24.0);
                    p.fill(at, 12.0, *card);
                    p.edge(at, 12.0, 1.0, l.text.alpha(0.35));
                    p.fill(r(at.x + 7.0, at.y + 7.0, 10.0, 10.0), 5.0, *accent);
                    if i == *chosen || self.lit(at) {
                        p.ring(at, 14.5, 2.0, if i == *chosen { l.accent } else { l.faint });
                    }
                    hits.push((r(x, mid - 15.0, 30.0, 30.0), Hit::Set(key.clone(), i as f32)));
                    x += 30.0;
                }
                start
            }
            Control::Hex(accent, value) => {
                let pick = r(end - 84.0, mid - 16.0, 84.0, 32.0);
                if self.lit(pick) {
                    p.fill(pick, 16.0, l.hover.alpha(1.6));
                }
                p.edge(pick, 16.0, 1.5, l.text.alpha(0.55));
                p.text(word(&l.lang, W::Pick), pick, 13.0, true, true, l.text);
                hits.push((pick, Hit::Do(Act::Colour(*accent))));
                let field = r(pick.x - 140.0, mid - 16.0, 128.0, 32.0);
                let typed = self.typing.as_ref().filter(|t| t.0 == *accent);
                p.fill(field, 8.0, l.hover);
                p.edge(field, 8.0, if typed.is_some() { 1.5 } else { 1.0 }, if typed.is_some() { l.accent } else { l.line });
                if let Some(c) = Rgba::parse(value) {
                    p.fill(r(field.x + 8.0, mid - 8.0, 16.0, 16.0), 8.0, c);
                }
                let shown = typed.map_or_else(|| value.clone(), |t| format!("#{}_", t.1));
                p.text(&shown, r(field.x + 32.0, field.y, field.w - 36.0, field.h), 13.0, false, false, l.text);
                hits.push((field, Hit::Do(Act::Hex(*accent))));
                field.x
            }
            Control::Part(key, on, i) => {
                let switch = Control::Switch(key.clone(), *on);
                // (it answers with the room left for the text, not with where it begins)
                let left = self.control(p, &switch, row, l, s, hits) + row.x + 56.0;
                let at = r(left - 44.0, mid - 16.0, 32.0, 32.0);
                if self.lit(at) {
                    p.fill(at, 16.0, l.hover.alpha(1.6));
                }
                p.edge(at, 16.0, 1.5, l.text.alpha(0.55));
                // Up the list is left in the pill; from the top, to the end.
                p.icon(if *i == 0 { '\u{E74B}' } else { '\u{E74A}' }, at, 12.0, l.text);
                // (before the row's own, which flips the switch)
                hits.insert(0, (at, Hit::Do(Act::Up(*i))));
                at.x
            }
            Control::Nothing => end,
        };
        left - row.x - 56.0
    }
}

/// The dock's own mark: a pill with rings going out from it.
fn mark(p: &mut Painter, at: R) {
    let u = at.w / 64.0;
    p.moved(at.x, at.y, u, |p| {
        let ink = c(0x14171C);
        p.sheen(r(0.0, 0.0, 64.0, 64.0), 16.0, &[(0.0, c(0xF7F9FA)), (1.0, c(0x8D97A5))], (0.0, 0.0), (64.0, 64.0));
        p.fill(r(9.0, 41.0, 46.0, 13.0), 6.5, ink);
        for (radius, y) in [(12.0, 31.0), (19.0, 29.0)] {
            p.clip(r(0.0, 0.0, 64.0, y), |p| p.ring(r(0.0, y - 32.0, 64.0, 64.0), radius, 3.5, ink.alpha(0.55)));
        }
    });
}

/// The wall behind the preview, with a few rings.
fn stage(p: &mut Painter, at: R, s: &Steel) {
    p.sheen(at, 16.0, &s.wall, (at.x, at.y), (at.x, at.y + at.h));
    p.clip(at, |p| {
        for (i, radius) in [70.0, 140.0, 220.0, 310.0].into_iter().enumerate() {
            p.ring(at, radius, 1.5, Rgba(255, 255, 255, 60 - 13 * i as u8));
        }
    });
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            // All of the window is drawn here; Windows keeps its shadow and round corners.
            WM_NCCALCSIZE if wp.0 != 0 => return LRESULT(0),
            WM_NCHITTEST => {
                let mut p = POINT { x: (lp.0 as i16) as i32, y: ((lp.0 >> 16) as i16) as i32 };
                let _ = ScreenToClient(h, &mut p);
                let bar = with(|a| {
                    let (x, y) = (p.x as f32 / a.scale, p.y as f32 / a.scale);
                    y < TOP && a.hit((x, y)).is_none()
                });
                return LRESULT(if bar == Some(true) { HTCAPTION } else { HTCLIENT } as isize);
            }
            WM_REFRESH => drop(with(Panel::draw)),
            WM_TIMER => {
                let on = with(|a| {
                    a.draw();
                    a.moves()
                });
                if on != Some(true) {
                    let _ = KillTimer(Some(h), wp.0);
                }
            }
            WM_MOUSEMOVE => {
                let t = with(|a| {
                    let at = a.at(lp);
                    let was = a.mouse.replace(at);
                    if was.is_none() {
                        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                        let _ = TrackMouseEvent(&mut t);
                    }
                    if let Some((k, track, least, most)) = &a.held {
                        return Some(Then::Set(k.clone(), slid(*track, at.0, *least, *most)));
                    }
                    if was.and_then(|w| a.hit(w)) != a.hit(at) {
                        a.draw();
                    }
                    None
                });
                then(h, t.flatten());
            }
            WM_MOUSELEAVE => drop(with(|a| {
                a.mouse = None;
                a.draw();
            })),
            WM_LBUTTONDOWN => {
                let t = with(|a| {
                    let at = a.at(lp);
                    a.focus = None;
                    let i = a.hit(at);
                    // Typing goes to the suggestion only once its field is clicked.
                    let writing = match i.map(|i| &a.hits[i].1) {
                        Some(Hit::Field) => true,
                        Some(Hit::Do(Act::SendIdea)) => a.writing,
                        _ => false,
                    };
                    let looking = matches!(i.map(|i| &a.hits[i].1), Some(Hit::Search));
                    if writing != a.writing || looking != a.looking {
                        a.writing = writing;
                        a.looking = looking;
                        a.draw();
                    }
                    i.and_then(|i| a.press(i, Some(at.0)))
                });
                then(h, t.flatten());
            }
            WM_LBUTTONUP => {
                if with(|a| a.held.is_some()) == Some(true) {
                    let _ = ReleaseCapture();
                }
            }
            WM_CAPTURECHANGED => drop(with(|a| {
                a.held = None;
                a.draw();
            })),
            WM_MOUSEWHEEL => drop(with(|a| {
                a.scroll = (a.scroll - ((wp.0 >> 16) as i16) as f32 / 120.0 * 60.0).clamp(0.0, a.over);
                a.draw();
            })),
            WM_CHAR if with(|a| a.typing.is_some()) == Some(true) => {
                type_hex(&char::from_u32(wp.0 as u32).map(String::from).unwrap_or_default());
            }
            WM_KEYDOWN if wp.0 == b'V' as usize && GetKeyState(VK_CONTROL.0 as i32) < 0 && with(|a| a.typing.is_some()) == Some(true) => {
                type_hex(&clipboard(h).unwrap_or_default());
            }
            WM_CHAR if with(|a| a.typing.is_none() && a.tour.is_none()) == Some(true) => {
                if let Some(c) = char::from_u32(wp.0 as u32) {
                    with(|a| a.typed(c));
                }
            }
            // Escape and Enter go to the field, not to the window.
            WM_KEYDOWN if with(|a| a.typing.is_some()) == Some(true) => {}
            WM_KEYDOWN if wp.0 == b'V' as usize && GetKeyState(VK_CONTROL.0 as i32) < 0 => {
                if with(|a| a.tour == Some(TOUR.len() - 1)) == Some(true) {
                    // The ID first; after a refusal, what looks like a secret is one.
                    let is_secret = with(|a| a.refused) == Some(true) && clipboard(h).and_then(|t| client_secret(&t)).is_some();
                    if is_secret { paste_secret(h) } else { paste(h) }
                }
            }
            WM_KEYDOWN => {
                let now = app::shown();
                then(h, with(|a| a.key(wp.0 as u16, now.as_ref())).flatten());
            }
            WM_DPICHANGED if staged().is_none() => {
                let to = *(lp.0 as *const RECT);
                with(|a| a.scale = GetDpiForWindow(h) as f32 / 96.0);
                let scale = with(|a| a.scale).unwrap_or(1.0);
                let _ = SetWindowPos(h, None, to.left, to.top, (WIDE * scale).round() as i32, (HIGH * scale).round() as i32, SWP_NOZORDER | SWP_NOACTIVATE);
                with(Panel::draw);
            }
            WM_DESTROY => {
                OPEN.set(0);
                drop(PANEL.take());
            }
            _ => return DefWindowProcW(h, msg, wp, lp),
        }
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery::{Device, Kind};

    fn now(lang: &str) -> Shown {
        let d = |kind, name: &str| Device { kind, name: name.into(), percent: 40, charging: false };
        Shown {
            settings: Settings::default(),
            look: Look { lang: lang.into(), ..Look::default() },
            devices: vec![d(Kind::Mouse, "Mouse"), d(Kind::Pad, "Pad")],
            linked: false,
            in_call: false,
            known: false,
        }
    }

    #[test]
    fn every_switch_flips_what_it_shows_and_back() {
        for page in 0..PAGES.len() {
            for i in 0..rows(page, &now("en")).len() {
                let mut s = now("en");
                let is = |s: &Shown| match &rows(page, s)[i].control {
                    Control::Switch(k, on) | Control::Part(k, on, _) => Some((k.clone(), *on)),
                    _ => None,
                };
                let Some((key, on)) = is(&s) else { continue };
                set(&mut s.settings, &key, f32::from(!on));
                assert_eq!(is(&s), Some((key.clone(), !on)));
                set(&mut s.settings, &key, f32::from(on));
                assert_eq!(s.settings, Settings::default(), "{key:?}");
            }
        }
    }

    #[test]
    fn a_slider_stops_at_its_ends_and_in_whole_steps() {
        let track = r(100.0, 0.0, 180.0, 4.0);
        assert_eq!([0.0, 100.0, 190.0, 280.0, 900.0].map(|x| slid(track, x, 1.0, 6.0)), [1.0, 1.0, 4.0, 6.0, 6.0]);
        let mut s = Settings::default();
        set(&mut s, &Key::Low, 35.0);
        set(&mut s, &Key::People, 3.0);
        assert_eq!((s.low, s.people), (35, 3));
    }

    #[test]
    fn a_word_finds_a_setting_and_both_histories_agree() {
        assert!(found("szklo", "Szkło, jak w rustyfiles"));
        assert!(found("colour accent", "Your accent color"));
        assert!(!found("lyrics", "Battery"));
        let of = |lang| news(lang).iter().map(|n| n.0).collect::<Vec<_>>();
        assert!(!of("en").is_empty());
        assert_eq!(of("en"), of("pl"));
    }

    #[test]
    fn the_button_goes_round_all_the_animations() {
        let mut name = Settings::default().song_move;
        let seen: Vec<W> = (0..8).map(|_| { let w = move_word(&name); name = next_move(&name); w }).collect();
        assert_eq!(name, "auto");
        assert!(seen.iter().enumerate().all(|(i, w)| !seen[..i].contains(w)));
    }

    #[test]
    fn only_a_client_id_is_taken_from_the_clipboard() {
        assert_eq!(client_id(" 123456789012345678\r\n"), Some("123456789012345678".into()));
        for bad in ["", "1234", "12345678901234567a", "123456789012345678901", "a secret"] {
            assert_eq!(client_id(bad), None);
        }
    }

    #[test]
    fn the_secret_stays_grey_until_the_id_is_refused() {
        let lock = |refused| tour_rows(2, &now("pl"), "123456789012345678", false, refused, None).into_iter().find(|r| r.icon == LOCK).unwrap();
        assert!(matches!(lock(false).control, Control::Nothing));
        assert!(matches!(lock(true).control, Control::Button(Act::PasteSecret, _)));
        assert_eq!(client_secret(" aB3-_aB3-_aB3-_aB3-_aB3-_aB3-_xy\r\n").map(|s| s.len()), Some(32));
        for bad in ["", "123456789012345678", "not a secret, but a long sentence"] {
            assert_eq!(client_secret(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_tour_texts_fit() {
        use windows::Win32::Graphics::DirectWrite::{DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory};
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.unwrap();
        let fonts = Fonts::new(&dwrite, "Segoe UI Variable Text");
        for lang in ["en", "pl"] {
            for step in 0..TOUR.len() {
                for (id, note) in [("", None), ("123456789012345678", Some(W::NotAnId)), ("123456789012345678", Some(W::Refused)), ("123456789012345678", Some(W::Waiting)), ("123456789012345678", Some(W::NotASecret))] {
                    for row in [false, true].into_iter().flat_map(|refused| tour_rows(step, &now(lang), id, refused, refused, note)) {
                        let taken = match &row.control {
                            Control::Button(_, w) => fonts.width(word(lang, *w), 13.0, true) + 33.0,
                            _ => 0.0,
                        };
                        let room = WIDE - 220.0 - 18.0 - 56.0 - 12.0 - taken;
                        assert!(fonts.width(&row.title, 14.0, true) < room && fonts.width(&row.says, 12.5, false) < room, "{lang}: {} / {}", row.title, row.says);
                    }
                }
            }
        }
    }

    /// Beside its control every text has room, in both languages.
    #[test]
    fn the_texts_fit() {
        use windows::Win32::Graphics::DirectWrite::{DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory};
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.unwrap();
        let fonts = Fonts::new(&dwrite, "Segoe UI Variable Text");
        for lang in ["en", "pl"] {
            for page in 0..PAGES.len() {
                for row in rows(page, &now(lang)) {
                    let taken = match &row.control {
                        Control::Switch(..) => 46.0,
                        Control::Part(..) => 98.0,
                        Control::Slider(..) => 250.0,
                        Control::Swatches(..) => colours::THEMES.len() as f32 * 30.0,
                        Control::Hex(..) => 224.0,
                        Control::Button(_, w) => fonts.width(word(lang, *w), 13.0, true) + 33.0,
                        Control::Nothing => 0.0,
                    };
                    let room = INNER - 18.0 - 56.0 - 12.0 - taken;
                    assert!(fonts.width(&row.title, 14.0, true) < room && fonts.width(&row.says, 12.5, false) < room, "{lang}: {} / {}", row.title, row.says);
                }
            }
        }
    }
}
