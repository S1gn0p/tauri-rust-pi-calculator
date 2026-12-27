//! Arbitrary-precision π computation using the unbounded spigot algorithm
//! (Rabinowitz–Wagon / Gibbs), plus the background worker, memory watchdog
//! and automatic saving next to the executable.

use chrono::Local;
use num_bigint::BigInt;
use num_traits::ToPrimitive;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::memory::{low_memory_threshold, system_memory};

/// Check the memory policy at most every `CHECK_EVERY` digits or once per
/// `CHECK_INTERVAL`, whichever comes first.
const CHECK_EVERY: usize = 256;
const CHECK_INTERVAL: Duration = Duration::from_millis(80);

/// One step of the unbounded spigot algorithm yields one decimal digit of π.
/// Memory grows only with the number of digits produced, and digits are streamed
/// immediately instead of recomputing from scratch.
pub struct PiSpigot {
    q: BigInt,
    r: BigInt,
    t: BigInt,
    k: u64,
    n: u64,
    l: u64,
    /// All decimal digits produced so far, starting with the leading `3`
    /// (without the decimal point).
    pub digits: String,
}

impl Default for PiSpigot {
    fn default() -> Self {
        Self::new()
    }
}

impl PiSpigot {
    pub fn new() -> Self {
        Self {
            q: BigInt::from(1u32),
            r: BigInt::from(0u32),
            t: BigInt::from(1u32),
            k: 1,
            n: 3,
            l: 3,
            // The first call to `next_digit()` yields the leading `3`.
            digits: String::new(),
        }
    }

    /// Produces the next fractional decimal digit (0..=9) and appends it.
    pub fn next_digit(&mut self) -> u8 {
        loop {
            let nt = &self.t * self.n;
            let condition_left = &self.q * 4u64 + &self.r - &self.t;
            if condition_left < nt {
                let digit = self.n as u8;
                // `nr` uses the old `r`; `n` also uses the old `r`.
                let nr = (&self.r - &nt) * 10u64;
                let three_q_plus_r = &self.q * 3u64 + &self.r;
                let quotient = &three_q_plus_r / &self.t;
                let next_n = (quotient - BigInt::from(self.n)) * 10u64;
                self.q *= 10u64;
                self.r = nr;
                self.n = next_n.to_u64().unwrap_or(0);
                self.digits.push(char::from(b'0' + digit));
                return digit;
            } else {
                let nr = (&self.q * 2u64 + &self.r) * self.l;
                let numerator = &self.q * (7 * self.k + 2) + &self.r * self.l;
                let denominator = &self.t * self.l;
                let next_n = (numerator / denominator).to_u64().unwrap_or(0);
                self.q *= self.k;
                self.t *= self.l;
                self.l += 2;
                self.k += 1;
                self.r = nr;
                self.n = next_n;
            }
        }
    }

