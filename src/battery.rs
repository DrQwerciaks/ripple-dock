//! The batteries of wireless devices. Each maker has a way of its own; what is here only asks, it never sets anything.
//!
//! * Bluetooth: Windows knows it (`DEVPKEY_Bluetooth_Battery`).
//! * Corsair receivers and Logitech receivers: asked over HID, without iCUE or G HUB.
//! * Attack Shark mice: their receivers' reports, or the question CompX receivers answer. Both as BatTray (MIT) does them.
//! * Xbox controllers: XInput, in four steps.
//! * Anything else, when the BatTray add-on runs and writes its `status.json`.

use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_ALLCLASSES, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, HDEVINFO, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW, SetupDiGetDevicePropertyW,
};
use windows::Win32::Devices::HumanInterfaceDevice::{HIDP_CAPS, HidD_FreePreparsedData, HidD_GetHidGuid, HidD_GetPreparsedData, HidP_GetCaps, PHIDP_PREPARSED_DATA};
use windows::Win32::Devices::Properties::DEVPROPTYPE;
use windows::Win32::Foundation::{CloseHandle, DEVPROPKEY, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile, WriteFile};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::UI::Input::XboxController::{BATTERY_DEVTYPE_GAMEPAD, XINPUT_BATTERY_INFORMATION, XInputGetBatteryInformation};
use windows::core::{GUID, HSTRING, PCWSTR};

use crate::events::{AppEvent, EventSender};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Mouse,
    Keyboard,
    Headset,
    Pad,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub kind: Kind,
    pub name: String,
    pub generated: Option<crate::words::GeneratedDeviceName>,
    pub percent: u8,
    pub charging: bool,
}

impl Device {
    pub fn display_name(&self, lang: &str) -> std::borrow::Cow<'_, str> {
        crate::words::device_label(lang, &self.name, self.generated)
    }
}

/// Short, so a cable just plugged in is seen soon.
const EVERY: Duration = Duration::from_secs(5);
/// A device that sleeps doesn't answer: what it said last stays this long.
const KEPT: Duration = Duration::from_secs(20 * 60);

/// Asks every five seconds, and at once when the sender is used (a device came or went).
pub fn start(tx: EventSender) -> Sender<()> {
    let (now, wait) = channel();
    let _ = std::thread::Builder::new().name("batteries".into()).spawn(move || {
        let (mut known, mut told) = (Vec::new(), None);
        loop {
            let list = remember(&mut known, look(), Instant::now());
            if told.as_ref() != Some(&list) {
                told = Some(list.clone());
                tx.send(AppEvent::Devices(list));
            }
            match wait.recv_timeout(EVERY) {
                Ok(()) => {
                    // A receiver needs a moment after it was plugged in, and Windows says it several times.
                    std::thread::sleep(Duration::from_secs(2));
                    while wait.try_recv().is_ok() {}
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    now
}

/// `found` with what lately was and doesn't answer now.
fn remember(known: &mut Vec<(Device, Instant)>, found: Vec<Device>, now: Instant) -> Vec<Device> {
    known.retain(|(d, t)| now.duration_since(*t) < KEPT && !found.iter().any(|f| f.name == d.name));
    known.extend(found.into_iter().map(|d| (d, now)));
    known.sort_by(|a, b| (a.0.kind, &a.0.name).cmp(&(b.0.kind, &b.0.name)));
    known.iter().map(|(d, _)| d.clone()).collect()
}

pub fn look() -> Vec<Device> {
    let mut all = corsair_and_logitech();
    all.extend(attack_shark());
    all.extend(bluetooth());
    all.extend(pads());
    let others = std::env::var_os("APPDATA").and_then(|a| std::fs::read(std::path::Path::new(&a).join(r"BatTray\status.json")).ok());
    for d in others.map(|b| battray(&b)).unwrap_or_default() {
        if !all.iter().any(|o| o.name == d.name) {
            all.push(d);
        }
    }
    all
}

/// What BatTray writes for others to read.
fn battray(b: &[u8]) -> Vec<Device> {
    let v: serde_json::Value = serde_json::from_slice(b).unwrap_or_default();
    let one = |d: &serde_json::Value| {
        let status = d["status"].as_str().unwrap_or_default();
        (!matches!(status, "Disconnected" | "Offline")).then_some(())?;
        Some(Device {
            kind: kind_of(d["kind"].as_str()?),
            name: d["name"].as_str()?.into(),
            generated: None,
            percent: d["percent"].as_u64()?.min(100) as u8,
            charging: status == "Charging",
        })
    };
    v["devices"].as_array().into_iter().flatten().filter_map(one).collect()
}

/// By a name, as people and makers write it.
fn kind_of(name: &str) -> Kind {
    let n = name.to_lowercase();
    let has = |l: &[&str]| l.iter().any(|w| n.contains(w));
    if has(&["mouse", "mx master", "mx anywhere", "superlight", "g502", "g305", "g703", "g903", "trackpad"]) {
        Kind::Mouse
    } else if has(&["keyboard", "keys", "keychron", "g915", "g913", "g515"]) {
        Kind::Keyboard
    } else if has(&["controller", "gamepad", "dualsense", "dualshock", "joy-con", "xbox"]) {
        Kind::Pad
    } else if has(&["headset", "headphone", "earbud", "airpods", "buds", "hs80", "virtuoso", "wh-", "wf-", "jbl", "bose", "jabra", "beats", "soundcore", "momentum"]) {
        Kind::Headset
    } else {
        Kind::Other
    }
}

struct Set(HDEVINFO);

impl Drop for Set {
    fn drop(&mut self) {
        unsafe {
            let _ = SetupDiDestroyDeviceInfoList(self.0);
        }
    }
}

const BATTERY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5), pid: 2 };
const NAME: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0), pid: 14 };
/// Whether the Bluetooth device is there now.
const CONNECTED: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x83DA6326_97A6_4088_9453_A1923F573B29), pid: 15 };

