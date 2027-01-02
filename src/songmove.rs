//! How the next song takes the place of the one before: five ways, one of
//! them chosen by the user, by chance, or by the colour of the song's cover.

use std::time::Duration;

/// One way of changing songs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    /// Up from below, pushing the other out.
    Slide,
    /// In from the right.
    Side,
    /// One fades into the other.
    Fade,
    /// The old shrinks away, the new one pops up.
    Pop,
    /// The new one drops from above and bounces.
    Drop,
}

pub const STYLES: [Style; 5] = [Style::Slide, Style::Side, Style::Fade, Style::Pop, Style::Drop];

/// Where one of the two songs is: moved by so much of its box, so large and
/// so much of it to see.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose {
    pub dx: f32,
    pub dy: f32,
    pub scale: f32,
    pub alpha: f32,
}

const AT_REST: Pose = Pose { dx: 0.0, dy: 0.0, scale: 1.0, alpha: 1.0 };

impl Style {
    pub fn millis(self) -> u64 {
        match self {
            Style::Drop => 620,
            Style::Fade | Style::Pop => 450,
            Style::Slide | Style::Side => 380,
        }
    }

    /// The song before and the next one, `t` (0..=1) of the way through.
    pub fn poses(self, t: f32) -> (Pose, Pose) {
        let t = t.clamp(0.0, 1.0);
        // Fast at first, soft at the end.
        let e = 1.0 - (1.0 - t).powi(3);
        match self {
            Style::Slide => (Pose { dy: -e, ..AT_REST }, Pose { dy: 1.0 - e, ..AT_REST }),
            Style::Side => (Pose { dx: -e, ..AT_REST }, Pose { dx: 1.0 - e, ..AT_REST }),
            // (hardly both at once: two titles over each other cannot be read)
            Style::Fade => (Pose { alpha: (1.0 - 1.6 * t).max(0.0), ..AT_REST }, Pose { alpha: (1.6 * t - 0.6).max(0.0), ..AT_REST }),
            Style::Pop => {
                // A little past its size, then back.
                let back = 1.0 + 2.7 * (t - 1.0).powi(3) + 1.7 * (t - 1.0).powi(2);
                (
                    Pose { scale: 1.0 - 0.5 * e, alpha: (1.0 - 2.0 * t).max(0.0), ..AT_REST },
                    Pose { scale: 0.4 + 0.6 * back, alpha: (2.0 * t).min(1.0), ..AT_REST },
                )
            }
            Style::Drop => (Pose { dy: e, ..AT_REST }, Pose { dy: bounce(t) - 1.0, ..AT_REST }),
        }
    }
}

/// From 0 to 1 as a ball dropped: there, and twice back a little.
fn bounce(t: f32) -> f32 {
    const N: f32 = 7.5625;
    const D: f32 = 2.75;
    if t >= 1.0 {
        1.0
    } else if t < 1.0 / D {
        N * t * t
    } else if t < 2.0 / D {
        let t = t - 1.5 / D;
        N * t * t + 0.75
    } else if t < 2.5 / D {
        let t = t - 2.25 / D;
        N * t * t + 0.9375
    } else {
        let t = t - 2.625 / D;
        N * t * t + 0.984375
    }
}

/// The way that suits a cover of this colour: grey ones fade, dark ones pop,
/// warm ones drop in, cool ones come from the side, the rest slide up.
pub fn by_colour(colour: Option<(u8, u8, u8)>) -> Style {
    let Some((r, g, b)) = colour else { return Style::Fade };
    let (r, g, b) = (f32::from(r), f32::from(g), f32::from(b));
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    if most <= 0.0 || (most - least) / most < 0.2 {
        return Style::Fade;
    }
    if most < 115.0 {
        return Style::Pop;
    }
    let d = most - least;
    let hue = 60.0 * if most == r { ((g - b) / d).rem_euclid(6.0) } else if most == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    match hue {
        h if !(60.0..330.0).contains(&h) => Style::Drop,
        h if (150.0..270.0).contains(&h) => Style::Side,
        _ => Style::Slide,
    }
}

