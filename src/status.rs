//! System status for the top bar: time, battery, network (Ethernet / Wi-Fi / airplane mode)
//! and Bluetooth. Network and Bluetooth are queried on a separate thread every few seconds.

use std::sync::mpsc::Sender;
use std::time::Duration;

/// How the device is connected, as shown in the top bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    /// Nothing known (no network adapters, or they could not be read): no icon.
    #[default]
    Unknown,
    /// Wired connection (Ethernet, USB adapter or dock).
    Ethernet,
    /// Connected to a wireless network; signal bars 0..=3.
    Wifi(u8),
    /// Wi-Fi on but not connected to any network.
    WifiDisconnected,
    /// Wi-Fi turned off.
    WifiOff,
    /// Airplane mode.
    Airplane,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Net {
    pub link: Link,
    /// Bluetooth on (`None` = no Bluetooth or it could not be determined).
    pub bt: Option<bool>,
}

/// State of the Wi-Fi adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wifi {
    Connected(u8),
    Disconnected,
    Off,
}

/// What the top bar shows. A cable wins over everything (it works even in airplane mode);
/// then airplane mode; then the Wi-Fi state.
pub fn link_state(ethernet: bool, airplane: bool, wifi: Option<Wifi>) -> Link {
    match (ethernet, airplane, wifi) {
        (true, _, _) => Link::Ethernet,
        (_, true, _) => Link::Airplane,
        (_, _, Some(Wifi::Connected(b))) => Link::Wifi(b.min(3)),
        (_, _, Some(Wifi::Disconnected)) => Link::WifiDisconnected,
        (_, _, Some(Wifi::Off)) => Link::WifiOff,
        (_, _, None) => Link::Unknown,
    }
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

/// `/proc/net/wireless`: link quality out of 70 for the first wireless interface listed.
pub fn parse_proc_wireless(text: &str) -> Option<u8> {
    text.lines().skip(2).find_map(|l| {
        let mut it = l.split_whitespace();
        it.next()?; // "wlan0:"
        it.next()?; // status
        let q: f32 = it.next()?.trim_end_matches('.').parse().ok()?;
        Some(bars_from_percent((q / 70.0 * 100.0) as u32))
    })
}

/// Windows: Wi-Fi state through the native WLAN API (no `netsh`, independent of the language).
#[cfg(windows)]
fn wifi() -> Option<Wifi> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::NetworkManagement::WiFi::{
        dot11_radio_state_on, wlan_interface_state_connected, wlan_intf_opcode_current_connection,
        wlan_intf_opcode_radio_state, WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory,
        WlanOpenHandle, WlanQueryInterface, WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST,
        WLAN_RADIO_STATE,
    };
    // SAFETY: every pointer comes from the WLAN API and is freed with WlanFreeMemory; the
    // handle is closed before returning. Structs are only read within the sizes the API reports.
    unsafe {
        let mut version = 0u32;
        let mut h = null_mut();
        if WlanOpenHandle(2, null(), &mut version, &mut h) != 0 {
            return None; // WLAN service not running: no Wi-Fi hardware
        }
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = null_mut();
        let mut best: Option<Wifi> = None;
        if WlanEnumInterfaces(h, null(), &mut list) == 0 && !list.is_null() {
            let n = (*list).dwNumberOfItems as usize;
            let infos = (*list).InterfaceInfo.as_ptr();
            for i in 0..n {
                let info = &*infos.add(i);
                let guid = &info.InterfaceGuid;
                // Radio: on if any PHY has both the software and the hardware switch on.
                let mut size = 0u32;
                let mut data = null_mut();
                let mut radio_on = true;
                if WlanQueryInterface(
                    h,
                    guid,
                    wlan_intf_opcode_radio_state,
                    null(),
                    &mut size,
                    &mut data,
                    null_mut(),
                ) == 0
                    && !data.is_null()
                {
                    let rs = &*(data as *const WLAN_RADIO_STATE);
                    let phys = (rs.dwNumberOfPhys as usize).min(rs.PhyRadioState.len());
                    radio_on = rs.PhyRadioState[..phys].iter().any(|p| {
                        p.dot11SoftwareRadioState == dot11_radio_state_on
                            && p.dot11HardwareRadioState == dot11_radio_state_on
                    });
                    WlanFreeMemory(data);
                }
                let state = if !radio_on {
                    Wifi::Off
                } else if info.isState == wlan_interface_state_connected {
                    let mut size = 0u32;
                    let mut data = null_mut();
                    let mut quality = 0u32;
                    if WlanQueryInterface(
                        h,
                        guid,
                        wlan_intf_opcode_current_connection,
                        null(),
                        &mut size,
                        &mut data,
                        null_mut(),
                    ) == 0
                        && !data.is_null()
                    {
                        let ca = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
                        quality = ca.wlanAssociationAttributes.wlanSignalQuality;
                        WlanFreeMemory(data);
                    }
                    Wifi::Connected(bars_from_percent(quality))
                } else {
                    Wifi::Disconnected
                };
                best = Some(match (best, state) {
                    (Some(Wifi::Connected(a)), Wifi::Connected(b)) => Wifi::Connected(a.max(b)),
                    (Some(Wifi::Connected(a)), _) => Wifi::Connected(a),
                    (_, Wifi::Connected(b)) => Wifi::Connected(b),
                    (Some(Wifi::Disconnected), _) | (_, Wifi::Disconnected) => Wifi::Disconnected,
                    _ => Wifi::Off,
                });
            }
            WlanFreeMemory(list as *const _);
        }
        WlanCloseHandle(h, null());
        best
    }
}

