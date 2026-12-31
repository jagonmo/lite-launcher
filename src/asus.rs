//! Performance modes of ASUS handhelds and laptops, through the ASUS System Control Interface
//! driver (`\\.\ATKACPI`). Only the firmware's own three modes are selected; no power limits
//! are written. The protocol is the one G-Helper (github.com/seerge/g-helper) documents.

/// The firmware's modes, in the order the panel offers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Silent,
    Balanced,
    Turbo,
}

pub const MODES: [Mode; 3] = [Mode::Silent, Mode::Balanced, Mode::Turbo];

impl Mode {
    /// Name in `settings.json`.
    pub fn name(self) -> &'static str {
        match self {
            Mode::Silent => "silent",
            Mode::Balanced => "balanced",
            Mode::Turbo => "turbo",
        }
    }

    pub fn parse(name: &str) -> Option<Mode> {
        MODES.into_iter().find(|m| m.name() == name)
    }

    /// The firmware's number for the mode.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn code(self) -> u32 {
        match self {
            Mode::Balanced => 0,
            Mode::Turbo => 1,
            Mode::Silent => 2,
        }
    }
}

/// The driver's "set device" request: method, argument length, device and value.
#[cfg_attr(not(windows), allow(dead_code))]
fn request(mode: Mode) -> [u8; 16] {
    const DEVS: u32 = 0x5356_4544;
    const PERFORMANCE_MODE: u32 = 0x0012_0075;
    let mut out = [0; 16];
    for (to, v) in out
        .chunks_exact_mut(4)
        .zip([DEVS, 8, PERFORMANCE_MODE, mode.code()])
    {
        to.copy_from_slice(&v.to_le_bytes());
    }
    out
}

#[cfg(windows)]
mod os {
    use super::{request, Mode};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{
        CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;

    const CONTROL_CODE: u32 = 0x0022_240C;

    fn open() -> Option<HANDLE> {
        let path: Vec<u16> = r"\\.\ATKACPI".encode_utf16().chain([0]).collect();
        // SAFETY: `path` is NUL terminated and outlives the call.
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                null_mut(),
            )
        };
        (handle != INVALID_HANDLE_VALUE).then_some(handle)
    }

    /// Whether the driver is there (an ASUS device).
    pub fn available() -> bool {
        // SAFETY: the handle was just opened and is closed once.
        open().map(|h| unsafe { CloseHandle(h) }).is_some()
    }

    pub fn set(mode: Mode) -> bool {
        let Some(handle) = open() else { return false };
        let input = request(mode);
        let mut output = [0u8; 16];
        let mut len = 0;
        // SAFETY: both buffers are local and passed with their sizes; the handle is open.
        let ok = unsafe {
            let ok = DeviceIoControl(
                handle,
                CONTROL_CODE,
                input.as_ptr().cast(),
                input.len() as u32,
                output.as_mut_ptr().cast(),
                output.len() as u32,
                &mut len,
                null_mut(),
            );
            CloseHandle(handle);
            ok != 0
        };
        // The driver answers 1 when the firmware accepted the value.
        ok && output[..4] == 1u32.to_le_bytes()
    }
}

#[cfg(not(windows))]
mod os {
    use super::Mode;
    pub fn available() -> bool {
        false
    }
    pub fn set(_: Mode) -> bool {
        false
    }
}

pub use os::{available, set};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turbo_request() {
        assert_eq!(
            request(Mode::Turbo),
            [0x44, 0x45, 0x56, 0x53, 8, 0, 0, 0, 0x75, 0, 0x12, 0, 1, 0, 0, 0]
        );
        assert_eq!(Mode::parse("silent"), Some(Mode::Silent));
        assert_eq!(Mode::parse("max"), None);
    }
}
