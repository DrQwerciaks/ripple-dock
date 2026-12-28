//! rustyfiles' look (`look.json`): the colours, the font, the text size, the language and the glass' values.

use std::path::PathBuf;
use std::time::SystemTime;

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    pub fn parse(s: &str) -> Option<Rgba> {
        let h = s.strip_prefix('#')?;
        if !h.is_ascii() || !matches!(h.len(), 6 | 8) {
            return None;
        }
        let b = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
        Some(Rgba(b(0)?, b(2)?, b(4)?, if h.len() == 8 { b(6)? } else { 255 }))
    }

    pub fn alpha(self, a: f32) -> Rgba {
        Rgba(self.0, self.1, self.2, (self.3 as f32 * a).round() as u8)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub dark: bool,
    /// Black theme: no glass, as rustyfiles has it.
    pub solid: bool,
    pub accent: Rgba,
    pub text: Rgba,
    pub faint: Rgba,
    pub line: Rgba,
    pub hover: Rgba,
    pub card: Rgba,
    pub danger: Rgba,
    pub font: String,
    pub text_scale: f32,
    pub lang: String,
    /// Frost, tint, refraction, saturation.
    pub glass: [f32; 4],
    /// It leans to the music's colour: the glass takes it too.
    pub washed: bool,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            dark: true,
            solid: false,
            accent: Rgba(0x4C, 0xC2, 0xFF, 255),
            text: Rgba(255, 255, 255, 0xF0),
            faint: Rgba(255, 255, 255, 0xB3),
            line: Rgba(255, 255, 255, 0x24),
            hover: Rgba(255, 255, 255, 0x16),
            card: Rgba(0x2C, 0x2C, 0x2C, 255),
            danger: Rgba(0xFF, 0x99, 0xA4, 255),
            font: "Segoe UI Variable Text".into(),
            text_scale: 1.0,
            lang: "en".into(),
            glass: [50.0; 4],
            washed: false,
        }
    }
}

impl Look {
    pub fn from_json(v: &Value) -> Look {
        let mut l = Look::default();
        let s = |k: &str| v.get(k).and_then(Value::as_str);
        let theme = s("theme").unwrap_or("dark");
        l.dark = theme != "light";
        l.solid = theme == "black" || s("material") == Some("solid");
        if !l.dark {
            l.text = Rgba(0, 0, 0, 0xE4);
            l.faint = Rgba(0, 0, 0, 0x9E);
            l.line = Rgba(0, 0, 0, 0x20);
            l.hover = Rgba(0, 0, 0, 0x10);
            l.card = Rgba(0xFB, 0xFB, 0xFB, 255);
        }
        let c = |k: &str, or: Rgba| v.pointer(&format!("/colors/{k}")).and_then(Value::as_str).and_then(Rgba::parse).unwrap_or(or);
        (l.text, l.faint, l.hover) = (c("text", l.text), c("text_secondary", l.faint), c("hover", l.hover));
        (l.card, l.danger) = (c("card", l.card), c("danger", l.danger));
        l.accent = c("accent", s("accent").and_then(Rgba::parse).unwrap_or(l.accent));
        if let Some(f) = s("font").filter(|f| !f.is_empty()) {
            l.font = f.into();
        }
        if let Some(p) = v.get("text_percent").and_then(Value::as_f64) {
            l.text_scale = (p as f32 / 100.0).clamp(0.8, 1.3);
        }
        if let Some(g) = s("language") {
            l.lang = g.into();
        }
        for (i, k) in ["frost", "tint", "refraction", "saturation"].iter().enumerate() {
            if let Some(n) = v.pointer(&format!("/glass/{k}")).and_then(Value::as_f64) {
                l.glass[i] = n as f32;
            }
        }
        l
    }
}

impl Look {
    /// Ripple's own silver, as on ripplerust.dev: by day or by night as rustyfiles is, without its glass. Font, text size and language stay.
    pub fn silver(&self) -> Look {
        let (on, off) = if self.dark { (Rgba(0xF6, 0xF8, 0xFA, 0xF5), Rgba(0x1C, 0x1F, 0x24, 255)) } else { (Rgba(0x14, 0x17, 0x1C, 0xF5), Rgba(0xF1, 0xF3, 0xF5, 255)) };
        Look {
            solid: true,
            accent: if self.dark { Rgba(0xEE, 0xF1, 0xF5, 255) } else { Rgba(0x14, 0x17, 0x1C, 255) },
            text: on,
            faint: on.alpha(0.72),
            line: on.alpha(0.16),
            hover: on.alpha(0.08),
            card: off,
            danger: if self.dark { Rgba(0xFF, 0x99, 0xA4, 255) } else { Rgba(0xC4, 0x2B, 0x1C, 255) },
            ..self.clone()
        }
    }
}

/// The file rustyfiles names, or the one two folders above the program's.
fn file() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("RUSTYFILES_LOOK") {
        return Some(p.into());
    }
    let exe = std::env::current_exe().ok()?;
    let near = exe.parent()?.parent()?.parent()?.join("look.json");
    if near.exists() {
        return Some(near);
    }
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"rustyfiles-addons\look.json"))
}

/// Reads the file again only when it changed.
pub struct Watch {
    file: Option<PathBuf>,
    seen: Option<SystemTime>,
}

impl Watch {
    pub fn new() -> Watch {
        Watch { file: file(), seen: None }
    }

    pub fn changed(&mut self) -> Option<Look> {
        let f = self.file.as_ref()?;
        let at = std::fs::metadata(f).and_then(|m| m.modified()).ok()?;
        if self.seen == Some(at) {
            return None;
        }
        let v = serde_json::from_slice(&std::fs::read(f).ok()?).ok()?;
        self.seen = Some(at);
        Some(Look::from_json(&v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_file_gives_the_look_and_what_it_lacks_stays_usual() {
        let l = Look::from_json(&json!({"theme": "light", "accent": "#102030", "language": "pl-PL", "text_percent": 112, "glass": {"frost": 20}, "colors": {"text": "#01020304"}}));
        assert!(!l.dark && !l.solid);
        assert_eq!((l.accent, l.text), (Rgba(0x10, 0x20, 0x30, 255), Rgba(1, 2, 3, 4)));
        assert_eq!((l.glass, l.lang.as_str()), ([20.0, 50.0, 50.0, 50.0], "pl-PL"));
        assert_eq!(Look::from_json(&json!({})), Look::default());
        assert!(Look::from_json(&json!({"theme": "black"})).solid);
        let s = l.silver();
        assert!(s.solid && !s.dark && s.lang == l.lang && s.font == l.font && s.accent != l.accent);
        for bad in ["", "red", "#12", "#GG0000", "#żółw1"] {
            assert_eq!(Rgba::parse(bad), None, "{bad}");
        }
    }
}
