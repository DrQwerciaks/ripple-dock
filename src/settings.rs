//! `%APPDATA%\Ripple Dock\settings.json`. What Discord gave is kept encrypted for the Windows account (DPAPI).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub call: bool,
    pub batteries: bool,
    pub music: bool,
    pub all_screens: bool,
    /// Pushed together to its least: see `plan::small`.
    pub small: bool,
    pub start_with_windows: bool,
    /// Ripple's own silver instead of rustyfiles' colours and glass.
    pub silver: bool,
    /// One of `colours::THEMES`; empty: rustyfiles, or silver from before there were themes.
    pub theme: String,
    /// The custom theme's background and accent.
    pub own_card: String,
    pub own_accent: String,
    /// Empty: whatever can be read on the background.
    pub own_text: String,
    /// The pill leans to the playing cover's colour.
    pub music_colour: bool,
    /// The colours Wyspa is set to.
    pub with_island: bool,
    /// A sound when a device gets its cable, or loses it.
    pub charge_sound: bool,
    /// The user's own .wav files; empty: Windows'.
    pub plug_file: String,
    pub unplug_file: String,
    /// Previous and next beside pause.
    pub buttons: bool,
    /// The song's words run beside its cover, asked of lrclib.net.
    pub lyrics: bool,
    /// The small pill's record turns with the music.
    pub spin: bool,
    /// How the next song takes the place of the one before (`songmove::NAMES`).
    pub song_move: String,
    /// At most so many people of the call.
    pub people: usize,
    /// From here on a battery asks for its cable.
    pub low: u8,
    /// The pill's size in percent of the dock's.
    pub size: u32,
    /// Extra room on each side of the line between two sections.
    pub spacing: u32,
    /// In the screen's bottom right corner instead of beside the dock's clock.
    pub corner: bool,
    /// Moved from its place: to the left, and up (down when negative), in the dock's units.
    /// The pill shows what is behind it, where its theme can; off: its background is solid.
    pub glass: bool,
    pub side: i32,
    pub lift: i32,
    /// The first start's tour has been shown.
    pub welcomed: bool,
    /// A button that sends the sound to the next output.
    pub output_button: bool,
    /// A button that mutes the microphone, for every program.
    pub mic_button: bool,
    /// The pill's sections from the left: see `Settings::sections`. Empty or short: the rest follow as usual.
    pub order: Vec<String>,
    /// Devices (their names) the user doesn't want to see.
    pub hidden: Vec<String>,
    /// `Keys`, encrypted, as hex.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub discord: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            call: true,
            batteries: true,
            music: true,
            all_screens: true,
            small: false,
            start_with_windows: false,
            silver: false,
            theme: String::new(),
            own_card: String::new(),
            own_accent: String::new(),
            own_text: String::new(),
            music_colour: false,
            with_island: false,
            charge_sound: true,
            plug_file: String::new(),
            unplug_file: String::new(),
            buttons: true,
            lyrics: false,
            spin: true,
            song_move: "auto".into(),
            people: 6,
            low: 20,
            size: 100,
            spacing: 0,
            corner: false,
            glass: true,
            side: 0,
            lift: 0,
            welcomed: false,
            output_button: false,
            mic_button: false,
            order: Vec::new(),
            hidden: Vec::new(),
            discord: String::new(),
        }
    }
}

/// What the pill is made of, as usual from the left.
pub const SECTIONS: [&str; 5] = ["music", "call", "batteries", "output", "mic"];

impl Settings {
    /// Every section once, in the user's order.
    pub fn sections(&self) -> Vec<&'static str> {
        let mut all: Vec<&str> = Vec::new();
        for name in self.order.iter().map(String::as_str).chain(SECTIONS) {
            if let Some(known) = SECTIONS.into_iter().find(|s| *s == name).filter(|s| !all.contains(s)) {
                all.push(known);
            }
        }
        all
    }

    /// Puts the section at `i` one to the left; the first goes to the end.
    pub fn move_left(&mut self, i: usize) {
        let mut all = self.sections();
        match i {
            0 => all.rotate_left(1),
            i if i < all.len() => all.swap(i, i - 1),
            _ => return,
        }
        self.order = all.into_iter().map(String::from).collect();
    }

    pub fn theme_name(&self) -> &str {
        match self.theme.as_str() {
            "" if self.silver => "silver",
            "" => "rustyfiles",
            t => t,
        }
    }
}