/// Windows: a wired adapter is up and has a gateway (virtual adapters from Hyper-V, VPNs, WSL…
/// are skipped by name).
#[cfg(windows)]
fn ethernet() -> bool {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, IF_TYPE_ETHERNET_CSMACD,
        IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    const ERROR_BUFFER_OVERFLOW: u32 = 111;
    let mut bytes = 16 * 1024u32;
    for _ in 0..3 {
        // u64 elements keep the buffer aligned for IP_ADAPTER_ADDRESSES_LH.
        let mut buf = vec![0u64; (bytes as usize).div_ceil(8)];
        let first = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        // SAFETY: the buffer is as large as `bytes`; the API fills a linked list inside it.
        let r = unsafe {
            GetAdaptersAddresses(
                0,
                GAA_FLAG_INCLUDE_GATEWAYS,
                std::ptr::null(),
                first,
                &mut bytes,
            )
        };
        if r == ERROR_BUFFER_OVERFLOW {
            continue;
        }
        if r != 0 {
            return false;
        }
        let mut p = first as *const IP_ADAPTER_ADDRESSES_LH;
        while !p.is_null() {
            // SAFETY: nodes of the list returned above, alive while `buf` is.
            let a = unsafe { &*p };
            if a.IfType == IF_TYPE_ETHERNET_CSMACD
                && a.OperStatus == IfOperStatusUp
                && !a.FirstGatewayAddress.is_null()
            {
                let desc = unsafe { wide_to_string(a.Description) };
                if !is_virtual_adapter(&desc) {
                    return true;
                }
            }
            p = a.Next;
        }
        return false;
    }
    false
}

#[cfg(windows)]
unsafe fn wide_to_string(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    // SAFETY (caller): `p` points to a NUL-terminated UTF-16 string.
    while *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
}

/// Adapter names that are virtual (they report "Ethernet, up" without being a cable).
#[cfg_attr(not(windows), allow(dead_code))]
fn is_virtual_adapter(desc: &str) -> bool {
    let d = desc.to_ascii_lowercase();
    [
        "virtual",
        "hyper-v",
        "vpn",
        "tap-",
        "tun",
        "wireguard",
        "loopback",
        "vmware",
        "virtualbox",
        "bluetooth",
        "zerotier",
        "tailscale",
        "npcap",
        "wan miniport",
    ]
    .iter()
    .any(|k| d.contains(k))
}

/// Windows: airplane mode switch (Settings > Network > Airplane mode).
#[cfg(windows)]
fn airplane() -> bool {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SYSTEM\CurrentControlSet\Control\RadioManagement\SystemRadioState")
        .and_then(|k| k.get_value::<u32, _>(""))
        .is_ok_and(|v| v == 1)
}

/// Linux view of `/sys/class/net` and `/sys/class/rfkill`, read into plain data so the logic
/// can be tested.
#[cfg_attr(windows, allow(dead_code))]
#[derive(Debug, Default)]
struct LinuxNet {
    /// Physical wired interfaces with link (operstate "up").
    wired_up: bool,
    /// Wireless interfaces: (operstate up).
    wireless: Vec<bool>,
    /// rfkill devices: (type, blocked).
    rfkill: Vec<(String, bool)>,
}

#[cfg_attr(windows, allow(dead_code))]
fn linux_link(n: &LinuxNet, proc_wireless: Option<&str>) -> Link {
    let wlan_blocked = n
        .rfkill
        .iter()
        .filter(|(t, _)| t == "wlan")
        .map(|(_, b)| *b)
        .collect::<Vec<_>>();
    // Every radio blocked = airplane mode (that's what desktop environments toggle).
    let airplane = !n.rfkill.is_empty() && n.rfkill.iter().all(|(_, b)| *b);
    let wifi = if n.wireless.is_empty() && wlan_blocked.is_empty() {
        None
    } else if !wlan_blocked.is_empty() && wlan_blocked.iter().all(|b| *b) {
        Some(Wifi::Off)
    } else if n.wireless.iter().any(|up| *up) {
        Some(Wifi::Connected(
            proc_wireless.and_then(parse_proc_wireless).unwrap_or(0),
        ))
    } else {
        Some(Wifi::Disconnected)
    };
    link_state(n.wired_up, airplane, wifi)
}

