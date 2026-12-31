//! Memory, processor and process count shown in the quick panel, and a saved reference to
//! compare against, to see whether a change to the system actually helped.

use std::path::Path;

/// One reading of the system.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    /// Physical memory in use and installed, in bytes.
    pub used: u64,
    pub total: u64,
    pub processes: u32,
}

/// Processor time counters since boot; usage is the difference between two of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTimes {
    pub busy: u64,
    pub total: u64,
}

pub fn cpu_percent(before: CpuTimes, now: CpuTimes) -> Option<u8> {
    let total = now.total.checked_sub(before.total)?;
    let busy = now.busy.saturating_sub(before.busy);
    (total > 0).then(|| (busy * 100 / total).min(100) as u8)
}

pub fn gb(bytes: u64) -> f64 {
    bytes as f64 / (1u64 << 30) as f64
}

/// The reference saved by the user.
pub fn load(path: &Path) -> Option<Sample> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let n = |k: &str| v.get(k).and_then(serde_json::Value::as_u64);
    Some(Sample {
        used: n("used")?,
        total: n("total")?,
        processes: n("processes")?.try_into().ok()?,
    })
}

pub fn save(path: &Path, s: Sample) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let v = serde_json::json!({ "used": s.used, "total": s.total, "processes": s.processes });
    std::fs::write(path, v.to_string())
}

/// Both readings take microseconds, so they run on the main thread.
#[cfg(windows)]
pub fn sample() -> Option<Sample> {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetPerformanceInfo, PERFORMANCE_INFORMATION,
    };
    // SAFETY: the structure is plain data and its size is passed along.
    unsafe {
        let mut p: PERFORMANCE_INFORMATION = std::mem::zeroed();
        let size = std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32;
        if K32GetPerformanceInfo(&mut p, size) == 0 {
            return None;
        }
        let page = p.PageSize as u64;
        Some(Sample {
            used: (p.PhysicalTotal.saturating_sub(p.PhysicalAvailable)) as u64 * page,
            total: p.PhysicalTotal as u64 * page,
            processes: p.ProcessCount,
        })
    }
}

#[cfg(windows)]
pub fn cpu_times() -> Option<CpuTimes> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    let ticks = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut idle, mut kernel, mut user) = (zero, zero, zero);
    // SAFETY: the three outputs are local variables.
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return None;
    }
    // Kernel time includes idle time.
    let total = ticks(kernel) + ticks(user);
    Some(CpuTimes {
        busy: total.saturating_sub(ticks(idle)),
        total,
    })
}

/// `MemTotal` and `MemAvailable` from `/proc/meminfo`, as (used, total) bytes.
#[cfg_attr(windows, allow(dead_code))]
fn parse_meminfo(text: &str) -> Option<(u64, u64)> {
    let kb = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
    };
    let (total, free) = (kb("MemTotal:")?, kb("MemAvailable:")?);
    Some((total.saturating_sub(free) * 1024, total * 1024))
}

/// The first line of `/proc/stat`: user nice system idle iowait irq softirq steal.
#[cfg_attr(windows, allow(dead_code))]
fn parse_stat(text: &str) -> Option<CpuTimes> {
    let mut it = text.lines().next()?.split_whitespace();
    if it.next()? != "cpu" {
        return None;
    }
    let v: Vec<u64> = it.take(8).filter_map(|n| n.parse().ok()).collect();
    let total: u64 = v.iter().sum();
    let idle = v.get(3)? + v.get(4).copied().unwrap_or(0);
    Some(CpuTimes {
        busy: total - idle,
        total,
    })
}

#[cfg(not(windows))]
pub fn sample() -> Option<Sample> {
    let (used, total) = parse_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)?;
    let processes = std::fs::read_dir("/proc")
        .ok()?
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
        })
        .count() as u32;
    Some(Sample {
        used,
        total,
        processes,
    })
}

#[cfg(not(windows))]
pub fn cpu_times() -> Option<CpuTimes> {
    parse_stat(&std::fs::read_to_string("/proc/stat").ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_files() {
        let mem = "MemTotal: 1000 kB\nMemFree: 100 kB\nMemAvailable: 400 kB\n";
        assert_eq!(parse_meminfo(mem), Some((600 * 1024, 1000 * 1024)));
        let a = parse_stat("cpu 10 0 10 70 10 0 0 0 0 0\n").unwrap();
        let b = parse_stat("cpu 30 0 20 130 20 0 0 0 0 0\n").unwrap();
        assert_eq!(cpu_percent(a, b), Some(30));
        assert_eq!(cpu_percent(a, a), None);
    }

    #[test]
    fn reference_file() {
        let path = std::env::temp_dir().join(format!("ll-metrics-{}.json", std::process::id()));
        let s = Sample {
            used: 5,
            total: 9,
            processes: 3,
        };
        save(&path, s).unwrap();
        assert_eq!(load(&path), Some(s));
        let _ = std::fs::remove_file(path);
    }
}
