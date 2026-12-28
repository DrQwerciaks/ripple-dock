//! The Discord call, over the pipe Discord opens on this PC for the apps it knows (its RPC). It takes the built-in
//! app or one of the user's own: Discord gives calls to an app's owner and testers only, until it approved the app.
//!
//! One thread, one pipe. Only when the user connects does it ask Discord to let it in; later the token it got is enough. On the network
//! it sends only the code or the token's renewal to discord.com, and gets the pictures of the people in the call from Discord.

use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use serde_json::{Value, json};
use windows::Foundation::Uri;
use windows::Storage::Streams::{DataReader, UnicodeEncoding};
use windows::Web::Http::{HttpClient, HttpStringContent};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom, BCryptHash};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Pipes::PeekNamedPipe;
use windows::core::HSTRING;

use crate::events::{AppEvent, EventSender};
use crate::log;
use crate::settings::Keys;
use crate::words::W;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub picture: Option<String>,
    pub speaking: bool,
    pub mute: bool,
    pub deaf: bool,
}

#[derive(Clone, Default, PartialEq)]
pub struct Call {
    /// Discord let us in and is there.
    pub linked: bool,
    /// The channel's name while in one.
    pub channel: Option<String>,
    /// The others in it.
    pub people: Vec<Person>,
    pub mute: bool,
    pub deaf: bool,
    pub speaking: bool,
    /// What to tell the user in the Discord window.
    pub note: Option<W>,
    /// Keys with a new token, to be kept.
    pub keys: Option<Keys>,
}

pub enum Ask {
    /// The user's app; asks Discord to let us in when there is no token yet.
    Connect(Keys),
    Forget,
    Mute(bool),
    Deaf(bool),
}

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;
/// Discord's own limit is far lower.
const LONGEST: u32 = 8 * 1024 * 1024;
const SCOPES: [&str; 4] = ["identify", "rpc", "rpc.voice.read", "rpc.voice.write"];
const REDIRECT: &str = "http://localhost";

pub struct Discord(Sender<Ask>);

impl Discord {
    pub fn start(tx: EventSender, keys: Option<Keys>) -> Discord {
        let (ask, asks) = channel();
        let spawned = std::thread::Builder::new().name("discord".into()).spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let faces = tx.clone();
            let mut seen = HashSet::new();
            Link {
                pipes: r"\\.\pipe\discord-ipc-".into(),
                tell: Box::new(move |c| {
                    for p in &c.people {
                        if let Some(url) = p.picture.as_deref().and_then(|h| picture_url(&p.id, h))
                            && seen.insert(url.clone())
                        {
                            fetch_face(p.id.clone(), url, faces.clone());
                        }
                    }
                    faces.send(AppEvent::Call(c.clone()));
                }),
                token: Box::new(token),
                call: Call::default(),
                keys,
                me: String::new(),
                channel: None,
                kept: String::new(),
                nonce: 0,
                said: None,
            }
            .run(&asks);
        });
        if let Err(e) = spawned {
            log::debug(&format!("discord thread failed: {e}"));
        }
        Discord(ask)
    }

    pub fn ask(&self, a: Ask) {
        let _ = self.0.send(a);
    }
}

/// Discord's address of a person's picture. Only what an id and a picture's name can be goes into it.
fn picture_url(id: &str, picture: &str) -> Option<String> {
    let ok = |s: &str| !s.is_empty() && s.len() < 80 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    (ok(id) && ok(picture)).then(|| format!("https://cdn.discordapp.com/avatars/{id}/{picture}.png?size=64"))
}