    /// Estimated live memory footprint of the big integers, digit buffer and
    /// temporary allocations during multiplication/division.
    pub fn estimated_bytes(&self) -> u64 {
        let bits = self
            .q
            .bits()
            .saturating_add(self.r.bits())
            .saturating_add(self.t.bits());
        // ~3x headroom for intermediate BigInt temporaries + 64 KiB base overhead.
        bits.saturating_div(8)
            .saturating_mul(3)
            .saturating_add(self.digits.len() as u64)
            .saturating_add(64 * 1024)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryPolicy {
    /// Human-defined memory ceiling in bytes.
    Limited { limit_bytes: u64 },
    /// No artificial ceiling; auto-save when physical memory runs low.
    Unlimited,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveReason {
    Manual,
    MemoryLimit,
    SystemLowMemory,
    Checkpoint,
}

impl SaveReason {
    pub fn message(self) -> &'static str {
        match self {
            SaveReason::Manual => "已保存当前结果并停止计算",
            SaveReason::MemoryLimit => "已达到自定义内存上限，已自动保存并停止",
            SaveReason::SystemLowMemory => "系统可用内存不足，已自动保存并停止",
            SaveReason::Checkpoint => "内存接近耗尽，已自动保存检查点",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerCommand {
    Pause,
    Resume,
    /// Save current progress, drop all big integers and terminate the worker.
    Clear,
}

#[derive(Debug)]
pub enum WorkerEvent {
    Progress {
        digits: usize,
        prefix: String,
        tail: String,
        estimated_bytes: u64,
        elapsed: Duration,
    },
    Paused {
        digits: usize,
        estimated_bytes: u64,
        elapsed: Duration,
    },
    Saved {
        path: PathBuf,
        digits: usize,
        reason: SaveReason,
    },
    /// The worker saved (when possible), freed its memory and exited.
    Cleared {
        path: Option<PathBuf>,
        error: Option<String>,
    },
    Error(String),
}

/// Directory containing the running executable — the required save location.
pub fn executable_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

/// Saves the complete computed digits as `3.14159...` next to the executable.
pub fn save_digits(digits: &str) -> io::Result<PathBuf> {
    let dir = executable_dir();
    fs::create_dir_all(&dir)?;
    let stamp = Local::now().format("%Y%m%d_%H%M%S");
    let mut counter = 0u32;
    let path = loop {
        let suffix = if counter == 0 {
            String::new()
        } else {
            format!("_{counter}")
        };
        let candidate = dir.join(format!(
            "pi_{stamp}_{}digits{suffix}.txt",
            digits.len().saturating_sub(1)
        ));
        if !candidate.exists() {
            break candidate;
        }
        counter += 1;
    };

    let mut text = String::with_capacity(digits.len() + 2);
    if let Some(first) = digits.chars().next() {
        text.push(first);
        text.push('.');
        text.push_str(&digits[first.len_utf8()..]);
    }
    fs::write(&path, text)?;
    Ok(path)
}

/// Starts the computation on a dedicated thread. The worker keeps its
/// `PiSpigot` state alive while paused, so resuming continues from the exact
/// digit where it stopped instead of recomputing.
pub fn start_worker(
    policy: Arc<Mutex<MemoryPolicy>>,
    cmd_rx: Receiver<WorkerCommand>,
    tx: Sender<WorkerEvent>,
) {
    std::thread::Builder::new()
        .name("pi-spigot".into())
        .spawn(move || run_worker(policy, cmd_rx, tx))
        .expect("failed to spawn computation thread");
}

const REPORT_EVERY: usize = 32;
const PREVIEW_TAIL: usize = 400;

fn run_worker(
    policy: Arc<Mutex<MemoryPolicy>>,
    cmd_rx: Receiver<WorkerCommand>,
    tx: Sender<WorkerEvent>,
) {
    let mut spigot = PiSpigot::new();
    let started = Instant::now();
    let mut paused_total = Duration::ZERO;
    let mut paused_at: Option<Instant> = None;
    let reason: SaveReason;
    let mut checkpoint_taken = false;
    let mut last_mem_check = Instant::now() - CHECK_INTERVAL;

    let active_elapsed = |paused_total: Duration, paused_at: Option<Instant>| {
        let current_pause = paused_at.map(|t| t.elapsed()).unwrap_or_default();
        started
            .elapsed()
            .saturating_sub(paused_total.saturating_add(current_pause))
    };

    // Saves any computed digits before the `PiSpigot` is dropped, then reports
    // completion so the UI can reset its counters and release its references.
    let finish_clear = |spigot: &PiSpigot, tx: &Sender<WorkerEvent>| {
        let (mut path, mut error) = (None, None);
        if spigot.digits.len() > 1 {
            match save_digits(&spigot.digits) {
                Ok(p) => path = Some(p),
                Err(e) => error = Some(format!("清0前保存计算结果失败：{e}")),
            }
        }
        let _ = tx.send(WorkerEvent::Cleared { path, error });
    };

    loop {
        // While paused, block on the command channel so no CPU is used but the
        // big integers stay alive in memory for instant resumption.
        let cmd = if paused_at.is_some() {
            match cmd_rx.recv() {
                Ok(cmd) => Some(cmd),
                Err(_) => {
                    finish_clear(&spigot, &tx);
                    return;
                }
            }
        } else {
            match cmd_rx.try_recv() {
                Ok(cmd) => Some(cmd),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    finish_clear(&spigot, &tx);
                    return;
                }
            }
        };

        if let Some(cmd) = cmd {
            match cmd {
                WorkerCommand::Pause if paused_at.is_none() => {
                    paused_at = Some(Instant::now());
                    let _ = tx.send(WorkerEvent::Paused {
                        digits: spigot.digits.len().saturating_sub(1),
                        estimated_bytes: spigot.estimated_bytes(),
                        elapsed: active_elapsed(paused_total, paused_at),
                    });
                }
                WorkerCommand::Resume => {
                    if let Some(at) = paused_at.take() {
                        paused_total += at.elapsed();
                    }
                }
                WorkerCommand::Clear => {
                    finish_clear(&spigot, &tx);
                    return;
                }
                WorkerCommand::Pause => {}
            }
            continue;
        }

        // Check memory/commands policy on a throttled schedule. Checking every
        // digit is expensive (mutex + /proc/meminfo/Win32 FFI) and dominates
        // runtime at small digit counts. We still check between digits only, so
        // pause/clear is responsive and the memory ceiling is never overshot by
        // more than CHECK_EVERY digits worth of growth.
        let should_check = (spigot.digits.len() % CHECK_EVERY) == 0
            || last_mem_check.elapsed() >= CHECK_INTERVAL;
        if should_check {
            last_mem_check = Instant::now();
            let current_policy = *policy.lock().unwrap_or_else(|e| e.into_inner());
            match current_policy {
                MemoryPolicy::Limited { limit_bytes } => {
                    if spigot.estimated_bytes() >= limit_bytes {
                        reason = SaveReason::MemoryLimit;
                        break;
                    }
                }
                MemoryPolicy::Unlimited => {}
            }

            // Safety net for both modes: never let the OS run out of physical RAM.
            if let Some(mem) = system_memory() {
                let threshold = low_memory_threshold(&mem);
                if mem.available_bytes <= threshold {
                    reason = SaveReason::SystemLowMemory;
                    break;
                }
                // In unlimited mode, proactively write a checkpoint before hitting
                // the critical threshold so progress is never lost.
                if matches!(current_policy, MemoryPolicy::Unlimited)
                    && !checkpoint_taken
                    && mem.available_bytes <= threshold * 3
                    && spigot.digits.len() > 1
                {
                    checkpoint_taken = true;
                    match save_digits(&spigot.digits) {
                        Ok(path) => {
                            let _ = tx.send(WorkerEvent::Saved {
                                path,
                                digits: spigot.digits.len() - 1,
                                reason: SaveReason::Checkpoint,
                            });
                        }
                        Err(e) => {
                            let _ = tx.send(WorkerEvent::Error(format!("自动检查点保存失败：{e}")));
                        }
                    }
                }
            }
        }

        spigot.next_digit();

        let fractional = spigot.digits.len() - 1;
        if fractional % REPORT_EVERY == 0 {
            let tail_start = spigot
                .digits
                .len()
                .saturating_sub(PREVIEW_TAIL + 1)
                .max(1);
            let tail = spigot.digits[tail_start..].to_owned();
            let prefix_end = 1 + fractional.min(100);
            let prefix = spigot.digits[1..prefix_end].to_owned();
            if tx
                .send(WorkerEvent::Progress {
                    digits: fractional,
                    prefix,
                    tail,
                    estimated_bytes: spigot.estimated_bytes(),
                    elapsed: active_elapsed(paused_total, None),
                })
                .is_err()
            {
                // UI dropped the receiver; stop gracefully and still save.
                reason = SaveReason::Manual;
                break;
            }
        }
    }

    match save_digits(&spigot.digits) {
        Ok(path) => {
            let _ = tx.send(WorkerEvent::Saved {
                path,
                digits: spigot.digits.len() - 1,
                reason,
            });
        }
        Err(e) => {
            let _ = tx.send(WorkerEvent::Error(format!("保存计算结果失败：{e}")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spigot_matches_known_pi_digits() {
        let known = concat!(
            "3141592653589793238462643383279502884197169399375105820974944592307816406286208",
            "9986280348253421170679821480865132823066470938446095505822317253594081284811174",
            "5028410270193852110555964462294895493038196442881097566593344612847564823378678",
        );
        let mut spigot = PiSpigot::new();
        for _ in 0..known.len() {
            spigot.next_digit();
        }
        assert_eq!(spigot.digits, known);
        assert!(spigot.estimated_bytes() > 64 * 1024);
    }

    #[test]
    fn worker_pause_resume_and_clear() {
        let policy = Arc::new(Mutex::new(MemoryPolicy::Limited {
            limit_bytes: 16 * 1024 * 1024,
        }));
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        start_worker(policy, cmd_rx, tx);

        let mut last_digits = 0;
        while last_digits < 64 {
            match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
                WorkerEvent::Progress { digits, .. } => last_digits = digits,
                other => panic!("unexpected event: {other:?}"),
            }
        }

        cmd_tx.send(WorkerCommand::Pause).unwrap();
        let paused_digits = loop {
            match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
                WorkerEvent::Progress { .. } => {}
                WorkerEvent::Paused { digits, .. } => break digits,
                other => panic!("unexpected event: {other:?}"),
            }
        };
        assert!(paused_digits >= last_digits);
        assert!(
            matches!(rx.recv_timeout(Duration::from_millis(80)), Err(mpsc::RecvTimeoutError::Timeout)),
            "worker kept reporting progress while paused"
        );

        cmd_tx.send(WorkerCommand::Resume).unwrap();
        loop {
            match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
                WorkerEvent::Progress { digits, .. } if digits > paused_digits => break,
                WorkerEvent::Progress { .. } => {}
                other => panic!("unexpected event: {other:?}"),
            }
        }

        cmd_tx.send(WorkerCommand::Clear).unwrap();
        let path = loop {
            match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
                WorkerEvent::Progress { .. } => {}
                WorkerEvent::Cleared { path, error } => {
                    assert!(error.is_none(), "clear error: {error:?}");
                    break path.expect("no file saved on clear");
                }
                other => panic!("unexpected event: {other:?}"),
            }
        };
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(5)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ), "worker did not exit after clear");
        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.starts_with("3.14159265358979323846"));
        assert!(content.len() - 2 > paused_digits);
        let _ = std::fs::remove_file(&path);
    }
}
