//! The extra buttons of ASUS handhelds (Command Center, Armoury Crate), which arrive as HID
//! reports and not as controller buttons. A thread blocks reading them, so waiting costs
//! nothing. Codes as G-Helper (github.com/seerge/g-helper) documents them.

use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;

/// For the panel's diagnostics line: ASUS interfaces listened to and the last code received.
static DEVICES: AtomicUsize = AtomicUsize::new(0);
static LAST: AtomicU8 = AtomicU8::new(0);

pub fn seen() -> (usize, Option<u8>) {
    let last = LAST.load(Ordering::Relaxed);
    (DEVICES.load(Ordering::Relaxed), (last != 0).then_some(last))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Command Center button: opens or closes the quick panel.
    Menu,
    /// Armoury Crate (ROG) button: brings LiteGame to the front.
    Home,
}

#[cfg_attr(not(windows), allow(dead_code))]
const REPORT_ID: u8 = 0x5A;

/// The key code of an input report, if it is a button being pressed.
#[cfg_attr(not(windows), allow(dead_code))]
fn code(report: &[u8]) -> Option<u8> {
    match report {
        // 0 is the release, 236 a heartbeat.
        [REPORT_ID, code, ..] if *code != 0 && *code != 236 => Some(*code),
        _ => None,
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn press(code: u8) -> Option<Press> {
    match code {
        166 => Some(Press::Menu),
        56 | 147 => Some(Press::Home),
        _ => None,
    }
}

/// The last `count` lines of `buttons.log`, oldest first, for the panel's diagnostics.
pub fn recent(count: usize) -> Vec<String> {
    let path = crate::platform::config_dir_in_use().join("buttons.log");
    tail(&std::fs::read_to_string(path).unwrap_or_default(), count)
}

/// Empties the log, so the next attempt is all there is to see.
pub fn clear() {
    let _ = std::fs::remove_file(crate::platform::config_dir_in_use().join("buttons.log"));
}

fn tail(text: &str, count: usize) -> Vec<String> {
    let skip = text.lines().count().saturating_sub(count);
    text.lines().skip(skip).map(str::to_string).collect()
}

/// Adds a line to `buttons.log`, which stays small.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn note(line: &str) {
    use std::io::Write;
    let path = crate::platform::config_dir_in_use().join("buttons.log");
    // Start over when full, so the latest lines are always there.
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 4096) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{} {line}", chrono::Local::now().format("%H:%M:%S"));
    }
}

#[cfg(windows)]
pub fn spawn(tx: Sender<Press>, wake: impl Fn() + Send + Sync + 'static) {
    let wake = std::sync::Arc::new(wake);
    std::thread::spawn(move || {
        let devices = os::open_all();
        DEVICES.store(devices.len(), Ordering::Relaxed);
        note(&format!("ASUS interfaces: {}", devices.len()));
        for device in devices {
            let (tx, wake) = (tx.clone(), wake.clone());
            std::thread::spawn(move || {
                os::read(device, |report| {
                    let Some(c) = code(report) else { return true };
                    LAST.store(c, Ordering::Relaxed);
                    note(&format!("button {c}"));
                    match press(c) {
                        Some(p) => tx.send(p).map(|()| wake()).is_ok(),
                        None => true,
                    }
                });
            });
        }
    });
}