fn fetch_face(id: String, url: String, tx: EventSender) {
    let _ = std::thread::Builder::new().name("face".into()).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let get = || -> windows::core::Result<Option<Vec<u8>>> {
            let r = HttpClient::new()?.GetAsync(&Uri::CreateUri(&HSTRING::from(url))?)?.join()?;
            if !r.IsSuccessStatusCode()? {
                return Ok(None);
            }
            let b = r.Content()?.ReadAsBufferAsync()?.join()?;
            let mut out = vec![0; b.Length()? as usize];
            DataReader::FromBuffer(&b)?.ReadBytes(&mut out)?;
            Ok(Some(out))
        };
        match get() {
            Ok(Some(b)) => tx.send(AppEvent::Face(id, b)),
            Ok(None) => {}
            Err(e) => log::debug(&format!("no picture: {e}")),
        }
    });
}

fn escaped(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// A secret for one connection (PKCE): what is kept, and its mark, which Discord is shown first. So an app needs no secret of its own.
fn proof() -> Option<(String, String)> {
    let (mut random, mut hash) = ([0u8; 32], [0u8; 32]);
    unsafe {
        BCryptGenRandom(None, &mut random, BCRYPT_USE_SYSTEM_PREFERRED_RNG).ok().ok()?;
        let kept = base64url(&random);
        BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, kept.as_bytes(), &mut hash).ok().ok()?;
        Some((kept, base64url(&hash)))
    }
}

fn base64url(b: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let three = |c: &[u8]| {
        let n = c.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - c.len()));
        (0..=c.len()).map(move |i| LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char).collect::<Vec<_>>()
    };
    b.chunks(3).flat_map(three).collect()
}

/// What discord.com is sent for a token. An app without a secret shows the connection's own (`kept`).
fn token_request(keys: &Keys, code: Option<(&str, &str)>) -> String {
    let mut body = match code {
        Some((c, kept)) => {
            let shown = if kept.is_empty() { String::new() } else { format!("&code_verifier={}", escaped(kept)) };
            format!("grant_type=authorization_code&code={}&redirect_uri={}{shown}", escaped(c), escaped(REDIRECT))
        }
        None => format!("grant_type=refresh_token&refresh_token={}", escaped(&keys.refresh)),
    };
    body += &format!("&client_id={}", escaped(&keys.id));
    if !keys.secret.is_empty() {
        body += &format!("&client_secret={}", escaped(&keys.secret));
    }
    body
}

/// Why Discord said no, for whoever looks into it: the step, and Discord's own words. Never anything of the user's keys.
fn why(step: &str, v: &Value) {
    let said: Vec<String> = ["code", "error", "error_description", "message"].iter().filter_map(|k| v.get(k).filter(|x| !x.is_null()).map(|x| format!("{k}={x}"))).collect();
    let line = format!("{step}: {}\n", said.join(" "));
    log::debug(&line);
    #[cfg(not(test))]
    {
        let path = crate::settings::folder().join("discord.log");
        let _ = std::fs::create_dir_all(crate::settings::folder()).and_then(|()| File::options().append(true).create(true).open(path)).and_then(|mut f| f.write_all(line.as_bytes()));
    }
}

/// Trades a code (or the renewal of a token) for a token: (access, refresh).
fn token(keys: &Keys, code: Option<(&str, &str)>) -> Option<(String, String)> {
    let body = token_request(keys, code);
    let post = || -> windows::core::Result<String> {
        let content = HttpStringContent::CreateFromStringWithEncodingAndMediaType(&HSTRING::from(body), UnicodeEncoding::Utf8, &HSTRING::from("application/x-www-form-urlencoded"))?;
        let r = HttpClient::new()?.PostAsync(&Uri::CreateUri(&HSTRING::from("https://discord.com/api/oauth2/token"))?, &content)?.join()?;
        Ok(r.Content()?.ReadAsStringAsync()?.join()?.to_string_lossy())
    };
    let v: Value = serde_json::from_str(&post().inspect_err(|e| log::debug(&format!("no token: {e}"))).ok()?).ok()?;
    if v.get("access_token").is_none() {
        why(if code.is_some() { "token" } else { "renewal" }, &v);
    }
    Some((v.get("access_token")?.as_str()?.into(), v.get("refresh_token").and_then(Value::as_str).unwrap_or_default().into()))
}