/// One by chance, from a number that is another each time.
pub fn by_chance(seed: u64) -> Style {
    let mixed = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32;
    STYLES[(mixed % STYLES.len() as u64) as usize]
}

/// What the settings may say: by the song, by chance, one way, or as Wyspa does.
pub const NAMES: [&str; 8] = ["auto", "random", "slide", "side", "fade", "pop", "drop", "island"];

/// The way for the setting `name`; anything else goes by the cover's colour.
pub fn chosen(name: &str, colour: Option<(u8, u8, u8)>, seed: u64) -> Style {
    match NAMES.iter().position(|n| *n == name) {
        Some(1) => by_chance(seed),
        Some(i @ 2..=6) => STYLES[i - 2],
        _ => by_colour(colour),
    }
}

/// The way Wyspa has just taken for the same change: what it wrote within
/// `since` the song was seen here, or a moment before.
pub fn told(since: Duration) -> Option<Style> {
    let file = std::env::temp_dir().join("ripple-island-song.txt");
    let old = std::fs::metadata(&file).ok()?.modified().ok()?.elapsed().unwrap_or_default();
    if old > since + Duration::from_millis(700) {
        return None;
    }
    named(std::fs::read_to_string(file).ok()?.trim())
}

/// The way of that name.
fn named(name: &str) -> Option<Style> {
    NAMES[2..7].iter().position(|n| *n == name).map(|i| STYLES[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_starts_with_the_old_alone_and_ends_with_the_new_one_at_rest() {
        for s in STYLES {
            let (old, new) = s.poses(0.0);
            assert_eq!(old, AT_REST, "{s:?}");
            assert!(new.alpha == 0.0 || new.dx.abs() >= 1.0 || new.dy.abs() >= 1.0, "{s:?}: {new:?}");
            let (old, new) = s.poses(1.0);
            assert!(old.alpha == 0.0 || old.dx.abs() >= 1.0 || old.dy.abs() >= 1.0, "{s:?}: {old:?}");
            assert!((new.scale - 1.0).abs() < 1e-4 && new.dx.abs() < 1e-4 && new.dy.abs() < 1e-4 && new.alpha == 1.0, "{s:?}: {new:?}");
        }
    }

    #[test]
    fn the_cover_colour_chooses() {
        assert_eq!(by_colour(None), Style::Fade);
        assert_eq!(by_colour(Some((128, 130, 132))), Style::Fade);
        assert_eq!(by_colour(Some((90, 20, 20))), Style::Pop);
        assert_eq!(by_colour(Some((230, 70, 40))), Style::Drop);
        assert_eq!(by_colour(Some((40, 120, 230))), Style::Side);
        assert_eq!(by_colour(Some((80, 200, 90))), Style::Slide);
    }

    #[test]
    fn a_name_in_the_settings_is_a_way_or_leaves_it_to_the_song() {
        assert_eq!(chosen("drop", None, 0), Style::Drop);
        assert_eq!(chosen("auto", Some((40, 120, 230)), 0), Style::Side);
        assert_eq!(chosen("?", None, 0), Style::Fade);
        assert!(NAMES.iter().skip(2).zip(STYLES).all(|(n, s)| chosen(n, None, 0) == s));
        assert!(NAMES.iter().skip(2).zip(STYLES).all(|(n, s)| named(n) == Some(s)), "what Wyspa writes");
        assert_eq!((named("island"), chosen("island", None, 0)), (None, Style::Fade));
    }

    #[test]
    fn chance_comes_to_all_of_them() {
        let seen: std::collections::HashSet<_> = (0..200u64).map(|n| format!("{:?}", by_chance(n * 977))).collect();
        assert_eq!(seen.len(), STYLES.len());
    }
}