/// The user's own Discord app, and what Discord gave it. The program has none of its own.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keys {
    pub id: String,
    /// May be left out: an app without one is let in with PKCE (`discord::proof`).
    pub secret: String,
    pub access: String,
    pub refresh: String,
}

pub fn folder() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Ripple Dock")
}

pub fn load() -> Settings {
    std::fs::read(folder().join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Written whole, then moved into place.
pub fn save(s: &Settings) {
    let dir = folder();
    let (new, file) = (dir.join("settings.new"), dir.join("settings.json"));
    let done = std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(&new, serde_json::to_vec_pretty(s).unwrap_or_default()))
        .and_then(|()| std::fs::rename(&new, &file));
    if let Err(e) = done {
        crate::log::debug(&format!("settings not saved: {e}"));
    }
}

fn crypt(data: &[u8], hide: bool) -> Option<Vec<u8>> {
    let mut data = data.to_vec();
    let from = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_mut_ptr() };
    let mut to = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let r = if hide {
            CryptProtectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to)
        } else {
            CryptUnprotectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to)
        };
        r.ok()?;
        let out = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(to.pbData.cast())));
        Some(out)
    }
}

impl Keys {
    /// From the window's fields: without an ID there is nothing to ask Discord with.
    pub fn typed(id: String, secret: String) -> Option<Keys> {
        (!id.is_empty()).then(|| Keys { id, secret, ..Keys::default() })
    }

    pub fn seal(&self) -> String {
        let hidden = serde_json::to_vec(self).ok().and_then(|b| crypt(&b, true)).unwrap_or_default();
        hidden.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn open(s: &str) -> Option<Keys> {
        if s.is_empty() || !s.is_ascii() || s.len() % 2 != 0 {
            return None;
        }
        let b: Option<Vec<u8>> = (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect();
        serde_json::from_slice(&crypt(&b?, false)?).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_discord_gave_is_not_readable_in_the_file_and_comes_back() {
        let k = Keys { id: "123".into(), secret: "made-up".into(), access: "a".into(), refresh: "r".into() };
        let s = k.seal();
        assert!(!s.is_empty() && !s.contains(&"made-up".bytes().map(|b| format!("{b:02x}")).collect::<String>()));
        assert!(Keys::open(&s) == Some(k));
        for bad in ["", "abc", "zz", "00ff", "żó"] {
            assert!(Keys::open(bad).is_none());
        }
    }

    #[test]
    fn without_an_id_there_is_no_app() {
        let typed = |id: &str, secret: &str| Keys::typed(id.into(), secret.into()).map(|k| (k.id, k.secret));
        assert_eq!(typed("", ""), None);
        assert_eq!(typed("7", ""), Some(("7".into(), String::new())));
        assert_eq!(typed("7", "s"), Some(("7".into(), "s".into())));
        assert_eq!(typed("", "s"), None);
    }

    #[test]
    fn the_sections_keep_the_users_order_and_none_gets_lost() {
        let mut s = Settings { order: ["mic", "nonsense", "mic", "call"].map(String::from).to_vec(), ..Settings::default() };
        assert_eq!(s.sections(), ["mic", "call", "music", "batteries", "output"]);
        s.move_left(2);
        assert_eq!(s.sections(), ["mic", "music", "call", "batteries", "output"]);
        s.move_left(0);
        assert_eq!(s.sections(), ["music", "call", "batteries", "output", "mic"]);
        s.move_left(9);
        assert_eq!(s.sections(), SECTIONS);
    }

    #[test]
    fn a_file_with_less_in_it_keeps_the_usual_rest() {
        let s: Settings = serde_json::from_str(r#"{"music": false, "later": 1}"#).unwrap();
        assert_eq!(s, Settings { music: false, ..Settings::default() });
        assert!(!s.start_with_windows, "only when the user turns it on");
    }
}
