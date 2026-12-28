//! The pill's colours: the themes (Wyspa's), the user's own, the playing cover's and what Wyspa is set to.

use std::path::PathBuf;

use crate::look::{Look, Rgba};

const fn c(rgb: u32) -> Rgba {
    Rgba((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255)
}

/// Name, background, accent. The first two come from rustyfiles and Ripple, the last is the user's.
pub const THEMES: [(&str, Rgba, Rgba); 12] = [
    ("rustyfiles", c(0x2C2C2C), c(0x4CC2FF)),
    ("silver", c(0x1C1F24), c(0xEEF1F5)),
    ("mono", c(0x1C1C1E), c(0xE5E5EA)),
    ("black", c(0x000000), c(0x2BE4EA)),
    ("graphite", c(0x2B2B2E), c(0x2BE4EA)),
    ("light", c(0xF2F2F7), c(0x0A7E86)),
    ("ocean", c(0x0B253B), c(0x66CCFF)),
    ("forest", c(0x0F291C), c(0x83E3A2)),
    ("sunset", c(0x351814), c(0xFFA56E)),
    ("rose", c(0x341328), c(0xFF98C8)),
    ("violet", c(0x22183A), c(0xBEA6FF)),
    ("custom", c(0x1E2A38), c(0xFFD166)),
];
pub const CUSTOM: usize = 11;
/// How far the background leans to the cover's colour.
const MUSIC_MIX: f32 = 0.35;

pub fn index(name: &str) -> usize {
    THEMES.iter().position(|t| t.0 == name).unwrap_or(0)
}

pub fn hex(c: Rgba) -> String {
    format!("#{:02X}{:02X}{:02X}", c.0, c.1, c.2)
}

pub fn mix(a: Rgba, b: Rgba, k: f32) -> Rgba {
    let m = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * k).round() as u8;
    Rgba(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2), m(a.3, b.3))
}

fn bright(c: Rgba) -> bool {
    u32::from(c.0) * 299 + u32::from(c.1) * 587 + u32::from(c.2) * 114 > 140_000
}

/// A solid pill of `card` with `accent`; the text is what can be read on it. Font, text size and language stay.
pub fn solid(given: &Look, card: Rgba, accent: Rgba) -> Look {
    let dark = !bright(card);
    let on = if dark { Rgba(255, 255, 255, 0xF2) } else { Rgba(0x1C, 0x1C, 0x1E, 0xF2) };
    Look {
        dark,
        solid: true,
        accent,
        text: on,
        faint: on.alpha(0.66),
        line: on.alpha(0.16),
        hover: on.alpha(0.09),
        card,
        danger: if dark { Rgba(0xFF, 0x99, 0xA4, 255) } else { Rgba(0xC4, 0x2B, 0x1C, 255) },
        ..given.clone()
    }
}

/// The theme by its name; `own` are the custom one's colours.
pub fn themed(given: &Look, name: &str, own: (Rgba, Rgba)) -> Look {
    match index(name) {
        0 => given.clone(),
        1 => given.silver(),
        CUSTOM => solid(given, own.0, own.1),
        i => solid(given, THEMES[i].1, THEMES[i].2),
    }
}

/// `look` leaning to the colour of what plays.
pub fn washed(look: Look, music: Rgba) -> Look {
    let card = mix(look.card, Rgba(music.0, music.1, music.2, look.card.3), MUSIC_MIX);
    Look { card, accent: mix(music, if look.dark { c(0xFFFFFF) } else { c(0x000000) }, 0.25), washed: true, ..look }
}

/// The colour a picture is mostly of, strong ones counting more; `None` for a grey one. From Wyspa.
pub fn accent_from_pixels(bgra: &[u8]) -> Option<Rgba> {
    let (mut r, mut g, mut b, mut weight, mut saturation, mut n) = (0f32, 0f32, 0f32, 0f32, 0f32, 0f32);
    for px in bgra.chunks_exact(4) {
        let p = [f32::from(px[2]) / 255.0, f32::from(px[1]) / 255.0, f32::from(px[0]) / 255.0];
        let (high, low) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
        let s = if high > 0.0 { (high - low) / high } else { 0.0 };
        let w = s * s * high;
        (r, g, b, weight) = (r + p[0] * w, g + p[1] * w, b + p[2] * w, weight + w);
        (saturation, n) = (saturation + s, n + 1.0);
    }
    if n == 0.0 || weight == 0.0 || saturation / n < 0.12 {
        return None;
    }
    let p = [r / weight, g / weight, b / weight];
    // Bright enough to be seen on a dark pill.
    let up = (0.75 / p[0].max(p[1]).max(p[2]).max(0.01)).max(1.0);
    let to8 = |v: f32| ((v * up).clamp(0.0, 1.0) * 255.0).round() as u8;
    Some(Rgba(to8(p[0]), to8(p[1]), to8(p[2]), 255))
}

