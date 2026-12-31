//! Wi-Fi networks for the quick panel: scan and connect through the native WLAN API, on a
//! worker thread. Windows only; elsewhere the list reports that it is not available.

use std::sync::mpsc::{Receiver, Sender};

/// How a network is protected, as far as joining it goes.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    Open,
    Wpa,
    Wpa2,
    Wpa3,
    /// Enterprise and other kinds that need more than a password.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    pub ssid: String,
    /// Signal bars 0..=3.
    pub bars: u8,
    pub security: Security,
    /// Windows already has a profile (and password) for it.
    pub saved: bool,
    pub connected: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Error {
    /// Windows 11 only lists networks with location services on.
    Location,
    Unavailable,
}

pub enum Cmd {
    Scan,
    /// `password` is `None` for open and saved networks.
    Connect {
        ssid: String,
        security: Security,
        password: Option<String>,
    },
}

pub enum Msg {
    /// The list; `done` once the scan that was asked for has finished.
    Networks {
        list: Result<Vec<Network>, Error>,
        done: bool,
    },
    Connected {
        ssid: String,
        ok: bool,
    },
}

pub fn spawn(tx: Sender<Msg>, wake: impl Fn() + Send + 'static) -> Sender<Cmd> {
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || worker(cmd_rx, move |m| tx.send(m).map(|()| wake()).is_ok()));
    cmd_tx
}

fn worker(rx: Receiver<Cmd>, send: impl Fn(Msg) -> bool) {
    while let Ok(cmd) = rx.recv() {
        match cmd {
            Cmd::Scan => {
                // What Windows already knows first, then a fresh scan.
                let list = os::list().map(tidy);
                let failed = list.is_err();
                send(Msg::Networks { list, done: failed });
                if !failed {
                    os::scan();
                    send(Msg::Networks {
                        list: os::list().map(tidy),
                        done: true,
                    });
                }
            }
            Cmd::Connect {
                ssid,
                security,
                password,
            } => {
                let ok = os::connect(&ssid, security, password.as_deref());
                send(Msg::Connected { ssid, ok });
            }
        }
    }
}

