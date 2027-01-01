//! Earlier builds limited the frame rate of games through AMD's driver library (ADLX). This
//! only puts the driver back if such a limit was left behind. Vtable positions come from AMD's
//! ADLX headers.

/// What the driver had before LiteGame set a limit, so it can be put back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Saved {
    pub chill: bool,
    pub enabled: bool,
    /// Limit of the target control, or Chill's minimum.
    pub min: i32,
    pub max: i32,
}

impl Saved {
    fn parse(text: &str) -> Option<Saved> {
        let mut it = text.split_whitespace().map(str::parse::<i32>);
        let mut next = || it.next()?.ok();
        Some(Saved {
            chill: next()? != 0,
            enabled: next()? != 0,
            min: next()?,
            max: next()?,
        })
    }
}

/// On disk while a limit is in place, so a crash or a restart does not leave it forever.
fn file() -> std::path::PathBuf {
    crate::platform::config_dir_in_use().join("fps-limit.txt")
}

/// Puts back what was there before the limit. Does nothing if no limit was set.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn restore() {
    let Some(saved) = std::fs::read_to_string(file())
        .ok()
        .and_then(|t| Saved::parse(&t))
    else {
        return;
    };
    if sys::put_back(saved) {
        let _ = std::fs::remove_file(file());
    }
}

#[cfg(not(windows))]
mod sys {
    use super::Saved;
    pub fn put_back(_: Saved) -> bool {
        false
    }
}

#[cfg(windows)]
mod sys {
    use super::Saved;
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    type Obj = *mut c_void;

    // Vtable positions (ISystem.h and I3DSettings.h).
    const RELEASE: usize = 1;
    const SYSTEM_GPUS: usize = 1;
    const SYSTEM_3D: usize = 7;
    const LIST_AT_GPU: usize = 11;
    const SERVICES_CHILL: usize = 4;
    const SERVICES_FRTC: usize = 9;
    const IS_SUPPORTED: usize = 3;
    const IS_ENABLED: usize = 4;
    const FRTC_ENABLE: usize = 7;
    const FRTC_SET: usize = 8;
    const CHILL_GET_MIN: usize = 6;
    const CHILL_ENABLE: usize = 8;
    const CHILL_SET_MIN: usize = 9;
    const CHILL_SET_MAX: usize = 10;

    /// Function `n` of the object's vtable.
    ///
    /// # Safety
    /// `o` must be a live ADLX interface and `F` the signature of that entry.
    unsafe fn method<F: Copy>(o: Obj, n: usize) -> F {
        let table = *(o as *const *const *const c_void);
        std::mem::transmute_copy(&*table.add(n))
    }

    /// An interface returned by `call`, released when dropped.
    struct Held(Obj);

    impl Held {
        fn get(call: impl FnOnce(*mut Obj) -> i32) -> Option<Held> {
            let mut o = null_mut();
            (call(&mut o) == 0 && !o.is_null()).then(|| Held(o))
        }

        fn flag(&self, n: usize) -> bool {
            type Get = unsafe extern "system" fn(Obj, *mut u8) -> i32;
            let mut v = 0u8;
            // SAFETY: a boolean getter of a live interface.
            unsafe { method::<Get>(self.0, n)(self.0, &mut v) == 0 && v != 0 }
        }

        fn int(&self, n: usize) -> i32 {
            type Get = unsafe extern "system" fn(Obj, *mut i32) -> i32;
            let mut v = 0;
            // SAFETY: an integer getter of a live interface.
            unsafe { method::<Get>(self.0, n)(self.0, &mut v) };
            v
        }

        fn put(&self, n: usize, v: i32) -> bool {
            type Set = unsafe extern "system" fn(Obj, i32) -> i32;
            // SAFETY: an integer setter of a live interface.
            unsafe { method::<Set>(self.0, n)(self.0, v) <= 2 }
        }

