//! The pill's own right-click menu, laid out as rustyfiles' dock has its: headings, ticks, then what can be done.

use std::cell::{Cell, RefCell};

use windows::Foundation::Numerics::Vector2;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{CompositionStretch, SpriteVisual};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, PCWSTR, Result, w};

use crate::app::{self, Shown};
use rf_glass::GlassOptions;
use crate::device::RenderDevice;
use crate::draw::{self, Fonts, r};
use crate::settings::Settings;
use crate::words::{W, w as word};

const CLASS: PCWSTR = w!("RippleDockMenu");
const WIDE: f32 = 264.0;
const ITEM: f32 = 32.0;
const HEAD: f32 = 28.0;
const LINE: f32 = 11.0;
const EDGE: f32 = 6.0;
/// `WM_MOUSELEAVE`, which the windows crate keeps with the controls.
const LEFT_IT: u32 = 0x02A3;

#[derive(Clone, Copy, PartialEq)]
enum Do {
    Panel,
    Connect,
    Restart,
    Quit,
    Small,
    AllScreens,
    Start,
    Music,
    Lyrics,
    Call,
    Batteries,
    MusicColour,
}

#[derive(Clone, Copy)]
enum Entry {
    Act(char, W, Do),
    Tick(W, Do, bool),
    Head(W),
    Line,
}

fn entries(s: &Settings) -> Vec<Entry> {
    use Entry::{Act, Head, Line, Tick};
    vec![
        Act('\u{E713}', W::Settings, Do::Panel),
        Line,
        Head(W::MenuPill),
        Tick(W::Small, Do::Small, s.small),
        Tick(W::AllScreens, Do::AllScreens, s.all_screens),
        Tick(W::StartWithWindows, Do::Start, s.start_with_windows),
        Line,
        Head(W::MenuShows),
        Tick(W::Music, Do::Music, s.music),
        Tick(W::Lyrics, Do::Lyrics, s.lyrics),
        Tick(W::Account, Do::Call, s.call),
        Tick(W::Batteries, Do::Batteries, s.batteries),
        Tick(W::MusicColour, Do::MusicColour, s.music_colour),
        Line,
        Act('\u{E8F2}', W::ConnectGo, Do::Connect),
        Act('\u{E72C}', W::Restart, Do::Restart),
        Act('\u{F3B1}', W::Quit, Do::Quit),
    ]
}

fn height(e: &Entry) -> f32 {
    match e {
        Entry::Head(_) => HEAD,
        Entry::Line => LINE,
        _ => ITEM,
    }
}

struct Menu {
    hwnd: HWND,
    dev: RenderDevice,
    fonts: Fonts,
    now: Shown,
    _target: DesktopWindowTarget,
    sprite: SpriteVisual,
    scale: f32,
    /// The row under the pointer.
    over: Option<usize>,
    /// Not the menu but a short word about a cable.
    note: Option<(char, String)>,
    /// Glass lies under it, as under the pill.
    glass: bool,
}

thread_local! {
    static OPEN: Cell<isize> = const { Cell::new(0) };
    static MENU: RefCell<Option<Menu>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Menu) -> T) -> Option<T> {
    MENU.with(|m| m.try_borrow_mut().ok().and_then(|mut m| m.as_mut().map(f)))
}

fn close() {
    let h = OPEN.replace(0);
    if h != 0 {
        let _ = unsafe { DestroyWindow(HWND(h as *mut _)) };
    }
}

/// Above the pointer (a test: above the pill that was clicked, taking no focus).
pub fn show(pill: HWND) {
    close();
    if let Err(e) = open(pill, None) {
        crate::log::debug(&format!("no menu: {e}"));
    }
}

/// A few seconds above the pill; an open menu is left alone.
pub fn note(pill: HWND, icon: char, text: String) {
    if with(|m| m.note.is_none()) == Some(true) {
        return;
    }
    close();
    if let Err(e) = open(pill, Some((icon, text))) {
        crate::log::debug(&format!("no note: {e}"));
    }
}

const NOTE: f32 = 48.0;
/// How long a note stays (ms).
const STAYS: u32 = 3_500;

