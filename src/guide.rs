//! The tour's moving picture: how one's own Discord app is made, step by step. A sketch of Discord's page, not a copy of it.

use crate::draw::{Painter, R, r};
use crate::look::{Look, Rgba};
use crate::words::{W, w as word};

/// How long one step is shown.
const SCENE: f32 = 3.2;
/// What is done, and where.
pub const SCENES: [(W, W); 5] =
    [(W::MakeNew, W::MakeNewSays), (W::MakeRedirect, W::MakeRedirectSays), (W::MakePublic, W::MakePublicSays), (W::MakeCopy, W::MakeCopySays), (W::MakePaste, W::MakePasteSays)];

/// Which step is shown at `t` seconds, and how far it is (0..1).
pub fn scene(t: f32) -> (usize, f32) {
    let n = (t.max(0.0) / SCENE) as usize % SCENES.len();
    (n, (t.max(0.0) % SCENE) / SCENE)
}

/// 0 before `from`, 1 after `to`, smooth between.
fn part(k: f32, from: f32, to: f32) -> f32 {
    let t = ((k - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn typed(text: &str, k: f32) -> &str {
    &text[..(text.len() as f32 * k).round() as usize]
}

/// The pointer on its way through `stops` (when, where), and a ring at each `clicks`.
fn pointer(p: &mut Painter, k: f32, stops: &[(f32, f32, f32)], clicks: &[f32], l: &Look) {
    let mut at = (stops[0].1, stops[0].2);
    for w in stops.windows(2) {
        let m = part(k, w[0].0, w[1].0);
        if k >= w[0].0 {
            at = (w[0].1 + (w[1].1 - w[0].1) * m, w[0].2 + (w[1].2 - w[0].2) * m);
        }
    }
    for c in clicks {
        let t = (k - c) / 0.12;
        if (0.0..1.0).contains(&t) {
            let d = 14.0 + 30.0 * t;
            p.ring(r(at.0 - d / 2.0, at.1 - d / 2.0, d, d), d / 2.0, 2.5, l.accent.alpha(1.0 - t));
        }
    }
    p.fill(r(at.0 - 7.0, at.1 - 7.0, 14.0, 14.0), 7.0, l.accent);
    p.edge(r(at.0 - 7.0, at.1 - 7.0, 14.0, 14.0), 7.0, 2.0, Rgba(0x14, 0x17, 0x1C, 255));
}

pub fn draw(p: &mut Painter, at: R, t: f32, l: &Look) {
    let (n, k) = scene(t);
    p.fill(at, 16.0, Rgba(0x0B, 0x0D, 0x10, if l.dark { 210 } else { 235 }));
    p.edge(at, 16.0, 1.0, l.line);
    let white = Rgba(255, 255, 255, 235);
    let grey = Rgba(255, 255, 255, 140);
    let soft = Rgba(255, 255, 255, 22);
    p.clip(at, |p| {
        p.moved(at.x, at.y, 1.0, |p| {
            let (w, h) = (at.w, at.h);
            let button = |p: &mut Painter, b: R, text: &str, main: bool| {
                p.fill(b, 8.0, if main { Rgba(0x58, 0x65, 0xF2, 255) } else { soft });
                p.text(text, b, 13.0, true, true, white);
            };
            let field = |p: &mut Painter, b: R, label: &str, value: &str| {
                p.text(label, r(b.x, b.y - 22.0, b.w, 18.0), 12.0, true, false, grey);
                p.fill(b, 8.0, soft);
                p.text(value, r(b.x + 12.0, b.y, b.w - 24.0, b.h), 13.5, false, false, white);
            };
            if n == 4 {
                // Back here: the ID goes in.
                p.text("Ripple Dock", r(40.0, 40.0, 300.0, 30.0), 20.0, true, false, white);
                let id = if k > 0.5 { "1234567890123456789" } else { "" };
                field(p, r(40.0, 130.0, w - 220.0, 44.0), "CLIENT ID", id);
                button(p, r(w - 160.0, 134.0, 120.0, 36.0), "Ctrl+V", true);
                if k > 0.68 {
                    button(p, r(w - 180.0, 220.0, 140.0, 38.0), word(&l.lang, W::Connect), true);
                }
                pointer(p, k, &[(0.0, w / 2.0, h - 40.0), (0.4, w - 100.0, 152.0), (0.6, w - 100.0, 152.0), (0.82, w - 110.0, 239.0)], &[0.45, 0.86], l);
                return;
            }
            // The page's side bar.
            p.fill(r(0.0, 0.0, 168.0, h), 0.0, Rgba(255, 255, 255, 10));
            p.text("Developer Portal", r(16.0, 14.0, 150.0, 20.0), 13.0, true, false, white);
            let chosen = if n == 0 { 0 } else { 1 };
            for (i, name) in ["Applications", "OAuth2", "Bot", "App Testers"].into_iter().enumerate() {
                let row = r(10.0, 52.0 + 36.0 * i as f32, 148.0, 30.0);
                if i == chosen {
                    p.fill(row, 8.0, soft);
                }
                p.text(name, r(row.x + 12.0, row.y, row.w - 12.0, row.h), 13.0, i == chosen, false, if i == chosen { white } else { grey });
            }
            let x = 196.0;
            match n {
                0 => {
                    p.text("Applications", r(x, 24.0, 200.0, 30.0), 20.0, true, false, white);
                    button(p, r(w - 180.0, 24.0, 152.0, 34.0), "New Application", true);
                    if k > 0.3 {
                        let d = r(x + 40.0, 84.0, w - x - 108.0, 170.0);
                        p.fill(d, 12.0, Rgba(0x23, 0x26, 0x2D, 255));
                        field(p, r(d.x + 20.0, d.y + 46.0, d.w - 40.0, 40.0), "NAME", typed("Ripple Dock", part(k, 0.36, 0.66)));
                        button(p, r(d.x + d.w - 130.0, d.y + 112.0, 110.0, 36.0), "Create", true);
                    }
                    pointer(p, k, &[(0.0, w / 2.0, h - 30.0), (0.24, w - 104.0, 42.0), (0.6, w - 104.0, 42.0), (0.82, w - 143.0, 214.0)], &[0.27, 0.86], l);
                }
                1 => {
                    p.text("OAuth2", r(x, 24.0, 200.0, 30.0), 20.0, true, false, white);
                    p.text("Redirects", r(x, 76.0, 200.0, 20.0), 14.0, true, false, white);
                    if k > 0.3 {
                        field(p, r(x, 134.0, w - x - 28.0, 40.0), "", typed("http://localhost", part(k, 0.34, 0.6)));
                    }
                    button(p, r(x, if k > 0.3 { 190.0 } else { 108.0 }, 140.0, 34.0), "Add Redirect", false);
                    if k > 0.62 {
                        let bar = r(x, h - 62.0, w - x - 28.0, 46.0);
                        p.fill(bar, 10.0, Rgba(0x23, 0x26, 0x2D, 255));
                        button(p, r(bar.x + bar.w - 140.0, bar.y + 7.0, 128.0, 32.0), "Save Changes", true);
                    }
                    pointer(p, k, &[(0.0, 80.0, 250.0), (0.1, 80.0, 103.0), (0.24, x + 70.0, 125.0), (0.62, x + 70.0, 207.0), (0.82, w - 102.0, h - 39.0)], &[0.13, 0.27, 0.86], l);
                }
                2 => {
                    p.text("OAuth2", r(x, 24.0, 200.0, 30.0), 20.0, true, false, white);
                    p.text("Public Client", r(x, 92.0, 200.0, 24.0), 15.0, true, false, white);
                    let flip = part(k, 0.36, 0.46);
                    let s = r(w - 88.0, 92.0, 52.0, 28.0);
                    p.fill(s, 14.0, soft);
                    p.fill(s, 14.0, Rgba(0x3B, 0xA5, 0x5D, 255).alpha(flip));
                    p.fill(r(s.x + 4.0 + 24.0 * flip, s.y + 4.0, 20.0, 20.0), 10.0, white);
                    if k > 0.5 {
                        let bar = r(x, h - 62.0, w - x - 28.0, 46.0);
                        p.fill(bar, 10.0, Rgba(0x23, 0x26, 0x2D, 255));
                        button(p, r(bar.x + bar.w - 140.0, bar.y + 7.0, 128.0, 32.0), "Save Changes", true);
                    }
                    pointer(p, k, &[(0.0, w / 2.0, h - 40.0), (0.3, w - 62.0, 106.0), (0.5, w - 62.0, 106.0), (0.76, w - 102.0, h - 39.0)], &[0.36, 0.82], l);
                }
                _ => {
                    p.text("OAuth2", r(x, 24.0, 200.0, 30.0), 20.0, true, false, white);
                    field(p, r(x, 108.0, w - x - 28.0, 44.0), "CLIENT ID", "1234567890123456789");
                    button(p, r(x, 166.0, 96.0, 34.0), if k > 0.5 { "Copied!" } else { "Copy" }, true);
                    pointer(p, k, &[(0.0, w / 2.0, h - 40.0), (0.4, x + 48.0, 183.0)], &[0.45], l);
                }
            }
        });
    });
    // How far the whole thing is.
    let each = (at.w - 4.0 * 8.0) / SCENES.len() as f32;
    for i in 0..SCENES.len() {
        let bar = r(at.x + i as f32 * (each + 8.0), at.y + at.h + 10.0, each, 4.0);
        p.fill(bar, 2.0, l.line);
        let done = match i.cmp(&n) {
            std::cmp::Ordering::Less => 1.0,
            std::cmp::Ordering::Equal => k,
            std::cmp::Ordering::Greater => 0.0,
        };
        if done > 0.0 {
            p.fill(r(bar.x, bar.y, (each * done).max(4.0), 4.0), 2.0, l.accent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_steps_follow_each_other_and_start_again() {
        assert_eq!(scene(0.0), (0, 0.0));
        assert!(scene(SCENE * 1.5).0 == 1 && (scene(SCENE * 1.5).1 - 0.5).abs() < 0.001);
        assert_eq!(scene(SCENE * 5.0).0, 0);
        assert_eq!((typed("abcd", 0.0), typed("abcd", 0.5), typed("abcd", 1.0)), ("", "ab", "abcd"));
    }
}