struct Pipe(File);

impl Pipe {
    fn open(base: &str) -> Option<Pipe> {
        (0..10).find_map(|i| File::options().read(true).write(true).open(format!("{base}{i}")).ok()).map(Pipe)
    }

    fn send(&mut self, op: u32, v: &Value) -> io::Result<()> {
        let body = v.to_string();
        let mut b = Vec::with_capacity(body.len() + 8);
        b.extend(op.to_le_bytes());
        b.extend((body.len() as u32).to_le_bytes());
        b.extend(body.as_bytes());
        self.0.write_all(&b)
    }

    /// A message, when one waits. Reading would hold up writing on the same handle, so it only reads what is there.
    fn next(&mut self) -> io::Result<Option<(u32, Value)>> {
        let mut waits = 0;
        unsafe { PeekNamedPipe(HANDLE(self.0.as_raw_handle()), None, 0, None, Some(&mut waits), None) }.map_err(|_| io::ErrorKind::BrokenPipe)?;
        if waits < 8 {
            return Ok(None);
        }
        let mut head = [0; 8];
        self.0.read_exact(&mut head)?;
        let n = |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
        if n(4) > LONGEST {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut body = vec![0; n(4) as usize];
        self.0.read_exact(&mut body)?;
        Ok(Some((n(0), serde_json::from_slice(&body).unwrap_or(Value::Null))))
    }
}

type Trade = Box<dyn FnMut(&Keys, Option<(&str, &str)>) -> Option<(String, String)> + Send>;

struct Link {
    pipes: String,
    tell: Box<dyn FnMut(&Call) + Send>,
    token: Trade,
    call: Call,
    keys: Option<Keys>,
    /// The user's own id.
    me: String,
    channel: Option<String>,
    /// Of the connection being asked for (see `proof`); empty with an app that has a secret.
    kept: String,
    nonce: u64,
    /// Why it was refused, when that can be said more closely.
    said: Option<W>,
}

/// Why a connection ended.
enum End {
    /// Discord went; try again.
    Gone,
    /// It won't let us in; wait for the user.
    Refused,
    /// Other keys, or none.
    Changed,
    Quit,
}

const OF_A_CHANNEL: [&str; 5] = ["VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE", "SPEAKING_START", "SPEAKING_STOP"];

impl Link {
    fn run(mut self, asks: &Receiver<Ask>) {
        // The user pressed Connect just now, and wants to hear what became of it.
        let mut asked = false;
        loop {
            if self.keys.as_ref().is_none_or(|k| k.id.is_empty()) {
                match asks.recv() {
                    Ok(a) => asked = self.set(a),
                    Err(_) => return,
                }
                continue;
            }
            let end = match Pipe::open(&self.pipes) {
                Some(p) => self.talk(p, asks),
                None => {
                    if asked {
                        self.note(W::NoDiscord);
                    }
                    End::Gone
                }
            };
            if self.call.linked || self.call.channel.is_some() {
                self.call = Call { note: self.call.note, ..Call::default() };
                (self.tell)(&self.call);
            }
            self.channel = None;
            match end {
                End::Quit => return,
                End::Changed => asked = true,
                End::Refused => {
                    let why = self.said.take().unwrap_or(W::Refused);
                    self.note(why);
                    match asks.recv() {
                        Ok(a) => asked = self.set(a),
                        Err(_) => return,
                    }
                }
                End::Gone => match asks.recv_timeout(Duration::from_secs(5)) {
                    Ok(a) => asked = self.set(a),
                    Err(RecvTimeoutError::Timeout) => asked = false,
                    Err(RecvTimeoutError::Disconnected) => return,
                },
            }
        }
    }

    /// Whether it was a wish to connect.
    fn set(&mut self, a: Ask) -> bool {
        match a {
            Ask::Connect(k) => {
                self.keys = Some(k);
                self.call.note = None;
                true
            }
            Ask::Forget => {
                self.keys = None;
                false
            }
            _ => false,
        }
    }

