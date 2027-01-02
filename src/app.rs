//! The pills, one per screen, and what the user does with them. All on one thread; other threads send events.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use rf_glass::{GlassOptions, GlassState, LookParams};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::UI::Color;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{ScalarKeyFrameAnimation, 
    AnimationIterationBehavior, CompositionDrawingSurface, CompositionRoundedRectangleGeometry, CompositionStretch, CompositionSurfaceBrush, ContainerVisual, InsetClip, SpriteVisual,
};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Controls::{
    TOOLTIPS_CLASSW, TTDT_INITIAL, TTF_SUBCLASS, TTM_ADDTOOLW, TTM_POP, TTM_SETDELAYTIME, TTM_UPDATETIPTEXTW, TTN_SHOW, NMHDR, SetWindowTheme, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW, WM_MOUSELEAVE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Interface, PCSTR, PCWSTR, PWSTR, Result, w};

use crate::songmove::{self, Pose, Style};
use crate::battery::{self, Device};
use crate::{audio, colours, sound};
use crate::lyrics::{self, LyricLine};
use crate::verses::{self, Pen, Room, Verse, Verses};
use crate::device::RenderDevice;
use crate::discord::{Ask, Discord};
use crate::dock::{self, Slot};
use crate::draw::{self, Fonts, Painter, R, r};
use crate::events::{AppEvent, EventSender, WM_APP_DOCK, WM_APP_EVENT, WM_APP_SHOW};
use crate::look::{Look, Rgba, Watch};
use crate::plan::{self, Model, Plan, What};
use crate::session::MusicService;
use crate::settings::{self, Keys, Settings};
use crate::timeline::{MusicAction, estimate_position};
use crate::words::{W, w as word};
use crate::{autostart, installed, menu, panel};

pub const HUB: PCWSTR = w!("RippleDockHub");
const PILL: PCWSTR = w!("RippleDock");

const TICK: usize = 1;
const FLOW: usize = 2;
/// The dock says it moved many times in a moment; it is looked at once after it.
const LOOK: usize = 3;
const SING: usize = 4;
/// The colours go over into new ones.
const HUE: usize = 5;
const HUE_STEPS: u32 = 16;

/// How long a pill takes to its new width.
const FLOWS: Duration = Duration::from_millis(260);
/// rustyfiles starts its dock again now and then. Only a dock that stays away is none.
const NO_DOCK: Duration = Duration::from_secs(12);
/// Let go by the hand it gives a little, like jelly.
const SOFT: Duration = Duration::from_millis(420);
/// The cover becomes a record.
const TURNS: Duration = Duration::from_millis(280);
/// How long "by the song" waits for the next song's cover to come.
const COVER_WAIT: Duration = Duration::from_millis(600);
/// How long "as on Wyspa" waits for Wyspa to say which way.
const ISLAND_WAIT: Duration = Duration::from_millis(900);
/// One round of the record: 33 a minute.
const ROUND: Duration = Duration::from_millis(1800);
/// How much of the left end can be taken hold of (units), and how large the record's picture is.
const GRIP: f32 = 9.0;
const PLATE: f32 = 40.0;
/// The size of the song's words.
const VERSE: f32 = 11.5;

const GREEN: (Rgba, Rgba) = (Rgba(0x6C, 0xCB, 0x7F, 255), Rgba(0x0F, 0x7B, 0x3A, 255));
const ORANGE: (Rgba, Rgba) = (Rgba(0xFF, 0xA9, 0x3C, 255), Rgba(0xB8, 0x62, 0x00, 255));

struct Bar {
    hwnd: HWND,
    slot: Slot,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    shape: CompositionRoundedRectangleGeometry,
    back: SpriteVisual,
    content: SpriteVisual,
    brush: CompositionSurfaceBrush,
    surface: Option<(CompositionDrawingSurface, i32, i32)>,
    plan: Plan,
    /// Widths (px): on the way from, seen now, to.
    flow: (f32, f32, f32),
    since: Instant,
    /// The window's own rectangle.
    placed: (i32, i32, i32, i32),
    /// Where the window's region begins: left of it nothing is drawn or clicked.
    cut: i32,
    /// When something last came in softly.
    faded: Instant,
    shown: bool,
    /// The song's words, over the content; and whether they are there now.
    verses: Verses,
    singing: bool,
    glass: bool,
    options: Option<GlassOptions>,
    hover: Option<What>,
    tip: HWND,
    /// The cover, or the record it becomes: a picture of its own, so that Windows turns it and nothing is drawn anew.
    disc: SpriteVisual,
    disc_brush: CompositionSurfaceBrush,
    /// Keeps what the cover has reached from showing beside it.
    behind: InsetClip,
    /// The same picture from the song's end on: it stays at the right while the song goes out with the left end.
    rest: SpriteVisual,
    rest_brush: CompositionSurfaceBrush,
    rest_clip: InsetClip,
    /// Windows is moving the pill to its new width.
    gliding: bool,
    /// Its surface, and what is on it: how far it is a record, and how often the cover had changed.
    plate: Option<(CompositionDrawingSurface, f32, u32)>,
    /// 0 a cover, 1 a record; and when it was last moved on.
    record: f32,
    stepped: Instant,
    turning: bool,
    /// The pointer is on the grip.
    grip: bool,
    /// In the hand: the pointer's x and the width (px) when it was taken, and the widths it goes between.
    held: Option<Held>,
    /// The window stays so wide (px) meanwhile: moved at every step, it would tremble.
    wide: f32,
}

#[derive(Clone, Copy)]
struct Held {
    x: i32,
    width: f32,
    small: f32,
    full: f32,
}

/// The width under the hand: it follows between its two ends, and gives a little past them.
fn pulled(h: Held, x: i32) -> f32 {
    let w = h.width + (h.x - x) as f32;
    let give = |over: f32| 14.0 * (1.0 - (-over / 40.0).exp());
    if w > h.full {
        h.full + give(w - h.full)
    } else if w < h.small {
        h.small - give(h.small - w)
    } else {
        w
    }
}

/// From 0 to 1, a little past it and back.
fn soft(t: f32) -> f32 {
    let u = t - 1.0;
    1.0 + 2.2 * u * u * u + 1.2 * u * u
}

pub struct App {
    hub: HWND,
    rx: Receiver<AppEvent>,
    dev: RenderDevice,
    fonts: Fonts,
    /// As rustyfiles gives it, and as it is shown (`Look::silver`).
    given: Look,
    look: Look,
    watch: Watch,
    /// The colours on the way from and to, and how far.
    hue: (Look, Look, u32),
    /// The playing cover's colour.
    cover_colour: Option<Rgba>,
    /// When the style sheet was last written.
    css: Option<std::time::SystemTime>,
    /// Wyspa's settings, and when its file was written.
    island: Option<(std::time::SystemTime, colours::Island)>,
    settings: Settings,
    model: Model,
    bars: Vec<Bar>,
    faces: HashMap<String, ID2D1Bitmap1>,
    cover: Option<(std::sync::Arc<Vec<u8>>, Option<ID2D1Bitmap1>)>,
    covers: u32,
    /// The song before this one, while it slides out.
    before: Option<Before>,
    /// The song (title, artist) whose words were asked for, and what came.
    lyrics: Option<((String, String), Vec<LyricLine>)>,
    /// Where the words' thread answers to.
    tx: EventSender,
    music: Option<MusicService>,
    batteries: Option<Sender<()>>,
    discord: Discord,
    #[cfg(feature = "demo")]
    _demo: Option<()>,
    hook: Option<(u32, HWINEVENTHOOK)>,
    dock_seen: Instant,
    checked: Instant,
}

/// What is kept of a song while the next one takes its place.
struct Before {
    title: String,
    artist: String,
    art: Option<ID2D1Bitmap1>,
    /// How often the cover had changed, when the next song was seen.
    covers: u32,
    noticed: Instant,
    /// When and how the change began.
    start: Option<(Instant, Style)>,
}

impl Before {
    /// Where the old song and the new one are now.
    fn poses(&self) -> (Pose, Pose) {
        match self.start {
            Some((since, s)) => s.poses(since.elapsed().as_secs_f32() / (s.millis() as f32 / 1000.0)),
            // Not begun: the old one, whole.
            None => Style::Fade.poses(0.0),
        }
    }
}

