//! System controls behind the quick panel: volume, screen brightness, Wi-Fi and Bluetooth
//! radios, and power. Everything runs on one worker thread, started the first time the panel
//! is opened, so the launcher stays idle until then.

use std::sync::mpsc::{Receiver, Sender};

/// What the panel shows. `None` = not read yet or not available on this device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub volume: Option<u8>,
    pub muted: bool,
    /// Counts volume buttons handled here, to show the level for each.
    pub volume_presses: u32,
    pub brightness: Option<u8>,
    pub wifi: Option<bool>,
    pub bt: Option<bool>,
    /// Audio outputs that are plugged in, and which one is in use.
    pub outputs: Vec<Output>,
    pub output: usize,
    /// Screen modes the display accepts, and the current one.
    pub modes: Vec<Mode>,
    pub mode: Option<Mode>,
    /// Console mode: the Windows desktop (Explorer) and Game Bar are closed.
    pub console: Option<bool>,
    /// The desktop is up as the user asked: the launcher is done.
    pub at_desktop: bool,
    /// Whether the ASUS performance modes can be chosen.
    pub performance: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub hz: u32,
}

/// The resolutions on offer, smallest first.
pub fn resolutions(modes: &[Mode]) -> Vec<(u32, u32)> {
    let mut v: Vec<(u32, u32)> = modes.iter().map(|m| (m.width, m.height)).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// The refresh rates available at a resolution, lowest first.
pub fn rates(modes: &[Mode], size: (u32, u32)) -> Vec<u32> {
    let mut v: Vec<u32> = modes
        .iter()
        .filter(|m| (m.width, m.height) == size)
        .map(|m| m.hz)
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// The mode for another resolution, keeping the refresh rate as close as it allows.
pub fn with_size(modes: &[Mode], now: Mode, size: (u32, u32)) -> Option<Mode> {
    let hz = rates(modes, size)
        .into_iter()
        .min_by_key(|r| r.abs_diff(now.hz))?;
    Some(Mode {
        width: size.0,
        height: size.1,
        hz,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    /// The system's identifier, used to select it.
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Refresh,
    /// Only the volume, which the physical buttons change behind our back.
    ReadVolume,
    Volume(u8),
    Mute(bool),
    /// Position in `State::outputs`.
    Output(usize),
    Brightness(u8),
    Wifi(bool),
    Bluetooth(bool),
    /// Screen mode for a game; `None` keeps the current size or refresh rate.
    GameDisplay {
        size: Option<(u32, u32)>,
        hz: Option<u32>,
    },
    /// Back to the screen mode of the desktop.
    NativeDisplay,
    Console(bool),
    /// A game closed: in console mode, close again what may have come back.
    Tidy,
    /// Close every program a game does not need (console mode only).
    Sweep,
    /// A volume button, pressed while there is no desktop to handle it.
    #[cfg_attr(not(windows), allow(dead_code))]
    VolumeKey(VolumeKey),
    Performance(crate::asus::Mode),
    Sleep,
    Restart,
    Shutdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum VolumeKey {
    Down,
    Up,
    Mute,
}

/// The volume and mute after a button press, in the steps Windows uses.
fn pressed(volume: u8, muted: bool, key: VolumeKey) -> (u8, bool) {
    match key {
        VolumeKey::Down => (volume.saturating_sub(2), muted),
        VolumeKey::Up => ((volume + 2).min(100), false),
        VolumeKey::Mute => (volume, !muted),
    }
}

/// The mode a game should run in: what was chosen over what the screen shows now.
pub fn game_mode(
    modes: &[Mode],
    now: Mode,
    size: Option<(u32, u32)>,
    hz: Option<u32>,
) -> Option<Mode> {
    let base = match size {
        Some(s) => with_size(modes, now, s)?,
        None => now,
    };
    let rates = rates(modes, (base.width, base.height));
    Some(match hz.filter(|h| rates.contains(h)) {
        Some(hz) => Mode { hz, ..base },
        None => base,
    })
}

/// Drops the commands a later one of the same kind replaces (a held arrow sends many).
fn coalesce(cmds: Vec<Cmd>) -> Vec<Cmd> {
    let mut out: Vec<Cmd> = Vec::new();
    for c in cmds {
        out.retain(|o| std::mem::discriminant(o) != std::mem::discriminant(&c));
        out.push(c);
    }
    out
}

/// `brightness=40`, `wifi=1`, `bt=0` lines, as printed by the query script.
#[cfg_attr(not(windows), allow(dead_code))]
fn parse(text: &str, st: &mut State) {
    for line in text.lines() {
        let Some((k, v)) = line.trim().split_once('=') else {
            continue;
        };
        let Ok(v) = v.parse::<u8>() else { continue };
        match k {
            "brightness" => st.brightness = Some(v.min(100)),
            "wifi" => st.wifi = Some(v != 0),
            "bt" => st.bt = Some(v != 0),
            _ => {}
        }
    }
}

/// Starts the worker. It sends the state after each `Refresh` or radio change.
pub fn spawn(tx: Sender<State>, wake: impl Fn() + Send + 'static) -> Sender<Cmd> {
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
    let own = cmd_tx.clone();
    std::thread::spawn(move || worker(cmd_rx, own, move |s| tx.send(s).map(|()| wake()).is_ok()));
    cmd_tx
}

fn worker(rx: Receiver<Cmd>, own: Sender<Cmd>, send: impl Fn(State) -> bool) {
    let mut os = os::Os::new(own);
    let mut st = State::default();
    // A limit left behind by a crash or a restart while playing.
    crate::adlx::restore();
    while let Ok(first) = rx.recv() {
        let mut cmds = vec![first];
        cmds.extend(rx.try_iter());
        // The panel shows a change at once; afterwards it is told what really happened, or a
        // reading sent before the change could stay on screen for good.
        let mut confirm_volume = false;
        for c in coalesce(cmds) {
            match c {
                Cmd::Refresh => {
                    // Volume is instant; show it before asking for the slow ones.
                    os.read_volume(&mut st);
                    os.read_outputs(&mut st);
                    os.read_display(&mut st);
                    send(st.clone());
                    st.performance = Some(crate::asus::available());
                    os.read_rest(&mut st);
                    send(st.clone());
                }
                Cmd::ReadVolume => {
                    let before = (st.volume, st.muted);
                    os.read_volume(&mut st);
                    if (st.volume, st.muted) != before {
                        send(st.clone());
                    }
                }
                Cmd::Volume(v) => {
                    os.set_volume(v);
                    st.volume = Some(v);
                    confirm_volume = true;
                }
                Cmd::Mute(m) => {
                    os.set_mute(m);
                    st.muted = m;
                    confirm_volume = true;
                }
                Cmd::Output(i) => {
                    if let Some(o) = st.outputs.get(i) {
                        os.set_output(&o.id);
                        // Each device has its own volume.
                        os.read_volume(&mut st);
                        os.read_outputs(&mut st);
                        send(st.clone());
                    }
                }
                Cmd::GameDisplay { size, hz } => {
                    os.read_display(&mut st);
                    let mode = st.mode.and_then(|now| game_mode(&st.modes, now, size, hz));
                    if let Some(mode) = mode.filter(|m| Some(*m) != st.mode) {
                        os.set_display(mode);
                        os.read_display(&mut st);
                    }
                    send(st.clone());
                }
                Cmd::NativeDisplay => {
                    crate::adlx::restore();
                    os.reset_display();
                    os.read_display(&mut st); // what really happened
                    send(st.clone());
                }
                Cmd::Console(on) => {
                    st.at_desktop = os.set_console(on);
                    os.read_display(&mut st);
                    send(st.clone());
                }
                Cmd::Tidy => os.tidy(),
                Cmd::Sweep => os.sweep(),
                Cmd::VolumeKey(key) => {
                    os.read_volume(&mut st);
                    if let Some(v) = st.volume {
                        let (v, mute) = pressed(v, st.muted, key);
                        os.set_volume(v);
                        os.set_mute(mute);
                        (st.volume, st.muted) = (Some(v), mute);
                        st.volume_presses = st.volume_presses.wrapping_add(1);
                        send(st.clone());
                    }
                }
                Cmd::Performance(mode) => {
                    if !crate::asus::set(mode) {
                        st.performance = Some(false);
                        send(st.clone());
                    }
                }
                Cmd::Brightness(v) => {
                    os.set_brightness(v);
                    st.brightness = Some(v);
                }
                Cmd::Wifi(on) | Cmd::Bluetooth(on) => {
                    os.set_radio(matches!(c, Cmd::Wifi(_)), on);
                    os.read_rest(&mut st); // what really happened
                    send(st.clone());
                }
                Cmd::Sleep | Cmd::Restart | Cmd::Shutdown => os.power(c),
            }
        }
        if confirm_volume {
            os.read_volume(&mut st);
            send(st.clone());
        }
    }
}

#[cfg(windows)]
mod os {
    use super::{parse, Cmd, Mode, Output, State, VolumeKey};
    use std::ffi::c_void;
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use std::ptr::{null, null_mut};
    use std::sync::mpsc::Sender;
    use windows_sys::core::{GUID, HRESULT};
    use windows_sys::Win32::Graphics::Gdi::{
        ChangeDisplaySettingsExW, EnumDisplaySettingsW, DEVMODEW, DM_DISPLAYFREQUENCY,
        DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS,
    };
    use windows_sys::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
    };
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        keybd_event, RegisterHotKey, KEYEVENTF_KEYUP, VK_F11, VK_LWIN, VK_VOLUME_DOWN,
        VK_VOLUME_MUTE, VK_VOLUME_UP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetMessageW, GetShellWindow, PostThreadMessageW, MSG, WM_HOTKEY, WM_QUIT,
    };

    const CLSID_ENUMERATOR: GUID = GUID::from_u128(0xBCDE0395_E52F_467C_8E3D_C4579291692E);
    const IID_ENUMERATOR: GUID = GUID::from_u128(0xA95664D2_9614_4F35_A746_DE8DB63617E6);
    const IID_ENDPOINT_VOLUME: GUID = GUID::from_u128(0x5CDF2C82_841E_4546_9722_0CF74078229A);

    // Positions in the COM vtables (mmdeviceapi.h and endpointvolume.h).
    const RELEASE: usize = 2;
    const ACTIVATE: usize = 3;
    const GET_DEFAULT_ENDPOINT: usize = 4;
    const SET_SCALAR: usize = 7;
    const GET_SCALAR: usize = 9;
    const SET_MUTE: usize = 14;
    const GET_MUTE: usize = 15;
    const ENUM_ENDPOINTS: usize = 3;
    const COUNT: usize = 3;
    const ITEM: usize = 4;
    const OPEN_PROPERTIES: usize = 4;
    const GET_VALUE: usize = 5;
    const GET_ID: usize = 5;
    const SET_DEFAULT: usize = 13;

    // Windows has no public way to choose the output; this is the interface that the sound
    // control panel (and audio switcher programs) use.
    const CLSID_POLICY: GUID = GUID::from_u128(0x870AF99C_171D_4F9E_AF0D_E63DF40C2BC9);
    const IID_POLICY: GUID = GUID::from_u128(0xF8679F50_850A_41CF_9C72_430F290290C8);

    /// `PKEY_Device_FriendlyName`.
    #[repr(C)]
    struct PropertyKey(GUID, u32);
    const FRIENDLY_NAME: PropertyKey =
        PropertyKey(GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0), 14);

    /// The parts of a `PROPVARIANT` holding a string.
    #[repr(C)]
    struct PropVariant {
        kind: u16,
        reserved: [u16; 3],
        text: *mut u16,
        rest: usize,
    }
    const VT_LPWSTR: u16 = 31;

    /// Copies a string the system allocated and frees it.
    ///
    /// # Safety
    /// `p` must be null or a NUL-terminated string allocated with `CoTaskMemAlloc`.
    unsafe fn take_string(p: *mut u16) -> Option<String> {
        if p.is_null() {
            return None;
        }
        let len = (0..).take_while(|&i| *p.add(i) != 0).count();
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
        CoTaskMemFree(p as *const c_void);
        Some(s)
    }

    /// The system's list of audio devices.
    ///
    /// # Safety
    /// COM must be initialized on this thread; the caller releases the result.
    unsafe fn enumerator() -> Option<*mut c_void> {
        let mut list = null_mut();
        let hr = CoCreateInstance(
            &CLSID_ENUMERATOR,
            null_mut(),
            CLSCTX_ALL,
            &IID_ENUMERATOR,
            &mut list,
        );
        (hr >= 0 && !list.is_null()).then_some(list)
    }

    /// # Safety
    /// `device` must be a live `IMMDevice`.
    unsafe fn device_id(device: *mut c_void) -> Option<String> {
        type GetId = unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT;
        let get: GetId = method(device, GET_ID);
        let mut p = null_mut();
        (get(device, &mut p) >= 0).then(|| take_string(p)).flatten()
    }

    /// # Safety
    /// `device` must be a live `IMMDevice`.
    unsafe fn device_name(device: *mut c_void) -> Option<String> {
        type Open = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT;
        type GetValue =
            unsafe extern "system" fn(*mut c_void, *const PropertyKey, *mut PropVariant) -> HRESULT;
        let open: Open = method(device, OPEN_PROPERTIES);
        let mut store = null_mut();
        if open(device, 0 /* STGM_READ */, &mut store) < 0 || store.is_null() {
            return None;
        }
        let get: GetValue = method(store, GET_VALUE);
        let mut value = PropVariant {
            kind: 0,
            reserved: [0; 3],
            text: null_mut(),
            rest: 0,
        };
        let hr = get(store, &FRIENDLY_NAME, &mut value);
        release(store);
        (hr >= 0 && value.kind == VT_LPWSTR)
            .then(|| take_string(value.text))
            .flatten()
    }

    /// The active outputs and the position of the one in use.
    fn outputs() -> Option<(Vec<Output>, usize)> {
        type Enum = unsafe extern "system" fn(*mut c_void, i32, u32, *mut *mut c_void) -> HRESULT;
        type Count = unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT;
        type Item = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT;
        type GetDefault =
            unsafe extern "system" fn(*mut c_void, i32, i32, *mut *mut c_void) -> HRESULT;
        // SAFETY: each pointer is checked before use and released once; the vtable positions
        // and signatures are those of the Core Audio headers.
        unsafe {
            let list = enumerator()?;
            let get_default: GetDefault = method(list, GET_DEFAULT_ENDPOINT);
            let mut device = null_mut();
            let mut current = None;
            if get_default(list, 0, 1, &mut device) >= 0 && !device.is_null() {
                current = device_id(device);
                release(device);
            }
            let enumerate: Enum = method(list, ENUM_ENDPOINTS);
            let mut all = null_mut();
            let hr = enumerate(
                list, 0, /* eRender */
                1, /* DEVICE_STATE_ACTIVE */
                &mut all,
            );
            release(list);
            if hr < 0 || all.is_null() {
                return None;
            }
            let count: Count = method(all, COUNT);
            let item: Item = method(all, ITEM);
            let mut n = 0;
            count(all, &mut n);
            let mut out = Vec::new();
            for i in 0..n {
                let mut device = null_mut();
                if item(all, i, &mut device) < 0 || device.is_null() {
                    continue;
                }
                if let (Some(id), Some(name)) = (device_id(device), device_name(device)) {
                    out.push(Output { id, name });
                }
                release(device);
            }
            release(all);
            let at = out
                .iter()
                .position(|o| Some(&o.id) == current.as_ref())
                .unwrap_or(0);
            Some((out, at))
        }
    }

    /// Function `i` of a COM object's vtable, as `F`.
    ///
    /// # Safety
    /// `obj` must be a live COM object and `F` the signature of its method `i`.
    unsafe fn method<F: Copy>(obj: *mut c_void, i: usize) -> F {
        let table = *(obj as *const *const *const c_void);
        std::mem::transmute_copy(&*table.add(i))
    }

    /// Leaves Windows' Xbox mode (the full screen experience), if it is on. Returns whether
    /// it is off in the end.
    fn leave_xbox_mode() -> bool {
        type Active = unsafe extern "system" fn() -> i32;
        type Set = unsafe extern "system" fn(i32) -> HRESULT;
        let dll: Vec<u16> = "api-ms-win-gaming-experience-l1-1-0.dll\0"
            .encode_utf16()
            .collect();
        // SAFETY: the entry points are checked and have the signatures of gamingexperience.h.
        unsafe {
            let lib = LoadLibraryW(dll.as_ptr());
            if lib.is_null() {
                return true;
            }
            let find = |name: &std::ffi::CStr| GetProcAddress(lib, name.as_ptr().cast());
            let Some(active) = find(c"IsGamingFullScreenExperienceActive") else {
                return true;
            };
            let active: Active = std::mem::transmute(active);
            if active() == 0 {
                crate::buttons::note("desktop: not in Xbox mode");
                return true;
            }
            // Windows lets only packaged gaming apps ask; the rest press what the user would.
            let set = find(c"SetGamingFullScreenExperience")
                .map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, Set>(f));
            // An accepted request is not proof: wait to see the mode really end.
            let ended = || {
                (0..15).any(|_| {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    active() == 0
                })
            };
            if let Some(set) = set {
                // Refused while the shell that has just started is still registering itself.
                for _ in 0..3 {
                    let result = set(0);
                    crate::buttons::note(&format!("desktop: asked Windows, result {result:#x}"));
                    if ended() {
                        crate::buttons::note("desktop: left Xbox mode");
                        return true;
                    }
                }
            }
            crate::buttons::note("desktop: still in Xbox mode, pressing Win+F11");
            for (key, flags) in [
                (VK_LWIN, 0),
                (VK_F11, 0),
                (VK_F11, KEYEVENTF_KEYUP),
                (VK_LWIN, KEYEVENTF_KEYUP),
            ] {
                keybd_event(key as u8, 0, flags, 0);
            }
            // Game Bar takes part in leaving the mode: say whether it is installed.
            let left = ended();
            let bar = crate::library::xbox::installed_packages()
                .iter()
                .any(|p| p.starts_with("Microsoft.XboxGamingOverlay_"));
            crate::buttons::note(&format!("desktop: left {left}, Game Bar installed {bar}"));
            left
        }
    }

    unsafe fn release(obj: *mut c_void) {
        let f: unsafe extern "system" fn(*mut c_void) -> u32 = method(obj, RELEASE);
        f(obj);
    }

    /// Runs `f` with the volume control of the current output (it changes with headphones).
    fn with_endpoint<R>(f: impl FnOnce(*mut c_void) -> R) -> Option<R> {
        type GetDefault =
            unsafe extern "system" fn(*mut c_void, i32, i32, *mut *mut c_void) -> HRESULT;
        type Activate = unsafe extern "system" fn(
            *mut c_void,
            *const GUID,
            u32,
            *const c_void,
            *mut *mut c_void,
        ) -> HRESULT;
        // SAFETY: each pointer is checked before use and released once; the vtable positions
        // and signatures are those of the Core Audio headers.
        unsafe {
            let mut list = null_mut();
            if CoCreateInstance(
                &CLSID_ENUMERATOR,
                null_mut(),
                CLSCTX_ALL,
                &IID_ENUMERATOR,
                &mut list,
            ) < 0
                || list.is_null()
            {
                return None;
            }
            let get: GetDefault = method(list, GET_DEFAULT_ENDPOINT);
            let mut device = null_mut();
            let hr = get(
                list,
                0, /* eRender */
                1, /* eMultimedia */
                &mut device,
            );
            release(list);
            if hr < 0 || device.is_null() {
                return None;
            }
            let activate: Activate = method(device, ACTIVATE);
            let mut volume = null_mut();
            let hr = activate(
                device,
                &IID_ENDPOINT_VOLUME,
                CLSCTX_ALL,
                null(),
                &mut volume,
            );
            release(device);
            if hr < 0 || volume.is_null() {
                return None;
            }
            let out = f(volume);
            release(volume);
            Some(out)
        }
    }

    fn empty_mode() -> DEVMODEW {
        // SAFETY: DEVMODEW is plain data; zero is a valid starting value.
        let mut dm: DEVMODEW = unsafe { std::mem::zeroed() };
        dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        dm
    }

    fn current_mode() -> Option<DEVMODEW> {
        let mut dm = empty_mode();
        // SAFETY: `dm` has its size set and is only written to.
        let ok = unsafe { EnumDisplaySettingsW(null(), ENUM_CURRENT_SETTINGS, &mut dm) };
        (ok != 0).then_some(dm)
    }

    fn mode_of(dm: &DEVMODEW) -> Mode {
        Mode {
            width: dm.dmPelsWidth,
            height: dm.dmPelsHeight,
            hz: dm.dmDisplayFrequency,
        }
    }

    /// Every full-color mode of the main screen, and the one in use.
    fn display_modes() -> (Vec<Mode>, Option<Mode>) {
        let mut all = Vec::new();
        for i in 0.. {
            let mut dm = empty_mode();
            // SAFETY: as in `current_mode`.
            if unsafe { EnumDisplaySettingsW(null(), i, &mut dm) } == 0 {
                break;
            }
            if dm.dmBitsPerPel == 32 && dm.dmPelsWidth >= 1024 {
                all.push(mode_of(&dm));
            }
        }
        all.sort_unstable();
        all.dedup();
        (all, current_mode().map(|dm| mode_of(&dm)))
    }

    fn powershell(script: &str) -> Option<String> {
        let out = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .output()
            .ok()?;
        Some(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// PowerShell helpers to use the WinRT radio API (what the Windows quick settings use).
    const RADIOS: &str = r#"
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
  $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and
  $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
function Await($op, $type) {
  $task = $asTask.MakeGenericMethod($type).Invoke($null, @($op)); $task.Wait() | Out-Null; $task.Result }
[Windows.Devices.Radios.Radio,Windows.System.Devices,ContentType=WindowsRuntime] | Out-Null
[Windows.Devices.Radios.RadioAccessStatus,Windows.System.Devices,ContentType=WindowsRuntime] | Out-Null
Await ([Windows.Devices.Radios.Radio]::RequestAccessAsync()) ([Windows.Devices.Radios.RadioAccessStatus]) | Out-Null
$radios = Await ([Windows.Devices.Radios.Radio]::GetRadiosAsync()) ([System.Collections.Generic.IReadOnlyList[Windows.Devices.Radios.Radio]])
"#;

    /// What console mode closes: the desktop, its overlays and the vendors' control apps,
    /// none of which a game needs. Windows starts them again on demand or at the next
    /// sign-in. Services are left alone (that takes admin rights).
    const DESKTOP_PROCESSES: [&str; 13] = [
        "explorer.exe",
        "GameBar.exe",
        "GameBarFTServer.exe",
        "TextInputHost.exe",
        "TabTip.exe",
        "CrossDeviceResume.exe",
        "CommandCenter.exe",
        "CommandCenterOsd.exe",
        "ArmouryCrateSE.UserSessionHelper.exe",
        "RadeonSoftware.exe",
        "AMDRSSrcExt.exe",
        "AMDRSServ.exe",
        "cncmd.exe",
    ];

    /// Takes the volume buttons until told to stop; returns the thread to tell.
    fn listen_volume(tx: Sender<Cmd>) -> Option<u32> {
        let (ready, id) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            const KEYS: [(i32, u16, VolumeKey); 3] = [
                (1, VK_VOLUME_DOWN, VolumeKey::Down),
                (2, VK_VOLUME_UP, VolumeKey::Up),
                (3, VK_VOLUME_MUTE, VolumeKey::Mute),
            ];
            // SAFETY: hotkeys and messages of this thread only; the system releases the
            // hotkeys when it ends.
            unsafe {
                for (n, key, _) in KEYS {
                    RegisterHotKey(null_mut(), n, 0, u32::from(key));
                }
                if ready.send(GetCurrentThreadId()).is_err() {
                    return;
                }
                let mut msg: MSG = std::mem::zeroed();
                // Blocks, so waiting costs nothing; 0 is the request to quit.
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    let key = KEYS.iter().find(|k| k.0 as usize == msg.wParam);
                    if let (WM_HOTKEY, Some(k)) = (msg.message, key) {
                        if tx.send(Cmd::VolumeKey(k.2)).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        id.recv().ok()
    }

    pub struct Os {
        tx: Sender<Cmd>,
        /// The thread holding the volume buttons.
        volume_keys: Option<u32>,
    }

    impl Os {
        pub fn new(tx: Sender<Cmd>) -> Os {
            // SAFETY: initializes COM for this thread, which lives as long as the program.
            unsafe { CoInitializeEx(null(), COINIT_MULTITHREADED as u32) };
            Os {
                tx,
                volume_keys: None,
            }
        }

        pub fn read_volume(&mut self, st: &mut State) {
            let read = with_endpoint(|v| {
                type GetScalar = unsafe extern "system" fn(*mut c_void, *mut f32) -> HRESULT;
                type GetMute = unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT;
                // SAFETY: `v` is the live endpoint volume; the outputs are local variables.
                unsafe {
                    let (mut level, mut mute) = (0.0f32, 0i32);
                    let scalar: GetScalar = method(v, GET_SCALAR);
                    let muted: GetMute = method(v, GET_MUTE);
                    let ok = scalar(v, &mut level) >= 0;
                    muted(v, &mut mute);
                    ok.then_some(((level * 100.0).round() as u8, mute != 0))
                }
            })
            .flatten();
            st.volume = read.map(|(v, _)| v);
            st.muted = read.is_some_and(|(_, m)| m);
        }

        pub fn read_display(&mut self, st: &mut State) {
            (st.modes, st.mode) = display_modes();
            // SAFETY: only returns a window handle, null when no desktop shell runs.
            st.console = Some(unsafe { GetShellWindow() }.is_null());
        }

        /// Changes the screen until the next change or restart; nothing is saved.
        pub fn set_display(&mut self, mode: Mode) {
            let Some(mut dm) = current_mode() else { return };
            dm.dmPelsWidth = mode.width;
            dm.dmPelsHeight = mode.height;
            dm.dmDisplayFrequency = mode.hz;
            dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;
            // SAFETY: `dm` is a complete DEVMODEW that outlives the call.
            unsafe { ChangeDisplaySettingsExW(null(), &dm, null_mut(), 0, null()) };
        }

        pub fn reset_display(&mut self) {
            // SAFETY: a null mode asks for the one stored in the registry.
            unsafe { ChangeDisplaySettingsExW(null(), null(), null_mut(), 0, null()) };
        }

        pub fn sweep(&mut self) {
            // SAFETY: only returns a window handle, null when no desktop shell runs.
            if unsafe { GetShellWindow() }.is_null() {
                crate::clean::sweep();
            }
        }

        /// Only without a desktop, so that choosing desktop mode is respected.
        pub fn tidy(&mut self) {
            // SAFETY: only returns a window handle, null when no desktop shell runs.
            let borrowed = crate::platform::take_borrowed_shell();
            if borrowed || unsafe { GetShellWindow() }.is_null() {
                self.set_console(true);
            }
        }

        /// Returns whether the desktop is up, out of Xbox mode.
        pub fn set_console(&mut self, on: bool) -> bool {
            if on {
                let mut kill = Command::new("taskkill");
                kill.arg("/F");
                for exe in DESKTOP_PROCESSES {
                    kill.args(["/IM", exe]);
                }
                // Missing ones, and those that need admin rights, are simply reported.
                let _ = kill.creation_flags(0x0800_0000).status();
                // The desktop handled the volume buttons.
                if self.volume_keys.is_none() {
                    self.volume_keys = listen_volume(self.tx.clone());
                }
                false
            } else {
                crate::platform::add_desktop_shortcut();
                // Chosen by the user: it is no longer on loan.
                crate::platform::take_borrowed_shell();
                if let Some(thread) = self.volume_keys.take() {
                    // SAFETY: posts a message; it fails harmlessly if the thread is gone.
                    unsafe { PostThreadMessageW(thread, WM_QUIT, 0, 0) };
                }
                // With no shell running, Explorer starts as the desktop again.
                crate::platform::mark_explorer_start();
                if let Err(e) = Command::new("explorer.exe").spawn() {
                    crate::buttons::note(&format!("desktop: Explorer did not start: {e}"));
                }
                // Leaving Xbox mode needs the shell: without it Windows has no one to ask.
                let mut shell = false;
                for _ in 0..30 {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    // SAFETY: only returns a window handle, null when no desktop shell runs.
                    shell = !unsafe { GetShellWindow() }.is_null();
                    if shell {
                        break;
                    }
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
                crate::buttons::note(&format!("desktop: shell running: {shell}"));
                // Each step may make Windows start the home app again, some seconds later.
                crate::platform::mark_explorer_start();
                let left = leave_xbox_mode();
                crate::platform::mark_explorer_start();
                shell && left
            }
        }

        pub fn read_outputs(&mut self, st: &mut State) {
            (st.outputs, st.output) = outputs().unwrap_or_default();
        }

        pub fn set_output(&mut self, id: &str) {
            type SetDefault = unsafe extern "system" fn(*mut c_void, *const u16, i32) -> HRESULT;
            let wide: Vec<u16> = id.encode_utf16().chain([0]).collect();
            // SAFETY: the object is checked and released; `wide` is NUL terminated and
            // outlives the calls.
            unsafe {
                let mut policy = null_mut();
                if CoCreateInstance(
                    &CLSID_POLICY,
                    null_mut(),
                    CLSCTX_ALL,
                    &IID_POLICY,
                    &mut policy,
                ) < 0
                    || policy.is_null()
                {
                    return;
                }
                let set: SetDefault = method(policy, SET_DEFAULT);
                // Console, multimedia and communications.
                for role in 0..3 {
                    set(policy, wide.as_ptr(), role);
                }
                release(policy);
            }
        }

        pub fn read_rest(&mut self, st: &mut State) {
            let script = format!(
                "$b = (Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness \
                 -ErrorAction SilentlyContinue | Select-Object -First 1).CurrentBrightness\n\
                 if ($b -ne $null) {{ \"brightness=$b\" }}\n{RADIOS}\n\
                 foreach ($r in $radios) {{ $on = [int]($r.State -eq 'On'); \
                 if ($r.Kind -eq 'WiFi') {{ \"wifi=$on\" }} \
                 elseif ($r.Kind -eq 'Bluetooth') {{ \"bt=$on\" }} }}"
            );
            if let Some(out) = powershell(&script) {
                parse(&out, st);
            }
        }

        pub fn set_volume(&mut self, percent: u8) {
            with_endpoint(|v| {
                type SetScalar =
                    unsafe extern "system" fn(*mut c_void, f32, *const GUID) -> HRESULT;
                // SAFETY: `v` is the live endpoint volume; a null event context is allowed.
                unsafe {
                    let set: SetScalar = method(v, SET_SCALAR);
                    set(v, f32::from(percent.min(100)) / 100.0, null());
                }
            });
        }

        pub fn set_mute(&mut self, mute: bool) {
            with_endpoint(|v| {
                type SetMute = unsafe extern "system" fn(*mut c_void, i32, *const GUID) -> HRESULT;
                // SAFETY: as in `set_volume`.
                unsafe {
                    let set: SetMute = method(v, SET_MUTE);
                    set(v, i32::from(mute), null());
                }
            });
        }

        pub fn set_brightness(&mut self, percent: u8) {
            powershell(&format!(
                "Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods | \
                 Invoke-CimMethod -MethodName WmiSetBrightness \
                 -Arguments @{{ Timeout = [uint32]1; Brightness = [byte]{} }}",
                percent.min(100)
            ));
        }

        pub fn set_radio(&mut self, wifi: bool, on: bool) {
            let kind = if wifi { "WiFi" } else { "Bluetooth" };
            let state = if on { "On" } else { "Off" };
            powershell(&format!(
                "{RADIOS}\nforeach ($r in $radios) {{ if ($r.Kind -eq '{kind}') {{ \
                 Await ($r.SetStateAsync('{state}')) ([Windows.Devices.Radios.RadioAccessStatus]) \
                 | Out-Null }} }}"
            ));
        }

        pub fn power(&mut self, cmd: Cmd) {
            match cmd {
                Cmd::Sleep => {
                    powershell(
                        "Add-Type -AssemblyName System.Windows.Forms; \
                         [System.Windows.Forms.Application]::SetSuspendState('Suspend', $false, $false)",
                    );
                }
                Cmd::Restart | Cmd::Shutdown => {
                    let flag = if cmd == Cmd::Restart { "/r" } else { "/s" };
                    let _ = Command::new("shutdown")
                        .args([flag, "/t", "0"])
                        .creation_flags(0x0800_0000)
                        .status();
                }
                _ => {}
            }
        }
    }
}

/// Elsewhere only the power actions work (through systemd).
#[cfg(not(windows))]
mod os {
    use super::{Cmd, State};

    pub struct Os;

    impl Os {
        pub fn new(_: std::sync::mpsc::Sender<super::Cmd>) -> Os {
            Os
        }
        pub fn read_volume(&mut self, _: &mut State) {}
        pub fn read_rest(&mut self, _: &mut State) {}
        pub fn read_outputs(&mut self, _: &mut State) {}
        pub fn read_display(&mut self, _: &mut State) {}
        pub fn set_display(&mut self, _: super::Mode) {}
        pub fn reset_display(&mut self) {}
        pub fn set_console(&mut self, _: bool) -> bool {
            false
        }
        pub fn tidy(&mut self) {}
        pub fn sweep(&mut self) {}
        pub fn set_output(&mut self, _: &str) {}
        pub fn set_volume(&mut self, _: u8) {}
        pub fn set_mute(&mut self, _: bool) {}
        pub fn set_brightness(&mut self, _: u8) {}
        pub fn set_radio(&mut self, _: bool, _: bool) {}
        pub fn power(&mut self, cmd: Cmd) {
            let verb = match cmd {
                Cmd::Sleep => "suspend",
                Cmd::Restart => "reboot",
                Cmd::Shutdown => "poweroff",
                _ => return,
            };
            let _ = std::process::Command::new("systemctl").arg(verb).status();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_buttons() {
        assert_eq!(pressed(99, true, VolumeKey::Up), (100, false));
        assert_eq!(pressed(1, true, VolumeKey::Down), (0, true));
        assert_eq!(pressed(40, false, VolumeKey::Mute), (40, true));
    }

    #[test]
    fn query_output() {
        let mut st = State::default();
        parse("brightness=40\r\nwifi=1\nbt=0\njunk\nbt=x\n", &mut st);
        assert_eq!(st.brightness, Some(40));
        assert_eq!((st.wifi, st.bt), (Some(true), Some(false)));
    }

    #[test]
    fn screen_modes() {
        let m = |width, height, hz| Mode { width, height, hz };
        let all = [m(1920, 1080, 120), m(1920, 1080, 60), m(1280, 720, 60)];
        assert_eq!(resolutions(&all), [(1280, 720), (1920, 1080)]);
        assert_eq!(rates(&all, (1920, 1080)), [60, 120]);
        let now = all[0];
        assert_eq!(with_size(&all, now, (1280, 720)), Some(m(1280, 720, 60)));
        assert_eq!(with_size(&all, now, (800, 600)), None);
    }

    #[test]
    fn only_the_last_of_each_kind() {
        let got = coalesce(vec![
            Cmd::Volume(10),
            Cmd::Refresh,
            Cmd::Volume(15),
            Cmd::Volume(20),
        ]);
        assert_eq!(got, vec![Cmd::Refresh, Cmd::Volume(20)]);
    }
}