    fn note(&mut self, w: W) {
        if self.call.note != Some(w) {
            self.call.note = Some(w);
            (self.tell)(&self.call);
        }
    }

    fn command(&mut self, p: &mut Pipe, cmd: &str, args: Value, evt: Option<&str>) -> io::Result<()> {
        self.nonce += 1;
        let mut v = json!({"cmd": cmd, "args": args, "nonce": self.nonce.to_string()});
        if let Some(e) = evt {
            v["evt"] = e.into();
        }
        p.send(FRAME, &v)
    }

    fn talk(&mut self, mut p: Pipe, asks: &Receiver<Ask>) -> End {
        let id = self.keys.as_ref().map(|k| k.id.clone()).unwrap_or_default();
        if p.send(HANDSHAKE, &json!({"v": 1, "client_id": id})).is_err() {
            return End::Gone;
        }
        let mut renewed = false;
        loop {
            let heard = match p.next() {
                Ok(h) => h,
                Err(_) => return End::Gone,
            };
            if let Some((op, v)) = heard {
                let went = match op {
                    // (4000: no such app)
                    CLOSE => {
                        why("closed", &v);
                        return if v["code"].as_u64() == Some(4000) { End::Refused } else { End::Gone };
                    }
                    PING => p.send(PONG, &v).map(|()| None),
                    FRAME => self.hear(&mut p, &v, &mut renewed),
                    _ => Ok(None),
                };
                match went {
                    Ok(None) => {}
                    Ok(Some(end)) => return end,
                    Err(_) => return End::Gone,
                }
                continue;
            }
            // Speaking has to show at once; without a call there is no hurry.
            let wait = Duration::from_millis(if self.channel.is_some() || !self.call.linked { 30 } else { 200 });
            let sent = match asks.recv_timeout(wait) {
                Ok(Ask::Mute(on)) => self.command(&mut p, "SET_VOICE_SETTINGS", json!({"mute": on}), None),
                Ok(Ask::Deaf(on)) => self.command(&mut p, "SET_VOICE_SETTINGS", json!({"deaf": on}), None),
                Ok(a) => {
                    self.set(a);
                    return End::Changed;
                }
                Err(RecvTimeoutError::Timeout) => Ok(()),
                Err(RecvTimeoutError::Disconnected) => return End::Quit,
            };
            if sent.is_err() {
                return End::Gone;
            }
        }
    }

    fn authenticate(&mut self, p: &mut Pipe) -> io::Result<Option<End>> {
        let access = self.keys.as_ref().map(|k| k.access.clone()).unwrap_or_default();
        self.command(p, "AUTHENTICATE", json!({"access_token": access}), None)?;
        Ok(None)
    }

    /// A token for `code`, or a new one for the old.
    fn trade(&mut self, code: Option<&str>) -> bool {
        let Some(k) = &mut self.keys else { return false };
        let Some((access, refresh)) = (self.token)(k, code.map(|c| (c, self.kept.as_str()))) else { return false };
        (k.access, k.refresh) = (access, refresh);
        self.call.keys = Some(k.clone());
        (self.tell)(&self.call);
        self.call.keys = None;
        true
    }