/// Draws one of the two songs where its pose has it: `pivot` keeps its place
/// when the size changes, `(w, h)` is what a whole step is.
fn posed(p: &mut Painter, pose: Pose, pivot: (f32, f32), (w, h): (f32, f32), f: impl FnOnce(&mut Painter)) {
    let s = pose.scale;
    p.faded(pose.alpha, |p| p.moved(pivot.0 * (1.0 - s) + pose.dx * w, pivot.1 * (1.0 - s) + pose.dy * h, s, f));
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static HUB_WINDOW: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

thread_local! {
    // A word about a cable that waits to be shown.
    static NOTE: std::cell::Cell<Option<(HWND, char, String)>> = const { std::cell::Cell::new(None) };
}

/// Windows calls back into the window's procedure from inside our calls; then `f` is left out, and the next tick makes up for it.
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

pub fn start() -> Result<()> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        for (name, proc) in [(HUB, hub_proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT), (PILL, pill_proc)] {
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(proc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hIcon: LoadIconW(Some(instance.into()), PCWSTR(1 as *const u16)).unwrap_or_default(),
                lpszClassName: name,
                ..Default::default()
            };
            RegisterClassExW(&wc);
        }
        // A window of its own, never seen: the pills come and go with the screens.
        let hub = CreateWindowExW(WS_EX_TOOLWINDOW, HUB, w!("Ripple Dock"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance.into()), None)?;
        HUB_WINDOW.set(hub.0 as isize);
        let (tx, rx) = EventSender::new(hub);
        let mut watch = Watch::new();
        let given = watch.changed().unwrap_or_default();
        let settings = settings::load();
        let mut look = colours::themed(&given, settings.theme_name(), own_colours(&settings));
        look.solid |= !settings.glass;
        let keys = Keys::open(&settings.discord);
        let dev = RenderDevice::new()?;
        #[cfg(feature = "demo")]
        let demo = std::env::args().any(|a| a == "--demo");
        #[cfg(not(feature = "demo"))]
        let demo = false;
        let mut app = App {
            hub,
            rx,
            fonts: Fonts::new(&dev.dwrite, &look.font),
            dev,
            given,
            hue: (look.clone(), look.clone(), HUE_STEPS),
            cover_colour: None,
            css: css_changed(),
            island: None,
            look,
            watch,
            model: Model { unknown_discord: keys.is_none() && !demo, ..Model::default() },
            settings,
            bars: Vec::new(),
            faces: HashMap::new(),
            cover: None,
            covers: 0,
            before: None,
            lyrics: None,
            tx: tx.clone(),
            music: (!demo).then(|| MusicService::start(tx.clone())),
            batteries: (!demo).then(|| battery::start(tx.clone())),
            #[cfg(feature = "demo")]
            _demo: demo.then(|| crate::demo::start(tx.clone())),
            discord: Discord::start(tx, keys.filter(|k| !demo && !k.access.is_empty())),
            hook: None,
            dock_seen: Instant::now().checked_sub(NO_DOCK).unwrap_or_else(Instant::now),
            checked: Instant::now(),
        };
        app.set_glass();
        app.hear_island();
        app.dress();
        app.place();
        app.theme();
        // The first start: how to use it, and the user's own Discord app.
        #[cfg(feature = "demo")]
        let tour = if demo { std::env::var_os("RIPPLEDOCK_WELCOME").is_some() } else { !app.settings.welcomed && app.settings.discord.is_empty() };
        #[cfg(not(feature = "demo"))]
        let tour = !app.settings.welcomed && app.settings.discord.is_empty();
        APP.set(Some(app));
        SetTimer(Some(hub), TICK, 1000, None);
        if tour {
            change(|s| s.welcomed = true);
            panel::welcome();
        }
    }
    Ok(())
}

/// Takes the glass off and lets everything go.
pub fn end() {
    if let Some(mut a) = APP.take() {
        for b in a.bars.drain(..) {
            b.close();
        }
        if let Some((_, h)) = a.hook.take() {
            let _ = unsafe { UnhookWinEvent(h) };
        }
    }
}

