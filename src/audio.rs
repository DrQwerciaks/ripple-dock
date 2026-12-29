//! Windows' own sound: which output is the usual one, and the usual microphone's mute.

use std::ffi::c_void;

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{DEVICE_STATE_ACTIVE, ERole, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eCommunications, eConsole, eMultimedia, eRender};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::core::{GUID, HRESULT, IUnknown, Interface, PCWSTR, Result};

const ROLES: [ERole; 3] = [eConsole, eMultimedia, eCommunications];

/// An output: what Windows calls it, to the program and to the user.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Output {
    pub id: String,
    pub name: String,
}

fn devices() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn id_of(d: &IMMDevice) -> Result<String> {
    unsafe {
        let id = d.GetId()?;
        let out = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0 as *const c_void));
        Ok(out)
    }
}

fn name_of(d: &IMMDevice) -> String {
    unsafe { d.OpenPropertyStore(STGM_READ).and_then(|s| s.GetValue(&PKEY_Device_FriendlyName)).map(|v| v.to_string()).unwrap_or_default() }
}

/// The one sound goes to now.
pub fn output() -> Option<Output> {
    let d = unsafe { devices().ok()?.GetDefaultAudioEndpoint(eRender, eConsole) }.ok()?;
    Some(Output { id: id_of(&d).ok()?, name: name_of(&d) })
}

fn outputs() -> Result<Vec<Output>> {
    unsafe {
        let all = devices()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        (0..all.GetCount()?).map(|i| all.Item(i).and_then(|d| Ok(Output { id: id_of(&d)?, name: name_of(&d) }))).collect()
    }
}

/// The one after `now`, round again after the last; none when there is no other.
pub fn after<'a>(all: &'a [Output], now: &str) -> Option<&'a Output> {
    let at = all.iter().position(|o| o.id == now);
    all.get(at.map_or(0, |i| (i + 1) % all.len())).filter(|o| o.id != now)
}

/// Sound goes to the next output; says which.
pub fn next_output() -> Option<Output> {
    let now = output().map(|o| o.id).unwrap_or_default();
    let all = outputs().ok()?;
    let next = after(&all, &now)?.clone();
    ROLES.iter().try_for_each(|role| set_default(&next.id, *role)).ok()?;
    Some(next)
}

/// Windows has no documented way to choose the usual output; its own sound panel does it through this one, as other switchers do.
fn set_default(id: &str, role: ERole) -> Result<()> {
    const CLASS: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    // IUnknown's three, then ten more before it.
    const SET_DEFAULT: usize = 13;
    let wide: Vec<u16> = id.encode_utf16().chain([0]).collect();
    unsafe {
        let any: IUnknown = CoCreateInstance(&CLASS, None, CLSCTX_ALL)?;
        let mut config: *mut c_void = std::ptr::null_mut();
        any.query(&CONFIG, &mut config).ok()?;
        let table = *(config as *const *const *const c_void);
        let set: unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT = std::mem::transmute(*table.add(SET_DEFAULT));
        let done = set(config, PCWSTR(wide.as_ptr()), role).ok();
        drop(IUnknown::from_raw(config));
        done
    }
}

fn mics() -> Vec<IAudioEndpointVolume> {
    let Ok(all) = devices() else { return Vec::new() };
    [eCommunications, eConsole].into_iter().filter_map(|role| unsafe { all.GetDefaultAudioEndpoint(eCapture, role).and_then(|d| d.Activate(CLSCTX_ALL, None)).ok() }).collect()
}

/// Whether the usual microphone is muted; none without one.
pub fn mic_muted() -> Option<bool> {
    unsafe { mics().first()?.GetMute() }.ok().map(|m| m.as_bool())
}

pub fn set_mic(muted: bool) {
    for m in mics() {
        if let Err(e) = unsafe { m.SetMute(muted, std::ptr::null()) } {
            crate::log::debug(&format!("microphone not muted: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

    #[test]
    fn the_next_output_goes_round() {
        let o = |id: &str| Output { id: id.into(), name: id.into() };
        let all = [o("a"), o("b")];
        assert_eq!(after(&all, "a").map(|o| &*o.id), Some("b"));
        assert_eq!(after(&all, "b").map(|o| &*o.id), Some("a"));
        assert_eq!(after(&all, "gone").map(|o| &*o.id), Some("a"));
        assert_eq!(after(&all[..1], "a"), None);
        assert_eq!(after(&[], "a"), None);
    }

    #[test]
    #[ignore = "asks this PC's sound"]
    fn live_sound_is_set_to_what_it_already_is() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        println!("outputs: {}", outputs().unwrap().len());
        // Each role gets the output it has, so nothing is heard to change.
        for role in ROLES {
            let d = unsafe { devices().unwrap().GetDefaultAudioEndpoint(eRender, role) }.unwrap();
            let id = id_of(&d).unwrap();
            set_default(&id, role).unwrap();
            assert_eq!(id_of(&unsafe { devices().unwrap().GetDefaultAudioEndpoint(eRender, role) }.unwrap()).unwrap(), id);
        }
        if let Some(m) = mic_muted() {
            set_mic(m);
            assert_eq!(mic_muted(), Some(m));
        }
    }
}