fn property(set: &Set, d: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<Vec<u8>> {
    let (mut kind, mut buf, mut n) = (DEVPROPTYPE::default(), [0u8; 512], 0);
    unsafe { SetupDiGetDevicePropertyW(set.0, d, key, &mut kind, Some(&mut buf), Some(&mut n), 0) }.ok()?;
    Some(buf[..n as usize].to_vec())
}

fn bluetooth() -> Vec<Device> {
    let mut found: Vec<Device> = Vec::new();
    for bus in ["BTHENUM", "BTHLE", "BTHLEDEVICE"] {
        let Ok(h) = (unsafe { SetupDiGetClassDevsW(None, &HSTRING::from(bus), None, DIGCF_PRESENT | DIGCF_ALLCLASSES) }) else { continue };
        let set = Set(h);
        let mut d = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
        let mut i = 0;
        while unsafe { SetupDiEnumDeviceInfo(set.0, i, &mut d) }.is_ok() {
            i += 1;
            let Some(&percent) = property(&set, &d, &BATTERY).as_ref().and_then(|b| b.first()).filter(|p| **p <= 100) else { continue };
            // Windows keeps the last level of a device that went.
            if property(&set, &d, &CONNECTED).is_some_and(|b| b.first() == Some(&0)) {
                continue;
            }
            let name = property(&set, &d, &NAME).map(|b| wide(&b)).unwrap_or_default();
            let name = name.trim_end_matches(" Hands-Free AG").trim_end_matches(" Hands-Free").trim().to_string();
            if !name.is_empty() && !found.iter().any(|f| f.name == name) {
                found.push(Device { kind: kind_of(&name), name, generated: None, percent, charging: false });
            }
        }
    }
    found
}

fn wide(b: &[u8]) -> String {
    let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&u)
}

fn pads() -> Vec<Device> {
    let mut list = Vec::new();
    for i in 0..4 {
        let mut b = XINPUT_BATTERY_INFORMATION::default();
        if unsafe { XInputGetBatteryInformation(i, BATTERY_DEVTYPE_GAMEPAD, &mut b) } != 0 {
            continue;
        }
        // (0 none, 1 on a cable, 0xFF unknown)
        if let (2 | 3, Some(percent)) = (b.BatteryType.0, [5u8, 30, 65, 100].get(b.BatteryLevel.0 as usize)) {
            let name = if i == 0 { "Xbox Controller".into() } else { format!("Xbox Controller {}", i + 1) };
            list.push(Device { kind: Kind::Pad, name, generated: Some(crate::words::GeneratedDeviceName::Xbox(i + 1)), percent: *percent, charging: false });
        }
    }
    list
}