#[cfg(not(windows))]
fn read_linux_net(sys: &std::path::Path) -> LinuxNet {
    let read = |p: std::path::PathBuf| {
        std::fs::read_to_string(p)
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let mut n = LinuxNet::default();
    if let Ok(rd) = std::fs::read_dir(sys.join("class/net")) {
        for e in rd.flatten() {
            let p = e.path();
            if e.file_name() == "lo" {
                continue;
            }
            // Bridges, docker, VPN tunnels… live under /sys/devices/virtual.
            let real = std::fs::canonicalize(&p).unwrap_or_default();
            if real.to_string_lossy().contains("/devices/virtual/") {
                continue;
            }
            let up = read(p.join("operstate")) == "up";
            if p.join("wireless").exists() || p.join("phy80211").exists() {
                n.wireless.push(up);
            } else if read(p.join("type")) == "1" {
                n.wired_up |= up;
            }
        }
    }
    if let Ok(rd) = std::fs::read_dir(sys.join("class/rfkill")) {
        for e in rd.flatten() {
            let p = e.path();
            let blocked = read(p.join("soft")) == "1" || read(p.join("hard")) == "1";
            n.rfkill.push((read(p.join("type")), blocked));
        }
    }
    n
}

#[cfg(not(windows))]
fn link() -> Link {
    let n = read_linux_net(std::path::Path::new("/sys"));
    let proc = std::fs::read_to_string("/proc/net/wireless").ok();
    linux_link(&n, proc.as_deref())
}

#[cfg(windows)]
fn link() -> Link {
    let eth = ethernet();
    let air = airplane();
    link_state(eth, air, wifi())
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
                link: link(),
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
    fn cable_wins_then_airplane_then_wifi() {
        assert_eq!(link_state(true, true, Some(Wifi::Off)), Link::Ethernet);
        assert_eq!(
            link_state(false, true, Some(Wifi::Connected(3))),
            Link::Airplane
        );
        assert_eq!(
            link_state(false, false, Some(Wifi::Connected(9))),
            Link::Wifi(3)
        );
        assert_eq!(
            link_state(false, false, Some(Wifi::Disconnected)),
            Link::WifiDisconnected
        );
        assert_eq!(link_state(false, false, Some(Wifi::Off)), Link::WifiOff);
        assert_eq!(link_state(false, false, None), Link::Unknown);
    }

    #[test]
    fn linux_states() {
        let rf = |v: &[(&str, bool)]| v.iter().map(|(t, b)| (t.to_string(), *b)).collect();
        let proc = "h\nh\n wlan0: 0000   54.  -56.  -256 0 0\n";
        let connected = LinuxNet {
            wired_up: false,
            wireless: vec![true],
            rfkill: rf(&[("wlan", false), ("bluetooth", false)]),
        };
        assert_eq!(linux_link(&connected, Some(proc)), Link::Wifi(3));
        let idle = LinuxNet {
            wireless: vec![false],
            ..LinuxNet::default()
        };
        assert_eq!(linux_link(&idle, None), Link::WifiDisconnected);
        let off = LinuxNet {
            wireless: vec![false],
            rfkill: rf(&[("wlan", true), ("bluetooth", false)]),
            ..LinuxNet::default()
        };
        assert_eq!(linux_link(&off, None), Link::WifiOff);
        let plane = LinuxNet {
            wireless: vec![false],
            rfkill: rf(&[("wlan", true), ("bluetooth", true)]),
            ..LinuxNet::default()
        };
        assert_eq!(linux_link(&plane, None), Link::Airplane);
        let wired = LinuxNet {
            wired_up: true,
            wireless: vec![false],
            rfkill: rf(&[("wlan", true)]),
        };
        assert_eq!(linux_link(&wired, None), Link::Ethernet);
        assert_eq!(linux_link(&LinuxNet::default(), None), Link::Unknown);
    }

    #[test]
    fn virtual_adapters_are_not_cables() {
        assert!(is_virtual_adapter("Hyper-V Virtual Ethernet Adapter"));
        assert!(is_virtual_adapter("WireGuard Tunnel"));
        assert!(is_virtual_adapter(
            "Bluetooth Device (Personal Area Network)"
        ));
        assert!(!is_virtual_adapter("Realtek USB GbE Family Controller"));
        assert!(!is_virtual_adapter(
            "ASIX AX88179 USB 3.0 to Gigabit Ethernet Adapter"
        ));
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