    fn hear(&mut self, p: &mut Pipe, v: &Value, renewed: &mut bool) -> io::Result<Option<End>> {
        let (cmd, evt, data) = (v["cmd"].as_str().unwrap_or_default(), v["evt"].as_str().unwrap_or_default(), &v["data"]);
        let failed = evt == "ERROR";
        let before = self.call.clone();
        match (cmd, evt) {
            ("DISPATCH", "READY") => {
                let k = self.keys.clone().unwrap_or_default();
                if !k.access.is_empty() {
                    return self.authenticate(p);
                }
                let mut args = json!({"client_id": k.id, "scopes": SCOPES});
                self.kept.clear();
                if k.secret.is_empty() {
                    let Some((kept, mark)) = proof() else { return Ok(Some(End::Refused)) };
                    self.kept = kept;
                    args["code_challenge"] = mark.into();
                    args["code_challenge_method"] = "S256".into();
                }
                self.command(p, "AUTHORIZE", args, None)?;
                self.call.note = Some(W::Waiting);
            }
            ("AUTHORIZE", _) => {
                let code = data["code"].as_str();
                if failed {
                    why("authorize", data);
                    // The app on Discord's page has no redirect saved: the one thing to say.
                    if data["message"].as_str().is_some_and(|m| m.contains("redirect_uri")) {
                        self.said = Some(W::NoRedirect);
                    }
                }
                if failed || code.is_none() || !self.trade(code) {
                    return Ok(Some(End::Refused));
                }
                *renewed = true;
                return self.authenticate(p);
            }
            ("AUTHENTICATE", _) if failed => {
                why("authenticate", data);
                if *renewed || !self.trade(None) {
                    // Only the user can let us in again.
                    if let Some(k) = &mut self.keys {
                        k.access.clear();
                    }
                    return Ok(Some(End::Refused));
                }
                *renewed = true;
                return self.authenticate(p);
            }
            ("AUTHENTICATE", _) => {
                self.me = data["user"]["id"].as_str().unwrap_or_default().into();
                (self.call.linked, self.call.note) = (true, None);
                self.command(p, "SUBSCRIBE", json!({}), Some("VOICE_CHANNEL_SELECT"))?;
                self.command(p, "SUBSCRIBE", json!({}), Some("VOICE_SETTINGS_UPDATE"))?;
                self.command(p, "GET_VOICE_SETTINGS", json!({}), None)?;
                self.command(p, "GET_SELECTED_VOICE_CHANNEL", json!({}), None)?;
            }
            ("DISPATCH", "VOICE_CHANNEL_SELECT") => self.command(p, "GET_SELECTED_VOICE_CHANNEL", json!({}), None)?,
            ("GET_SELECTED_VOICE_CHANNEL", _) if !failed => self.enter(p, data)?,
            ("DISPATCH", "VOICE_SETTINGS_UPDATE") | ("GET_VOICE_SETTINGS" | "SET_VOICE_SETTINGS", "") => {
                let b = |k: &str, was: bool| data[k].as_bool().unwrap_or(was);
                // Deafened is muted too.
                self.call.deaf = b("deaf", self.call.deaf);
                self.call.mute = b("mute", self.call.mute) || self.call.deaf;
            }
            ("DISPATCH", "VOICE_STATE_CREATE" | "VOICE_STATE_UPDATE") => {
                if let Some(new) = person(data).filter(|n| n.id != self.me) {
                    match self.call.people.iter_mut().find(|o| o.id == new.id) {
                        Some(old) => *old = Person { speaking: old.speaking && !new.mute, ..new },
                        None => self.call.people.push(new),
                    }
                }
            }
            ("DISPATCH", "VOICE_STATE_DELETE") => {
                let id = data["user"]["id"].as_str().unwrap_or_default();
                self.call.people.retain(|o| o.id != id);
            }
            ("DISPATCH", "SPEAKING_START" | "SPEAKING_STOP") => {
                let (id, on) = (data["user_id"].as_str().unwrap_or_default(), evt == "SPEAKING_START");
                if id == self.me {
                    self.call.speaking = on;
                } else if let Some(o) = self.call.people.iter_mut().find(|o| o.id == id) {
                    o.speaking = on;
                }
            }
            _ => {}
        }
        if before != self.call {
            (self.tell)(&self.call);
        }
        Ok(None)
    }