#[cfg(not(windows))]
pub fn spawn(_: Sender<Press>, _: impl Fn() + Send + Sync + 'static) {}

#[cfg(windows)]
mod os {
    use super::REPORT_ID;
    use std::ptr::{null, null_mut};
    use windows_sys::core::GUID;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
        SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
        SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
    };
    use windows_sys::Win32::Devices::HumanInterfaceDevice::{
        HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData,
        HidD_SetFeature, HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS,
    };
    use windows_sys::Win32::Foundation::{
        CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, ReadFile, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    const ASUS: u16 = 0x0B05;

    /// An open ASUS HID interface that has the button reports.
    pub struct Device {
        handle: usize,
        input_len: usize,
    }

    /// The paths of every HID interface present.
    fn paths() -> Vec<Vec<u16>> {
        let mut out = Vec::new();
        // SAFETY: every structure has its size set, the detail buffer is as large as the
        // system asked for, and the list is destroyed once.
        unsafe {
            let mut guid: GUID = std::mem::zeroed();
            HidD_GetHidGuid(&mut guid);
            let list = SetupDiGetClassDevsW(
                &guid,
                null(),
                null_mut(),
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            );
            if list == -1 {
                return out;
            }
            for i in 0.. {
                let mut item: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
                item.cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
                if SetupDiEnumDeviceInterfaces(list, null(), &guid, i, &mut item) == 0 {
                    break;
                }
                let mut size = 0;
                SetupDiGetDeviceInterfaceDetailW(list, &item, null_mut(), 0, &mut size, null_mut());
                if size < 8 {
                    continue;
                }
                // `u32` elements keep the structure aligned.
                let mut buf = vec![0u32; (size as usize).div_ceil(4) + 1];
                buf[0] = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                if SetupDiGetDeviceInterfaceDetailW(
                    list,
                    &item,
                    buf.as_mut_ptr().cast(),
                    size,
                    null_mut(),
                    null_mut(),
                ) == 0
                {
                    continue;
                }
                // The path follows the size field.
                let text = buf.as_ptr().add(1).cast::<u16>();
                let len = (0..).take_while(|&n| *text.add(n) != 0).count();
                out.push(std::slice::from_raw_parts(text, len + 1).to_vec());
            }
            SetupDiDestroyDeviceInfoList(list);
        }
        out
    }

    /// The input report length, if the handle is an ASUS interface that accepts the greeting
    /// that turns the button reports on.
    ///
    /// # Safety
    /// `handle` must be an open HID device.
    unsafe fn greet(handle: HANDLE) -> Option<usize> {
        let mut attr: HIDD_ATTRIBUTES = std::mem::zeroed();
        attr.Size = std::mem::size_of::<HIDD_ATTRIBUTES>() as u32;
        if !HidD_GetAttributes(handle, &mut attr) || attr.VendorID != ASUS {
            return None;
        }
        let mut data = 0;
        if !HidD_GetPreparsedData(handle, &mut data) {
            return None;
        }
        let mut caps: HIDP_CAPS = std::mem::zeroed();
        let ok = HidP_GetCaps(data, &mut caps) == HIDP_STATUS_SUCCESS;
        HidD_FreePreparsedData(data);
        let hello = b"ASUS Tech.Inc.";
        let len = usize::from(caps.FeatureReportByteLength);
        if !ok || len <= hello.len() || caps.InputReportByteLength < 2 {
            return None;
        }
        let mut report = vec![0u8; len];
        report[0] = REPORT_ID;
        report[1..=hello.len()].copy_from_slice(hello);
        HidD_SetFeature(handle, report.as_ptr().cast(), len as u32)
            .then(|| usize::from(caps.InputReportByteLength))
    }

    pub fn open_all() -> Vec<Device> {
        paths()
            .into_iter()
            .filter_map(|path| {
                // SAFETY: `path` is NUL terminated; the handle is closed unless it is kept.
                unsafe {
                    let handle = CreateFileW(
                        path.as_ptr(),
                        GENERIC_READ | GENERIC_WRITE,
                        FILE_SHARE_READ | FILE_SHARE_WRITE,
                        null(),
                        OPEN_EXISTING,
                        0,
                        null_mut(),
                    );
                    if handle == INVALID_HANDLE_VALUE {
                        return None;
                    }
                    let found = greet(handle).map(|input_len| Device {
                        handle: handle as usize,
                        input_len,
                    });
                    if found.is_none() {
                        CloseHandle(handle);
                    }
                    found
                }
            })
            .collect()
    }

    /// Hands every report to `each` until it returns `false` or the device goes away.
    pub fn read(device: Device, mut each: impl FnMut(&[u8]) -> bool) {
        let handle = device.handle as HANDLE;
        let mut buf = vec![0u8; device.input_len];
        loop {
            let mut got = 0;
            // SAFETY: a blocking read into a buffer of the length passed.
            let ok = unsafe {
                ReadFile(
                    handle,
                    buf.as_mut_ptr(),
                    buf.len() as u32,
                    &mut got,
                    null_mut(),
                )
            };
            if ok == 0 || !each(&buf[..got as usize]) {
                break;
            }
        }
        // SAFETY: the handle is owned by this thread and closed once.
        unsafe { CloseHandle(handle) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_lines() {
        assert_eq!(tail("a\nb\nc\n", 2), ["b", "c"]);
        assert_eq!(tail("a\n", 5), ["a"]);
    }

    #[test]
    fn button_reports() {
        assert_eq!(code(&[0x5A, 166, 0]).and_then(press), Some(Press::Menu));
        assert_eq!(code(&[0x5A, 56]).and_then(press), Some(Press::Home));
        assert_eq!(code(&[0x5A, 0]), None);
        assert_eq!(code(&[0x5A, 236]), None);
        assert_eq!(code(&[0x01, 166]), None);
    }
}
