//! System status for the top bar: time, battery, Wi-Fi and Bluetooth.
//! Wi-Fi and Bluetooth are queried on a separate thread every few seconds.

use std::sync::mpsc::Sender;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Net {
    /// Wi-Fi bars 0..=3 (`None` = no adapter or it could not be determined).
    pub wifi: Option<u8>,
    /// Bluetooth on (`None` = could not be determined).
    pub bt: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

pub fn clock(h24: bool) -> String {
    let now = chrono::Local::now();
    if h24 {
        now.format("%H:%M").to_string()
    } else {
        now.format("%-I:%M %p").to_string()
    }
}

/// Battery via SDL (works the same on Windows and Linux). `None` on devices without a battery.
pub fn battery() -> Option<Battery> {
    use sdl2::sys::{SDL_GetPowerInfo, SDL_PowerState};
    let mut secs = 0;
    let mut pct = -1;
    // SAFETY: SDL_GetPowerInfo only writes to the two integers we pass in.
    let state = unsafe { SDL_GetPowerInfo(&mut secs, &mut pct) };
    let charging = match state {
        SDL_PowerState::SDL_POWERSTATE_ON_BATTERY => false,
        SDL_PowerState::SDL_POWERSTATE_CHARGING | SDL_PowerState::SDL_POWERSTATE_CHARGED => true,
        _ => return None,
    };
    (pct >= 0).then(|| Battery {
        percent: pct.min(100) as u8,
        charging,
    })
}

fn bars_from_percent(p: u32) -> u8 {
    match p {
        75.. => 3,
        45..=74 => 2,
        1..=44 => 1,
        _ => 0,
    }
}

/// Output of `netsh wlan show interfaces`. The labels change with the Windows language,
/// but signal strength is the only line ending in `%`, and `GUID` is not translated.
#[cfg_attr(not(windows), allow(dead_code))] // on Linux only the tests use it
pub fn parse_netsh(text: &str) -> Option<u8> {
    if !text.lines().any(|l| l.trim_start().starts_with("GUID")) {
        return None; // no wireless adapter
    }
    let pct = text.lines().find_map(|l| {
        let (_, v) = l.split_once(':')?;
        v.trim().strip_suffix('%')?.trim().parse::<u32>().ok()
    });
    Some(pct.map_or(0, bars_from_percent))
}

/// `/proc/net/wireless`: link quality out of 70.
pub fn parse_proc_wireless(text: &str) -> Option<u8> {
    text.lines().skip(2).find_map(|l| {
        let mut it = l.split_whitespace();
        it.next()?; // "wlan0:"
        it.next()?; // status
        let q: f32 = it.next()?.trim_end_matches('.').parse().ok()?;
        Some(bars_from_percent((q / 70.0 * 100.0) as u32))
    })
}

#[cfg(windows)]
fn wifi() -> Option<u8> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("netsh")
        .args(["wlan", "show", "interfaces"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    parse_netsh(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(not(windows))]
fn wifi() -> Option<u8> {
    parse_proc_wireless(&std::fs::read_to_string("/proc/net/wireless").ok()?)
}

/// Windows: whether a Bluetooth radio is available. When Bluetooth is turned off in Settings
/// the radio disappears, so this is equivalent to "on".
#[cfg(windows)]
fn bluetooth() -> Option<bool> {
    use windows_sys::Win32::Devices::Bluetooth::{
        BluetoothFindFirstRadio, BluetoothFindRadioClose, BLUETOOTH_FIND_RADIO_PARAMS,
    };
    use windows_sys::Win32::Foundation::CloseHandle;
    let params = BLUETOOTH_FIND_RADIO_PARAMS {
        dwSize: std::mem::size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32,
    };
    let mut radio = std::ptr::null_mut();
    // SAFETY: valid parameters; we close the handle and the search if they were opened.
    unsafe {
        let find = BluetoothFindFirstRadio(&params, &mut radio);
        if find.is_null() {
            return Some(false);
        }
        CloseHandle(radio);
        BluetoothFindRadioClose(find);
    }
    Some(true)
}

/// Linux: rfkill (software or hardware block = off).
#[cfg(not(windows))]
fn bluetooth() -> Option<bool> {
    let dir = std::fs::read_dir("/sys/class/rfkill").ok()?;
    let mut found = None;
    for e in dir.flatten() {
        let p = e.path();
        let read = |f: &str| {
            std::fs::read_to_string(p.join(f))
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        if read("type") == "bluetooth" {
            let on = read("soft") == "0" && read("hard") == "0";
            found = Some(found.unwrap_or(false) || on);
        }
    }
    found
}

/// Thread that watches Wi-Fi and Bluetooth and notifies only when something changes.
pub fn spawn_monitor(tx: Sender<Net>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let mut last: Option<Net> = None;
        loop {
            let now = Net {
                wifi: wifi(),
                bt: bluetooth(),
            };
            if last != Some(now) {
                if tx.send(now).is_err() {
                    return; // the app has exited
                }
                wake();
                last = Some(now);
            }
            std::thread::sleep(Duration::from_secs(10));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn netsh_in_any_language() {
        // Real output from a Spanish-language Windows: parsing must not depend on the labels.
        let es = "Hay 1 interfaz en el sistema:\n\n    Nombre                 : Wi-Fi\n    GUID                   : 1234-abcd\n    Estado                 : conectado\n    SSID                   : Casa\n    Señal                  : 82%\n";
        let en = "    Name                   : Wi-Fi\n    GUID                   : 1234\n    State                  : connected\n    Signal                 : 51% \n";
        let off = "    Nombre                 : Wi-Fi\n    GUID                   : 1234\n    Estado                 : desconectado\n";
        assert_eq!(parse_netsh(es), Some(3));
        assert_eq!(parse_netsh(en), Some(2));
        assert_eq!(parse_netsh(off), Some(0));
        assert_eq!(
            parse_netsh("No hay ninguna interfaz inalámbrica en el sistema."),
            None
        );
    }

    #[test]
    fn proc_wireless() {
        let t = "Inter-| sta-|   Quality        |   Discarded packets\n face | tus | link level noise |  nwid  crypt\n wlan0: 0000   54.  -56.  -256        0      0\n";
        assert_eq!(parse_proc_wireless(t), Some(3));
        let weak = "h\nh\n wlan0: 0000   20.  -80.  -256 0 0\n";
        assert_eq!(parse_proc_wireless(weak), Some(1));
        assert_eq!(parse_proc_wireless("h\nh\n"), None);
    }
}