    /// The channel the user is in now (null: none).
    fn enter(&mut self, p: &mut Pipe, data: &Value) -> io::Result<()> {
        let new = data["id"].as_str().map(str::to_string);
        if new != self.channel {
            for (id, cmd) in [(self.channel.clone(), "UNSUBSCRIBE"), (new.clone(), "SUBSCRIBE")] {
                let Some(id) = id else { continue };
                for e in OF_A_CHANNEL {
                    self.command(p, cmd, json!({"channel_id": id}), Some(e))?;
                }
            }
            self.call.speaking = false;
        }
        self.call.channel = new.as_ref().map(|_| data["name"].as_str().unwrap_or_default().to_string());
        self.channel = new;
        self.call.people = data["voice_states"].as_array().into_iter().flatten().filter_map(person).filter(|o| o.id != self.me).collect();
        Ok(())
    }
}

fn person(v: &Value) -> Option<Person> {
    let (u, s) = (&v["user"], &v["voice_state"]);
    let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_string);
    let on = |a: &str, b: &str| s[a].as_bool() == Some(true) || s[b].as_bool() == Some(true);
    let deaf = on("deaf", "self_deaf");
    Some(Person {
        id: text(&u["id"])?,
        name: text(&v["nick"]).or_else(|| text(&u["global_name"])).or_else(|| text(&u["username"])).unwrap_or_default(),
        picture: text(&u["avatar"]),
        speaking: false,
        mute: on("mute", "self_mute") || deaf,
        deaf,
    })
}