/// The user's own colours as a little style sheet: `--background`, `--accent`, `--text`, each a #hex.
pub fn css(text: &str) -> (Option<Rgba>, Option<Rgba>, Option<Rgba>) {
    let mut bare = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("/*") {
        bare.push_str(&rest[..i]);
        rest = rest[i + 2..].find("*/").map_or("", |j| &rest[i + 4 + j..]);
    }
    bare.push_str(rest);
    let of = |name: &str| {
        bare.split([';', '{', '}']).filter_map(|d| d.split_once(':')).filter(|(k, _)| k.trim() == name).filter_map(|(_, v)| Rgba::parse(v.trim())).next_back()
    };
    (of("--background"), of("--accent"), of("--text"))
}

pub fn template(card: Rgba, accent: Rgba) -> String {
    format!("/* Ripple Dock: change a colour and save the file, the pill takes it at once. */\n:root {{\n  --background: {};\n  --accent: {};\n  /* --text: #FFFFFF; */\n}}\n", hex(card), hex(accent))
}

/// What Wyspa is set to.
#[derive(Debug, PartialEq)]
pub struct Island {
    pub theme: String,
    /// It takes the music's colour.
    pub music: bool,
    /// Of a theme the user made there.
    pub own: Option<(Rgba, Rgba)>,
}

pub fn island_file() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"Wyspa\config.toml")
}

/// The few lines of Wyspa's `config.toml` that say its colours.
pub fn island(toml: &str) -> Island {
    let (mut theme, mut music, mut tint, mut accent) = (String::from("glass"), false, None, None);
    let mut table = String::new();
    let lines: Vec<&str> = toml.lines().map(str::trim).filter(|l| !l.starts_with('#')).collect();
    for l in &lines {
        if let Some(t) = l.strip_prefix('[') {
            table = t.trim_end_matches(']').to_string();
        } else if let Some((k, v)) = l.split_once('=') {
            let (k, v) = (k.trim(), v.trim().trim_matches('"'));
            match (table.as_str(), k) {
                ("", "theme") => theme = v.to_string(),
                ("music", "tint") => music = v == "true",
                (t, "tint") if t.strip_prefix("themes.") == Some(theme.as_str()) => tint = Rgba::parse(v),
                (t, "accent") if t.strip_prefix("themes.") == Some(theme.as_str()) => accent = Rgba::parse(v),
                _ => {}
            }
        }
    }
    let own = tint.map(|t: Rgba| (Rgba(t.0, t.1, t.2, 255), accent.unwrap_or(c(0x2BE4EA))));
    // Its plain glass is the dock's graphite; a desktop picture's colours it cannot know.
    let theme = match theme.as_str() {
        _ if own.is_some() => "custom".into(),
        "glass" => "graphite".into(),
        "wallpaper" => "rustyfiles".into(),
        t => t.to_string(),
    };
    Island { theme, music, own }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_gives_readable_colours() {
        let given = Look::default();
        for (name, card, accent) in THEMES {
            let l = themed(&given, name, (c(0xFFFFFF), c(0x112233)));
            assert_ne!(bright(l.text), bright(l.card), "{name}");
            if !["rustyfiles", "silver", "custom"].contains(&name) {
                assert_eq!((l.card, l.accent, l.solid), (card, accent, true), "{name}");
            }
        }
        assert_eq!(themed(&given, "nonsense", (given.card, given.accent)), given);
    }

    #[test]
    fn a_cover_gives_its_strongest_colour_and_a_grey_one_none() {
        let red = [0, 0, 200, 255].repeat(16);
        let c = accent_from_pixels(&red).unwrap();
        assert!(c.0 > 180 && c.1 < 20 && c.2 < 20, "{c:?}");
        assert_eq!(accent_from_pixels(&[90, 90, 90, 255].repeat(16)), None);
        assert_eq!(accent_from_pixels(&[]), None);
    }

    #[test]
    fn a_style_sheet_gives_its_colours() {
        let (b, a, t) = css(":root { --background: #101820; /* --text: #000000; */ --accent:#FF0000 }");
        assert_eq!((b, a, t), (Some(c(0x101820)), Some(c(0xFF0000)), None));
        assert_eq!(css(&template(c(0x112233), c(0x445566))), (Some(c(0x112233)), Some(c(0x445566)), None));
        assert_eq!(css("body { color: red }"), (None, None, None));
    }

    #[test]
    fn what_wyspa_is_set_to_is_read() {
        let i = island("theme = \"ocean\"\n[music]\ntint = true\n");
        assert_eq!(i, Island { theme: "ocean".into(), music: true, own: None });
        let i = island("theme = \"mine\"\n# theme = \"rose\"\n[themes.mine]\ntint = \"#101820\"\naccent = \"#FF0000\"\n");
        assert_eq!((i.theme.as_str(), i.own), ("custom", Some((c(0x101820), c(0xFF0000)))));
        assert_eq!(island("").theme, "graphite");
    }
}
