//! `--demo`: made-up music, call and batteries that come one after another, for pictures. Not in the released program.
//! `cover.png` and `face-<id>.png` in the working folder are its pictures.

use std::sync::Arc;
use std::time::Duration;

use windows::Win32::System::SystemInformation::GetTickCount64;

use crate::discord::Call;
use crate::events::{AppEvent, EventSender};
use crate::plan::sample;

pub fn start(tx: EventSender) {
    std::thread::spawn(move || {
        let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
        let m = sample();
        for p in &m.call.people {
            if let Ok(b) = std::fs::read(format!("face-{}.png", p.id)) {
                tx.send(AppEvent::Face(p.id.clone(), b));
            }
        }
        let call = |f: &dyn Fn(&mut Call)| {
            let mut c = m.call.clone();
            f(&mut c);
            tx.send(AppEvent::Call(c));
        };
        let mut devices = m.devices.clone();
        // One in the middle, to see the orange.
        devices.iter_mut().filter(|d| d.kind == crate::battery::Kind::Mouse).for_each(|d| d.percent = 38);
        // A long list, to try scrolling.
        if std::env::var_os("RIPPLEDOCK_MANY").is_some() {
            devices.extend((1..=6).map(|i| crate::battery::Device { name: format!("Device {i}"), generated: None, percent: 50, ..m.devices[0].clone() }));
        }
        // The headset on its cable, to see the bolt.
        let cable = std::env::var("RIPPLEDOCK_CHARGING").ok();
        let plug = |d: &mut Vec<crate::battery::Device>| d.iter_mut().filter(|d| d.kind == crate::battery::Kind::Headset).for_each(|d| d.charging = true);
        // "later": the cable goes in while the dock runs, to see the word about it.
        if cable.as_deref().is_some_and(|c| c != "later") {
            plug(&mut devices);
        }
        tx.send(AppEvent::Devices(devices.clone()));
        if cable.as_deref() == Some("later") {
            wait(3000);
            plug(&mut devices);
            tx.send(AppEvent::Devices(devices));
        }
        wait(2500);
        let mut song = m.media.clone().unwrap_or_default();
        song.art = std::fs::read("cover.png").ok().map(Arc::new);
        (song.duration_ms, song.position_ms) = (168_000, 52_000);
        (song.updated_at_ms, song.rate) = (unsafe { GetTickCount64() }, 1.0);
        let key = (song.title.clone(), song.artist.clone());
        tx.send(AppEvent::Media(Some(song)));
        if std::env::var_os("RIPPLEDOCK_VERSES").is_some() {
            // After the dock has asked for them.
            wait(1300);
            let words = ["Lights go low along the river", "Every window keeps a story", "We were walking home so slowly", "Counting lanterns on the water", "", "Hold the evening for a while", "Let the morning wait outside", "Paper boats are drifting by"];
            let lines = words.iter().enumerate().map(|(i, w)| crate::lyrics::LyricLine { at_ms: 52_600 + i as u32 * 2_700, text: (*w).into() }).collect();
            tx.send(AppEvent::Lyrics { key, lines });
        }
        wait(2500);
        call(&|c| c.people.truncate(1));
        wait(1200);
        call(&|c| c.people.truncate(2));
        wait(1200);
        loop {
            for step in 0..6 {
                call(&|c| {
                    c.people[0].speaking = matches!(step, 0 | 3);
                    c.people[2].speaking = matches!(step, 1 | 4);
                    c.people[1].mute = true;
                    c.mute = matches!(step, 2 | 3 | 4);
                    c.deaf = step == 4;
                });
                wait(1300);
            }
        }
    });
}
