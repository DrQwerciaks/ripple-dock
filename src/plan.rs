//! What goes into the pill and where: arithmetic only, in the dock's units.

use crate::battery::{Device, Kind};
use crate::discord::Call;
use crate::dock::HEIGHT;
use crate::draw::{R, r};
use crate::settings::Settings;
use crate::timeline::{MediaSnapshot, is_player};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Cover,
    /// The small pill's record: a click pauses and plays.
    Disc,
    /// The song's two lines.
    Song,
    Prev,
    Play,
    Next,
    /// Turns the song's words on and off.
    Words,
    /// A person in the call, by place in the list.
    Face(usize),
    /// So many more.
    More(usize),
    Mute,
    Deaf,
    Device(usize),
    /// A device in the small pill: its percent under it.
    Low(usize),
    Line,
    /// The sound goes to the next output.
    Output,
    /// The microphone, for every program.
    Mic,
    /// Nothing to show yet: a way to the menu.
    Menu,
}

impl What {
    pub fn clicks(self) -> bool {
        matches!(self, What::Prev | What::Play | What::Next | What::Words | What::Mute | What::Deaf | What::Menu | What::Disc | What::Output | What::Mic)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub width: f32,
    pub parts: Vec<(What, R)>,
}

impl Plan {
    pub fn at(&self, x: f32, y: f32) -> Option<What> {
        self.parts.iter().find(|(w, p)| *w != What::Line && p.has(x, y)).map(|(w, _)| *w)
    }
}

#[derive(Default)]
pub struct Model {
    pub media: Option<MediaSnapshot>,
    pub call: Call,
    pub devices: Vec<Device>,
    /// Who speaks, or spoke last (the id).
    pub speaker: Option<String>,
    /// The song's words are at hand.
    pub verses: bool,
    /// The user has not connected Discord.
    pub unknown_discord: bool,
    /// The microphone's mute, for every program.
    pub mic_muted: bool,
    /// Where the sound goes, by Windows' name.
    pub output: String,
}

impl Model {
    /// Takes in what Discord says now. Who speaks stays until somebody else does, so that the small pill doesn't flicker with every breath.
    pub fn hear(&mut self, call: Call) {
        let still = |id: &String| call.people.iter().find(|p| p.id == *id);
        let now = self.speaker.take().filter(|id| still(id).is_some());
        let speaks = now.as_ref().and_then(still).is_some_and(|p| p.speaking);
        self.speaker = if speaks { now } else { call.people.iter().find(|p| p.speaking).map(|p| p.id.clone()).or(now) };
        self.call = call;
    }
}

/// How much is left out to fit, from nothing to the most.
#[derive(Clone, Copy)]
struct Fit {
    /// The song's text, at most so wide.
    song: f32,
    /// The song: its picture and the way to pause it.
    music: bool,
    buttons: bool,
    faces: usize,
    devices: usize,
}

const fn fit(song: f32, music: bool, buttons: bool, faces: usize, devices: usize) -> Fit {
    Fit { song, music, buttons, faces, devices }
}

const FITS: [Fit; 11] = [
    fit(150.0, true, true, 6, 6),
    fit(100.0, true, true, 5, 4),
    fit(100.0, true, false, 4, 3),
    fit(70.0, true, false, 3, 3),
    fit(0.0, true, false, 3, 3),
    fit(0.0, true, false, 3, 2),
    fit(0.0, false, false, 3, 2),
    fit(0.0, false, false, 2, 2),
    fit(0.0, false, false, 2, 1),
    fit(0.0, false, false, 1, 1),
    fit(0.0, false, false, 0, 0),
];

/// Sizes of the text (units).
pub const TITLE: f32 = 12.5;
pub const ARTIST: f32 = 11.0;
pub const PERCENT: f32 = 14.0;

/// Text under the small pill's device.
pub const LITTLE: f32 = 10.5;

pub const SIDE: f32 = 12.0;
/// The small pill's ends.
pub const SMALL_SIDE: f32 = 9.0;
pub const COVER: f32 = 32.0;
pub const DISC: f32 = 36.0;
const BETWEEN: f32 = 11.0;
const FACE: f32 = 30.0;
const BUTTON: f32 = 28.0;

/// The song to show: a music player's. A browser's film is none of the dock's business.
pub fn song(m: &Model) -> Option<&MediaSnapshot> {
    m.media.as_ref().filter(|s| is_player(&s.app_id) && !s.title.is_empty())
}

/// The largest plan that fits into `room`; `None` when there is nothing to show or no room at all. `width` measures a text.
pub fn plan(m: &Model, s: &Settings, room: f32, width: &dyn Fn(&str, f32, bool) -> f32) -> Option<Plan> {
    if s.small {
        return (0..4).map(|less| small(m, s, less, width)).find(|p| p.width <= room && !p.parts.is_empty());
    }
    FITS.iter().map(|f| lay(m, s, *f, width)).find(|p| p.width <= room && !p.parts.is_empty())
}

/// The least there is: the record, who speaks, mute above deafen, and the emptiest battery. `less` more are left out.
fn small(m: &Model, s: &Settings, less: usize, width: &dyn Fn(&str, f32, bool) -> f32) -> Plan {
    const GAP: f32 = 8.0;
    let (mut x, mut parts) = (SMALL_SIDE, Vec::new());
    let mut add = |all: &[(What, f32, f32)], w: f32| {
        x += if parts.is_empty() { 0.0 } else { GAP };
        parts.extend(all.iter().map(|(what, y, h)| (*what, r(x, *y, w, *h))));
        x += w;
    };
    let middle = |h: f32| (HEIGHT - h) / 2.0;
    let order = s.sections();
    let mut done_sound = false;
    for name in &order {
        match *name {
            "music" if s.music && less < 3 && song(m).is_some() => add(&[(What::Disc, middle(DISC), DISC)], DISC),
            "call" if s.call && m.call.linked && m.call.channel.is_some() => {
                let who = m.speaker.as_ref().and_then(|id| m.call.people.iter().position(|p| p.id == *id));
                if let Some(i) = who.filter(|_| less < 2) {
                    add(&[(What::Face(i), middle(FACE), FACE)], FACE);
                }
                add(&[(What::Mute, 3.0, 21.0), (What::Deaf, 24.0, 21.0)], 24.0);
            }
            "batteries" => {
                if let Some((i, d)) = m.devices.iter().enumerate().filter(|(_, d)| wanted(s, d)).min_by_key(|(_, d)| d.percent).filter(|_| s.batteries && less < 1) {
                    add(&[(What::Low(i), 5.0, 38.0)], width(&percent(d), LITTLE, true).ceil().max(24.0));
                }
            }
            // The two buttons stand one above the other.
            "output" | "mic" if !std::mem::replace(&mut done_sound, true) => {
                let on: Vec<What> = order.iter().filter_map(|n| sound_button(s, n)).collect();
                match on[..] {
                    [one] => add(&[(one, middle(BUTTON), BUTTON)], 24.0),
                    [top, under] => add(&[(top, 3.0, 21.0), (under, 24.0, 21.0)], 24.0),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if parts.is_empty() && m.unknown_discord && s.call {
        parts.push((What::Menu, r(x, middle(BUTTON), BUTTON, BUTTON)));
        x += BUTTON;
    }
    Plan { width: if parts.is_empty() { 0.0 } else { x + SMALL_SIDE + 1.0 }, parts }
}

fn lay(m: &Model, s: &Settings, f: Fit, width: &dyn Fn(&str, f32, bool) -> f32) -> Plan {
    let mut named: Vec<(&str, Vec<(What, f32, f32)>)> = Vec::new(); // each section: (what, gap before, width)
    if let Some(song) = song(m).filter(|_| s.music && f.music) {
        let mut g = vec![(What::Cover, 0.0, COVER)];
        if f.song > 0.0 {
            let w = width(&song.title, TITLE, true).max(width(&song.artist, ARTIST, false)).ceil() + 1.0;
            // Words take half as much again, and keep their width from line to line.
            g.push((What::Song, 9.0, if s.lyrics && m.verses { f.song * 1.5 } else { w.clamp(40.0, f.song) }));
        }
        if f.buttons && s.buttons {
            g.extend([(What::Prev, 5.0, BUTTON), (What::Play, 0.0, BUTTON), (What::Next, 0.0, BUTTON)]);
        } else {
            g.push((What::Play, 4.0, BUTTON));
        }
        if f.buttons {
            g.push((What::Words, 0.0, BUTTON));
        }
        named.push(("music", g));
    }
    if s.call && m.call.linked && m.call.channel.is_some() {
        let n = m.call.people.len();
        // "+1" takes the place of a face: then the face itself.
        let shown = if n > f.faces { f.faces.saturating_sub(1) } else { n }.min(s.people);
        let mut g: Vec<_> = (0..shown).map(|i| (What::Face(i), if i == 0 { 0.0 } else { 5.0 }, FACE)).collect();
        if n > shown && f.faces > 0 {
            g.push((What::More(n - shown), 5.0, FACE));
        }
        g.push((What::Mute, if g.is_empty() { 0.0 } else { 7.0 }, BUTTON));
        g.push((What::Deaf, 0.0, BUTTON));
        named.push(("call", g));
    }
    // The emptiest matter most when not all fit.
    let mut which: Vec<usize> = (0..m.devices.len()).filter(|i| wanted(s, &m.devices[*i])).collect();
    if s.batteries && !which.is_empty() && f.devices > 0 {
        which.sort_by_key(|i| m.devices[*i].percent);
        which.truncate(f.devices);
        which.sort_unstable();
        named.push(("batteries", which.iter().enumerate().map(|(n, i)| (What::Device(*i), if n == 0 { 0.0 } else { 15.0 }, 26.0 + width(&percent(&m.devices[*i]), PERCENT, false).ceil())).collect()));
    }
    // Both buttons side by side are one group, without a line between them.
    let mut groups: Vec<Vec<(What, f32, f32)>> = Vec::new();
    let mut after_button = false;
    for name in s.sections() {
        if let Some(what) = sound_button(s, name) {
            match groups.last_mut().filter(|_| after_button) {
                Some(g) => g.push((what, 0.0, BUTTON)),
                None => groups.push(vec![(what, 0.0, BUTTON)]),
            }
            after_button = true;
        } else if let Some(i) = named.iter().position(|g| g.0 == name) {
            groups.push(named.swap_remove(i).1);
            after_button = false;
        }
    }
    if groups.is_empty() && m.unknown_discord && s.call {
        groups.push(vec![(What::Menu, 0.0, BUTTON)]);
    }
    let between = BETWEEN + s.spacing.min(24) as f32;
    let (mut x, mut parts) = (SIDE, Vec::new());
    for (i, g) in groups.into_iter().enumerate() {
        if i > 0 {
            parts.push((What::Line, r(x + between, 14.0, 1.0, HEIGHT - 28.0)));
            x += 2.0 * between + 1.0;
        }
        for (what, gap, w) in g {
            x += gap;
            let h = match what {
                What::Cover => COVER,
                What::Song | What::Device(_) => 34.0,
                What::Face(_) | What::More(_) => FACE,
                _ => BUTTON,
            };
            parts.push((what, r(x, (HEIGHT - h) / 2.0, w, h)));
            x += w;
        }
    }
    Plan { width: if parts.is_empty() { 0.0 } else { x + SIDE }, parts }
}

/// The button of this section, when it is one and turned on.
fn sound_button(s: &Settings, name: &str) -> Option<What> {
    match name {
        "output" if s.output_button => Some(What::Output),
        "mic" if s.mic_button => Some(What::Mic),
        _ => None,
    }
}

fn wanted(s: &Settings, d: &Device) -> bool {
    !s.hidden.contains(&d.name)
}

pub fn percent(d: &Device) -> String {
    format!("{}%", d.percent)
}

pub fn glyph(k: Kind) -> char {
    match k {
        Kind::Mouse => '\u{E962}',
        Kind::Keyboard => '\u{E92E}',
        Kind::Headset => '\u{E7F6}',
        Kind::Pad => '\u{E7FC}',
        Kind::Other => '\u{E702}',
    }
}

/// Two letters for a person without a picture.
pub fn initials(name: &str) -> String {
    let mut words = name.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric()));
    let s: String = words.next().into_iter().chain(words.next()).flat_map(char::to_uppercase).collect();
    if s.is_empty() { "?".into() } else { s }
}

/// Made-up people, devices and music: for tests, pictures, and what is missing in the settings' preview.
pub fn sample() -> Model {
    use crate::discord::Person;
    let person = |id: &str, name: &str| Person { id: id.into(), name: name.into(), ..Person::default() };
    let device = |kind, percent| Device { kind, name: format!("{kind:?}"), generated: None, percent, charging: false };
    Model {
        media: Some(MediaSnapshot { app_id: "Spotify.exe".into(), title: "Evening Hills".into(), artist: "Paper Lanterns".into(), playing: true, ..MediaSnapshot::default() }),
        call: Call { linked: true, channel: Some("Lobby".into()), people: vec![person("1", "Ada Nowak"), person("2", "Bo"), person("3", "Cy Reed")], ..Call::default() },
        devices: vec![device(Kind::Mouse, 64), device(Kind::Headset, 15), device(Kind::Pad, 88)],
        speaker: None,
        verses: false,
        unknown_discord: false,
        mic_muted: false,
        output: "Speakers".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn about(s: &str, size: f32, _: bool) -> f32 {
        s.chars().count() as f32 * size * 0.5
    }

    fn of(m: &Model, room: f32) -> Option<Plan> {
        plan(m, &Settings::default(), room, &about)
    }

    #[test]
    fn everything_is_there_and_nothing_overlaps() {
        let p = of(&sample(), 2000.0).unwrap();
        for w in [What::Cover, What::Song, What::Next, What::Face(2), What::Mute, What::Deaf, What::Device(2)] {
            assert!(p.parts.iter().any(|x| x.0 == w), "{w:?}");
        }
        assert!(p.parts.windows(2).all(|w| w[0].1.x + w[0].1.w <= w[1].1.x));
        assert!(p.parts.iter().all(|(_, r)| r.y >= 0.0 && r.y + r.h <= HEIGHT && r.x + r.w <= p.width - SIDE + 0.01));
        let (what, at) = p.parts.iter().find(|x| x.0 == What::Mute).unwrap();
        assert_eq!(p.at(at.x + 3.0, at.y + 3.0), Some(*what));
        assert_eq!(p.at(1.0, 1.0), None);
    }

    #[test]
    fn with_less_room_it_leaves_out_the_least_and_keeps_muting() {
        let m = sample();
        let mut last = f32::MAX;
        for room in (120..900).rev().step_by(20) {
            let p = of(&m, room as f32).unwrap_or_else(|| panic!("nothing at {room}"));
            assert!(p.width <= room as f32 && p.width <= last);
            last = p.width;
            assert!(p.parts.iter().any(|x| x.0 == What::Mute), "{room}");
        }
        assert_eq!(of(&m, 20.0), None);
        // Two devices fit: the emptiest is one of them.
        let small = lay(&m, &Settings::default(), FITS[5], &about);
        assert!(small.parts.iter().any(|x| x.0 == What::Device(1)));
    }

    #[test]
    fn it_shows_only_what_is_there_and_wanted() {
        let mut m = sample();
        m.media.as_mut().unwrap().app_id = "MSEdge".into();
        m.call.channel = None;
        let p = of(&m, 900.0).unwrap();
        assert!(p.parts.iter().all(|x| matches!(x.0, What::Device(_))), "no browser, no call: {p:?}");
        let off = Settings { batteries: false, ..Settings::default() };
        assert_eq!(plan(&m, &off, 900.0, &about), None);
        m.unknown_discord = true;
        assert_eq!(plan(&m, &off, 900.0, &about).unwrap().parts[0].0, What::Menu);
    }

    #[test]
    fn small_it_has_the_record_who_speaks_and_the_emptiest_battery() {
        let (mut m, s) = (sample(), Settings { small: true, ..Settings::default() });
        let what = |m: &Model, room: f32| plan(m, &s, room, &about).unwrap().parts.iter().map(|x| x.0).collect::<Vec<_>>();
        assert_eq!(what(&m, 900.0), [What::Disc, What::Mute, What::Deaf, What::Low(1)], "nobody has spoken yet");
        let mut c = m.call.clone();
        c.people[2].speaking = true;
        m.hear(c);
        assert_eq!(what(&m, 900.0), [What::Disc, What::Face(2), What::Mute, What::Deaf, What::Low(1)]);
        let p = plan(&m, &s, 900.0, &about).unwrap();
        assert!(p.width * 2.0 < of(&m, 900.0).unwrap().width);
        let at = |w| p.parts.iter().find(|x| x.0 == w).unwrap().1;
        let (mute, deaf) = (at(What::Mute), at(What::Deaf));
        assert!(mute.x == deaf.x && mute.y + mute.h <= deaf.y, "one above the other");
        assert!(p.parts.iter().all(|(_, r)| r.x >= SMALL_SIDE && r.y >= 0.0 && r.y + r.h <= HEIGHT && r.x + r.w <= p.width));
        for room in (45..300).rev() {
            assert!(what(&m, room as f32).contains(&What::Mute), "{room}");
        }
    }

    #[test]
    fn what_the_user_turned_off_is_left_out() {
        let m = sample();
        let of = |s: &Settings| plan(&m, s, 2000.0, &about).unwrap().parts.iter().map(|x| x.0).collect::<Vec<_>>();
        let usual = Settings::default();
        let p = of(&Settings { buttons: false, people: 2, hidden: vec!["Headset".into()], ..usual.clone() });
        assert!(p.contains(&What::Play) && !p.contains(&What::Prev) && !p.contains(&What::Next));
        assert!(p.contains(&What::Face(1)) && p.contains(&What::More(1)) && !p.contains(&What::Face(2)));
        assert!(p.contains(&What::Device(0)) && !p.contains(&What::Device(1)));
        assert!(of(&Settings { small: true, hidden: vec!["Headset".into()], ..usual.clone() }).contains(&What::Low(0)), "the next emptiest");
        let all = ["Mouse", "Headset", "Pad"].map(String::from).to_vec();
        assert!(!of(&Settings { hidden: all, ..usual }).iter().any(|w| matches!(w, What::Device(_))));
    }

    #[test]
    fn who_spoke_last_stays_until_somebody_else_does_or_they_leave() {
        let mut m = sample();
        let mut say = |on: &[usize], people: usize| {
            let mut c = sample().call;
            on.iter().for_each(|i| c.people[*i].speaking = true);
            c.people.truncate(people);
            m.hear(c);
            m.speaker.clone()
        };
        assert_eq!(say(&[], 3), None);
        assert_eq!(say(&[2], 3).as_deref(), Some("3"));
        assert_eq!(say(&[0, 2], 3).as_deref(), Some("3"), "still speaking");
        assert_eq!(say(&[], 3).as_deref(), Some("3"));
        assert_eq!(say(&[0], 3).as_deref(), Some("1"));
        assert_eq!(say(&[], 0), None);
    }

    #[test]
    fn the_sections_stand_in_the_users_order_with_the_buttons_turned_on() {
        let m = sample();
        let s = Settings { output_button: true, mic_button: true, order: ["mic", "batteries"].map(String::from).to_vec(), ..Settings::default() };
        for s in [s.clone(), Settings { small: true, ..s }] {
            let p = plan(&m, &s, 2000.0, &about).unwrap();
            let at = |w: What| p.parts.iter().find(|x| x.0 == w).unwrap_or_else(|| panic!("{w:?} in {p:?}")).1;
            let battery = if s.small { What::Low(1) } else { What::Device(0) };
            assert_eq!(p.parts[0].0, What::Mic);
            assert!(at(What::Mic).x < at(battery).x && at(battery).x < at(What::Mute).x);
            assert!(at(What::Output).x > at(What::Mic).x || at(What::Output).y > at(What::Mic).y);
            assert!(p.parts.iter().all(|(_, r)| r.x >= 0.0 && r.y >= 0.0 && r.y + r.h <= HEIGHT && r.x + r.w <= p.width));
        }
        let none = plan(&m, &Settings::default(), 2000.0, &about).unwrap();
        assert!(!none.parts.iter().any(|x| matches!(x.0, What::Mic | What::Output)), "off until asked for");
    }

    #[test]
    fn a_crowd_is_counted() {
        let mut m = sample();
        let one = m.call.people[0].clone();
        m.call.people = vec![one; 9];
        let p = of(&m, 2000.0).unwrap();
        let faces = p.parts.iter().filter(|x| matches!(x.0, What::Face(_))).count();
        assert!(p.parts.iter().any(|x| x.0 == What::More(9 - faces)) && faces == 5);
        assert_eq!((initials("ada lovelace x"), initials("  "), initials("~żuk")), ("AL".into(), "?".into(), "Ż".into()));
    }
}