/// Corsair wireless headsets' receivers that speak its newer protocol.
const CORSAIR: u16 = 0x1B1C;
const CORSAIR_HEADSETS: [(u16, &str); 4] = [(0x0A69, "Corsair HS80"), (0x0A6B, "Corsair HS80"), (0x0A73, "Corsair HS80"), (0x0A40, "Corsair Virtuoso")];
const LOGITECH: u16 = 0x046D;
/// Unifying, Bolt and the Lightspeed receivers.
const LOGITECH_RECEIVERS: [u16; 10] = [0xC52B, 0xC532, 0xC539, 0xC53A, 0xC53D, 0xC53F, 0xC541, 0xC545, 0xC547, 0xC548];

/// One top-level collection of a HID device, open for asking.
struct Hid {
    h: HANDLE,
    event: HANDLE,
    read: usize,
    write: usize,
}

impl Drop for Hid {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.event);
            let _ = CloseHandle(self.h);
        }
    }
}

/// `...vid_1b1c&pid_0a73...` in a device's path.
fn ids(path: &str) -> Option<(u16, u16)> {
    let p = path.to_ascii_lowercase();
    let n = |k: &str| p.split_once(k).and_then(|(_, r)| r.get(..4)).and_then(|h| u16::from_str_radix(h, 16).ok());
    Some((n("vid_")?, n("pid_")?))
}

impl Hid {
    fn open(path: &str, page: u16, usage: u16) -> Option<Hid> {
        Hid::open_with(path, |c| (c.UsagePage, c.Usage) == (page, usage))
    }

    /// Whatever its usage on this page.
    fn open_page(path: &str, page: u16) -> Option<Hid> {
        Hid::open_with(path, |c| c.UsagePage == page)
    }

    fn open_with(path: &str, wanted: impl Fn(&HIDP_CAPS) -> bool) -> Option<Hid> {
        unsafe {
            let h = CreateFileW(&HSTRING::from(path), (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None).ok()?;
            let mut me = Hid { h, event: HANDLE::default(), read: 0, write: 0 };
            let mut pre = PHIDP_PREPARSED_DATA::default();
            if HidD_GetPreparsedData(h, &mut pre) == 0 {
                return None;
            }
            let mut c = HIDP_CAPS::default();
            let _ = HidP_GetCaps(pre, &mut c);
            HidD_FreePreparsedData(pre);
            if !wanted(&c) || c.InputReportByteLength == 0 || c.OutputReportByteLength == 0 {
                return None;
            }
            (me.read, me.write) = (c.InputReportByteLength as usize, c.OutputReportByteLength as usize);
            me.event = CreateEventW(None, true, false, PCWSTR::null()).ok()?;
            Some(me)
        }
    }

    /// A collection of `page` that is only listened to: its input reports are `read` bytes long and it takes none.
    fn listen(path: &str, page: u16, read: u16) -> Option<Hid> {
        unsafe {
            let h = CreateFileW(&HSTRING::from(path), GENERIC_READ.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None).ok()?;
            let mut me = Hid { h, event: HANDLE::default(), read: read as usize, write: 0 };
            let mut pre = PHIDP_PREPARSED_DATA::default();
            if HidD_GetPreparsedData(h, &mut pre) == 0 {
                return None;
            }
            let mut c = HIDP_CAPS::default();
            let _ = HidP_GetCaps(pre, &mut c);
            HidD_FreePreparsedData(pre);
            if (c.UsagePage, c.InputReportByteLength, c.OutputReportByteLength, c.FeatureReportByteLength) != (page, read, 0, 0) {
                return None;
            }
            me.event = CreateEventW(None, true, false, PCWSTR::null()).ok()?;
            Some(me)
        }
    }

    /// Reads or writes all of `buf`, for `ms` at most.
    fn transfer(&self, buf: &mut [u8], write: bool, ms: u32) -> bool {
        let mut o = OVERLAPPED { hEvent: self.event, ..Default::default() };
        let mut n = 0;
        unsafe {
            let _ = if write { WriteFile(self.h, Some(buf), None, Some(&mut o)) } else { ReadFile(self.h, Some(buf), None, Some(&mut o)) };
            if WaitForSingleObject(self.event, ms) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(self.h, Some(&o));
            }
            // Waits for the end of a cancelled one too: until then the driver may still write into `buf`.
            GetOverlappedResult(self.h, &o, &mut n, true).is_ok() && n > 0
        }
    }