unsafe extern "system" fn moved(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW.0 && !h.is_invalid() {
        unsafe {
            let _ = PostMessageW(Some(HWND(HUB_WINDOW.get() as *mut _)), WM_APP_DOCK, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn hub_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TIMER if wp.0 == TICK => {
                if with(App::tick) == Some(true) {
                    let _ = DestroyWindow(hwnd);
                }
            }
            WM_TIMER if wp.0 == FLOW => drop(with(App::flow)),
            WM_TIMER if wp.0 == SING => drop(with(App::sing)),
            WM_TIMER if wp.0 == HUE => drop(with(App::hue_on)),
            WM_TIMER if wp.0 == LOOK => {
                let _ = KillTimer(Some(hwnd), LOOK);
                with(App::place);
            }
            WM_APP_DOCK => {
                SetTimer(Some(hwnd), LOOK, 30, None);
            }
            WM_APP_EVENT => {
                with(App::events);
                if let Some((pill, icon, text)) = NOTE.take() {
                    menu::note(pill, icon, text);
                }
            }
            WM_APP_SHOW => panel::show(),
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                SetTimer(Some(hwnd), LOOK, 300, None);
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            WM_DEVICECHANGE => {
                with(|a| a.batteries.as_ref().map(|b| b.send(())));
                return LRESULT(1);
            }
            WM_DESTROY => {
                end();
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
    LRESULT(0)
}

unsafe extern "system" fn pill_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let at = || ((lp.0 as i16) as f32, ((lp.0 >> 16) as i16) as f32);
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            with(|a| a.hover(hwnd, Some(at())));
        }
        WM_MOUSELEAVE => {
            with(|a| a.hover(hwnd, None));
        }
        WM_LBUTTONDOWN => {
            with(|a| a.take(hwnd, at()));
        }
        WM_CAPTURECHANGED => {
            with(|a| a.let_go(hwnd));
        }
        WM_SETCURSOR if with(|a| a.on_grip(hwnd)) == Some(true) => unsafe {
            SetCursor(LoadCursorW(None, IDC_SIZEWE).ok());
            return LRESULT(1);
        },
        WM_LBUTTONUP if with(|a| a.let_go(hwnd)) == Some(true) => {
            let _ = unsafe { ReleaseCapture() };
        }
        WM_LBUTTONUP => {
            if with(|a| a.click(hwnd, at())) == Some(true) {
                panel::show();
            }
        }
        WM_RBUTTONUP => menu::show(hwnd),
        // The tooltip stands above the pill, not over it.
        WM_NOTIFY if unsafe { (*(lp.0 as *const NMHDR)).code } == TTN_SHOW => unsafe {
            let tip = (*(lp.0 as *const NMHDR)).hwndFrom;
            let (mut t, mut p) = (RECT::default(), RECT::default());
            if GetWindowRect(tip, &mut t).is_ok() && GetWindowRect(hwnd, &mut p).is_ok() {
                let _ = SetWindowPos(tip, None, t.left, p.top - (t.bottom - t.top) - 6, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                return LRESULT(1);
            }
        },
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

fn color(c: Rgba) -> Color {
    Color { R: c.0, G: c.1, B: c.2, A: c.3 }
}

impl Bar {
    fn new(dev: &RenderDevice, slot: Slot) -> Result<Bar> {
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP;
            let hwnd = CreateWindowExW(ex, PILL, w!("Ripple Dock"), WS_POPUP, slot.right - 1, slot.top, 1, slot.height, None, None, Some(instance.into()), None)?;
            let c = &dev.compositor;
            let target = c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, true)?;
            let root = c.CreateContainerVisual()?;
            target.SetRoot(&root)?;
            let shape = c.CreateRoundedRectangleGeometry()?;
            root.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
            let (back, content) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
            back.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
            let brush = c.CreateSurfaceBrush()?;
            brush.SetStretch(CompositionStretch::None)?;
            brush.SetHorizontalAlignmentRatio(0.0)?;
            brush.SetVerticalAlignmentRatio(0.0)?;
            content.SetBrush(&brush)?;
            root.Children()?.InsertAtTop(&back)?;
            root.Children()?.InsertAtTop(&content)?;
            let (disc, disc_brush) = (c.CreateSpriteVisual()?, c.CreateSurfaceBrush()?);
            disc_brush.SetStretch(CompositionStretch::None)?;
            disc.SetBrush(&disc_brush)?;
            disc.SetIsVisible(false)?;
            let behind = c.CreateInsetClip()?;
            content.SetClip(&behind)?;
            let (rest, rest_brush, rest_clip) = (c.CreateSpriteVisual()?, c.CreateSurfaceBrush()?, c.CreateInsetClip()?);
            rest_brush.SetStretch(CompositionStretch::None)?;
            rest_brush.SetHorizontalAlignmentRatio(0.0)?;
            rest_brush.SetVerticalAlignmentRatio(0.0)?;
            rest.SetBrush(&rest_brush)?;
            rest.SetClip(&rest_clip)?;
            root.Children()?.InsertAtTop(&rest)?;
            root.Children()?.InsertAtTop(&disc)?;
            let tip = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                TOOLTIPS_CLASSW,
                None,
                WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX),
                0,
                0,
                0,
                0,
                Some(hwnd),
                None,
                Some(instance.into()),
                None,
            )
            .unwrap_or_default();
            let verses = Verses::new(c, &content.cast::<ContainerVisual>()?)?;
            let b = Bar {
                hwnd,
                slot,
                _target: target,
                root,
                shape,
                back,
                content,
                brush,
                verses,
                singing: false,
                surface: None,
                plan: Plan::default(),
                flow: (0.0, 0.0, 0.0),
                since: Instant::now(),
                placed: (0, 0, 0, 0),
                cut: -1,
                faded: Instant::now(),
                shown: false,
                glass: false,
                options: None,
                hover: None,
                tip,
                disc,
                disc_brush,
                behind,
                rest,
                rest_brush,
                rest_clip,
                gliding: false,
                plate: None,
                record: 0.0,
                stepped: Instant::now(),
                turning: false,
                grip: false,
                held: None,
                wide: 0.0,
            };
            b.tell(TTM_ADDTOOLW, "");
            SendMessageW(tip, TTM_SETDELAYTIME, Some(WPARAM(TTDT_INITIAL as usize)), Some(LPARAM(500)));
            Ok(b)
        }
    }

    fn tip_theme(&self, dark: bool) {
        let _ = unsafe { SetWindowTheme(self.tip, if dark { w!("DarkMode_Explorer") } else { w!("Explorer") }, None) };
    }

    /// Sends the tooltip its text.
    fn tell(&self, msg: u32, text: &str) {
        let mut wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let t = TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_SUBCLASS,
            hwnd: self.hwnd,
            uId: 1,
            rect: RECT { left: 0, top: 0, right: 20_000, bottom: 2_000 },
            lpszText: PWSTR(wide.as_mut_ptr()),
            ..Default::default()
        };
        unsafe {
            SendMessageW(self.tip, msg, None, Some(LPARAM(&raw const t as isize)));
        }
    }

    fn close(self) {
        rf_glass::detach(self.hwnd.0 as isize);
        unsafe {
            let _ = DestroyWindow(self.tip);
            let _ = DestroyWindow(self.hwnd);
        }
    }

    fn flows(&self) -> bool {
        self.flow.1 != self.flow.2
    }

    /// Turns the record, or lets it stand as it is.
    fn turn(&mut self, on: bool) {
        if on == self.turning {
            return;
        }
        self.turning = on;
        let angle = HSTRING::from("RotationAngleInDegrees");
        let done = || -> Result<()> {
            if !on {
                return self.disc.StopAnimation(&angle);
            }
            let a = self.disc.Compositor()?.CreateScalarKeyFrameAnimation()?;
            let even = self.disc.Compositor()?.CreateLinearEasingFunction()?;
            a.InsertExpressionKeyFrame(0.0, &HSTRING::from("Mod(this.StartingValue, 360)"))?;
            a.InsertExpressionKeyFrameWithEasingFunction(1.0, &HSTRING::from("Mod(this.StartingValue, 360) + 360"), &even)?;
            a.SetDuration(span(ROUND))?;
            a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            self.disc.StartAnimation(&angle, &a)
        };
        if let Err(e) = done() {
            crate::log::debug(&format!("the record doesn't turn: {e}"));
        }
    }

    /// What is new in the pill comes softly (the compositor does it, so nothing stalls it).
    fn fade(&mut self) {
        // Clicked over and over it would only blink: then it comes at once.
        if std::mem::replace(&mut self.faded, Instant::now()).elapsed() < 3 * FLOWS {
            return;
        }
        let done = || -> Result<()> {
            let a = self.content.Compositor()?.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrame(0.0, 0.15)?;
            a.InsertKeyFrame(0.35, 0.3)?;
            a.InsertKeyFrame(1.0, 1.0)?;
            a.SetDuration(span(FLOWS))?;
            self.content.StartAnimation(&HSTRING::from("Opacity"), &a)
        };
        if let Err(e) = done() {
            crate::log::debug(&format!("no fade: {e}"));
        }
    }

    /// Back upright, onward and not back: a cover stands straight.
    fn upright(&mut self) {
        self.turning = false;
        let done = || -> Result<()> {
            let a = self.disc.Compositor()?.CreateScalarKeyFrameAnimation()?;
            a.InsertExpressionKeyFrame(0.0, &HSTRING::from("Mod(this.StartingValue, 360)"))?;
            a.InsertKeyFrame(1.0, 360.0)?;
            a.SetDuration(span(TURNS))?;
            self.disc.StartAnimation(&HSTRING::from("RotationAngleInDegrees"), &a)
        };
        if let Err(e) = done() {
            crate::log::debug(&format!("the cover isn't upright: {e}"));
        }
    }

    fn hide(&mut self) {
        if self.shown {
            self.shown = false;
            self.flow = (0.0, 0.0, 0.0);
            (self.held, self.wide, self.grip) = (None, 0.0, false);
            self.turn(false);
            self.glass_off();
            let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        }
    }

    fn glass_off(&mut self) {
        if self.options.take().is_some() {
            rf_glass::detach(self.hwnd.0 as isize);
        }
        self.glass = false;
    }

    /// The cover's middle, from the pill's left end.
    fn mid(&self) -> f32 {
        self.slot.unit * (plan::SIDE + plan::COVER / 2.0 + (plan::SMALL_SIDE + plan::DISC / 2.0 - plan::SIDE - plan::COVER / 2.0) * self.record)
    }

    fn disc_x(&self, left: f32) -> f32 {
        (left + self.mid() - (self.slot.unit * PLATE).ceil() / 2.0).round()
    }

    /// Gives the way to the new width to Windows' compositor: it moves with the screen's own beat, whatever this program is busy
    /// with. What is left of the change goes out with the left end, the rest stays where it is.
    fn glide(&mut self, was: &Plan) -> Result<()> {
        let w = self.placed.2 as f32;
        let split = (stays_from(was, &self.plan) * self.slot.unit).floor();
        if split <= 0.0 || self.wide > 0.0 || self.record > 0.0 || !self.shown {
            self.gliding = false;
            return Ok(());
        }
        let (from, _, to) = self.flow;
        let c = self.content.Compositor()?;
        // The same curve as the glass follows: 1 - (1 - t)³.
        let ease = c.CreateCubicBezierEasingFunction(Vector2 { x: 1.0 / 3.0, y: 1.0 }, Vector2 { x: 2.0 / 3.0, y: 1.0 })?;
        let way = |start: Option<f32>, end: f32| -> Result<ScalarKeyFrameAnimation> {
            let a = c.CreateScalarKeyFrameAnimation()?;
            match start {
                Some(v) => a.InsertKeyFrame(0.0, v)?,
                None => a.InsertExpressionKeyFrame(0.0, &HSTRING::from("this.StartingValue"))?,
            }
            a.InsertKeyFrameWithEasingFunction(1.0, end, &ease)?;
            a.SetDuration(span(FLOWS))?;
            Ok(a)
        };
        let offset = HSTRING::from("Offset.X");
        self.shape.StartAnimation(&offset, &way(None, w - to)?)?;
        self.shape.StartAnimation(&HSTRING::from("Size.X"), &way(None, to)?)?;
        self.content.StartAnimation(&offset, &way(Some(w - from), w - to)?)?;
        let tail = (to - split).max(0.0);
        self.behind.SetLeftInset(0.0)?;
        self.behind.StartAnimation(&HSTRING::from("RightInset"), &way(Some(tail + (to - from).max(0.0)), tail)?)?;
        self.rest.SetOffset(Vector3 { x: w - to, y: 0.0, z: 0.0 })?;
        self.rest.SetIsVisible(true)?;
        self.rest_clip.SetLeftInset(split)?;
        self.disc.StartAnimation(&offset, &way(None, self.disc_x(w - to))?)?;
        self.gliding = true;
        Ok(())
    }

    /// Puts window, shape and glass where the width is now.
    fn settle(&mut self, look: &Look) -> Result<()> {
        let (_, now, to) = self.flow;
        // The window keeps all the room it could ever need and stays still: moved along with every change of width, it showed
        // what was drawn a frame before in the wrong place. The region gives up what the pill doesn't fill.
        let used = now.max(to).max(self.wide).ceil() as i32;
        let (w, h) = (used.max(self.slot.room + 16), self.slot.height);
        let place = (self.slot.right - w, self.slot.top, w, h);
        if place != self.placed || !self.shown {
            self.placed = place;
            unsafe {
                let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), place.0, place.1, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
            self.root.SetSize(Vector2 { x: w as f32, y: h as f32 })?;
            self.shown = true;
            self.cut = -1;
        }
        if w - used != self.cut {
            self.cut = w - used;
            // (Windows owns the region from here on.)
            unsafe { SetWindowRgn(self.hwnd, Some(CreateRectRgn(self.cut, 0, w, h)), true) };
        }
        let (left, h) = (w as f32 - now, h as f32);
        // While Windows moves it, setting a value here would stop the movement.
        self.gliding &= self.since.elapsed() < FLOWS && self.wide == 0.0;
        if !self.gliding {
            self.shape.SetOffset(Vector2 { x: left, y: 0.0 })?;
            self.shape.SetSize(Vector2 { x: now, y: h })?;
            self.shape.SetCornerRadius(Vector2 { x: h / 2.0, y: h / 2.0 })?;
            // Its right end rests: what comes and goes on the left doesn't move the rest.
            self.content.SetOffset(Vector3 { x: w as f32 - to, y: 0.0, z: 0.0 })?;
            self.rest.SetOffset(Vector3 { x: w as f32 - to, y: 0.0, z: 0.0 })?;
            self.rest.SetIsVisible(false)?;
            self.behind.SetRightInset(0.0)?;
            // The cover keeps to the left end instead: under the hand it goes along.
            let mid = self.mid();
            self.disc.SetOffset(Vector3 { x: self.disc_x(left), y: (h / 2.0 - (self.slot.unit * PLATE).ceil() / 2.0).round(), z: 0.0 })?;
            let cover = self.plan.parts.iter().any(|x| matches!(x.0, What::Cover | What::Disc));
            let reach = left + mid + self.slot.unit * (plan::COVER / 2.0 + 3.0) - (w as f32 - to);
            self.behind.SetLeftInset(if cover && now < to - 1.0 { reach.max(0.0) } else { 0.0 })?;
        }
        if look.solid {
            self.glass_off();
        } else {
            let o = GlassOptions { dark: look.dark, radius_px: Some(h / 2.0), cut_corners: true, shape: Some([left, 0.0, now, h]), shadow: None, notch_ear: None };
            let hwnd = self.hwnd.0 as isize;
            match self.options {
                None if rf_glass::attach_with(hwnd, o) => self.options = Some(o),
                Some(was) if was != o => {
                    if was.dark != o.dark {
                        rf_glass::set_dark(hwnd, o.dark);
                    }
                    rf_glass::set_options(hwnd, o);
                    self.options = Some(o);
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl App {
    /// Every second. True: a newer version took over.
    fn tick(&mut self) -> bool {
        if let Some(l) = self.watch.changed().filter(|l| *l != self.given) {
            self.given = l;
            self.dress();
            self.fill();
        }
        self.events();
        if self.hear_sound() {
            self.fill();
        }
        if self.hear_island() {
            self.recolour();
        }
        self.hear_css();
        self.place();
        self.backs();
        // The song's line goes on.
        if !self.settings.small && plan::song(&self.model).is_some_and(|s| s.playing) {
            self.paint();
            panel::refresh();
        }
        if self.checked.elapsed() > Duration::from_secs(60) {
            self.checked = Instant::now();
            if let Some(new) = installed::newer() {
                let me = std::process::id().to_string();
                return std::process::Command::new(new).args(["--after", &me]).spawn().is_ok();
            }
        }
        false
    }

    /// Asks Windows about what the sound's buttons show, when they are there. True: it changed.
    fn hear_sound(&mut self) -> bool {
        let muted = self.settings.mic_button && audio::mic_muted().unwrap_or(false);
        let output = self.settings.output_button.then(audio::output).flatten().map(|o| o.name).unwrap_or_default();
        if (muted, &output) == (self.model.mic_muted, &self.model.output) {
            return false;
        }
        (self.model.mic_muted, self.model.output) = (muted, output);
        true
    }

    /// The colours as the settings, Wyspa and the music have them now.
    fn wanted(&self) -> Look {
        let island = self.island.as_ref().map(|i| &i.1).filter(|_| self.settings.with_island);
        let own = island.and_then(|i| i.own).unwrap_or_else(|| own_colours(&self.settings));
        let name = island.map_or(self.settings.theme_name(), |i| &i.theme);
        let mut look = colours::themed(&self.given, name, own);
        look.solid |= !self.settings.glass;
        if let Some(t) = Rgba::parse(&self.settings.own_text).filter(|_| name == "custom" && island.is_none()) {
            (look.text, look.faint) = (t, t.alpha(0.66));
        }
        let music = island.map_or(self.settings.music_colour, |i| i.music);
        match self.cover_colour.filter(|_| music && plan::song(&self.model).is_some()) {
            Some(c) => colours::washed(look, c),
            None => look,
        }
    }

    /// Reads Wyspa's colours again when its file changed. True: it did.
    fn hear_island(&mut self) -> bool {
        let at = std::fs::metadata(colours::island_file()).and_then(|m| m.modified()).ok();
        if at == self.island.as_ref().map(|i| i.0) {
            return false;
        }
        self.island = at.map(|at| (at, colours::island(&std::fs::read_to_string(colours::island_file()).unwrap_or_default())));
        true
    }

    /// Takes the colours from the user's style sheet when it is saved anew.
    fn hear_css(&mut self) {
        let at = css_changed();
        if std::mem::replace(&mut self.css, at) == at || at.is_none() {
            return;
        }
        let (card, accent, text) = colours::css(&std::fs::read_to_string(css_file()).unwrap_or_default());
        self.change(|s| {
            s.theme = "custom".into();
            if let Some(c) = card {
                s.own_card = colours::hex(c);
            }
            if let Some(c) = accent {
                s.own_accent = colours::hex(c);
            }
            s.own_text = text.map(colours::hex).unwrap_or_default();
        });
        // (only the text may have changed)
        self.recolour();
    }

    /// Goes over into the wanted colours.
    fn recolour(&mut self) {
        let to = self.wanted();
        if to != self.hue.1 {
            self.hue = (self.look.clone(), to, 0);
            unsafe { SetTimer(Some(self.hub), HUE, 30, None) };
        }
    }

    fn hue_on(&mut self) {
        let (from, to, step) = (&self.hue.0, &self.hue.1, self.hue.2 + 1);
        let k = (step as f32 / HUE_STEPS as f32).min(1.0);
        let m = |a, b| colours::mix(a, b, k);
        self.look = Look { card: m(from.card, to.card), accent: m(from.accent, to.accent), text: m(from.text, to.text), faint: m(from.faint, to.faint), line: m(from.line, to.line), hover: m(from.hover, to.hover), ..to.clone() };
        self.hue.2 = step;
        if step >= HUE_STEPS {
            let _ = unsafe { KillTimer(Some(self.hub), HUE) };
        }
        self.theme();
        for b in &mut self.bars {
            b.plate = None;
            let _ = b.back.SetBrush(None);
            let _ = b.settle(&self.look);
        }
        self.backs();
        self.paint();
        self.sing();
        panel::refresh();
    }

    /// The look has changed, or which one is wanted.
    fn dress(&mut self) {
        self.look = self.wanted();
        self.hue = (self.look.clone(), self.look.clone(), HUE_STEPS);
        self.fonts = Fonts::new(&self.dev.dwrite, &self.look.font);
        self.set_glass();
        self.theme();
        for b in &mut self.bars {
            (b.surface, b.plate) = (None, None);
            let _ = b.back.SetBrush(None);
        }
    }

    /// Dark or light menus and tooltips.
    fn theme(&self) {
        theme_menus(self.look.dark);
        for b in &self.bars {
            b.tip_theme(self.look.dark);
        }
    }

    fn set_glass(&self) {
        let [frost, tint, refraction, saturation] = self.look.glass;
        rf_glass::set_look(LookParams { frost, tint, refraction, saturation });
    }

    /// Without the glass (not there yet, no graphics card for it, a solid theme) a plain fill.
    fn backs(&mut self) {
        for b in &mut self.bars {
            let there = b.options.is_some() && rf_glass::state(b.hwnd.0 as isize) == GlassState::Running;
            if there != b.glass || b.back.Brush().is_err() {
                b.glass = there;
                let c = if there { Rgba(0, 0, 0, 0) } else { self.look.card };
                if let Ok(brush) = self.dev.compositor.CreateColorBrushWithColor(color(c)) {
                    let _ = b.back.SetBrush(&brush);
                }
            }
        }
    }

    /// Begins the change of songs: at once, or by the song when its cover is here.
    fn start_move(&mut self) {
        let Some(b) = self.before.as_mut().filter(|b| b.start.is_none()) else { return };
        // As Wyspa does: its word comes within a moment; without Wyspa, by the song.
        let with = self.settings.song_move == "island";
        let told = with.then(|| songmove::told(b.noticed.elapsed())).flatten();
        if with && told.is_none() && b.noticed.elapsed() < ISLAND_WAIT {
            return;
        }
        let auto = !songmove::NAMES[1..7].contains(&self.settings.song_move.as_str());
        if told.is_none() && auto && self.covers == b.covers && b.noticed.elapsed() < COVER_WAIT {
            return;
        }
        let colour = self.cover_colour.map(|c| (c.0, c.1, c.2));
        let style = told.unwrap_or_else(|| songmove::chosen(&self.settings.song_move, colour, unsafe { GetTickCount64() }));
        b.start = Some((Instant::now(), style));
    }

    fn events(&mut self) {
        let mut news = false;
        while let Ok(e) = self.rx.try_recv() {
            news = true;
            match e {
                AppEvent::Media(m) => {
                    // Another song than the one here: that one slides out.
                    let was = plan::song(&self.model).map(|s| (s.title.clone(), s.artist.clone()));
                    let old_art = self.cover.as_ref().and_then(|c| c.1.clone());
                    let covers = self.covers;
                    let art = m.as_ref().and_then(|m| m.art.clone());
                    if art != self.cover.as_ref().map(|c| c.0.clone()) {
                        self.covers += 1;
                        self.cover_colour = art.as_ref().and_then(|a| draw::pixels(a, 48).ok()).and_then(|p| colours::accent_from_pixels(&p.2));
                        self.cover = art.map(|a| (a.clone(), draw::picture(&self.dev, &a, 128).ok()));
                    }
                    self.model.media = m;
                    let now = plan::song(&self.model).map(|s| (&s.title, &s.artist));
                    match (was, now) {
                        (Some((title, artist)), Some(new)) if (&title, &artist) != new => {
                            self.before = Some(Before { title, artist, art: old_art, covers, noticed: Instant::now(), start: None });
                            unsafe { SetTimer(Some(self.hub), FLOW, 10, None) };
                        }
                        (_, None) => self.before = None,
                        _ => {}
                    }
                }
                AppEvent::Devices(d) => {
                    self.cables(&d);
                    self.model.devices = d;
                }
                AppEvent::Lyrics { key, lines } => {
                    if let Some(l) = self.lyrics.as_mut().filter(|l| l.0 == key) {
                        l.1 = lines;
                    }
                }
                AppEvent::Face(id, b) => {
                    if let Ok(p) = draw::picture(&self.dev, &b, 96) {
                        self.faces.insert(id, p);
                    }
                }
                AppEvent::Call(mut c) => {
                    if let Some(k) = c.keys.take() {
                        self.settings.discord = k.seal();
                        settings::save(&self.settings);
                    }
                    if c.note != self.model.call.note || c.linked != self.model.call.linked {
                        panel::told(c.note);
                    }
                    self.model.hear(c);
                }
            }
        }
        if news {
            self.fill();
        }
    }

    /// Looks where the dock is and has a pill there on each screen.
    fn place(&mut self) {
        let stage = stage();
        let found = dock::find();
        if found.pid.is_some() {
            self.dock_seen = Instant::now();
        }
        if found.pid != self.hook.map(|h| h.0) && found.pid.is_some() {
            if let Some((_, h)) = self.hook.take() {
                let _ = unsafe { UnhookWinEvent(h) };
            }
            let pid = found.pid.unwrap_or_default();
            // From shown (0x8002) and hidden to moved (0x800B).
            let h = unsafe { SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_LOCATIONCHANGE, None, Some(moved), pid, 0, WINEVENT_OUTOFCONTEXT) };
            self.hook = Some((pid, h));
        }
        let screens = dock::screens();
        let covered = dock::covered();
        let pinned = self.settings.corner;
        let mut slots: Vec<Slot> = screens
            .iter()
            .filter(|s| self.settings.all_screens || s.primary)
            .filter_map(|s| if pinned { Some(dock::pinned(s, &found.windows).sized(self.settings.size, true)) } else { dock::slot(s, &found.windows).map(|d| d.sized(self.settings.size, false)) })
            .collect();
        if !pinned && found.pid.is_none() && self.dock_seen.elapsed() >= NO_DOCK {
            slots.extend(screens.iter().find(|s| s.primary).map(|s| dock::corner(s).sized(self.settings.size, true)));
        }
        slots.retain(|s| Some(s.screen) != covered);
        for s in &mut slots {
            *s = s.moved(self.settings.side, self.settings.lift);
        }
        if let Some(s) = stage {
            slots = vec![s.sized(self.settings.size, false)];
        }
        // A pill stays with its screen; one whose dock is away for now (a film, auto-hide) is only hidden.
        let (keep, gone): (Vec<Bar>, Vec<Bar>) = std::mem::take(&mut self.bars).into_iter().partition(|b| screens.iter().any(|s| s.rect == b.slot.screen && (self.settings.all_screens || s.primary)));
        self.bars = keep;
        gone.into_iter().for_each(Bar::close);
        let mut news = false;
        for s in &slots {
            match self.bars.iter_mut().find(|b| b.slot.screen == s.screen) {
                Some(b) if b.slot == *s => news |= !b.shown && b.flow.2 > 0.0,
                Some(b) => {
                    if b.slot.unit != s.unit {
                        (b.surface, b.plate) = (None, None);
                    }
                    (b.slot, news) = (*s, true);
                }
                None => match Bar::new(&self.dev, *s) {
                    Ok(b) => {
                        b.tip_theme(self.look.dark);
                        self.bars.push(b);
                        news = true;
                    }
                    Err(e) => crate::log::debug(&format!("no pill: {e}")),
                },
            }
        }
        for b in &mut self.bars {
            let there = slots.iter().any(|s| s.screen == b.slot.screen);
            if !there {
                b.hide();
            }
            news |= there && !b.shown;
        }
        if news {
            self.fill();
        }
    }

    /// Lays everything out anew for each screen's room, and draws it.
    fn fill(&mut self) {
        let covered = dock::covered();
        let found = dock::find();
        let none = found.pid.is_none();
        let screens = dock::screens();
        let size = self.look.text_scale;
        let mut flows = false;
        self.recolour();
        self.ask_words();
        for b in &mut self.bars {
            let there = stage().is_some() || Some(b.slot.screen) != covered && (none || self.settings.corner || screens.iter().any(|s| s.rect == b.slot.screen && dock::slot(s, &found.windows).is_some()));
            let p = there.then(|| plan::plan(&self.model, &self.settings, b.slot.room as f32 / b.slot.unit, &|s, z, bold| self.fonts.width(s, z * size, bold))).flatten();
            let Some(p) = p else {
                b.hide();
                continue;
            };
            let to = (p.width * b.slot.unit).round();
            let mut moved = false;
            if b.held.is_some() {
                b.flow.2 = to;
            } else if to != b.flow.2 {
                // A pill that was not there comes at its full width.
                // Where it is now, not where the last tick left it.
                let t = (b.since.elapsed().as_secs_f32() / FLOWS.as_secs_f32()).min(1.0);
                let at = if b.flows() && b.wide == 0.0 { b.flow.0 + (b.flow.2 - b.flow.0) * (1.0 - (1.0 - t).powi(3)) } else { b.flow.1 };
                b.flow = if b.shown { (at, at, to) } else { (to, to, to) };
                b.since = Instant::now();
                moved = b.shown;
            }
            if b.hover.is_some_and(|h| !p.parts.iter().any(|x| x.0 == h)) {
                b.hover = None;
            }
            let was = std::mem::replace(&mut b.plan, p);
            if !b.shown {
                b.record = f32::from(self.settings.small);
            }
            b.stepped = Instant::now();
            flows |= b.record != f32::from(self.settings.small);
            if moved && let Err(e) = b.glide(&was) {
                crate::log::debug(&format!("no glide: {e}"));
            }
            if let Err(e) = b.settle(&self.look) {
                crate::log::debug(&format!("not placed: {e}"));
            }
            flows |= b.flows();
        }
        if flows {
            unsafe { SetTimer(Some(self.hub), FLOW, 10, None) };
        }
        self.sing();
        self.paint();
        self.backs();
        panel::refresh();
    }

    /// Says it when a device that was there gets its cable, or loses it.
    fn cables(&self, now: &[Device]) {
        for d in now {
            if let Some(was) = self.model.devices.iter().find(|w| w.name == d.name)
                && was.charging != d.charging
            {
                // (the demo is silent)
                if self.settings.charge_sound && self.music.is_some() {
                    sound::cable(d.charging, if d.charging { &self.settings.plug_file } else { &self.settings.unplug_file });
                }
                if let Some(b) = self.bars.iter().find(|b| b.shown) {
                    let how = word(&self.look.lang, if d.charging { W::Plugged } else { W::Unplugged });
                    // Shown once the app is let go of: the note reads from it.
                    NOTE.set(Some((b.hwnd, plan::glyph(d.kind), format!("{}: {how}, {}", d.name, plan::percent(d)))));
                }
            }
        }
    }

    /// Asks for the words of a song that is new, when the user wants them.
    fn ask_words(&mut self) {
        let song = plan::song(&self.model).filter(|s| self.settings.lyrics && s.duration_ms > 0);
        let key = song.map(|s| (s.title.clone(), s.artist.clone()));
        if let (Some(s), Some(key)) = (song, &key)
            && self.lyrics.as_ref().is_none_or(|l| l.0 != *key)
        {
            self.lyrics = Some((key.clone(), Vec::new()));
            // (The demo makes its own up.)
            if self.music.is_some() {
                lyrics::fetch(self.tx.clone(), lyrics::TrackQuery { key: key.clone(), album: s.album.clone(), duration_ms: s.duration_ms });
            }
        }
        self.model.verses = key.is_some_and(|k| self.lyrics.as_ref().is_some_and(|l| l.0 == k && !l.1.is_empty()));
    }

    /// Where the song is in its words now.
    fn verse(&self) -> Option<Verse> {
        let s = plan::song(&self.model).filter(|_| self.model.verses && self.settings.lyrics && !self.settings.small)?;
        let lines = &self.lyrics.as_ref()?.1;
        let now = unsafe { GetTickCount64() };
        let pos = estimate_position(s, now);
        let at = lyrics::current_line(lines, pos + verses::LEAD_MS).map_or(0, |i| i + 1);
        let text = |i: usize| lines.get(i).map(|l| if l.text.is_empty() { "\u{266A}".to_string() } else { l.text.clone() }).unwrap_or_default();
        let line = at.checked_sub(1).and_then(|i| lines.get(i));
        let gap = line.and_then(|l| lines.get(at).map(|n| u64::from(n.at_ms - l.at_ms)));
        let now_text = at.checked_sub(1).map(text).unwrap_or_default();
        Some(Verse {
            at,
            next: text(at),
            sung: verses::sung_ms(&now_text, gap),
            now: now_text,
            origin: now as i64 - pos as i64,
            starts_in: line.map_or(0, |l| i64::from(l.at_ms) - pos as i64),
            still: !s.playing,
        })
    }

    /// The words move on: the compositor does the moving, this only says when the next line is there.
    fn sing(&mut self) {
        let verse = self.verse();
        let pen = Pen { dev: &self.dev, fonts: &self.fonts, text: self.look.text };
        let size = VERSE * self.look.text_scale;
        let (mut any, mut changed) = (false, false);
        for b in &mut self.bars {
            let at = b.plan.parts.iter().find(|x| x.0 == What::Song).map(|x| x.1);
            let done = match (&verse, at.filter(|_| b.shown)) {
                (Some(v), Some(at)) => {
                    let room = Room { x: at.x, y: at.y - 2.0, w: at.w, h: at.h - 2.0, scale: b.slot.unit, size };
                    b.verses.show(v, room, &pen).map(|()| true)
                }
                _ => b.verses.hide().map(|()| false),
            };
            let singing = done.inspect_err(|e| crate::log::debug(&format!("no words: {e}"))).unwrap_or(false);
            changed |= singing != b.singing;
            b.singing = singing;
            any |= singing;
        }
        unsafe {
            if any && verse.is_some_and(|v| !v.still) {
                SetTimer(Some(self.hub), SING, 100, None);
            } else {
                let _ = KillTimer(Some(self.hub), SING);
            }
        }
        // The title gives way to the words, or comes back.
        if changed {
            self.paint();
            self.bars.iter_mut().filter(|b| b.shown).for_each(Bar::fade);
        }
    }

    fn flow(&mut self) {
        let mut on = false;
        for b in &mut self.bars {
            let record = f32::from(self.settings.small);
            if !b.shown || (!b.flows() || b.held.is_some()) && b.record == record {
                continue;
            }
            if b.record != record {
                let step = b.stepped.elapsed().as_secs_f32() / TURNS.as_secs_f32();
                b.record = if b.record < record { (b.record + step).min(1.0) } else { (b.record - step).max(0.0) };
            }
            b.stepped = Instant::now();
            if b.held.is_none() {
                let long = if b.wide > 0.0 { SOFT } else { FLOWS };
                let t = (b.since.elapsed().as_secs_f32() / long.as_secs_f32()).min(1.0);
                // Fast at first, soft at the end.
                let e = if b.wide > 0.0 { soft(t) } else { 1.0 - (1.0 - t).powi(3) };
                b.flow.1 = if t >= 1.0 { b.flow.2 } else { b.flow.0 + (b.flow.2 - b.flow.0) * e };
                if t >= 1.0 {
                    b.wide = 0.0;
                }
            }
            let _ = b.settle(&self.look);
            on |= b.flows() && b.held.is_none() || b.record != record;
        }
        self.start_move();
        if let Some(b) = &self.before {
            if b.start.is_some_and(|(since, s)| since.elapsed() >= Duration::from_millis(s.millis())) {
                self.before = None;
                // The cover is drawn once more, on its own.
                self.covers += 1;
            } else {
                on = true;
            }
            self.paint();
        } else {
            self.discs();
        }
        if !on {
            let _ = unsafe { KillTimer(Some(self.hub), FLOW) };
        }
    }

    fn paint(&mut self) {
        let mut bars = std::mem::take(&mut self.bars);
        for b in bars.iter_mut().filter(|b| b.shown) {
            if let Err(e) = self.paint_one(b) {
                crate::log::debug(&format!("not drawn: {e}"));
            }
        }
        self.bars = bars;
        self.discs();
    }

    /// The covers and records: drawn only when they have changed.
    fn discs(&mut self) {
        let mut bars = std::mem::take(&mut self.bars);
        for b in bars.iter_mut().filter(|b| b.shown) {
            if let Err(e) = self.disc(b) {
                crate::log::debug(&format!("no record: {e}"));
            }
        }
        self.bars = bars;
    }

    fn disc(&self, b: &mut Bar) -> Result<()> {
        let there = b.plan.parts.iter().any(|x| matches!(x.0, What::Cover | What::Disc));
        b.disc.SetIsVisible(there)?;
        let small = self.settings.small;
        if small {
            b.turn(there && self.settings.spin && plan::song(&self.model).is_some_and(|s| s.playing));
        } else if b.turning || b.plate.as_ref().is_some_and(|p| p.1 == 1.0 && b.record < 1.0) {
            b.upright();
        }
        // (a record that turns is not slid: the next cover is just on it)
        let moving = self.before.as_ref().filter(|_| b.record == 0.0);
        if !there || moving.is_none() && b.plate.as_ref().is_some_and(|p| (p.1, p.2) == (b.record, self.covers)) {
            return Ok(());
        }
        let surface = match b.plate.take() {
            Some(p) => p.0,
            None => {
                let px = (b.slot.unit * PLATE).ceil();
                let s = self.dev.create_surface(px, px)?;
                b.disc_brush.SetSurface(&s)?;
                b.disc.SetSize(Vector2 { x: px, y: px })?;
                b.disc.SetCenterPoint(Vector3 { x: px / 2.0, y: px / 2.0, z: 0.0 })?;
                s
            }
        };
        let art = self.cover.as_ref().and_then(|c| c.1.as_ref());
        draw::draw_on(&surface, &self.fonts, b.slot.unit, |p| match moving {
            // The next cover takes the place of the other.
            Some(before) => {
                let ((out, into), size) = (before.poses(), plan::COVER);
                let (top, mid) = ((PLATE - size) / 2.0, PLATE / 2.0);
                p.clip(r(top, top, size, size), |p| {
                    for (pose, art) in [(out, before.art.as_ref()), (into, art)] {
                        posed(p, pose, (mid, mid), (size, size), |p| record(p, art, 0.0, &self.look));
                    }
                });
            }
            None => record(p, art, b.record, &self.look),
        })?;
        b.plate = Some((surface, b.record, self.covers));
        Ok(())
    }

    fn paint_one(&self, b: &mut Bar) -> Result<()> {
        let (w, h) = (b.flow.2.ceil() as i32, b.slot.height);
        if !b.surface.as_ref().is_some_and(|s| (s.1, s.2) == (w, h)) {
            let s = self.dev.create_surface(w as f32, h as f32)?;
            b.brush.SetSurface(&s)?;
            b.rest_brush.SetSurface(&s)?;
            b.content.SetSize(Vector2 { x: w as f32, y: h as f32 })?;
            b.rest.SetSize(Vector2 { x: w as f32, y: h as f32 })?;
            b.surface = Some((s, w, h));
        }
        let Some((surface, ..)) = &b.surface else { return Ok(()) };
        draw::draw_on(surface, &self.fonts, b.slot.unit, |p| {
            for (what, at) in &b.plan.parts {
                if what.clicks() && b.hover == Some(*what) {
                    p.fill(*at, at.h / 2.0, self.look.hover.alpha(1.6));
                }
                self.part(p, *what, *at, &self.model, b.singing);
            }
            if self.look.solid {
                p.edge(r(0.0, 0.0, b.flow.2 / b.slot.unit, dock::HEIGHT), dock::HEIGHT / 2.0, 1.0, self.look.line);
            }
            if b.grip {
                p.fill(r(3.0, plan_middle(16.0), 2.5, 16.0), 1.25, self.look.faint);
            }
        })
    }

    fn part(&self, p: &mut Painter, what: What, at: R, m: &Model, singing: bool) {
        let l = &self.look;
        let size = l.text_scale;
        let green = if l.dark { GREEN.0 } else { GREEN.1 };
        let call = &m.call;
        let low = self.settings.low;
        match what {
            What::Line => p.fill(at, 0.0, l.line),
            What::Menu => p.icon('\u{E712}', at, 16.0, l.text),
            What::Output => p.icon('\u{E7F5}', at, if at.h < 24.0 { 14.0 } else { 16.0 }, l.text),
            What::Mic => {
                // On a plate of its own, so that it isn't taken for the call's mute.
                let d = at.h.min(at.w) - 2.0;
                let plate = r(at.x + (at.w - d) / 2.0, at.y + (at.h - d) / 2.0, d, d);
                p.fill(plate, d / 2.0, if m.mic_muted { Rgba(0xC4, 0x2B, 0x3A, 255) } else { l.hover.alpha(1.5) });
                let c = if m.mic_muted { Rgba(255, 255, 255, 255) } else { l.text };
                p.icon(if m.mic_muted { '\u{EC54}' } else { '\u{E720}' }, at, if at.h < 24.0 { 12.0 } else { 14.0 }, c);
            }
            // (`disc`)
            What::Cover | What::Disc => {}
            What::Song => {
                let Some(s) = plan::song(m) else { return };
                if !singing {
                    let words = |p: &mut Painter, y: f32, title: &str, artist: &str| {
                        p.text(title, r(at.x, y - 1.0, at.w, 16.0), plan::TITLE * size, true, false, l.text);
                        p.text(artist, r(at.x, y + 14.0, at.w, 14.0), plan::ARTIST * size, false, false, l.faint);
                    };
                    match &self.before {
                        Some(before) => {
                            let ((out, into), high) = (before.poses(), 30.0);
                            // (words grow and shrink from where they begin)
                            let pivot = (at.x, at.y - 1.0 + high / 2.0);
                            p.clip(r(at.x, at.y - 1.0, at.w, high), |p| {
                                posed(p, out, pivot, (at.w, high), |p| words(p, at.y, &before.title, &before.artist));
                                posed(p, into, pivot, (at.w, high), |p| words(p, at.y, &s.title, &s.artist));
                            });
                        }
                        None => words(p, at.y, &s.title, &s.artist),
                    }
                }
                let at = r(at.x, at.y + at.h - 3.0, at.w, 2.5);
                p.fill(at, 1.25, l.line);
                if s.duration_ms > 0 {
                    let f = estimate_position(s, unsafe { GetTickCount64() }) as f32 / s.duration_ms as f32;
                    p.fill(r(at.x, at.y, (at.w * f).max(2.5), at.h), 1.25, l.accent);
                }
            }
            What::Prev => p.icon('\u{E892}', at, 13.0, l.text),
            What::Next => p.icon('\u{E893}', at, 13.0, l.text),
            What::Words => {
                if self.settings.lyrics {
                    p.fill(r(at.x + 2.0, at.y + 2.0, at.w - 4.0, at.h - 4.0), at.h / 2.0, l.hover.alpha(1.6));
                }
                p.icon('\u{E7F0}', at, 14.0, if self.settings.lyrics { l.text } else { l.faint });
            }
            What::Play => p.icon(if plan::song(m).is_some_and(|s| s.playing) { '\u{E769}' } else { '\u{E768}' }, at, 15.0, l.text),
            What::Face(i) => {
                let Some(o) = call.people.get(i) else { return };
                let mid = r(at.x + 1.0, at.y + 1.0, at.w - 2.0, at.h - 2.0);
                match self.faces.get(&o.id) {
                    Some(b) => p.picture(b, mid, mid.h / 2.0),
                    None => {
                        // A colour of the person's own.
                        const TONES: [Rgba; 6] = [Rgba(0x58, 0x65, 0xF2, 255), Rgba(0x1F, 0x8B, 0x7A, 255), Rgba(0xB0, 0x52, 0x79, 255), Rgba(0x8A, 0x5C, 0xD1, 255), Rgba(0xB3, 0x6B, 0x26, 255), Rgba(0x3B, 0x7D, 0xB8, 255)];
                        let n = o.id.bytes().fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
                        p.fill(mid, mid.h / 2.0, TONES[n % TONES.len()]);
                        p.text(&plan::initials(&o.name), mid, 11.5, true, true, Rgba(255, 255, 255, 240));
                    }
                }
                if o.speaking {
                    p.ring(at, at.w / 2.0, 2.0, green);
                }
                if o.mute {
                    let dot = r(at.x + at.w - 11.0, at.y + at.h - 11.0, 13.0, 13.0);
                    p.fill(dot, 6.5, Rgba(0xC4, 0x2B, 0x3A, 255));
                    p.icon(if o.deaf { '\u{E7F6}' } else { '\u{EC54}' }, dot, 8.0, Rgba(255, 255, 255, 255));
                }
            }
            What::More(n) => {
                p.fill(at, at.h / 2.0, l.hover.alpha(1.5));
                p.text(&format!("+{n}"), at, 11.5, true, true, l.text);
            }
            What::Mute => {
                let icon = if at.h < 24.0 { 14.0 } else { 16.0 };
                let c = if call.mute { l.danger } else if call.speaking { green } else { l.text };
                p.icon(if call.mute { '\u{EC54}' } else { '\u{E720}' }, at, icon, c);
            }
            What::Deaf => {
                let icon = if at.h < 24.0 { 14.0 } else { 16.0 };
                let c = if call.deaf { l.danger } else { l.text };
                p.icon('\u{E7F6}', at, icon, c);
                if call.deaf {
                    let (x, y, d) = (at.x + at.w / 2.0, at.y + at.h / 2.0, icon * 0.44);
                    p.line((x - d, y - d), (x + d, y + d), 1.6, c);
                }
            }
            What::Low(i) => {
                let Some(d) = m.devices.get(i) else { return };
                let c = level(d, low, l);
                p.icon(plan::glyph(d.kind), r(at.x, at.y + 1.0, at.w, 20.0), 17.0, l.text);
                if d.charging {
                    bolt(p, r(at.x + at.w / 2.0 + 3.0, at.y + 9.0, 12.0, 12.0), l);
                }
                p.text(&plan::percent(d), r(at.x - 3.0, at.y + 22.0, at.w + 6.0, 15.0), plan::LITTLE * size, true, true, c);
            }
            What::Device(i) => {
                let Some(d) = m.devices.get(i) else { return };
                let c = level(d, low, l);
                p.icon(plan::glyph(d.kind), r(at.x - 1.0, at.y, 22.0, 22.0), 18.0, l.text);
                p.text(&plan::percent(d), r(at.x + 25.0, at.y, at.w - 24.0, 22.0), plan::PERCENT * size, false, false, c);
                // A battery lying down, filled as far as it is charged.
                let shell = r(at.x, at.y + at.h - 11.0, at.w - 3.0, 11.0);
                p.edge(shell, 5.5, 1.2, l.faint);
                p.fill(r(shell.x + shell.w + 1.0, shell.y + 3.0, 2.5, 5.0), 1.25, l.faint);
                let full = shell.w - 4.0;
                p.fill(r(shell.x + 2.0, shell.y + 2.0, (full * d.percent as f32 / 100.0).max(7.0), shell.h - 4.0), 3.5, c);
                if d.charging {
                    bolt(p, r(shell.x + shell.w / 2.0 - 6.5, shell.y - 1.0, 13.0, 13.0), l);
                }
            }
        }
    }

    fn part_at(b: &Bar, (x, y): (f32, f32)) -> Option<What> {
        let left = b.placed.2 as f32 - b.flow.2;
        b.plan.at((x - left) / b.slot.unit, y / b.slot.unit)
    }

    /// Whether there is a smaller or larger one to pull it to, and the point (px) is on its left end.
    fn grips(b: &Bar, (x, _): (f32, f32)) -> bool {
        let left = b.placed.2 as f32 - b.flow.1;
        (0.0..GRIP * b.slot.unit).contains(&(x - left)) && !matches!(b.plan.parts.first(), None | Some((What::Menu, _)))
    }

    fn on_grip(&self, hwnd: HWND) -> bool {
        self.bars.iter().any(|b| b.hwnd == hwnd && (b.grip || b.held.is_some()))
    }

    /// The pill's left end is taken in the hand.
    fn take(&mut self, hwnd: HWND, at: (f32, f32)) {
        let Some(i) = self.bars.iter().position(|b| b.hwnd == hwnd && Self::grips(b, at)) else { return };
        let size = self.look.text_scale;
        let (room, unit) = (self.bars[i].slot.room as f32, self.bars[i].slot.unit);
        let [small, full] = [true, false].map(|small| {
            let s = Settings { small, ..self.settings.clone() };
            plan::plan(&self.model, &s, room / unit, &|s, z, bold| self.fonts.width(s, z * size, bold)).map_or(0.0, |p| (p.width * unit).round())
        });
        let mut p = POINT::default();
        if small <= 0.0 || full < small + 8.0 || unsafe { GetCursorPos(&mut p) }.is_err() {
            return;
        }
        let b = &mut self.bars[i];
        b.held = Some(Held { x: p.x, width: b.flow.1, small, full });
        b.wide = full + 16.0;
        b.hover = None;
        unsafe {
            SendMessageW(b.tip, TTM_POP, None, None);
            SetCapture(hwnd);
        }
        b.tell(TTM_UPDATETIPTEXTW, "");
    }

    /// The hand moves: past the middle it becomes the other one, still in the hand.
    fn pull(&mut self, i: usize) {
        let mut p = POINT::default();
        let (Some(h), Ok(())) = (self.bars[i].held, unsafe { GetCursorPos(&mut p) }) else { return };
        let now = pulled(h, p.x);
        self.bars[i].flow.1 = now;
        let small = now < (h.small + h.full) / 2.0;
        if small != self.settings.small {
            self.settings.small = small;
            self.fill();
        } else {
            let _ = self.bars[i].settle(&self.look);
        }
    }

    /// True: it was in the hand, and goes to the nearer end by itself now.
    fn let_go(&mut self, hwnd: HWND) -> bool {
        let Some(b) = self.bars.iter_mut().find(|b| b.hwnd == hwnd && b.held.is_some()) else { return false };
        b.held = None;
        b.flow.0 = b.flow.1;
        b.since = Instant::now();
        if !b.flows() {
            b.wide = 0.0;
        }
        unsafe { SetTimer(Some(self.hub), FLOW, 10, None) };
        settings::save(&self.settings);
        true
    }

    fn hover(&mut self, hwnd: HWND, at: Option<(f32, f32)>) {
        let Some(i) = self.bars.iter().position(|b| b.hwnd == hwnd) else { return };
        if self.bars[i].held.is_some() {
            return self.pull(i);
        }
        let grip = at.is_some_and(|at| Self::grips(&self.bars[i], at));
        if grip != self.bars[i].grip {
            self.bars[i].grip = grip;
            self.paint();
        }
        let new = at.and_then(|at| Self::part_at(&self.bars[i], at));
        if at.is_some() {
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = unsafe { TrackMouseEvent(&mut t) };
        }
        if new == self.bars[i].hover {
            return;
        }
        let tip = new.map(|w| self.tip(w)).unwrap_or_default();
        let b = &mut self.bars[i];
        b.hover = new;
        unsafe { SendMessageW(b.tip, TTM_POP, None, None) };
        b.tell(TTM_UPDATETIPTEXTW, &tip);
        self.paint();
    }

    fn tip(&self, w: What) -> String {
        match w {
            What::Face(i) => self.model.call.people.get(i).map(|p| p.name.clone()),
            What::More(n) => Some(self.model.call.people.iter().rev().take(n).rev().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")),
            What::Device(i) | What::Low(i) => self.model.devices.get(i).map(|d| format!("{} {}", d.name, plan::percent(d))),
            What::Song | What::Cover | What::Disc => plan::song(&self.model).map(|s| [s.title.as_str(), &s.artist].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ")),
            What::Words => Some(word(&self.look.lang, W::Lyrics).into()),
            What::Output => Some(self.model.output.clone()),
            What::Mic => Some(word(&self.look.lang, if self.model.mic_muted { W::Unmute } else { W::Mute }).into()),
            What::Mute => Some(word(&self.look.lang, if self.model.call.mute { W::Unmute } else { W::Mute }).into()),
            What::Deaf => Some(word(&self.look.lang, if self.model.call.deaf { W::Undeafen } else { W::Deafen }).into()),
            _ => None,
        }
        .unwrap_or_default()
    }

    /// True: the menu is wanted.
    fn click(&mut self, hwnd: HWND, at: (f32, f32)) -> bool {
        let what = self.bars.iter().find(|b| b.hwnd == hwnd).and_then(|b| Self::part_at(b, at));
        let song = |a| {
            if let Some(m) = &self.music {
                m.act(a);
            }
        };
        match what {
            Some(What::Prev) => song(MusicAction::Prev),
            Some(What::Play | What::Disc) => song(MusicAction::PlayPause),
            Some(What::Next) => song(MusicAction::Next),
            Some(What::Words) => {
                self.settings.lyrics = !self.settings.lyrics;
                settings::save(&self.settings);
                self.fill();
            }
            // Undeafened by the microphone too, as in Discord.
            Some(What::Mute) if self.model.call.deaf => self.discord.ask(Ask::Deaf(false)),
            Some(What::Mute) => self.discord.ask(Ask::Mute(!self.model.call.mute)),
            Some(What::Deaf) => self.discord.ask(Ask::Deaf(!self.model.call.deaf)),
            Some(What::Output) => {
                if let Some(o) = audio::next_output() {
                    self.model.output = o.name.clone();
                    if let Some(b) = self.bars.iter().find(|b| b.hwnd == hwnd) {
                        b.tell(TTM_POP, "");
                        b.tell(TTM_UPDATETIPTEXTW, &o.name);
                    }
                    self.fill();
                }
            }
            Some(What::Mic) => {
                audio::set_mic(!self.model.mic_muted);
                if self.hear_sound() {
                    self.fill();
                }
            }
            Some(What::Menu) => return true,
            _ => {}
        }
        false
    }

    /// The user changed something: keeps it, and shows it everywhere.
    fn change(&mut self, f: impl FnOnce(&mut Settings)) {
        let was = self.settings.clone();
        f(&mut self.settings);
        if self.settings == was {
            return;
        }
        if self.settings.start_with_windows != was.start_with_windows && stage().is_none() {
            if let Err(e) = autostart::apply(self.settings.start_with_windows) {
                crate::log::debug(&format!("not in Run: {e}"));
                self.settings.start_with_windows = was.start_with_windows;
            }
        }
        settings::save(&self.settings);
        self.hear_sound();
        self.place();
        self.fill();
    }

    /// The pill as it is now, for the settings' window. What isn't there (no call, no music) is made up, so that every change is seen.
    fn preview(&self, p: &mut Painter, at: R) {
        let (mut m, real) = (plan::sample(), &self.model);
        m.call.people[0].speaking = true;
        m.speaker = Some(m.call.people[0].id.clone());
        if plan::song(real).is_some() {
            m.media = real.media.clone();
        }
        if real.call.linked && real.call.channel.is_some() {
            (m.call, m.speaker) = (real.call.clone(), real.speaker.clone());
        }
        m.mic_muted = real.mic_muted;
        if !real.output.is_empty() {
            m.output = real.output.clone();
        }
        if !real.devices.is_empty() {
            m.devices = real.devices.clone();
        }
        let (l, size) = (&self.look, self.look.text_scale);
        let Some(plan) = plan::plan(&m, &self.settings, 1200.0, &|s, z, bold| p.width(s, z * size, bold)) else { return };
        let s = (at.w / plan.width).min(1.0);
        p.moved(at.x + (at.w - plan.width * s) / 2.0, at.y + (at.h - dock::HEIGHT * s) / 2.0, s, |p| {
            let all = r(0.0, 0.0, plan.width, dock::HEIGHT);
            p.fill(all, dock::HEIGHT / 2.0, l.card);
            p.edge(all, dock::HEIGHT / 2.0, 1.0, l.line);
            for (what, at) in &plan.parts {
                if matches!(what, What::Cover | What::Disc) {
                    let art = self.cover.as_ref().and_then(|c| c.1.as_ref()).filter(|_| plan::song(real).is_some());
                    let (x, y) = (at.x + at.w / 2.0 - PLATE / 2.0, at.y + at.h / 2.0 - PLATE / 2.0);
                    p.moved(x, y, 1.0, |p| record(p, art, f32::from(*what == What::Disc), l));
                } else {
                    self.part(p, *what, *at, &m, false);
                }
            }
        });
    }
}

/// Where a picture of the pill is taken instead of in the dock (`demo`): "right,top,unit" in RIPPLEDOCK_STAGE.
#[cfg(feature = "demo")]
pub fn stage() -> Option<Slot> {
    let v = std::env::var("RIPPLEDOCK_STAGE").ok()?;
    let n: Vec<f32> = v.split(',').filter_map(|n| n.parse().ok()).collect();
    let &[right, top, unit] = n.as_slice() else { return None };
    let screen = dock::screens().iter().find(|s| s.primary)?.rect;
    Some(Slot { screen, right: right as i32, top: top as i32, height: (dock::HEIGHT * unit).round() as i32, room: (1200.0 * unit) as i32, unit })
}
#[cfg(not(feature = "demo"))]
pub fn stage() -> Option<Slot> {
    None
}

/// What the settings' window shows.
pub struct Shown {
    pub settings: Settings,
    pub look: Look,
    pub devices: Vec<battery::Device>,
    pub linked: bool,
    pub in_call: bool,
    pub known: bool,
}

pub fn shown() -> Option<Shown> {
    with(|a| Shown {
        settings: a.settings.clone(),
        look: a.given.clone(),
        devices: a.model.devices.clone(),
        linked: a.model.call.linked,
        in_call: a.model.call.linked && a.model.call.channel.is_some(),
        known: !a.model.unknown_discord,
    })
}

pub fn device() -> Option<RenderDevice> {
    with(|a| a.dev.clone())
}

pub fn preview(p: &mut Painter, at: R) {
    with(|a| a.preview(p, at));
}

pub fn change(f: impl FnOnce(&mut Settings)) {
    with(|a| a.change(f));
}

pub fn quit() {
    let _ = unsafe { PostMessageW(Some(HWND(HUB_WINDOW.get() as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

/// The settings' window, where Discord is connected.
pub fn connect() {
    panel::link();
}

static RESTART: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Ends, and starts again.
pub fn restart() {
    RESTART.store(true, std::sync::atomic::Ordering::Relaxed);
    quit();
}

pub fn restarting() -> bool {
    RESTART.load(std::sync::atomic::Ordering::Relaxed)
}

/// Lets Discord go and forgets what it gave.
pub fn disconnect() {
    with(|a| {
        a.model.unknown_discord = true;
        a.discord.ask(Ask::Forget);
        a.change(|s| s.discord.clear());
    });
}

fn span(d: Duration) -> windows::Foundation::TimeSpan {
    windows::Foundation::TimeSpan { duration: d.as_nanos() as i64 / 100 }
}

/// From where on (units, from the new plan's left) everything is as it was, seen from the right end. What is left of it
/// goes along with the left end. The whole width when nothing at the right stayed.
fn stays_from(was: &Plan, is: &Plan) -> f32 {
    let same = |a: &(What, R), b: &(What, R)| a.0 == b.0 && (a.1.w - b.1.w).abs() < 0.5 && ((was.width - a.1.x) - (is.width - b.1.x)).abs() < 0.5;
    was.parts.iter().rev().zip(is.parts.iter().rev()).take_while(|(a, b)| same(a, b)).last().map_or(is.width, |(_, b)| b.1.x)
}

pub fn css_file() -> std::path::PathBuf {
    settings::folder().join("theme.css")
}

fn css_changed() -> Option<std::time::SystemTime> {
    std::fs::metadata(css_file()).and_then(|m| m.modified()).ok()
}

fn own_colours(s: &Settings) -> (Rgba, Rgba) {
    let custom = colours::THEMES[colours::CUSTOM];
    (Rgba::parse(&s.own_card).unwrap_or(custom.1), Rgba::parse(&s.own_accent).unwrap_or(custom.2))
}

fn plan_middle(h: f32) -> f32 {
    (dock::HEIGHT - h) / 2.0
}

/// Red from where the cable is asked for, orange up to half, green above it and on the cable.
fn level(d: &Device, low: u8, l: &Look) -> Rgba {
    if d.charging || d.percent > 50.max(low) {
        if l.dark { GREEN.0 } else { GREEN.1 }
    } else if d.percent > low {
        if l.dark { ORANGE.0 } else { ORANGE.1 }
    } else {
        l.danger
    }
}

/// The sign of charging: a full yellow bolt with a dark rim, to stand out of whatever is under it.
fn bolt(p: &mut Painter, at: R, l: &Look) {
    let yellow = if l.dark { Rgba(0xFF, 0xD6, 0x3A, 255) } else { Rgba(0xFF, 0xC4, 0x00, 255) };
    // The font's bolt is an outline: drawn over itself, a little aside each time, it fills.
    let mut over = |far: f32, c: Rgba| {
        for x in [-1.0, -0.5, 0.0, 0.5, 1.0] {
            for y in [-1.0, -0.5, 0.0, 0.5, 1.0] {
                p.icon('\u{E945}', r(at.x + x * far, at.y + y * far, at.w, at.h), at.h * 0.86, c);
            }
        }
    };
    over(1.4, Rgba(0x14, 0x16, 0x1A, 255));
    over(0.65, yellow);
}

/// The cover, `t` of the way to a record with the cover as its label.
fn record(p: &mut Painter, art: Option<&ID2D1Bitmap1>, t: f32, l: &Look) {
    // Slow, fast, slow.
    let t = t * t * (3.0 - 2.0 * t);
    let to = |a: f32, b: f32| a + (b - a) * t;
    let square = |s: f32| r((PLATE - s) / 2.0, (PLATE - s) / 2.0, s, s);
    let whole = to(plan::COVER, plan::DISC);
    let all = square(whole);
    let faded = |c: Rgba| Rgba(c.0, c.1, c.2, (c.3 as f32 * t) as u8);
    p.fill(all, to(7.0, whole / 2.0), faded(Rgba(0x12, 0x12, 0x15, 255)));
    if t > 0.0 {
        for f in [0.34, 0.38, 0.42, 0.46] {
            p.ring(all, whole * f, 0.5, faded(Rgba(255, 255, 255, 34)));
        }
        // The light on the grooves, from two sides.
        for (x, y) in [(0.8, -0.6), (0.6, -0.8), (0.71, -0.71)] {
            let at = |f: f32| (PLATE / 2.0 + x * whole * f, PLATE / 2.0 + y * whole * f);
            p.line(at(0.31), at(0.48), 2.6, faded(Rgba(255, 255, 255, 30)));
            p.line(at(-0.31), at(-0.48), 2.6, faded(Rgba(255, 255, 255, 30)));
        }
        p.ring(all, whole / 2.0 - 0.5, 0.8, faded(Rgba(255, 255, 255, 46)));
    }
    let label = square(to(whole, whole * 0.58));
    let radius = to(7.0, label.w / 2.0);
    match art {
        Some(b) => p.picture(b, label, radius),
        None => {
            p.fill(label, radius, if t > 0.5 { l.accent } else { l.hover.alpha(1.5) });
            p.icon('\u{E8D6}', label, to(15.0, 9.0), if t > 0.5 { Rgba(255, 255, 255, 230) } else { l.faint });
        }
    }
    if t > 0.0 {
        p.fill(square(3.4), 1.7, faded(Rgba(0x12, 0x12, 0x15, 255)));
    }
}

/// The menu, at the pointer. Not while `App` is held: Windows runs a loop of its own in it.
/// The user filled in their app: keeps it and asks Discord.
pub fn connect_with(keys: Keys) {
    with(|a| {
        a.settings.discord = keys.seal();
        a.settings.call = true;
        settings::save(&a.settings);
        a.model.unknown_discord = false;
        a.discord.ask(Ask::Connect(keys));
    });
}

/// Dark or light menus, as rustyfiles' theme is. Windows offers it only by number; where it isn't, they stay as they are.
fn theme_menus(dark: bool) {
    unsafe {
        let Ok(ux) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        let (Some(set), Some(flush)) = (GetProcAddress(ux, PCSTR(135 as *const u8)), GetProcAddress(ux, PCSTR(136 as *const u8))) else { return };
        let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set);
        let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
        set(if dark { 2 } else { 3 });
        flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_the_hand_it_follows_and_gives_only_a_little_past_its_ends() {
        let h = Held { x: 1000, width: 400.0, small: 120.0, full: 400.0 };
        assert_eq!((pulled(h, 1000), pulled(h, 1100)), (400.0, 300.0));
        assert!(pulled(h, 2000) < 120.0 && pulled(h, 2000) >= 106.0);
        assert!(pulled(h, 0) > 400.0 && pulled(h, 0) <= 414.0, "within the window's 16 px");
        assert!(soft(0.0).abs() < 1e-5 && soft(1.0) == 1.0);
        let most = (0..100).map(|i| soft(i as f32 / 100.0)).fold(0.0, f32::max);
        assert!(most > 1.02 && most < 1.1, "{most}");
    }

    #[test]
    fn what_stays_is_found_from_the_right_end() {
        let at = |x: f32, w: f32| r(x, 0.0, w, 20.0);
        let was = Plan { width: 100.0, parts: vec![(What::Cover, at(5.0, 20.0)), (What::Song, at(30.0, 40.0)), (What::Words, at(75.0, 20.0))], ..Plan::default() };
        // The song got wider: what follows it is where it was, seen from the right.
        let is = Plan { width: 120.0, parts: vec![(What::Cover, at(5.0, 20.0)), (What::Song, at(30.0, 60.0)), (What::Words, at(95.0, 20.0))], ..Plan::default() };
        assert_eq!(stays_from(&was, &is), 95.0);
        assert_eq!(stays_from(&Plan::default(), &is), 120.0);
    }
}
