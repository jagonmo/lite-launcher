//! Bluetooth devices: listing, pairing and forgetting, classic and low energy alike.
//! Windows only (WinRT, through Microsoft's `windows` crate); a worker thread does the waiting.

use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// Windows' identifier of the device.
    pub id: String,
    pub name: String,
    pub paired: bool,
}

pub enum Cmd {
    Scan,
    Pair(String),
    Forget(String),
}

#[cfg_attr(not(windows), allow(dead_code))]
pub enum Msg {
    /// The list so far; `done` once the search has finished. `None`: Bluetooth cannot be used.
    Devices {
        list: Option<Vec<Device>>,
        done: bool,
    },
    /// Code to type on the device (or that it is showing).
    Pin(String),
    /// Pairing or forgetting has ended.
    Done { ok: bool },
}

/// One entry per name (many devices show up both as classic and low energy), paired ones
/// first, then by name. Nameless devices are left out.
#[cfg_attr(not(windows), allow(dead_code))]
fn tidy(mut list: Vec<Device>) -> Vec<Device> {
    list.retain(|d| !d.name.trim().is_empty());
    list.sort_by(|a, b| {
        (!a.paired, a.name.to_lowercase()).cmp(&(!b.paired, b.name.to_lowercase()))
    });
    let mut seen = std::collections::HashSet::new();
    list.retain(|d| seen.insert(d.name.to_lowercase()));
    list
}

type Sink = Arc<dyn Fn(Msg) + Send + Sync>;

pub fn spawn(tx: Sender<Msg>, wake: impl Fn() + Send + Sync + 'static) -> Sender<Cmd> {
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
    let send: Sink = Arc::new(move |m| {
        if tx.send(m).is_ok() {
            wake();
        }
    });
    std::thread::spawn(move || worker(cmd_rx, send));
    cmd_tx
}

fn worker(rx: Receiver<Cmd>, send: Sink) {
    while let Ok(cmd) = rx.recv() {
        match cmd {
            Cmd::Scan => os::scan(&send),
            Cmd::Pair(id) => {
                let ok = os::pair(&id, &send);
                send(Msg::Done { ok });
            }
            Cmd::Forget(id) => {
                let ok = os::forget(&id);
                send(Msg::Done { ok });
            }
        }
    }
}

#[cfg(not(windows))]
mod os {
    use super::{Msg, Sink};
    pub fn scan(send: &Sink) {
        send(Msg::Devices {
            list: None,
            done: true,
        });
    }
    pub fn pair(_: &str, _: &Sink) -> bool {
        false
    }
    pub fn forget(_: &str) -> bool {
        false
    }
}

#[cfg(windows)]
mod os {
    use super::{tidy, Device, Msg, Sink};
    use windows::core::{Result, HSTRING};
    use windows::Devices::Bluetooth::{BluetoothDevice, BluetoothLEDevice};
    use windows::Devices::Enumeration::{
        DeviceInformation, DeviceInformationCustomPairing, DevicePairingKinds,
        DevicePairingRequestedEventArgs, DevicePairingResultStatus, DeviceUnpairingResultStatus,
    };
    use windows::Foundation::TypedEventHandler;

    /// Devices that are (or are not) paired. Asking for unpaired ones searches the air,
    /// which takes a while.
    fn find(paired: bool) -> Result<Vec<Device>> {
        let selectors = [
            BluetoothDevice::GetDeviceSelectorFromPairingState(paired)?,
            BluetoothLEDevice::GetDeviceSelectorFromPairingState(paired)?,
        ];
        let mut out = Vec::new();
        for selector in selectors {
            let found = DeviceInformation::FindAllAsyncAqsFilter(&selector)?.join()?;
            for i in 0..found.Size()? {
                let d = found.GetAt(i)?;
                out.push(Device {
                    id: d.Id()?.to_string(),
                    name: d.Name()?.to_string(),
                    paired,
                });
            }
        }
        Ok(out)
    }

    pub fn scan(send: &Sink) {
        let Ok(mut list) = find(true) else {
            return send(Msg::Devices {
                list: None,
                done: true,
            });
        };
        send(Msg::Devices {
            list: Some(tidy(list.clone())),
            done: false,
        });
        list.extend(find(false).unwrap_or_default());
        send(Msg::Devices {
            list: Some(tidy(list)),
            done: true,
        });
    }

    fn device(id: &str) -> Result<DeviceInformation> {
        DeviceInformation::CreateFromIdAsync(&HSTRING::from(id))?.join()
    }

    fn try_pair(id: &str, send: &Sink) -> Result<bool> {
        let custom = device(id)?.Pairing()?.Custom()?;
        let send = send.clone();
        let handler = TypedEventHandler::<
            DeviceInformationCustomPairing,
            DevicePairingRequestedEventArgs,
        >::new(move |_, args| {
            let args = args.ok()?;
            let kind = args.PairingKind()?;
            if kind == DevicePairingKinds::ProvidePin {
                // Old accessories with a fixed code.
                return args.AcceptWithPin(&HSTRING::from("0000"));
            }
            if kind == DevicePairingKinds::DisplayPin || kind == DevicePairingKinds::ConfirmPinMatch
            {
                send(Msg::Pin(args.Pin()?.to_string()));
            }
            args.Accept()
        });
        let token = custom.PairingRequested(&handler)?;
        let kinds = DevicePairingKinds::ConfirmOnly
            | DevicePairingKinds::DisplayPin
            | DevicePairingKinds::ProvidePin
            | DevicePairingKinds::ConfirmPinMatch;
        let status = custom.PairAsync(kinds)?.join()?.Status()?;
        custom.RemovePairingRequested(token)?;
        Ok(status == DevicePairingResultStatus::Paired
            || status == DevicePairingResultStatus::AlreadyPaired)
    }

    pub fn pair(id: &str, send: &Sink) -> bool {
        try_pair(id, send).unwrap_or(false)
    }

    pub fn forget(id: &str) -> bool {
        let status = || -> Result<DeviceUnpairingResultStatus> {
            device(id)?.Pairing()?.UnpairAsync()?.join()?.Status()
        };
        status().is_ok_and(|s| {
            s == DeviceUnpairingResultStatus::Unpaired
                || s == DeviceUnpairingResultStatus::AlreadyUnpaired
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_entry_per_name_paired_first() {
        let d = |name: &str, paired| Device {
            id: format!("{name}{paired}"),
            name: name.into(),
            paired,
        };
        let list = tidy(vec![
            d("Mouse", false),
            d("", false),
            d("Buds", false),
            d("Pad", true),
            d("pad", false),
        ]);
        let names: Vec<_> = list.iter().map(|d| (d.name.as_str(), d.paired)).collect();
        assert_eq!(names, [("Pad", true), ("Buds", false), ("Mouse", false)]);
    }
}