    /// Sends `ask` and gives the first answer `mine` knows. Others (iCUE, G HUB) ask the same device, and everyone hears every answer.
    fn ask<T>(&self, ask: &[u8], mine: impl Fn(&[u8]) -> Option<T>) -> Option<T> {
        let mut out = vec![0; self.write];
        out[..ask.len()].copy_from_slice(ask);
        if !self.transfer(&mut out, true, 300) {
            return None;
        }
        let until = Instant::now() + Duration::from_millis(400);
        while Instant::now() < until {
            let mut b = vec![0; self.read];
            if self.transfer(&mut b, false, 150)
                && let Some(t) = mine(&b)
            {
                return Some(t);
            }
        }
        None
    }
}

fn hid_paths() -> Vec<String> {
    let mut list = Vec::new();
    unsafe {
        let guid = HidD_GetHidGuid();
        let Ok(h) = SetupDiGetClassDevsW(Some(&guid), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) else { return list };
        let set = Set(h);
        let mut i = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
        let mut n = 0;
        while SetupDiEnumDeviceInterfaces(set.0, None, &guid, n, &mut i).is_ok() {
            n += 1;
            let mut need = 0;
            let _ = SetupDiGetDeviceInterfaceDetailW(set.0, &i, None, 0, Some(&mut need), None);
            // u32s, for the alignment.
            let mut b = vec![0u32; (need as usize).div_ceil(4) + 1];
            let d = b.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            (*d).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set.0, &i, Some(d), need, None, None).is_ok() {
                list.push(PCWSTR((&raw const (*d).DevicePath).cast()).to_string().unwrap_or_default());
            }
        }
    }
    list
}

fn corsair_and_logitech() -> Vec<Device> {
    let mut found: Vec<Device> = Vec::new();
    for path in hid_paths() {
        match ids(&path) {
            Some((CORSAIR, pid)) => {
                if let Some((_, name)) = CORSAIR_HEADSETS.iter().find(|h| h.0 == pid)
                    && let Some(h) = Hid::open(&path, 0xFF42, 1)
                    && let Some(percent) = corsair(&h)
                {
                    found.push(Device { kind: Kind::Headset, name: (*name).into(), generated: None, percent, charging: corsair_charges(&h).map_or_else(|| LAST_CHARGE.get(), |c| {
                        LAST_CHARGE.set(c);
                        c
                    }) });
                }
            }
            Some((LOGITECH, pid)) if LOGITECH_RECEIVERS.contains(&pid) => {
                if let Some(h) = Hid::open(&path, 0xFF00, 2) {
                    (1..=6).filter_map(|i| logitech(&h, i)).for_each(|d| {
                        if !found.iter().any(|f| f.name == d.name) {
                            found.push(d);
                        }
                    });
                }
            }
            _ => {}
        }
    }
    found
}

/// Attack Shark X11, X6 and their kind: a receiver that says its battery by itself now and then.
const XENTA: u16 = 0x1D57;
const XENTA_MICE: [u16; 3] = [0xFA60, 0xFA55, 0xFA61];
/// Receivers that answer CompX's question, as Attack Shark's other mice use them.
const COMPX: [u16; 3] = [0x3554, 0x3555, 0x25A7];
/// "How full are you", which sets nothing: report 8, command 4, and the byte that makes the sum 0x55.
const COMPX_ASK: [u8; 17] = [8, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x49];

/// Percent and whether it charges, from a report `03 55 40 state percent` (X11) or `03 10 40 state tenths` (X6).
fn shark_report(b: &[u8]) -> Option<(u8, bool)> {
    let [3, maker, 0x40, state @ 1..=3, level] = *b else { return None };
    let percent = match maker {
        0x55 if level <= 100 => level,
        0x10 if level <= 10 => level * 10,
        _ => return None,
    };
    Some((percent, state == 3))
}

/// The same from CompX's answer. All zeros is a mouse that sleeps.
fn compx_answer(b: &[u8]) -> Option<(u8, bool)> {
    let sum = b.get(..17)?.iter().fold(0u8, |a, x| a.wrapping_add(*x));
    let (percent, state) = (b[6], b[7]);
    (b[..5] == [8, 4, 0, 0, 0] && sum == 0x55 && (1..=100).contains(&percent) && state <= 3).then_some((percent, state == 1))
}

