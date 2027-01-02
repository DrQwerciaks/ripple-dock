//! Ripple Dock: one more pill in rustyfiles' dock, with the Discord call, the devices' batteries and the music.
//!
//! An add-on of rustyfiles, a program of its own: it finds the dock's windows and puts its own beside them. Nothing is loaded into
//! rustyfiles or Discord.

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod audio;
mod autostart;
mod battery;
mod colours;
#[cfg(feature = "demo")]
mod demo;
mod device;
mod discord;
mod dock;
mod draw;
mod events;
mod guide;
mod ideas;
mod installed;
mod log;
mod lyrics;
mod look;
mod menu;
mod panel;
mod plan;
mod session;
mod songmove;
mod sound;
mod settings;
mod timeline;
mod verses;
mod words;
mod wrapped;

use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, OpenProcess, PROCESS_SYNCHRONIZE, TerminateProcess, WaitForSingleObject};
use windows::Win32::System::WinRT::{CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, FindWindowW, GetMessageW, MSG, PostMessageW, TranslateMessage, WM_CLOSE};
use windows::core::{Result, w};

/// Behind a small pill the picture need not follow a film at every frame.
const GLASS_FPS: u32 = 20;

#[derive(Debug, PartialEq)]
enum Job {
    Run,
    Quit,
    Uninstall,
}

/// Unknown arguments are let through: rustyfiles says its theme and language, and `look.json` says more.
fn job(args: &[String]) -> Job {
    let has = |a: &str| args.iter().any(|x| x == a);
    if has("--uninstall") {
        Job::Uninstall
    } else if has("--quit") {
        Job::Quit
    } else {
        Job::Run
    }
}

/// The old version's process, when it starts the new one.
fn after(args: &[String]) -> Option<u32> {
    args.iter().position(|a| a == "--after").and_then(|i| args.get(i + 1)?.parse().ok())
}

fn quit_the_other() {
    unsafe {
        if let Ok(h) = FindWindowW(app::HUB, None) {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

fn main() {
    installed::note_own();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match job(&args) {
        Job::Quit => quit_the_other(),
        Job::Uninstall => {
            quit_the_other();
            if autostart::remove().is_err() {
                std::process::exit(1);
            }
        }
        Job::Run => {
            if let Err(e) = run(&args) {
                log::debug(&format!("{e}"));
                std::process::exit(1);
            }
        }
    }
}

fn run(args: &[String]) -> Result<()> {
    unsafe {
        if let Some(p) = after(args).and_then(|pid| OpenProcess(PROCESS_SYNCHRONIZE, false, pid).ok()) {
            WaitForSingleObject(p, 10_000);
        }
        let _one = CreateMutexW(None, false, w!("Local\\RippleDock"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS && app::stage().is_none() {
            if let Ok(h) = FindWindowW(app::HUB, None) {
                PostMessageW(Some(h), events::WM_APP_SHOW, WPARAM(0), LPARAM(0))?;
            }
            return Ok(());
        }
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _queue: DispatcherQueueController =
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_NONE })?;
        rf_glass::set_behind_fps(GLASS_FPS);
        app::start()?;
        if app::stage().is_none() {
            wrapped::start();
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // The glass' engine lets go of the screen a moment after it was told; ended meanwhile, a program can end with an error.
        std::thread::sleep(std::time::Duration::from_millis(150));
        if app::restarting()
            && let Ok(me) = std::env::current_exe()
        {
            let _ = std::process::Command::new(me).args(["--after", &std::process::id().to_string()]).spawn();
        }
        let _ = TerminateProcess(GetCurrentProcess(), 0);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arguments_say_what_to_do_and_unknown_ones_are_let_through() {
        let of = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(job(&of(&["--theme", "dark", "--lang", "pl", "--later"])), Job::Run);
        assert_eq!((job(&of(&["--quit"])), job(&of(&["--uninstall"]))), (Job::Quit, Job::Uninstall));
        assert_eq!((after(&of(&["--after", "12"])), after(&of(&["--after"]))), (Some(12), None));
    }
}
