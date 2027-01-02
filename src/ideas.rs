//! Suggestions, kept as issues on GitHub: a new one is written there with the
//! words typed here, and those the author labelled as approved are listed
//! with their 👍. No server of our own, and nothing is sent by itself.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Foundation::Uri;
use windows::Web::Http::HttpClient;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::{HSTRING, Result};

const REPO: &str = "DrQwerciaks/ripple-dock";
/// The label the author gives to what is to be listed.
const APPROVED: &str = "approved";
/// A list this old is asked for again.
const FRESH: Duration = Duration::from_secs(600);
pub const MOST_LETTERS: usize = 300;

#[derive(Clone, Debug, PartialEq)]
pub struct Idea {
    pub number: u32,
    pub title: String,
    pub likes: u64,
    /// Its issue is closed: it was done.
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum List {
    #[default]
    Loading,
    Failed,
    Got(Vec<Idea>),
}

static KEPT: Mutex<(List, Option<Instant>)> = Mutex::new((List::Loading, None));

fn kept() -> std::sync::MutexGuard<'static, (List, Option<Instant>)> {
    KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn list() -> List {
    kept().0.clone()
}

/// Asks GitHub for the approved ones, unless they were asked for lately; `done` when they came.
pub fn look(done: fn()) {
    {
        let mut k = kept();
        if k.0 != List::Failed && k.1.is_some_and(|at| at.elapsed() < FRESH) {
            return;
        }
        k.1 = Some(Instant::now());
        if !matches!(k.0, List::Got(_)) {
            k.0 = List::Loading;
        }
    }
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let got = ask().ok().flatten().and_then(|v| read(&v));
        {
            let mut k = kept();
            match got {
                Some(all) => k.0 = List::Got(all),
                None if matches!(k.0, List::Got(_)) => {}
                None => k.0 = List::Failed,
            }
        }
        done();
    });
}

/// Asks now, however lately they were asked for.
pub fn again(done: fn()) {
    *kept() = (List::Loading, None);
    look(done);
}

fn ask() -> Result<Option<serde_json::Value>> {
    let url = format!("https://api.github.com/repos/{REPO}/issues?labels={APPROVED}&state=all&per_page=30");
    let client = HttpClient::new()?;
    client.DefaultRequestHeaders()?.UserAgent()?.TryParseAdd(&HSTRING::from("RippleDock"))?;
    let resp = client.GetAsync(&Uri::CreateUri(&HSTRING::from(url))?)?.join()?;
    if !resp.IsSuccessStatusCode()? {
        return Ok(None);
    }
    Ok(serde_json::from_str(&resp.Content()?.ReadAsStringAsync()?.join()?.to_string_lossy()).ok())
}

/// GitHub's list of issues, the most liked first; pull requests are not suggestions.
fn read(v: &serde_json::Value) -> Option<Vec<Idea>> {
    let mut all: Vec<Idea> = v
        .as_array()?
        .iter()
        // (one closed as "not planned" was turned down, not done)
        .filter(|i| i.get("pull_request").is_none() && i["state_reason"] != "not_planned")
        .filter_map(|i| {
            let title = i["title"].as_str()?;
            Some(Idea {
                number: u32::try_from(i["number"].as_u64()?).ok()?,
                title: title.strip_prefix("[Idea]").unwrap_or(title).trim().to_string(),
                likes: i["reactions"]["+1"].as_u64().unwrap_or(0),
                done: i["state"] == "closed",
            })
        })
        .collect();
    all.sort_by_key(|i| (i.done, std::cmp::Reverse(i.likes), i.number));
    Some(all)
}

fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// GitHub's page of a new issue with `text` filled in; the user sends it there.
pub fn new_url(text: &str) -> String {
    let text = text.trim();
    let title: String = text.chars().take(70).collect();
    let body = format!("{text}\n\nRipple Dock {}", env!("CARGO_PKG_VERSION"));
    format!("https://github.com/{REPO}/issues/new?title={}&body={}", encode(&format!("[Idea] {title}")), encode(&body))
}

/// The page of one, where it is liked.
pub fn page(number: u32) -> String {
    format!("https://github.com/{REPO}/issues/{number}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_approved_ones_are_read_the_most_liked_first() {
        let v = serde_json::json!([
            { "number": 1, "title": "[Idea] Timer", "state": "open", "reactions": { "+1": 2 } },
            { "number": 2, "title": "Old one", "state": "closed", "reactions": { "+1": 9 } },
            { "number": 3, "title": "A change", "state": "open", "pull_request": {} },
            { "number": 4, "title": "Weather", "state": "open", "reactions": { "+1": 5 } },
        ]);
        let all = read(&v).unwrap();
        assert_eq!(all.iter().map(|i| (i.number, i.title.as_str(), i.done)).collect::<Vec<_>>(), [(4, "Weather", false), (1, "Timer", false), (2, "Old one", true)]);
        assert_eq!(read(&serde_json::json!({ "message": "rate limited" })), None);
        assert!(new_url("a & b").ends_with(&format!("body={}", encode(&format!("a & b\n\nRipple Dock {}", env!("CARGO_PKG_VERSION"))))));
    }
}