fn attack_shark() -> Vec<Device> {
    let mouse = |name: &str, (percent, charging): (u8, bool)| Device { kind: Kind::Mouse, name: name.into(), generated: Some(crate::words::GeneratedDeviceName::AttackShark), percent, charging };
    for path in hid_paths() {
        let found = match ids(&path) {
            Some((XENTA, pid)) if XENTA_MICE.contains(&pid) => Hid::listen(&path, 0x0A, 5).and_then(|h| {
                // The first report after the receiver was plugged in may say 100 % wrongly: that one has to be said twice.
                let (until, mut last) = (Instant::now() + Duration::from_secs(9), None);
                while Instant::now() < until {
                    let mut b = [0; 5];
                    if !h.transfer(&mut b, false, 1000) {
                        continue;
                    }
                    if let Some(said) = shark_report(&b) {
                        if said.0 < 100 || last == Some(said) {
                            return Some(said);
                        }
                        last = Some(said);
                    }
                }
                None
            }),
            Some((vid, _)) if COMPX.contains(&vid) => Hid::open_page(&path, 0xFF02).filter(|h| (h.read, h.write) == (17, 17)).and_then(|h| h.ask(&COMPX_ASK, compx_answer)),
            _ => continue,
        };
        if let Some(said) = found {
            return vec![mouse("Attack Shark mouse", said)];
        }
    }
    Vec::new()
}

/// The battery in an answer: `01`, from the headset (`01`), to a "get" (`02`), no fault, then thousandths in four bytes. What
/// follows is left over from other answers. Below ten it is another question's answer (whether it charges: 1 to 3).
fn corsair_level(b: &[u8]) -> Option<u16> {
    let v = u32::from_le_bytes(b.get(4..8)?.try_into().ok()?);
    (b[..4] == [1, 1, 2, 0] && (10..=1000).contains(&v)).then_some(v as u16)
}

/// An answer doesn't say to which question it is, and iCUE asks questions too. So it is asked until two answers agree.
fn corsair(h: &Hid) -> Option<u8> {
    let mut last: Option<u16> = None;
    for _ in 0..4 {
        let v = h.ask(&[2, 9, 2, 0x0F], corsair_level)?;
        if last.is_some_and(|l| l.abs_diff(v) <= 20) {
            return Some((v / 10).max(1) as u8);
        }
        last = Some(v);
    }
    None
}

/// The answer to "is it charging": 1 charging, 2 on its battery, 3 full on the cable. A level is ten or more, so it is not taken for this.
fn corsair_state(b: &[u8]) -> Option<u8> {
    let v = u32::from_le_bytes(b.get(4..8)?.try_into().ok()?);
    (b[..4] == [1, 1, 2, 0] && (1..=3).contains(&v)).then_some(v as u8)
}