/// One entry per name (there is one per access point and per saved profile), the connected
/// one first, then by signal.
fn tidy(mut all: Vec<Network>) -> Vec<Network> {
    all.retain(|n| !n.ssid.is_empty());
    all.sort_by(|a, b| a.ssid.cmp(&b.ssid));
    all.dedup_by(|b, a| {
        let same = a.ssid == b.ssid;
        if same {
            a.bars = a.bars.max(b.bars);
            a.saved |= b.saved;
            a.connected |= b.connected;
        }
        same
    });
    all.sort_by(|a, b| (b.connected, b.bars, &a.ssid).cmp(&(a.connected, a.bars, &b.ssid)));
    all
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// The XML Windows stores for a network. `None` for kinds a password is not enough for.
#[cfg_attr(not(windows), allow(dead_code))]
fn profile_xml(ssid: &str, security: Security, password: Option<&str>) -> Option<String> {
    let (auth, cipher) = match security {
        Security::Open => ("open", "none"),
        Security::Wpa => ("WPAPSK", "TKIP"),
        Security::Wpa2 => ("WPA2PSK", "AES"),
        Security::Wpa3 => ("WPA3SAE", "AES"),
        Security::Other => return None,
    };
    let key = match (security, password) {
        (Security::Open, _) => String::new(),
        (_, Some(p)) => format!(
            "<sharedKey><keyType>passPhrase</keyType><protected>false</protected>\
             <keyMaterial>{}</keyMaterial></sharedKey>",
            escape(p)
        ),
        (_, None) => return None,
    };
    let name = escape(ssid);
    Some(format!(
        "<?xml version=\"1.0\"?>\
         <WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">\
         <name>{name}</name><SSIDConfig><SSID><name>{name}</name></SSID></SSIDConfig>\
         <connectionType>ESS</connectionType><connectionMode>auto</connectionMode>\
         <MSM><security><authEncryption><authentication>{auth}</authentication>\
         <encryption>{cipher}</encryption><useOneX>false</useOneX></authEncryption>\
         {key}</security></MSM></WLANProfile>"
    ))
}

#[cfg(windows)]
mod os {
    use super::{profile_xml, Error, Network, Security};
    use std::ptr::{null, null_mut};
    use std::time::Duration;
    use windows_sys::core::GUID;
    use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE};
    use windows_sys::Win32::NetworkManagement::WiFi::*;

    /// An open WLAN handle and the first wireless adapter.
    struct Wlan(HANDLE, GUID);

    impl Wlan {
        fn open() -> Option<Wlan> {
            // SAFETY: the outputs are local; the list is read within its count and freed.
            unsafe {
                let (mut version, mut h) = (0u32, null_mut());
                if WlanOpenHandle(2, null(), &mut version, &mut h) != 0 {
                    return None;
                }
                let mut list: *mut WLAN_INTERFACE_INFO_LIST = null_mut();
                if WlanEnumInterfaces(h, null(), &mut list) == 0 && !list.is_null() {
                    let guid = ((*list).dwNumberOfItems > 0)
                        .then(|| (*list).InterfaceInfo[0].InterfaceGuid);
                    WlanFreeMemory(list as _);
                    if let Some(g) = guid {
                        return Some(Wlan(h, g));
                    }
                }
                WlanCloseHandle(h, null());
                None
            }
        }

        fn connected_to(&self, ssid: &str) -> bool {
            // SAFETY: the answer is read only if large enough, then freed.
            unsafe {
                let (mut size, mut data) = (0u32, null_mut());
                if WlanQueryInterface(
                    self.0,
                    &self.1,
                    wlan_intf_opcode_current_connection,
                    null(),
                    &mut size,
                    &mut data,
                    null_mut(),
                ) != 0
                    || data.is_null()
                {
                    return false;
                }
                let ok = size as usize >= std::mem::size_of::<WLAN_CONNECTION_ATTRIBUTES>() && {
                    let c = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
                    c.isState == wlan_interface_state_connected
                        && name(&c.wlanAssociationAttributes.dot11Ssid) == ssid
                };
                WlanFreeMemory(data);
                ok
            }
        }
    }

    impl Drop for Wlan {
        fn drop(&mut self) {
            // SAFETY: the handle was opened by `open` and is closed once.
            unsafe { WlanCloseHandle(self.0, null()) };
        }
    }

    fn name(s: &DOT11_SSID) -> String {
        let n = (s.uSSIDLength as usize).min(s.ucSSID.len());
        String::from_utf8_lossy(&s.ucSSID[..n]).into_owned()
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    pub fn list() -> Result<Vec<Network>, Error> {
        let w = Wlan::open().ok_or(Error::Unavailable)?;
        // SAFETY: the list is read within the count it reports and freed once.
        unsafe {
            let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = null_mut();
            match WlanGetAvailableNetworkList(w.0, &w.1, 0, null(), &mut list) {
                0 if !list.is_null() => {}
                ERROR_ACCESS_DENIED => return Err(Error::Location),
                _ => return Err(Error::Unavailable),
            }
            let first = (*list).Network.as_ptr();
            let out = (0..(*list).dwNumberOfItems as usize)
                .map(|i| {
                    let n = &*first.add(i);
                    let security = match n.dot11DefaultAuthAlgorithm {
                        _ if n.bSecurityEnabled == 0 => Security::Open,
                        DOT11_AUTH_ALGO_WPA_PSK => Security::Wpa,
                        DOT11_AUTH_ALGO_RSNA_PSK => Security::Wpa2,
                        DOT11_AUTH_ALGO_WPA3_SAE => Security::Wpa3,
                        _ => Security::Other,
                    };
                    Network {
                        ssid: name(&n.dot11Ssid),
                        bars: match n.wlanSignalQuality {
                            75.. => 3,
                            45..=74 => 2,
                            1..=44 => 1,
                            _ => 0,
                        },
                        security,
                        // WLAN_AVAILABLE_NETWORK_CONNECTED and _HAS_PROFILE.
                        connected: n.dwFlags & 1 != 0,
                        saved: n.dwFlags & 2 != 0,
                    }
                })
                .collect();
            WlanFreeMemory(list as _);
            Ok(out)
        }
    }

    pub fn scan() {
        if let Some(w) = Wlan::open() {
            // SAFETY: only the handle and adapter are passed.
            unsafe { WlanScan(w.0, &w.1, null(), null(), null()) };
            std::thread::sleep(Duration::from_secs(4)); // what the scan is allowed to take
        }
    }

    pub fn connect(ssid: &str, security: Security, password: Option<&str>) -> bool {
        let Some(w) = Wlan::open() else {
            return false;
        };
        let profile = wide(ssid);
        // A password (or an open network) means a new profile has to be written.
        let new = password.is_some() || security == Security::Open;
        let existed = list().is_ok_and(|l| l.iter().any(|n| n.ssid == ssid && n.saved));
        if new && !(security == Security::Open && existed) {
            let Some(xml) = profile_xml(ssid, security, password) else {
                return false;
            };
            let xml = wide(&xml);
            let mut reason = 0;
            // SAFETY: `xml` is NUL terminated and outlives the call.
            let hr = unsafe {
                WlanSetProfile(w.0, &w.1, 0, xml.as_ptr(), null(), 1, null(), &mut reason)
            };
            if hr != 0 {
                return false;
            }
        }
        let params = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: profile.as_ptr(),
            pDot11Ssid: null_mut(),
            pDesiredBssidList: null_mut(),
            dot11BssType: dot11_BSS_type_any,
            dwFlags: 0,
        };
        // SAFETY: `params` and the profile name outlive the call.
        let started = unsafe { WlanConnect(w.0, &w.1, &params, null()) } == 0;
        let ok = started
            && (0..30).any(|_| {
                std::thread::sleep(Duration::from_millis(500));
                w.connected_to(ssid)
            });
        // Do not keep a profile with a wrong password; never remove one that was there.
        if !ok && password.is_some() && !existed {
            // SAFETY: `profile` is NUL terminated.
            unsafe { WlanDeleteProfile(w.0, &w.1, profile.as_ptr(), null()) };
        }
        ok
    }
}