/// How long a wait in the tests may take.
#[cfg(test)]
const SOON: Duration = Duration::from_secs(10);

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::io::FromRawHandle;
    use std::time::Instant;
    use std::sync::atomic::{AtomicU32, Ordering};
    use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_TYPE_BYTE};

    /// A stand-in for Discord, on a pipe of its own.
    struct Fake(Pipe);

    static N: AtomicU32 = AtomicU32::new(0);

    fn base() -> String {
        format!(r"\\.\pipe\rippledock-test-{}-{}-", std::process::id(), N.fetch_add(1, Ordering::Relaxed))
    }

    fn listen(base: &str) -> impl FnOnce() -> Fake + use<> {
        let h = unsafe { CreateNamedPipeW(&HSTRING::from(format!("{base}0")), PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 65536, 65536, 0, None) };
        let raw = h.0 as isize;
        move || unsafe {
            let _ = ConnectNamedPipe(HANDLE(raw as *mut _), None);
            Fake(Pipe(File::from_raw_handle(raw as *mut _)))
        }
    }

    impl Fake {
        fn next(&mut self) -> (u32, Value) {
            let t = Instant::now();
            loop {
                if let Some(m) = self.0.next().expect("the other side is there") {
                    return m;
                }
                assert!(t.elapsed() < SOON, "nothing came");
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        /// The next command, answered with `data`.
        fn answer(&mut self, cmd: &str, data: Value) -> Value {
            let (op, v) = self.next();
            assert_eq!((op, v["cmd"].as_str()), (FRAME, Some(cmd)), "{v}");
            self.0.send(FRAME, &json!({"cmd": cmd, "data": data, "evt": null, "nonce": v["nonce"]})).unwrap();
            v
        }

        fn event(&mut self, evt: &str, data: Value) {
            self.0.send(FRAME, &json!({"cmd": "DISPATCH", "evt": evt, "data": data})).unwrap();
        }

        fn hello(&mut self) {
            assert_eq!(self.next(), (HANDSHAKE, json!({"v": 1, "client_id": "42"})));
            self.event("READY", json!({"v": 1}));
        }

        fn subscribed(&mut self, cmd: &str, n: usize) {
            (0..n).for_each(|_| drop(self.answer(cmd, json!({}))));
        }
    }

    fn link(pipes: String, keys: Keys, trade: impl FnMut(&Keys, Option<(&str, &str)>) -> Option<(String, String)> + Send + 'static) -> (Sender<Ask>, Receiver<Call>) {
        let ((ask, asks), (tx, calls)) = (channel(), channel());
        let l = Link { pipes, tell: Box::new(move |c| drop(tx.send(c.clone()))), token: Box::new(trade), call: Call::default(), keys: Some(keys), me: String::new(), channel: None, kept: String::new(), nonce: 0, said: None };
        std::thread::spawn(move || l.run(&asks));
        (ask, calls)
    }

    fn until(calls: &Receiver<Call>, what: &str, f: impl Fn(&Call) -> bool) -> Call {
        let t = Instant::now();
        loop {
            match calls.recv_timeout(SOON.saturating_sub(t.elapsed())) {
                Ok(c) if f(&c) => return c,
                Ok(_) => {}
                Err(_) => panic!("never: {what}"),
            }
        }
    }

    fn state(id: &str, name: &str, mute: bool) -> Value {
        json!({"nick": name, "voice_state": {"self_mute": mute, "self_deaf": false, "mute": false, "deaf": false}, "user": {"id": id, "username": "u", "avatar": null}})
    }

    #[test]
    fn a_call_is_followed_from_the_first_yes_to_the_end() {
        let base = base();
        let there = listen(&base);
        let (ask, calls) = link(base, Keys { id: "42".into(), secret: "s".into(), ..Keys::default() }, |_, code| {
            assert_eq!(code, Some(("the code", "")));
            Some(("access".into(), "refresh".into()))
        });
        let mut d = there();
        d.hello();
        until(&calls, "told to look at Discord", |c| c.note == Some(W::Waiting));
        let v = d.answer("AUTHORIZE", json!({"code": "the code"}));
        assert_eq!(v["args"], json!({"client_id": "42", "scopes": SCOPES}));
        until(&calls, "the token is to be kept", |c| c.keys.as_ref().is_some_and(|k| k.access == "access" && k.refresh == "refresh"));
        assert_eq!(d.answer("AUTHENTICATE", json!({"user": {"id": "1"}}))["args"]["access_token"], "access");
        d.subscribed("SUBSCRIBE", 2);
        d.answer("GET_VOICE_SETTINGS", json!({"mute": true, "deaf": false}));
        d.answer("GET_SELECTED_VOICE_CHANNEL", json!({"id": "7", "name": "Lobby", "voice_states": [state("1", "me", false), state("2", "Ada", true)]}));
        let c = until(&calls, "in the call", |c| c.channel.is_some());
        assert_eq!((c.channel.as_deref(), c.people.len(), c.people[0].name.as_str(), c.people[0].mute, c.mute), (Some("Lobby"), 1, "Ada", true, true), "without the user");
        d.subscribed("SUBSCRIBE", OF_A_CHANNEL.len());

        d.event("VOICE_STATE_CREATE", state("3", "Bo", false));
        d.event("SPEAKING_START", json!({"user_id": "3"}));
        until(&calls, "Bo speaks", |c| c.people.iter().any(|p| p.name == "Bo" && p.speaking));
        d.event("SPEAKING_START", json!({"user_id": "1"}));
        until(&calls, "the user speaks", |c| c.speaking);
        d.event("VOICE_STATE_DELETE", state("2", "Ada", true));
        until(&calls, "Ada left", |c| c.people.len() == 1 && c.people[0].name == "Bo");

        ask.send(Ask::Mute(false)).unwrap();
        assert_eq!(d.answer("SET_VOICE_SETTINGS", json!({"mute": false, "deaf": false}))["args"], json!({"mute": false}));
        until(&calls, "not muted", |c| !c.mute);
        ask.send(Ask::Deaf(true)).unwrap();
        d.answer("SET_VOICE_SETTINGS", json!({"mute": false, "deaf": true}));
        until(&calls, "deafened, so muted", |c| c.deaf && c.mute);

        d.event("VOICE_CHANNEL_SELECT", json!({"channel_id": null}));
        d.answer("GET_SELECTED_VOICE_CHANNEL", Value::Null);
        let c = until(&calls, "left", |c| c.channel.is_none());
        assert!(c.linked && c.people.is_empty());
        d.subscribed("UNSUBSCRIBE", OF_A_CHANNEL.len());
        drop(d);
        until(&calls, "Discord closed", |c| !c.linked);
    }

    #[test]
    fn an_old_token_is_renewed_once_and_then_the_user_is_asked() {
        let base = base();
        let there = listen(&base);
        let keys = Keys { id: "42".into(), secret: "s".into(), access: "old".into(), refresh: "r".into() };
        let (_ask, calls) = link(base, keys, |k, code| {
            assert!(code.is_none() && k.refresh == "r");
            Some(("new".into(), "r2".into()))
        });
        let mut d = there();
        d.hello();
        for token in ["old", "new"] {
            let (_, v) = d.next();
            assert_eq!((v["cmd"].as_str(), v["args"]["access_token"].as_str()), (Some("AUTHENTICATE"), Some(token)));
            d.0.send(FRAME, &json!({"cmd": "AUTHENTICATE", "evt": "ERROR", "data": {"code": 4009}, "nonce": v["nonce"]})).unwrap();
        }
        until(&calls, "refused", |c| c.note == Some(W::Refused));
    }

    #[test]
    fn an_app_without_a_secret_shows_one_of_the_connection() {
        let base = base();
        let there = listen(&base);
        let (tx, shown) = channel();
        let (_ask, _calls) = link(base, Keys { id: "42".into(), ..Keys::default() }, move |_, code| {
            tx.send(code.map(|c| c.1.to_string())).unwrap();
            None
        });
        let mut d = there();
        d.hello();
        let v = d.answer("AUTHORIZE", json!({"code": "c"}));
        assert_eq!(v["args"]["code_challenge_method"], "S256");
        let kept = shown.recv_timeout(SOON).unwrap().unwrap();
        let mut hash = [0; 32];
        assert!(unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, kept.as_bytes(), &mut hash) }.is_ok());
        assert_eq!(v["args"]["code_challenge"], base64url(&hash));
        assert!(kept.len() == 43 && proof().unwrap().0 != kept);
        assert_eq!((base64url(b"\xfb\xff"), base64url(b"Man"), base64url(b"")), ("-_8".into(), "TWFu".into(), String::new()));
    }

    #[test]
    fn a_secret_is_sent_only_when_there_is_one() {
        let mut k = Keys { id: "42".into(), refresh: "r".into(), ..Keys::default() };
        assert_eq!(token_request(&k, Some(("c", "v"))), "grant_type=authorization_code&code=c&redirect_uri=http%3A%2F%2Flocalhost&code_verifier=v&client_id=42");
        assert_eq!(token_request(&k, None), "grant_type=refresh_token&refresh_token=r&client_id=42");
        k.secret = "s".into();
        assert_eq!(token_request(&k, Some(("c", ""))), "grant_type=authorization_code&code=c&redirect_uri=http%3A%2F%2Flocalhost&client_id=42&client_secret=s");
    }

    /// Discord itself, asked with an app that isn't: it says no, and nobody is bothered. `cargo test live_discord -- --ignored`
    #[test]
    #[ignore = "needs Discord running"]
    fn live_discord() {
        let keys = Keys { id: "1".into(), secret: "none".into(), ..Keys::default() };
        let (_ask, calls) = link(r"\\.\pipe\discord-ipc-".into(), keys, |_, _| panic!("no token without a yes"));
        until(&calls, "refused by Discord", |c| c.note == Some(W::Refused));
    }

    #[test]
    fn only_an_id_and_a_name_go_into_a_pictures_address() {
        assert_eq!(picture_url("12", "a_9f").as_deref(), Some("https://cdn.discordapp.com/avatars/12/a_9f.png?size=64"));
        for (id, p) in [("", "a"), ("1/../2", "a"), ("1", "a?b"), ("1", "")] {
            assert_eq!(picture_url(id, p), None);
        }
        assert_eq!(escaped("a b&c=d~"), "a%20b%26c%3Dd~");
    }
}