thread_local! {
    /// What the headset said last about its cable: an answer that doesn't come must not sound like a cable taken out.
    static LAST_CHARGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// As with the level, two answers must agree.
fn corsair_charges(h: &Hid) -> Option<bool> {
    let mut last = None;
    for _ in 0..4 {
        let v = h.ask(&[2, 9, 2, 0x10], corsair_state);
        if v.is_some() && v == last {
            return v.map(|v| v != 2);
        }
        last = v;
    }
    None
}

/// This program's mark in a question to a Logitech device, sent back in the answer.
const MARK: u8 = 0x0B;

/// Logitech's HID++ 2.0: calls `function` of the feature at `index`.
fn hidpp(h: &Hid, device: u8, index: u8, function: u8, args: [u8; 2]) -> Option<Vec<u8>> {
    let f = function << 4 | MARK;
    h.ask(&[0x11, device, index, f, args[0], args[1]], |b| {
        if b.len() < 7 || b[1] != device {
            return None;
        }
        // An error: the same question behind `FF` or `8F`.
        if matches!(b[2], 0xFF | 0x8F) && b[3] == index && b[4] == f {
            return Some(None);
        }
        (b[0] == 0x11 && b[2] == index && b[3] == f).then(|| Some(b[4..].to_vec()))
    })?
}

fn logitech(h: &Hid, device: u8) -> Option<Device> {
    let feature = |id: u16| hidpp(h, device, 0, 0, id.to_be_bytes()).map(|b| b[0]).filter(|i| *i != 0);
    let (percent, charging) = if let Some(i) = feature(0x1004) {
        let b = hidpp(h, device, i, 1, [0, 0])?;
        (unified(&b)?, matches!(b[2], 1..=3))
    } else if let Some(i) = feature(0x1001) {
        let b = hidpp(h, device, i, 0, [0, 0])?;
        (by_voltage(u16::from_be_bytes([b[0], b[1]])), b[2] & 0x80 != 0)
    } else {
        let b = hidpp(h, device, feature(0x1000)?, 0, [0, 0])?;
        ((1..=100).contains(&b[0]).then_some(b[0])?, matches!(b[2], 1..=4))
    };
    let mut name = String::new();
    if let Some(i) = feature(0x0005) {
        let n = hidpp(h, device, i, 0, [0, 0])?[0].min(48) as usize;
        while name.len() < n {
            let b = hidpp(h, device, i, 1, [name.len() as u8, 0])?;
            let part: String = b.iter().take(n - name.len()).take_while(|c| c.is_ascii_graphic() || **c == b' ').map(|c| *c as char).collect();
            if part.is_empty() {
                break;
            }
            name += &part;
        }
    }
    if name.is_empty() {
        name = format!("Logitech {device}");
    }
    Some(Device { kind: kind_of(&name), name, generated: None, percent, charging })
}

/// Percent, or for a device that knows only steps (critical, low, good, full) one for its step.
fn unified(b: &[u8]) -> Option<u8> {
    match (b[0], b[1]) {
        (1..=100, _) => Some(b[0]),
        (0, s) if s & 8 != 0 => Some(100),
        (0, s) if s & 4 != 0 => Some(55),
        (0, s) if s & 2 != 0 => Some(20),
        (0, s) if s & 1 != 0 => Some(5),
        _ => None,
    }
}

/// A lithium cell's rest voltage (mV) as percent, in straight pieces.
fn by_voltage(mv: u16) -> u8 {
    const AT: [(u16, u8); 8] = [(4186, 100), (4067, 90), (3989, 80), (3859, 60), (3778, 40), (3732, 20), (3671, 5), (3500, 0)];
    if mv >= AT[0].0 {
        return 100;
    }
    for w in AT.windows(2) {
        let ((hi, a), (lo, b)) = (w[0], w[1]);
        if mv >= lo {
            return b + ((mv - lo) as u32 * (a - b) as u32 / (hi - lo) as u32) as u8;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str, percent: u8) -> Device {
        Device { kind: kind_of(name), name: name.into(), generated: None, percent, charging: false }
    }

    #[test]
    fn a_sleeping_device_stays_a_while_and_then_goes() {
        let (mut known, t) = (Vec::new(), Instant::now());
        assert_eq!(remember(&mut known, vec![device("Buds", 50), device("G305", 80)], t), vec![device("G305", 80), device("Buds", 50)], "a mouse first");
        let later = t + Duration::from_secs(60);
        assert_eq!(remember(&mut known, vec![device("Buds", 49)], later), vec![device("G305", 80), device("Buds", 49)]);
        assert_eq!(remember(&mut known, vec![device("Buds", 40)], t + KEPT), vec![device("Buds", 40)]);
    }

    #[test]
    fn only_an_answer_about_the_headset_counts() {
        let answer = |b: &[u8]| corsair_level(&[b, &[0; 56]].concat());
        assert_eq!(answer(&[1, 1, 2, 0, 0x7A, 0x02]), Some(634));
        // From an HS80 in use, with iCUE running.
        assert_eq!(answer(&[1, 1, 2, 0, 0xB6, 3, 0, 0, 0, 0x11, 0xC3, 0x20]), Some(950));
        assert_eq!(answer(&[1, 1, 2, 0, 2, 0, 0, 0, 0, 0x11, 0xC3, 0x20]), None, "whether it charges");
        assert_eq!(answer(&[1, 1, 6, 0, 4, 0, 0, 0, 0, 0, 0x1F, 0x4B]), None);
        // The receiver's own number, a fault, and more than a full battery.
        assert_eq!(answer(&[1, 0, 2, 0, 0x73, 0x0A]), None);
        assert_eq!(answer(&[1, 1, 2, 5, 0x7A, 0x02]), None);
        assert_eq!(answer(&[1, 1, 2, 0, 0x73, 0x0A]), None);
        assert_eq!(answer(&[1, 1, 2, 0, 0, 0]), None);
        assert_eq!(corsair_level(&[1, 1]), None);
    }

    #[test]
    fn whether_the_headset_charges_is_told_apart_from_its_level() {
        let answer = |b: &[u8]| corsair_state(&[b, &[0; 56]].concat());
        assert_eq!([answer(&[1, 1, 2, 0, 1]), answer(&[1, 1, 2, 0, 2]), answer(&[1, 1, 2, 0, 3])], [Some(1), Some(2), Some(3)]);
        for other in [&[1, 1, 2, 0, 0x7A, 2][..], &[1, 1, 2, 0, 0], &[1, 1, 2, 5, 1], &[1, 0, 2, 0, 1]] {
            assert_eq!(answer(other), None);
        }
    }

    #[test]
    fn steps_and_volts_become_percent() {
        assert_eq!((unified(&[64, 4, 0]), unified(&[0, 8, 0]), unified(&[0, 1, 0]), unified(&[0, 0, 0]), unified(&[200, 0, 0])), (Some(64), Some(100), Some(5), None, None));
        assert_eq!((by_voltage(4300), by_voltage(3859), by_voltage(3400)), (100, 60, 0));
        assert!((3400..4300).collect::<Vec<_>>().windows(2).all(|w| by_voltage(w[0]) <= by_voltage(w[1])));
    }

    #[test]
    fn names_say_what_it_is() {
        for (n, k) in [("G305", Kind::Mouse), ("MX Keys", Kind::Keyboard), ("Someone’s AirPods Pro", Kind::Headset), ("Xbox Wireless Controller", Kind::Pad), ("Thing", Kind::Other)] {
            assert_eq!(kind_of(n), k, "{n}");
        }
        assert_eq!(ids(r"\\?\hid#vid_1b1c&pid_0a73&mi_03&col05#8"), Some((0x1B1C, 0x0A73)));
        assert_eq!(ids(r"\\?\hid#vid_1b"), None);
    }

    #[test]
    fn a_shark_says_how_full_it_is() {
        assert_eq!(shark_report(&[3, 0x55, 0x40, 1, 85]), Some((85, false)));
        assert_eq!(shark_report(&[3, 0x10, 0x40, 3, 6]), Some((60, true)));
        for other in [[3, 0x55, 1, 0, 0], [3, 0x55, 0x40, 0, 85], [3, 0x55, 0x40, 1, 101], [3, 0x10, 0x40, 1, 11]] {
            assert_eq!(shark_report(&other), None);
        }
        assert_eq!(COMPX_ASK.iter().fold(0u8, |a, x| a.wrapping_add(*x)), 0x55);
        let answer = |percent: u8, state: u8| {
            let mut b = [8, 4, 0, 0, 0, 0, percent, state, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            b[16] = 0x55u8.wrapping_sub(b.iter().fold(0u8, |a, x| a.wrapping_add(*x)));
            b
        };
        assert_eq!(compx_answer(&answer(70, 0)), Some((70, false)));
        assert_eq!(compx_answer(&answer(70, 1)), Some((70, true)));
        assert_eq!(compx_answer(&answer(0, 0)), None, "asleep");
        assert_eq!(compx_answer(&COMPX_ASK), None);
        assert_eq!(compx_answer(&[8, 4]), None);
    }

    #[test]
    fn what_battray_writes_is_read() {
        let b = br#"{"version":"2.7.0","updated":"10:00:00","devices":[{"id":"a","name":"Viper V3 Pro","kind":"Mouse","percent":71,"status":"Charging"},{"id":"b","name":"X","kind":"Headset","percent":null,"status":"Unknown"}]}"#;
        assert_eq!(battray(b), vec![Device { kind: Kind::Mouse, name: "Viper V3 Pro".into(), generated: None, percent: 71, charging: true }]);
        assert!(battray(b"nonsense").is_empty());
    }

    /// `cargo test live_batteries -- --ignored --nocapture`
    #[test]
    #[ignore = "asks this PC's devices"]
    fn live_batteries() {
        let t = Instant::now();
        let l = look();
        println!("{} ms: {l:#?}", t.elapsed().as_millis());
        assert!(t.elapsed() < Duration::from_secs(10));
    }
}