fn open(pill: HWND, note: Option<(char, String)>) -> Result<()> {
    let (Some(dev), Some(now)) = (app::device(), app::shown()) else { return Ok(()) };
    let test = app::stage().is_some();
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let wc = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(proc), hInstance: instance.into(), hCursor: LoadCursorW(None, IDC_ARROW)?, lpszClassName: CLASS, ..Default::default() };
        RegisterClassExW(&wc);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        if test || note.is_some() {
            let mut at = RECT::default();
            let _ = GetWindowRect(pill, &mut at);
            (p.x, p.y) = (at.right - 400, at.top);
        }
        let screens = crate::dock::screens();
        let on = screens.iter().find(|s| p.x >= s.rect[0] && p.x < s.rect[2] && p.y >= s.rect[1] && p.y < s.rect[3]).or(screens.first());
        let tall: f32 = if note.is_some() { NOTE } else { entries(&now.settings).iter().map(height).sum::<f32>() + 2.0 * EDGE };
        // (on the demo's stage: as large as the pill, for pictures)
        let mut scale = app::stage().map_or_else(|| on.map_or(1.0, |s| s.scale), |s| s.unit);
        if let Some(s) = on.filter(|_| !test) {
            scale = scale.min((s.work[3] - s.work[1]) as f32 / (tall + 8.0));
        }
        let (w, h) = ((WIDE * scale).round() as i32, (tall * scale).round() as i32);
        let (mut x, mut y) = (p.x, p.y - h - 4);
        if let Some(s) = on.filter(|_| !test) {
            x = x.clamp(s.work[0] + 4, (s.work[2] - w - 4).max(s.work[0] + 4));
            y = y.clamp(s.work[1] + 4, (s.work[3] - h - 4).max(s.work[1] + 4));
        }
        let hwnd = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | if note.is_some() { WS_EX_NOACTIVATE } else { Default::default() }, CLASS, w!("Ripple Dock"), WS_POPUP, x, y, w, h, None, None, Some(instance.into()), None)?;
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const corner).cast(), size_of_val(&corner) as u32);
        let target = dev.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)?;
        let sprite = dev.compositor.CreateSpriteVisual()?;
        target.SetRoot(&sprite)?;
        sprite.SetSize(Vector2 { x: w as f32, y: h as f32 })?;
        let fonts = Fonts::new(&dev.dwrite, &now.look.font);
        OPEN.set(hwnd.0 as isize);
        let quiet = test || note.is_some();
        let o = GlassOptions { dark: now.look.dark, radius_px: Some(8.0 * scale), cut_corners: true, shape: None, shadow: None, notch_ear: None };
        let glass = !now.look.solid && rf_glass::attach_with(hwnd.0 as isize, o);
        if note.is_some() {
            SetTimer(Some(hwnd), 1, STAYS, None);
        }
        MENU.set(Some(Menu { hwnd, dev, fonts, now, _target: target, sprite, scale, over: None, note, glass }));
        with(|m| m.draw());
        let _ = ShowWindow(hwnd, if quiet { SW_SHOWNOACTIVATE } else { SW_SHOW });
        if !quiet {
            let _ = SetForegroundWindow(hwnd);
        }
    }
    Ok(())
}

impl Menu {
    fn draw(&mut self) {
        if let Err(e) = self.paint() {
            crate::log::debug(&format!("menu not drawn: {e}"));
        }
    }