#[cfg(not(windows))]
mod os {
    use super::{Error, Network, Security};

    pub fn list() -> Result<Vec<Network>, Error> {
        Err(Error::Unavailable)
    }
    pub fn scan() {}
    pub fn connect(_: &str, _: Security, _: Option<&str>) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(ssid: &str, bars: u8, saved: bool, connected: bool) -> Network {
        Network {
            ssid: ssid.into(),
            bars,
            security: Security::Wpa2,
            saved,
            connected,
        }
    }

    #[test]
    fn one_entry_per_name_connected_first() {
        let got = tidy(vec![
            net("b", 3, false, false),
            net("", 3, false, false),
            net("a", 1, true, false),
            net("c", 1, false, true),
            net("a", 2, false, false),
        ]);
        let names: Vec<&str> = got.iter().map(|n| n.ssid.as_str()).collect();
        assert_eq!(names, ["c", "b", "a"]);
        assert!(got[2].saved && got[2].bars == 2);
    }

    #[test]
    fn profiles() {
        let x = profile_xml("Casa <3", Security::Wpa2, Some("a&b\"c")).unwrap();
        assert!(x.contains("<name>Casa &lt;3</name>"));
        assert!(x.contains("<keyMaterial>a&amp;b&quot;c</keyMaterial>"));
        assert!(!profile_xml("x", Security::Open, None)
            .unwrap()
            .contains("sharedKey"));
        assert!(profile_xml("x", Security::Wpa2, None).is_none());
        assert!(profile_xml("x", Security::Other, Some("12345678")).is_none());
    }
}
