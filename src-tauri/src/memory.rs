//! Physical memory detection and human-readable formatting.
//!
//! Windows: `GlobalMemoryStatusEx` (kernel32).
//! Other platforms: `/proc/meminfo`.
//! If detection fails, callers fall back to 4 GiB.

pub const FALLBACK_LIMIT_BYTES: u64 = 4 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct SystemMemory {
    pub total_bytes: u64,
    pub available_bytes: u64,
    /// Windows: commit (pagefile-backed) available bytes. More relevant than
    /// physical RAM for large heap allocations that may live in commit.
    pub commit_available_bytes: u64,
}

pub fn system_memory() -> Option<SystemMemory> {
    #[cfg(target_os = "windows")]
    {
        system_memory_windows()
    }
    #[cfg(not(target_os = "windows"))]
    {
        system_memory_proc()
    }
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct MemoryStatusEx {
    dw_length: u32,
    dw_memory_load: u32,
    ull_total_phys: u64,
    ull_avail_phys: u64,
    ull_total_page_file: u64,
    ull_avail_page_file: u64,
    ull_total_virtual: u64,
    ull_avail_virtual: u64,
    ull_avail_extended_virtual: u64,
}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
extern "system" {
    fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
}

#[cfg(target_os = "windows")]
fn system_memory_windows() -> Option<SystemMemory> {
    let mut status = MemoryStatusEx {
        dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };
    // SAFETY: correctly sized and initialized MEMORYSTATUSEX with dwLength set.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok == 0 || status.ull_total_phys == 0 {
        return None;
    }
    Some(SystemMemory {
        total_bytes: status.ull_total_phys,
        available_bytes: status.ull_avail_phys,
        commit_available_bytes: status.ull_avail_page_file,
    })
}

#[cfg(not(target_os = "windows"))]
fn system_memory_proc() -> Option<SystemMemory> {
    let content = std::fs::read_to_string("/proc/meminfo").ok()?;
    let mut total_kb = None;
    let mut avail_kb = None;
    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let key = parts.next()?;
        let val = parts.next().and_then(|v| v.parse::<u64>().ok())?;
        match key {
            "MemTotal:" => total_kb = Some(val),
            "MemAvailable:" => avail_kb = Some(val),
            _ => {}
        }
    }
    let total = total_kb? * 1024;
    let available = avail_kb.unwrap_or(total / 2) * 1024;
    if total == 0 {
        return None;
    }
    Some(SystemMemory {
        total_bytes: total,
        available_bytes: available,
        commit_available_bytes: available,
    })
}

/// 80 % of physical memory, or 4 GiB when detection fails.
pub fn default_limit_bytes() -> u64 {
    match system_memory() {
        Some(mem) => ((mem.total_bytes as f64) * 0.8) as u64,
        None => FALLBACK_LIMIT_BYTES,
    }
}

/// Safety threshold below which unlimited mode stops and saves.
pub fn low_memory_threshold(mem: &SystemMemory) -> u64 {
    (mem.total_bytes / 50).clamp(64 * 1024 * 1024, 256 * 1024 * 1024)
}

/// Memory considered "available for another big allocation" (conservative).
pub fn effective_available_bytes(mem: &SystemMemory) -> u64 {
    mem.available_bytes.min(mem.commit_available_bytes)
}

pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= KIB * KIB * KIB {
        format!("{:.2} GB", b / (KIB * KIB * KIB))
    } else if b >= KIB * KIB {
        format!("{:.1} MB", b / (KIB * KIB))
    } else if b >= KIB {
        format!("{:.0} KB", b / KIB)
    } else {
        format!("{} B", bytes)
    }
}

pub fn mb_to_bytes(mb: u64) -> u64 {
    mb.saturating_mul(1024 * 1024)
}

pub fn bytes_to_mb(bytes: u64) -> u64 {
    bytes / (1024 * 1024)
}