    fn paint(&mut self) -> Result<()> {
        let mut at = RECT::default();
        unsafe { GetClientRect(self.hwnd, &mut at)? };
        let surface = self.dev.create_surface(at.right.max(1) as f32, at.bottom.max(1) as f32)?;
        let brush = self.dev.compositor.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::None)?;
        let (l, over, glass, note) = (&self.now.look, self.over, self.glass, &self.note);
        let all = entries(&self.now.settings);
        let tall = at.bottom as f32 / self.scale;
        draw::draw_on(&surface, &self.fonts, self.scale, |p| {
            let card = l.card;
            // Over glass only a veil, so that the words stay readable.
            p.fill(r(0.0, 0.0, WIDE, tall), 0.0, crate::look::Rgba(card.0, card.1, card.2, if glass { 150 } else { 255 }));
            p.edge(r(0.5, 0.5, WIDE - 1.0, tall - 1.0), 8.0, 1.0, l.line);
            if let Some((icon, text)) = note {
                p.icon(*icon, r(12.0, 0.0, 24.0, tall), 17.0, l.accent);
                p.text(text, r(46.0, 0.0, WIDE - 54.0, tall), 13.0, true, false, l.text);
                return;
            }
            let mut y = EDGE;
            for (i, e) in all.iter().enumerate() {
                let row = r(EDGE, y, WIDE - 2.0 * EDGE, height(e));
                if over == Some(i) && matches!(e, Entry::Act(..) | Entry::Tick(..)) {
                    p.fill(row, 6.0, l.hover.alpha(1.6));
                }
                let text = r(row.x + 36.0, y, row.w - 40.0, row.h);
                match e {
                    Entry::Act(icon, name, _) => {
                        p.icon(*icon, r(row.x + 8.0, y, 20.0, row.h), 15.0, l.text);
                        p.text(word(&l.lang, *name), text, 13.0, false, false, l.text);
                    }
                    Entry::Tick(name, _, on) => {
                        if *on {
                            p.icon('\u{E73E}', r(row.x + 8.0, y, 20.0, row.h), 13.0, l.accent);
                        }
                        p.text(word(&l.lang, *name), text, 13.0, false, false, l.text);
                    }
                    Entry::Head(name) => p.text(word(&l.lang, *name), r(row.x + 10.0, y, row.w - 10.0, row.h), 12.0, false, false, l.faint),
                    Entry::Line => p.fill(r(row.x + 4.0, y + LINE / 2.0, row.w - 8.0, 1.0), 0.0, l.line),
                }
                y += row.h;
            }
        })?;
        self.sprite.SetBrush(&brush)?;
        Ok(())
    }

    fn row(&self, l: LPARAM) -> Option<usize> {
        if self.note.is_some() {
            return None;
        }
        let y = ((l.0 >> 16) as i16) as f32 / self.scale;
        let mut top = EDGE;
        entries(&self.now.settings).iter().position(|e| {
            let hit = y >= top && y < top + height(e);
            top += height(e);
            hit
        })
    }
}

fn run(d: Do) {
    let flip = |f: fn(&mut Settings) -> &mut bool| {
        app::change(|s| {
            let v = f(s);
            *v = !*v;
        });
    };
    match d {
        Do::Panel => crate::panel::show(),
        Do::Connect => app::connect(),
        Do::Restart => app::restart(),
        Do::Quit => app::quit(),
        Do::Small => flip(|s| &mut s.small),
        Do::AllScreens => flip(|s| &mut s.all_screens),
        Do::Start => flip(|s| &mut s.start_with_windows),
        Do::Music => flip(|s| &mut s.music),
        Do::Lyrics => flip(|s| &mut s.lyrics),
        Do::Call => flip(|s| &mut s.call),
        Do::Batteries => flip(|s| &mut s.batteries),
        Do::MusicColour => flip(|s| &mut s.music_colour),
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEMOVE => drop(with(|m| {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                let over = m.row(lp);
                if over != m.over {
                    m.over = over;
                    m.draw();
                }
            })),
            LEFT_IT => drop(with(|m| {
                m.over = None;
                m.draw();
            })),
            WM_LBUTTONUP | WM_RBUTTONUP => {
                let chosen = with(|m| {
                    m.row(lp).and_then(|i| match entries(&m.now.settings)[i] {
                        Entry::Act(_, _, d) | Entry::Tick(_, d, _) => Some(d),
                        _ => None,
                    })
                })
                .flatten();
                if let Some(d) = chosen {
                    close();
                    run(d);
                }
            }
            WM_TIMER => close(),
            WM_KEYDOWN if wp.0 == VK_ESCAPE.0 as usize => close(),
            WM_ACTIVATE if wp.0 & 0xFFFF == 0 => close(),
            WM_DESTROY => {
                rf_glass::detach(h.0 as isize);
                // (another one may be open by now)
                if with(|m| m.hwnd == h) == Some(true) {
                    OPEN.set(0);
                    MENU.set(None);
                }
            }
            _ => return DefWindowProcW(h, msg, wp, lp),
        }
        LRESULT(0)
    }
}
