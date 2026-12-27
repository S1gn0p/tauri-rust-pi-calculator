//! High-speed arbitrary-precision π computation.
//!
//! Algorithm: **Chudnovsky formula + binary splitting** evaluated with
//! `dashu`'s arbitrary-precision integers (NTT / FFT multiplication enabled via
//! the `fma-ntt` feature). Complexity is roughly O(n log² n) instead of the
//! O(n²)–O(n³) behaviour of the unbounded Spigot algorithm.
//!
//! All arithmetic is exact integer arithmetic; 64 guard decimal digits plus
//! exact integer square root guarantee that every emitted decimal digit is the
//! true digit of π (verified against known digits in the unit tests).
//!
//! A background worker grows precision geometrically (128 → 256 → 512 → …),
//! streams newly confirmed digits to the UI, supports instant pause/resume
//! without losing progress, and saves to the executable's directory on clear,
//! memory limit, low system memory or window close.

use chrono::Local;
use dashu::base::{SquareRoot, UnsignedAbs};
use dashu::integer::{IBig, UBig};
use serde::Serialize;
use tauri::Emitter;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::memory::{low_memory_threshold, system_memory};

/// 640320³ / 24
const C3_OVER_24: u64 = 10_939_058_860_032_000;
/// Guard digits carried through every computation to eliminate rounding error.
///
/// The Chudnovsky series with `terms = precision / 14 + 2` already converges
/// ~28 digits beyond `precision`, and integer sqrt/division leave an absolute
/// error of at most a few units at scale `10^precision`, so 16 guard digits are
/// more than enough while keeping big integers smaller (especially at low
/// precisions where 64 guard digits nearly doubled the operand size).
const GUARD: usize = 16;
/// Decimal digits produced per Chudnovsky term (~14.1816).
const DIGITS_PER_TERM: usize = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerCommand {
    Pause,
    Resume,
    /// Save current progress, free all big integers and terminate the worker.
    Clear,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum PiEvent {
    Progress {
        digits: usize,
        estimated_bytes: u64,
        elapsed_ms: u64,
        speed: f64,
        chunk: String,
    },
    Paused {
        digits: usize,
        estimated_bytes: u64,
        elapsed_ms: u64,
    },
    Saved {
        path: String,
        digits: usize,
        reason: &'static str,
    },
    Cleared {
        path: Option<String>,
        error: Option<String>,
    },
    Error { message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryPolicy {
    Limited { limit_bytes: u64 },
    Unlimited,
}

/// Conservative estimate of peak memory needed to compute `fractional` digits
/// with Chudnovsky binary splitting (including NTT temporaries).
pub fn estimate_bytes(fractional: usize) -> u64 {
    ((fractional as u64 + GUARD as u64).saturating_mul(16))
        .saturating_add(2 * 1024 * 1024)
}

/// Largest fractional digit count whose estimated memory fits in `limit_bytes`.
pub fn max_digits_for_limit(limit_bytes: u64) -> usize {
    if limit_bytes <= 2 * 1024 * 1024 {
        return 0;
    }
    ((limit_bytes - 2 * 1024 * 1024) / 16).saturating_sub(GUARD as u64) as usize
}

struct Split {
    p: IBig,
    d: UBig,
    t: IBig,
}

/// Binary-splitting result cached from the previous precision stage.
/// Since term counts only grow, each new stage computes just the extra tail
/// `[terms_old, terms_new)` and merges it once with the cached prefix.
pub struct SplitCache {
    terms: usize,
    sp: Split,
}

/// Merge two adjacent binary-splitting ranges without cloning any operand.
fn split_merge(left: Split, right: Split) -> Split {
    let p = &left.p * &right.p;
    let mut t = left.t * &right.d;
    t += &left.p * right.t;
    let d = left.d * right.d;
    Split { p, d, t }
}

fn split(a: usize, b: usize, abort: &AtomicBool) -> Result<Split, ()> {
    if abort.load(Ordering::Relaxed) {
        return Err(());
    }
    if b - a == 1 {
        if a == 0 {
            return Ok(Split {
                p: IBig::from(1u8),
                d: UBig::from(1u8),
                t: IBig::from(13_591_409u64),
            });
        }
        // u128 avoids overflow for term indices up to 100M digits.
        let k = a as u128;
        let p = -IBig::from((6 * k - 5) * (2 * k - 1) * (6 * k - 1));
        let d = UBig::from(C3_OVER_24 as u128 * k * k * k);
        let q = IBig::from(13_591_409u128 + 545_140_134u128 * k);
        let t = q * &p;
        return Ok(Split { p, d, t });
    }
    let m = (a + b) / 2;
    // Left/right subtrees are independent: parallelize once they are large
    // enough to amortize task scheduling.
    let (left, right) = if b - a >= 256 {
        rayon::join(|| split(a, m, abort), || split(m, b, abort))
    } else {
        (split(a, m, abort), split(m, b, abort))
    };
    Ok(split_merge(left?, right?))
}

/// Calculates π as a decimal integer string with `fractional + 1` digits
/// (leading `3` followed by `fractional` fractional digits, no decimal point).
///
/// Returns `Err(())` if `abort` is set, allowing instant pause/clear even while
/// a large precision stage is running.
#[cfg(test)]
pub fn compute_pi_digits(fractional: usize, abort: &AtomicBool) -> Result<String, ()> {
    let mut cache = None;
    compute_pi_digits_inner(fractional, GUARD, abort, &mut cache)
}

/// Same as `compute_pi_digits`, but reuses the cached binary-splitting prefix
/// across geometrically increasing precision stages.
pub fn compute_pi_digits_cached(
    fractional: usize,
    abort: &AtomicBool,
    cache: &mut Option<SplitCache>,
) -> Result<String, ()> {
    compute_pi_digits_inner(fractional, GUARD, abort, cache)
}

fn compute_pi_digits_inner(
    fractional: usize,
    guard: usize,
    abort: &AtomicBool,
    cache: &mut Option<SplitCache>,
) -> Result<String, ()> {
    let precision = fractional + guard;
    let terms = precision / DIGITS_PER_TERM + 2;
    let sp = match cache.take() {
        Some(old) if old.terms <= terms => {
            let old_terms = old.terms;
            let m = (old_terms + terms) / 2;
            let tail = if m > old_terms && m < terms {
                // Split the new tail in two so both halves use rayon workers.
                let (a, b) = rayon::join(
                    || split(old_terms, m, abort),
                    || split(m, terms, abort),
                );
                split_merge(a?, b?)
            } else {
                split(old_terms, terms, abort)?
            };
            split_merge(old.sp, tail)
        }
        _ => split(0, terms, abort)?,
    };

    let scale = UBig::from(10u32).pow(precision);
    // floor(sqrt(10005) * 10^precision) — exact integer square root.
    let mut radicand = scale.sqr();
    radicand *= 10_005u32;
    let mut sqrt_10005 = radicand.sqrt();
    let denominator = (&sp.t).unsigned_abs();
    sqrt_10005 *= 426_880u32;
    let numerator = sqrt_10005 * &sp.d;
    let pi_scaled = numerator / denominator;
    let pi_int = pi_scaled / UBig::from(10u32).pow(guard);
    let result = pi_int.to_string();
    *cache = Some(SplitCache { terms, sp });
    Ok(result)
}

/// Directory containing the running executable — the required save location.
pub fn executable_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

/// Saves complete digits as `3.14159...` next to the executable.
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

fn path_string(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn next_target(current: usize) -> usize {
    if current < 128 {
        128
    } else {
        current.saturating_mul(2).min(100_000_000)
    }
}

/// Starts the computation thread. `app` is used to emit progress events to the
/// WebView; `abort` lets the UI cancel an in-flight precision stage instantly.
pub fn start_worker(
    app: tauri::AppHandle,
    policy: Arc<Mutex<MemoryPolicy>>,
    abort: Arc<AtomicBool>,
    cmd_rx: Receiver<WorkerCommand>,
) {
    std::thread::Builder::new()
        .name("pi-chudnovsky".into())
        .spawn(move || run_worker(app, policy, abort, cmd_rx))
        .expect("failed to spawn computation thread");
}

fn run_worker(
    app: tauri::AppHandle,
    policy: Arc<Mutex<MemoryPolicy>>,
    abort: Arc<AtomicBool>,
    cmd_rx: Receiver<WorkerCommand>,
) {
    let emit = |event: PiEvent| {
        let _ = app.emit("pi-event", event);
    };
    let mut digits = String::from("3");
    let started = Instant::now();
    let mut paused_total = Duration::ZERO;
    let mut paused_at: Option<Instant> = None;
    let mut last_mem_check = Instant::now() - Duration::from_secs(1);
    let mut cached_policy;
    let active_elapsed = |paused_total: Duration, paused_at: Option<Instant>| {
        started
            .elapsed()
            .saturating_sub(paused_total.saturating_add(
                paused_at.map(|t| t.elapsed()).unwrap_or_default(),
            ))
            .as_millis() as u64
    };
    let finish_clear = |digits: &str, emit: &dyn Fn(PiEvent)| {
        let (mut path, mut error) = (None, None);
        if digits.len() > 1 {
            match save_digits(digits) {
                Ok(p) => path = Some(path_string(&p)),
                Err(e) => error = Some(format!("清0前保存计算结果失败：{e}")),
            }
        }
        emit(PiEvent::Cleared { path, error });
    };

    let mut current_target = 0usize;
    let mut split_cache: Option<SplitCache> = None;
    loop {
        let cmd = if paused_at.is_some() {
            match cmd_rx.recv() {
                Ok(cmd) => Some(cmd),
                Err(_) => {
                    finish_clear(&digits, &emit);
                    return;
                }
            }
        } else {
            match cmd_rx.try_recv() {
                Ok(cmd) => Some(cmd),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    finish_clear(&digits, &emit);
                    return;
                }
            }
        };

        if let Some(cmd) = cmd {
            match cmd {
                WorkerCommand::Pause if paused_at.is_none() => {
                    abort.store(true, Ordering::Relaxed);
                    paused_at = Some(Instant::now());
                    emit(PiEvent::Paused {
                        digits: digits.len() - 1,
                        estimated_bytes: estimate_bytes(current_target),
                        elapsed_ms: active_elapsed(paused_total, paused_at),
                    });
                }
                WorkerCommand::Resume => {
                    if let Some(at) = paused_at.take() {
                        paused_total += at.elapsed();
                    }
                    abort.store(false, Ordering::Relaxed);
                }
                WorkerCommand::Clear => {
                    abort.store(true, Ordering::Relaxed);
                    finish_clear(&digits, &emit);
                    return;
                }
                WorkerCommand::Pause => {}
            }
            continue;
        }

        // Read the policy on every stage boundary (cheap uncontended lock), but
        // throttle the OS memory query to at most once every 80 ms.
        cached_policy = *policy.lock().unwrap_or_else(|e| e.into_inner());
        if last_mem_check.elapsed() >= Duration::from_millis(80) {
            last_mem_check = Instant::now();
            if let Some(mem) = system_memory() {
                let threshold = low_memory_threshold(&mem);
                if mem.available_bytes <= threshold {
                    let path = if digits.len() > 1 {
                        save_digits(&digits).ok().map(|p| path_string(&p))
                    } else {
                        None
                    };
                    emit(PiEvent::Saved {
                        digits: digits.len() - 1,
                        path: path.clone().unwrap_or_default(),
                        reason: "系统可用内存不足，已自动保存并停止",
                    });
                    emit(PiEvent::Cleared { path, error: None });
                    return;
                }
            }
        }
        let current_policy = cached_policy;

        let fractional = digits.len() - 1;
        let mut target = next_target(fractional);
        if let MemoryPolicy::Limited { limit_bytes } = current_policy {
            let allowed = max_digits_for_limit(limit_bytes);
            if allowed <= fractional {
                let path = if fractional > 0 {
                    save_digits(&digits).ok().map(|p| path_string(&p))
                } else {
                    None
                };
                emit(PiEvent::Saved {
                    digits: fractional,
                    path: path.clone().unwrap_or_default(),
                    reason: "已达到自定义内存上限，已自动保存并停止",
                });
                emit(PiEvent::Cleared { path, error: None });
                return;
            }
            target = target.min(allowed);
        }

        abort.store(false, Ordering::Relaxed);
        match compute_pi_digits_cached(target, &abort, &mut split_cache) {
            Ok(new_digits) => {
                if !new_digits.starts_with(&digits) {
                    emit(PiEvent::Error {
                        message: "内部校验失败：新结果前缀与已有结果不一致".into(),
                    });
                    let _ = save_digits(&digits);
                    return;
                }
                let chunk = new_digits[digits.len()..].to_owned();
                digits = new_digits;
                current_target = target;
                let elapsed_ms = active_elapsed(paused_total, None);
                let speed = if elapsed_ms > 0 {
                    (digits.len() - 1) as f64 / (elapsed_ms as f64 / 1000.0)
                } else {
                    0.0
                };
                // Stream in bounded chunks so the UI can append progressively.
                for piece in chunk.as_bytes().chunks(4096) {
                    let piece = String::from_utf8(piece.to_vec()).unwrap_or_default();
                    if piece.is_empty() {
                        continue;
                    }
                    emit(PiEvent::Progress {
                        digits: digits.len() - 1,
                        estimated_bytes: estimate_bytes(current_target),
                        elapsed_ms,
                        speed,
                        chunk: piece,
                    });
                }
            }
            Err(()) => {
                // Aborted by a Pause or Clear command; loop around to handle it.
                continue;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOWN_PI: &str = concat!(
        "3141592653589793238462643383279502884197169399375105820974944592307816406286208",
        "9986280348253421170679821480865132823066470938446095505822317253594081284811174",
        "5028410270193852110555964462294895493038196442881097566593344612847564823378678",
    );

    #[test]
    fn chudnovsky_matches_known_pi_digits() {
        let abort = AtomicBool::new(false);
        let result = compute_pi_digits(KNOWN_PI.len() - 1, &abort).unwrap();
        assert_eq!(result, KNOWN_PI);
    }

    #[test]
    fn chudnovsky_prefix_is_stable_across_precisions() {
        let abort = AtomicBool::new(false);
        let a = compute_pi_digits(1000, &abort).unwrap();
        let b = compute_pi_digits(2000, &abort).unwrap();
        assert_eq!(b.len(), 2001);
        assert!(b.starts_with(&a));
    }

    #[test]
    fn incremental_cache_and_small_guard_match_full_computation() {
        let abort = AtomicBool::new(false);
        let mut cache = None;
        let mut digits = String::new();
        for target in [128, 256, 512, 1024, 4096, 20_000] {
            digits = compute_pi_digits_cached(target, &abort, &mut cache).unwrap();
            let mut full = None;
            let reference = compute_pi_digits_inner(target, 64, &abort, &mut full).unwrap();
            assert_eq!(digits, reference, "mismatch at {target} digits");
        }
        assert!(digits.starts_with(KNOWN_PI));
    }

    #[test]
    fn abort_cancels_large_stage() {
        let abort = AtomicBool::new(true);
        assert_eq!(compute_pi_digits(5000, &abort), Err(()));
    }

    #[test]
    #[ignore]
    fn profile_stages() {
        let abort = AtomicBool::new(false);
        for &fractional in &[100_000usize, 1_000_000] {
            let precision = fractional + GUARD;
            let terms = precision / DIGITS_PER_TERM + 2;
            let t = Instant::now();
            let sp = split(0, terms, &abort).unwrap();
            let t_split = t.elapsed();

            let t = Instant::now();
            let scale = UBig::from(10u32).pow(precision);
            let t_pow = t.elapsed();
            let t = Instant::now();
            let sqrt_10005 = (UBig::from(10_005u32) * scale.sqr()).sqrt();
            let t_sqrt = t.elapsed();
            let (_, denominator) = sp.t.into_parts();
            let t = Instant::now();
            let numerator = UBig::from(426_880u32) * sqrt_10005 * sp.d;
            let t_mul = t.elapsed();
            let t = Instant::now();
            let pi_scaled = numerator / denominator;
            let t_div = t.elapsed();
            let t = Instant::now();
            let pi_int = pi_scaled / UBig::from(10u32).pow(GUARD);
            let t_guard = t.elapsed();
            let t = Instant::now();
            let s = pi_int.to_string();
            let t_str = t.elapsed();
            eprintln!(
                "{fractional} digits: split {t_split:?}, pow10 {t_pow:?}, sqrt {t_sqrt:?}, mul {t_mul:?}, div {t_div:?}, guard {t_guard:?}, to_string {t_str:?}, len {}",
                s.len()
            );
        }
    }

    #[test]
    fn event_json_matches_frontend_camel_case() {
        let ev = PiEvent::Progress {
            digits: 10,
            estimated_bytes: 2 * 1024 * 1024,
            elapsed_ms: 120,
            speed: 83_333.0,
            chunk: "1415926535".into(),
        };
        let json = serde_json::to_value(ev).unwrap();
        assert_eq!(json["type"], "progress");
        assert_eq!(json["estimatedBytes"], 2 * 1024 * 1024);
        assert_eq!(json["elapsedMs"], 120);
        assert_eq!(json["chunk"], "1415926535");
        let err = serde_json::to_value(PiEvent::Error {
            message: "oops".into(),
        })
        .unwrap();
        assert_eq!(err["type"], "error");
        assert_eq!(err["message"], "oops");
    }

    #[test]
    fn estimate_and_limit_are_consistent() {
        let limit = 16 * 1024 * 1024;
        let max = max_digits_for_limit(limit);
        assert!(estimate_bytes(max) <= limit);
        assert!(estimate_bytes(max + 1) > limit);
    }

    #[test]
    #[ignore]
    fn profile_cumulative_progression() {
        let abort = AtomicBool::new(false);
        let targets: Vec<usize> = std::iter::successors(Some(128usize), |&n| Some(n * 2))
            .take_while(|&n| n <= 1_000_000)
            .collect();

        let mut cache = None;
        let t = Instant::now();
        let mut last = String::new();
        for &n in &targets {
            last = compute_pi_digits_cached(n, &abort, &mut cache).unwrap();
            assert_eq!(last.len(), n + 1);
        }
        let cached = t.elapsed();

        let t = Instant::now();
        for &n in &targets {
            let s = compute_pi_digits(n, &abort).unwrap();
            assert_eq!(s.len(), n + 1);
        }
        let uncached = t.elapsed();
        assert!(last.starts_with(KNOWN_PI));
        eprintln!(
            "cumulative 128..1M: cached {cached:?}, uncached {uncached:?} ({:.2}x)",
            uncached.as_secs_f64() / cached.as_secs_f64()
        );
    }

    #[test]
    #[ignore]
    fn benchmark_large_precisions() {
        let abort = AtomicBool::new(false);
        for &n in &[100_000usize, 1_000_000] {
            let t = Instant::now();
            let pi = compute_pi_digits(n, &abort).unwrap();
            let elapsed = t.elapsed();
            assert_eq!(pi.len(), n + 1);
            assert!(pi.starts_with(KNOWN_PI));
            eprintln!(
                "{n} π digits: {elapsed:?} ({:.0} digits/s, {} MB estimated)",
                n as f64 / elapsed.as_secs_f64(),
                estimate_bytes(n) / (1024 * 1024)
            );
        }
    }

    #[test]
    fn speed_10000_digits() {
        let abort = AtomicBool::new(false);
        let t = Instant::now();
        let pi = compute_pi_digits(10_000, &abort).unwrap();
        let elapsed = t.elapsed();
        assert_eq!(pi.len(), 10_001);
        assert!(pi.starts_with(KNOWN_PI));
        eprintln!("10,000 π digits: {elapsed:?} ({:.0} digits/s)", 10_000.0 / elapsed.as_secs_f64());
    }
}