        fn enable(&self, n: usize, on: bool) -> bool {
            type Set = unsafe extern "system" fn(Obj, u8) -> i32;
            // SAFETY: a boolean setter of a live interface.
            unsafe { method::<Set>(self.0, n)(self.0, u8::from(on)) <= 2 }
        }
    }

    impl Drop for Held {
        fn drop(&mut self) {
            type Release = unsafe extern "system" fn(Obj) -> i32;
            // SAFETY: we own one reference to this interface.
            unsafe { method::<Release>(self.0, RELEASE)(self.0) };
        }
    }

    /// The library's system object, loaded once. It is a singleton: never released.
    fn system() -> Option<Obj> {
        static SYSTEM: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        let at = *SYSTEM.get_or_init(|| {
            type Version = unsafe extern "C" fn(*mut u64) -> i32;
            type Init = unsafe extern "C" fn(u64, *mut Obj) -> i32;
            let dll: Vec<u16> = "amdadlx64.dll\0".encode_utf16().collect();
            // SAFETY: the library comes with AMD's driver; both entry points are checked
            // and have the signatures declared in ADLX.h.
            unsafe {
                let lib = LoadLibraryW(dll.as_ptr());
                if lib.is_null() {
                    return 0;
                }
                let version = GetProcAddress(lib, c"ADLXQueryFullVersion".as_ptr().cast());
                let init = GetProcAddress(lib, c"ADLXInitialize".as_ptr().cast());
                let (Some(version), Some(init)) = (version, init) else {
                    return 0;
                };
                let version: Version = std::mem::transmute(version);
                let init: Init = std::mem::transmute(init);
                let (mut v, mut system) = (0, null_mut());
                if version(&mut v) != 0 || init(v, &mut system) != 0 {
                    return 0;
                }
                system as usize
            }
        });
        (at != 0).then_some(at as Obj)
    }

    /// The limiter of the first GPU that has one, and whether it is Chill.
    fn limiter() -> Option<(Held, bool)> {
        type Get = unsafe extern "system" fn(Obj, *mut Obj) -> i32;
        type At = unsafe extern "system" fn(Obj, u32, *mut Obj) -> i32;
        type For = unsafe extern "system" fn(Obj, Obj, *mut Obj) -> i32;
        let system = system()?;
        // SAFETY: every object is checked before use and the positions match the headers.
        unsafe {
            let gpus = Held::get(|p| method::<Get>(system, SYSTEM_GPUS)(system, p))?;
            let services = Held::get(|p| method::<Get>(system, SYSTEM_3D)(system, p))?;
            let gpu = Held::get(|p| method::<At>(gpus.0, LIST_AT_GPU)(gpus.0, 0, p))?;
            [(SERVICES_FRTC, false), (SERVICES_CHILL, true)]
                .into_iter()
                .find_map(|(n, chill)| {
                    let get = method::<For>(services.0, n);
                    let it = Held::get(|p| get(services.0, gpu.0, p))?;
                    it.flag(IS_SUPPORTED).then_some((it, chill))
                })
        }
    }

    pub fn put_back(s: Saved) -> bool {
        let Some((it, chill)) = limiter() else {
            return false;
        };
        if chill != s.chill {
            return false;
        }
        if chill {
            it.put(CHILL_SET_MIN, s.min.min(it.int(CHILL_GET_MIN)));
            it.put(CHILL_SET_MAX, s.max);
            it.put(CHILL_SET_MIN, s.min);
            it.enable(CHILL_ENABLE, s.enabled)
        } else {
            it.put(FRTC_SET, s.min);
            it.enable(FRTC_ENABLE, s.enabled)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_saved_state() {
        let s = Saved {
            chill: true,
            enabled: false,
            min: 40,
            max: 120,
        };
        assert_eq!(Saved::parse("1 0 40 120"), Some(s));
        assert_eq!(Saved::parse("1 0 40"), None);
    }
}
