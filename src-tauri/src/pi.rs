//! High-speed arbitrary-precision π computation.
//!
//! Algorithm: **Chudnovsky formula + binary splitting** evaluated with
//! `dashu`'s arbitrary-precision integers (NTT / FFT multiplication enabled via
//! the `fma-ntt` feature). Complexity is roughly O(n log² n) instead of the
//! O(n²)–O(n³) behaviour of the unbounded Spigot algorithm.
//!
//! All arithmetic is exact integer arithmetic; 16 guard decimal digits plus
//! exact integer square root guarantee that every emitted decimal digit is the
//! true digit of π (verified against known digits in the unit tests).
//!
//! A background worker grows precision geometrically (128 → 256 → 512 → …),
//! streams newly confirmed digits to the UI, supports instant pause/resume
//! without losing progress, and saves to the executable's directory on clear,
//! memory limit, low system memory or window close.

use chrono::Local;
use dashu::base::{DivRem, SquareRoot, UnsignedAbs};
use dashu::integer::{IBig, UBig};
use serde::Serialize;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::Emitter;

use crate::memory::{effective_available_bytes, low_memory_threshold, system_memory};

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
const SPLIT_PARALLEL_THRESHOLD: usize = 128;
const MERGE_PARALLEL_THRESHOLD: usize = 8192;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerCommand {
    Pause,
    Resume,
    /// Save current progress, free all big integers and terminate the worker.
    Clear,
}

#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum PiEvent {
    /// Emitted at stage completion (and occasional heartbeats) with a bounded
    /// preview only. The frontend must never rely on receiving every digit chunk.
    Progress {
        digits: usize,
        estimated_bytes: u64,
        elapsed_ms: u64,
        speed: f64,
        /// First digits including the leading "3." (bounded).
        head: String,
        /// Last fractional digits preview (bounded, may be empty on heartbeat).
        chunk: String,
    },
    Paused {
        digits: usize,
        estimated_bytes: u64,
        elapsed_ms: u64,
    },
    /// Auto-stop (memory limit / low memory / panic recovery): digits remain on
    /// screen, file was saved (or attempted).
    Stopped {
        digits: usize,
        path: Option<String>,
        reason_code: &'static str,
        reason: &'static str,
    },
    /// Explicit clear finished (memory released). Frontend resets to idle.
    Cleared {
        path: Option<String>,
        error: Option<String>,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryPolicy {
    Limited { limit_bytes: u64 },
    Unlimited,
}

/// Conservative estimate of peak memory needed to compute `fractional` digits
/// with Chudnovsky binary splitting (including NTT temporaries, sqrt/division
/// scratch, Barrett reciprocal, and the final decimal string).
///
/// Benchmarked clean peak RSS (Linux x86_64, release, 8-core) is roughly
/// 27–32 bytes/decimal digit at 16M digits; we budget 40 B/digit + 64 MiB
/// headroom to stay safe across allocators/platforms without being absurdly
/// conservative like the old 64 B/digit + 32 MiB.
pub fn estimate_bytes(fractional: usize) -> u64 {
    let digits = (fractional as u64).saturating_add(GUARD as u64);
    digits.saturating_mul(40).saturating_add(64 * 1024 * 1024)
}

/// Largest fractional digit count whose estimated memory fits in `limit_bytes`.
pub fn max_digits_for_limit(limit_bytes: u64) -> usize {
    let overhead = 64 * 1024 * 1024u64;
    if limit_bytes <= overhead {
        return 0;
    }
    ((limit_bytes - overhead) / 40).saturating_sub(GUARD as u64) as usize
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
        let k = a as u128;
        let p = -IBig::from((6 * k - 5) * (2 * k - 1) * (6 * k - 1));
        let d = UBig::from(C3_OVER_24 as u128 * k * k * k);
        let q = IBig::from(13_591_409u128 + 545_140_134u128 * k);
        let t = q * &p;
        return Ok(Split { p, d, t });
    }
    let m = (a + b) / 2;
    // Parallel recursion for large ranges; leaf threshold 128 keeps tasks chunky.
    let (left, right) = if b - a >= SPLIT_PARALLEL_THRESHOLD {
        rayon::join(|| split(a, m, abort), || split(m, b, abort))
    } else {
        (split(a, m, abort), split(m, b, abort))
    };
    let left = left?;
    let right = right?;
    // At this size the four independent products are large enough to keep the
    // worker pool busy; benchmarking showed this beats serial two-phase merges.
    if b - a >= MERGE_PARALLEL_THRESHOLD {
        let ((p, d), (t1, t2)) = rayon::join(
            || rayon::join(|| &left.p * &right.p, || &left.d * &right.d),
            || rayon::join(|| &left.t * &right.d, || &left.p * &right.t),
        );
        let mut t = t1;
        t += t2;
        Ok(Split { p, d, t })
    } else {
        Ok(split_merge(left, right))
    }
}

#[cfg(test)]
pub fn compute_pi_digits(fractional: usize, abort: &AtomicBool) -> Result<String, ()> {
    let mut cache = None;
    compute_pi_digits_inner(fractional, GUARD, abort, &mut cache)
}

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
    if abort.load(Ordering::Relaxed) {
        return Err(());
    }
    let precision = fractional + guard;
    let terms = precision / DIGITS_PER_TERM + 2;
    let sp = match cache.as_ref().map(|c| c.terms) {
        Some(old_terms) if old_terms <= terms => {
            if old_terms == terms {
                let old = cache.take().expect("cache present");
                let sp = old.sp;
                let digits = compute_from_split(&sp, precision, guard, abort)?;
                *cache = Some(SplitCache { terms, sp });
                return Ok(digits);
            }
            let tail = split(old_terms, terms, abort)?;
            if abort.load(Ordering::Relaxed) {
                return Err(());
            }
            let old = cache.take().expect("cache present");
            split_merge(old.sp, tail)
        }
        _ => split(0, terms, abort)?,
    };
    if abort.load(Ordering::Relaxed) {
        return Err(());
    }
    let result = compute_from_split(&sp, precision, guard, abort)?;
    *cache = Some(SplitCache { terms, sp });
    Ok(result)
}

fn compute_from_split(
    sp: &Split,
    precision: usize,
    guard: usize,
    abort: &AtomicBool,
) -> Result<String, ()> {
    let scale = UBig::from(10u32).pow(precision);
    if abort.load(Ordering::Relaxed) {
        return Err(());
    }
    let mut radicand = scale.sqr();
    drop(scale);
    radicand *= 10_005u32;
    let sqrt_10005 = radicand.sqrt();
    drop(radicand);
    if abort.load(Ordering::Relaxed) {
        return Err(());
    }

    let denominator = (&sp.t).unsigned_abs();
    let (sqrt_c, bar_div) = rayon::join(
        || sqrt_10005 * 426_880u32,
        || dashu::integer::fast_div::ConstDivisor::new_with_reciprocal(denominator),
    );
    if abort.load(Ordering::Relaxed) {
        return Err(());
    }
    let numerator = sqrt_c * &sp.d;
    if abort.load(Ordering::Relaxed) {
        return Err(());
    }
    let pi_scaled = numerator / &bar_div;
    drop(bar_div);
    if abort.load(Ordering::Relaxed) {
        return Err(());
    }
    let pi_int = if guard == 0 {
        pi_scaled
    } else {
        pi_scaled / UBig::from(10u32).pow(guard)
    };
    if abort.load(Ordering::Relaxed) {
        return Err(());
    }
    to_decimal_string_parallel(&pi_int, precision - guard + 1, abort)
}

fn collect_decimal_sizes(n: usize, leaf: usize, out: &mut Vec<usize>) {
    if n <= leaf {
        return;
    }
    let r = n / 2;
    out.push(r);
    collect_decimal_sizes(n - r, leaf, out);
    collect_decimal_sizes(r, leaf, out);
}

fn build_const_divs(
    sizes: &[usize],
    out: &mut Vec<(usize, dashu::integer::fast_div::ConstDivisor)>,
) {
    use dashu::integer::fast_div::ConstDivisor;
    if sizes.is_empty() {
        return;
    }
    if sizes.len() == 1 {
        let k = sizes[0];
        out.push((
            k,
            ConstDivisor::new_with_reciprocal(UBig::from(10u32).pow(k)),
        ));
        return;
    }
    let m = sizes.len() / 2;
    let (mut a, mut b) = rayon::join(
        || {
            let mut v = Vec::new();
            build_const_divs(&sizes[..m], &mut v);
            v
        },
        || {
            let mut v = Vec::new();
            build_const_divs(&sizes[m..], &mut v);
            v
        },
    );
    a.append(&mut b);
    *out = a;
}

fn fmt_decimal_parallel(
    x: UBig,
    n: usize,
    divs: &std::collections::HashMap<usize, dashu::integer::fast_div::ConstDivisor>,
    out: &mut [u8],
    leaf: usize,
    abort: &AtomicBool,
) -> Result<(), ()> {
    if abort.load(Ordering::Relaxed) {
        return Err(());
    }
    if n <= leaf {
        let s = x.to_string();
        let bytes = s.as_bytes();
        let pad = n.saturating_sub(bytes.len());
        out[..pad].fill(b'0');
        let copy = (n - pad).min(bytes.len());
        out[pad..pad + copy].copy_from_slice(&bytes[bytes.len() - copy..]);
        return Ok(());
    }
    let right_n = n / 2;
    let left_n = n - right_n;
    let (q, r) = x.div_rem(&divs[&right_n]);
    let (left_buf, right_buf) = out.split_at_mut(left_n);
    let (ra, rb) = rayon::join(
        || fmt_decimal_parallel(q, left_n, divs, left_buf, leaf, abort),
        || fmt_decimal_parallel(r, right_n, divs, right_buf, leaf, abort),
    );
    ra?;
    rb
}

fn to_decimal_string_parallel(x: &UBig, n: usize, abort: &AtomicBool) -> Result<String, ()> {
    // Small outputs: serial to_string is already trivial.
    if n <= 4096 {
        let mut s = x.to_string();
        if s.len() < n {
            let mut padded = String::with_capacity(n);
            padded.extend(std::iter::repeat('0').take(n - s.len()));
            padded.push_str(&s);
            s = padded;
        }
        return Ok(s);
    }
    let leaf = 2048usize;
    let mut sizes = Vec::new();
    collect_decimal_sizes(n, leaf, &mut sizes);
    sizes.sort_unstable();
    sizes.dedup();
    if abort.load(Ordering::Relaxed) {
        return Err(());
    }
    let mut pairs = Vec::new();
    build_const_divs(&sizes, &mut pairs);
    let divs: std::collections::HashMap<usize, dashu::integer::fast_div::ConstDivisor> =
        pairs.into_iter().collect();
    if abort.load(Ordering::Relaxed) {
        return Err(());
    }
    let mut buf = vec![0u8; n];
    fmt_decimal_parallel(x.clone(), n, &divs, &mut buf, leaf, abort)?;
    String::from_utf8(buf).map_err(|_| ())
}

/// Directory containing the running executable — the required save location.
pub fn executable_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

pub fn save_digits(digits: &str) -> io::Result<PathBuf> {
    use std::io::Write;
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

    let mut file = fs::File::create(&path)?;
    if let Some(first) = digits.chars().next() {
        let mut buf = [0u8; 4];
        let s = first.encode_utf8(&mut buf);
        file.write_all(s.as_bytes())?;
        file.write_all(b".")?;
        file.write_all(digits[first.len_utf8()..].as_bytes())?;
    }
    file.flush()?;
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

fn target_within_limit(current: usize, cap: usize) -> Option<usize> {
    if current >= cap {
        return None;
    }
    Some(next_target(current).min(cap))
}

pub fn start_worker(
    app: tauri::AppHandle,
    policy: Arc<Mutex<MemoryPolicy>>,
    abort: Arc<AtomicBool>,
    worker_alive: Arc<AtomicBool>,
    cmd_rx: Receiver<WorkerCommand>,
) -> Result<(), String> {
    let alive = worker_alive.clone();
    let abort_for_exit = abort.clone();
    let app_for_exit = app.clone();
    std::thread::Builder::new()
        .name("pi-chudnovsky".into())
        .spawn(move || {
            struct ExitGuard {
                alive: Arc<AtomicBool>,
                abort: Arc<AtomicBool>,
            }
            impl Drop for ExitGuard {
                fn drop(&mut self) {
                    self.abort.store(true, Ordering::SeqCst);
                    self.alive.store(false, Ordering::SeqCst);
                }
            }
            let _guard = ExitGuard {
                alive,
                abort: abort_for_exit,
            };
            let hb_stop = Arc::new(AtomicBool::new(false));
            let hb_digits = Arc::new(std::sync::atomic::AtomicUsize::new(1));
            let hb_busy = Arc::new(AtomicBool::new(false));
            let res = std::thread::scope(|scope| {
                {
                    let stop = hb_stop.clone();
                    let d = hb_digits.clone();
                    let busy = hb_busy.clone();
                    let app_hb = app.clone();
                    scope.spawn(move || {
                        while !stop.load(Ordering::Relaxed) {
                            std::thread::sleep(Duration::from_millis(500));
                            if stop.load(Ordering::Relaxed) {
                                break;
                            }
                            if !busy.load(Ordering::Relaxed) {
                                continue;
                            }
                            let n = d.load(Ordering::Relaxed);
                            let _ = app_hb.emit(
                                "pi-event",
                                PiEvent::Progress {
                                    digits: n.saturating_sub(1),
                                    estimated_bytes: 0, // 0 = heartbeat, keep UI estimate
                                    elapsed_ms: 0,      // 0 = keep UI timer running locally
                                    speed: -1.0,        // sentinel: heartbeat only
                                    head: String::new(),
                                    chunk: String::new(),
                                },
                            );
                            let _ = n;
                        }
                    });
                }
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run_worker(app.clone(), policy, abort, cmd_rx, &hb_digits, &hb_busy)
                }));
                hb_stop.store(true, Ordering::Relaxed);
                r
            });
            if let Err(payload) = res {
                let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                    (*s).to_string()
                } else if let Some(s) = payload.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "panic".to_string()
                };
                let _ = app_for_exit.emit(
                    "pi-event",
                    PiEvent::Error {
                        message: format!("计算线程异常终止：{msg}"),
                    },
                );
            }
        })
        .map(|_| ())
        .map_err(|e| format!("无法启动计算线程：{e}"))
}

fn head_preview(digits: &str) -> String {
    const HEAD_CHARS: usize = 120;
    digits.chars().take(HEAD_CHARS).collect()
}

fn tail_preview(digits: &str) -> String {
    const HEAD_CHARS: usize = 120;
    const TAIL_CHARS: usize = 240;
    let total = digits.chars().count();
    if total <= HEAD_CHARS + TAIL_CHARS {
        return digits.chars().skip(HEAD_CHARS).collect();
    }
    digits.chars().skip(total - TAIL_CHARS).collect()
}

fn run_worker(
    app: tauri::AppHandle,
    policy: Arc<Mutex<MemoryPolicy>>,
    abort: Arc<AtomicBool>,
    cmd_rx: Receiver<WorkerCommand>,
    hb_digits: &std::sync::atomic::AtomicUsize,
    hb_busy: &AtomicBool,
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
            .saturating_sub(
                paused_total.saturating_add(paused_at.map(|t| t.elapsed()).unwrap_or_default()),
            )
            .as_millis() as u64
    };
    let save_best_effort = |digits: &str| -> Option<String> {
        if digits.len() > 1 {
            save_digits(digits).ok().map(|p| path_string(&p))
        } else {
            None
        }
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
                    hb_busy.store(false, Ordering::Relaxed);
                    abort.store(true, Ordering::SeqCst);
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
                    abort.store(false, Ordering::SeqCst);
                }
                WorkerCommand::Clear => {
                    hb_busy.store(false, Ordering::Relaxed);
                    abort.store(true, Ordering::SeqCst);
                    finish_clear(&digits, &emit);
                    return;
                }
                WorkerCommand::Pause => {}
            }
            continue;
        }

        cached_policy = *policy.lock().unwrap_or_else(|e| e.into_inner());
        let current_policy = cached_policy;
        let fractional = digits.len().saturating_sub(1);
        // User limit cap (never usize::MAX, never fractional+1 tiny-step loop).
        let user_cap = match current_policy {
            MemoryPolicy::Limited { limit_bytes } => Some(max_digits_for_limit(limit_bytes)),
            MemoryPolicy::Unlimited => None,
        };

        if last_mem_check.elapsed() >= Duration::from_millis(80) {
            last_mem_check = Instant::now();
            if let Some(mem) = system_memory() {
                let threshold = low_memory_threshold(&mem);
                if effective_available_bytes(&mem) <= threshold {
                    let path = save_best_effort(&digits);
                    emit(PiEvent::Stopped {
                        digits: fractional,
                        path,
                        reason_code: "low_memory",
                        reason: "系统可用内存不足，已自动保存并停止",
                    });
                    return;
                }
            }
        }

        // Hard safety cap from currently available RAM/commit so even Limited or
        // Unlimited cannot drive the process into OS commit exhaustion.
        let mut sys_cap = usize::MAX;
        if let Some(mem) = system_memory() {
            let avail = effective_available_bytes(&mem).saturating_sub(low_memory_threshold(&mem));
            sys_cap = max_digits_for_limit(avail);
        }
        let cap = match user_cap {
            Some(uc) => uc.min(sys_cap),
            None => sys_cap,
        };

        let Some(bounded_target) = target_within_limit(fractional, cap) else {
            let hit_user_limit = user_cap.map(|uc| uc <= sys_cap).unwrap_or(false);
            let path = save_best_effort(&digits);
            emit(PiEvent::Stopped {
                digits: fractional,
                path,
                reason_code: if hit_user_limit {
                    "memory_limit"
                } else {
                    "low_memory"
                },
                reason: if hit_user_limit {
                    "已达到自定义内存上限，已自动保存并停止"
                } else {
                    "系统可用内存不足，已自动保存并停止"
                },
            });
            return;
        };
        let target = bounded_target;

        if abort.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        hb_digits.store(digits.len(), Ordering::Relaxed);
        hb_busy.store(true, Ordering::Relaxed);
        emit(PiEvent::Progress {
            digits: fractional,
            estimated_bytes: estimate_bytes(target),
            elapsed_ms: active_elapsed(paused_total, None),
            speed: -1.0, // computing, no new stage stats yet
            head: head_preview(&digits),
            chunk: tail_preview(&digits),
        });
        let computed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            compute_pi_digits_cached(target, &abort, &mut split_cache)
        }));
        match computed {
            Err(payload) => {
                hb_busy.store(false, Ordering::Relaxed);
                let msg = payload
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "未知内部错误".into());
                let path = save_best_effort(&digits);
                let _ = app.emit(
                    "pi-event",
                    PiEvent::Error {
                        message: format!("计算异常：{msg}"),
                    },
                );
                emit(PiEvent::Stopped {
                    digits: fractional,
                    path,
                    reason_code: "error",
                    reason: "计算出现异常，已保存当前结果并停止",
                });
                return;
            }
            Ok(Ok(new_digits)) => {
                hb_busy.store(false, Ordering::Relaxed);
                if !new_digits.starts_with(&digits) {
                    emit(PiEvent::Error {
                        message: "内部校验失败：新结果前缀与已有结果不一致".into(),
                    });
                    let path = save_best_effort(&digits);
                    emit(PiEvent::Stopped {
                        digits: fractional,
                        path,
                        reason_code: "error",
                        reason: "内部校验失败，已保存当前结果并停止",
                    });
                    return;
                }
                digits = new_digits;
                hb_digits.store(digits.len(), Ordering::Relaxed);
                current_target = target;
                let elapsed_ms = active_elapsed(paused_total, None);
                let speed = if elapsed_ms > 0 {
                    (digits.len().saturating_sub(1)) as f64 / (elapsed_ms as f64 / 1000.0)
                } else {
                    0.0
                };
                emit(PiEvent::Progress {
                    digits: digits.len().saturating_sub(1),
                    estimated_bytes: estimate_bytes(current_target),
                    elapsed_ms,
                    speed,
                    head: head_preview(&digits),
                    chunk: tail_preview(&digits),
                });
            }
            Ok(Err(())) => {
                hb_busy.store(false, Ordering::Relaxed);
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
        for &fractional in &[1_000_000usize, 4_000_000, 16_000_000] {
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
            head: "3.1415926535".into(),
            chunk: "1415926535".into(),
        };
        let json = serde_json::to_value(ev).unwrap();
        assert_eq!(json["type"], "progress");
        assert_eq!(json["estimatedBytes"], 2 * 1024 * 1024);
        assert_eq!(json["elapsedMs"], 120);
        assert_eq!(json["head"], "3.1415926535");
        assert_eq!(json["chunk"], "1415926535");

        let stopped = serde_json::to_value(PiEvent::Stopped {
            digits: 10,
            path: Some("C:/pi.txt".into()),
            reason_code: "memory_limit",
            reason: "limit",
        })
        .unwrap();
        assert_eq!(stopped["type"], "stopped");
        assert_eq!(stopped["reasonCode"], "memory_limit");

        let err = serde_json::to_value(PiEvent::Error {
            message: "oops".into(),
        })
        .unwrap();
        assert_eq!(err["type"], "error");
        assert_eq!(err["message"], "oops");
    }

    #[test]
    fn estimate_and_limit_are_consistent() {
        for limit in [
            64 * 1024 * 1024u64 + 1024 * 1024,
            256 * 1024 * 1024,
            4 * 1024 * 1024 * 1024,
        ] {
            let max = max_digits_for_limit(limit);
            assert!(max > 0);
            assert!(estimate_bytes(max) <= limit);
        }
    }

    #[test]
    fn initial_target_does_not_jump_to_memory_cap() {
        assert_eq!(target_within_limit(0, 100_000_000), Some(128));
        assert_eq!(target_within_limit(128, 100_000_000), Some(256));
        assert_eq!(target_within_limit(128, 200), Some(200));
        assert_eq!(target_within_limit(200, 200), None);
    }

    #[test]
    fn decimal_parallel_matches_serial_at_medium_sizes() {
        let abort = AtomicBool::new(false);
        // Test the parallel formatter directly on non-pi integers of varying sizes,
        // including cases with leading zeros inside chunks and exact power lengths.
        for &n in &[4097usize, 4098, 10_000, 65_537, 131_073] {
            let p = UBig::from(10u32).pow(n);
            for x in [
                (&p / UBig::from(7u32)),
                (&p - UBig::from(1u8)),
                UBig::from(1u8),
            ] {
                let expected = x.to_string();
                let got = to_decimal_string_parallel(&x, expected.len(), &abort).unwrap();
                assert_eq!(got, expected, "mismatch at {n}");
            }
        }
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
        eprintln!(
            "10,000 π digits: {elapsed:?} ({:.0} digits/s)",
            10_000.0 / elapsed.as_secs_f64()
        );
    }

    #[test]
    #[ignore]
    fn diagnose_peak_rss_large_stages() {
        fn hwm_mb() -> u64 {
            std::fs::read_to_string("/proc/self/status")
                .ok()
                .and_then(|s| {
                    s.lines()
                        .find(|l| l.starts_with("VmHWM:"))
                        .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
                })
                .unwrap_or(0)
        }
        let abort = AtomicBool::new(false);
        let mut cache = None;
        for &n in &[1_000_000usize, 2_000_000, 4_000_000, 8_000_000, 16_000_000] {
            let t = Instant::now();
            let r = compute_pi_digits_cached(n, &abort, &mut cache);
            let dt = t.elapsed();
            match r {
                Ok(s) => {
                    assert_eq!(s.len(), n + 1);
                    eprintln!(
                        "n={n}: ok in {dt:?}, VmHWM={} MB, estimate={} MB",
                        hwm_mb() / 1024,
                        estimate_bytes(n) / (1024 * 1024)
                    );
                }
                Err(()) => eprintln!("n={n}: aborted"),
            }
        }
    }

    use dashu::base::DivRem;
    use std::collections::HashMap;

    fn split_v3(
        a: usize,
        b: usize,
        abort: &AtomicBool,
        leaf: usize,
        par_merge: usize,
    ) -> Result<Split, ()> {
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
            let k = a as u128;
            let p = -IBig::from((6 * k - 5) * (2 * k - 1) * (6 * k - 1));
            let d = UBig::from(C3_OVER_24 as u128 * k * k * k);
            let q = IBig::from(13_591_409u128 + 545_140_134u128 * k);
            let t = q * &p;
            return Ok(Split { p, d, t });
        }
        let m = (a + b) / 2;
        let (left, right) = if b - a >= leaf {
            rayon::join(
                || split_v3(a, m, abort, leaf, par_merge),
                || split_v3(m, b, abort, leaf, par_merge),
            )
        } else {
            (
                split_v3(a, m, abort, leaf, par_merge),
                split_v3(m, b, abort, leaf, par_merge),
            )
        };
        let left = left?;
        let right = right?;
        if b - a >= par_merge {
            // Two phases of 2 concurrent multiplications: (p, d) then (t1, t2).
            let ((p, d), (t1, t2)) = rayon::join(
                || rayon::join(|| &left.p * &right.p, || &left.d * &right.d),
                || rayon::join(|| &left.t * &right.d, || &left.p * &right.t),
            );
            let mut t = t1;
            t += t2;
            Ok(Split { p, d, t })
        } else {
            Ok(split_merge(left, right))
        }
    }

    fn fmt_borrow(
        x: &UBig,
        n: usize,
        powers: &HashMap<usize, UBig>,
        out: &mut [u8],
        abort: &AtomicBool,
        leaf: usize,
    ) -> Result<(), ()> {
        if abort.load(Ordering::Relaxed) {
            return Err(());
        }
        if n <= leaf {
            let s = x.to_string();
            let bytes = s.as_bytes();
            let pad = n.saturating_sub(bytes.len());
            out[..pad].fill(b'0');
            let copy = (n - pad).min(bytes.len());
            out[pad..pad + copy].copy_from_slice(&bytes[bytes.len() - copy..]);
            return Ok(());
        }
        let right_n = n / 2;
        let left_n = n - right_n;
        let div = &powers[&right_n];
        let (q, r) = x.div_rem(div);
        let (left_buf, right_buf) = out.split_at_mut(left_n);
        let (ra, rb) = rayon::join(
            || fmt_borrow(&q, left_n, powers, left_buf, abort, leaf),
            || fmt_borrow(&r, right_n, powers, right_buf, abort, leaf),
        );
        ra?;
        rb?;
        Ok(())
    }

    fn pow10_par(k: usize) -> UBig {
        UBig::from(10u32).pow(k)
    }

    fn to_decimal_borrow(
        x: &UBig,
        n: usize,
        cache: &mut HashMap<usize, UBig>,
        abort: &AtomicBool,
        leaf: usize,
    ) -> Result<String, ()> {
        let mut sizes = Vec::new();
        fn collect(n: usize, leaf: usize, sizes: &mut Vec<usize>) {
            if n <= leaf {
                return;
            }
            let r = n / 2;
            sizes.push(r);
            collect(n - r, leaf, sizes);
            collect(r, leaf, sizes);
        }
        collect(n, leaf, &mut sizes);
        sizes.sort_unstable();
        sizes.dedup();
        let missing: Vec<usize> = sizes
            .into_iter()
            .filter(|s| !cache.contains_key(s))
            .collect();
        // Compute powers in parallel batches of 8 to bound memory.
        fn build_powers(sizes: &[usize], out: &mut Vec<(usize, UBig)>) {
            if sizes.is_empty() {
                return;
            }
            if sizes.len() == 1 {
                out.push((sizes[0], pow10_par(sizes[0])));
                return;
            }
            let m = sizes.len() / 2;
            let (mut a, mut b) = rayon::join(
                || {
                    let mut v = Vec::new();
                    build_powers(&sizes[..m], &mut v);
                    v
                },
                || {
                    let mut v = Vec::new();
                    build_powers(&sizes[m..], &mut v);
                    v
                },
            );
            a.append(&mut b);
            *out = a;
        }
        for chunk in missing.chunks(32) {
            let mut computed = Vec::new();
            build_powers(chunk, &mut computed);
            for (k, v) in computed {
                cache.entry(k).or_insert(v);
            }
        }
        if abort.load(Ordering::Relaxed) {
            return Err(());
        }
        let mut buf = vec![0u8; n];
        fmt_borrow(x, n, cache, &mut buf, abort, leaf)?;
        String::from_utf8(buf).map_err(|_| ())
    }

    fn hwm_mb() -> u64 {
        std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find(|l| l.starts_with("VmHWM:"))
                    .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
            })
            .unwrap_or(0)
            / 1024
    }

    #[test]
    #[ignore]
    fn bench_engine_v3() {
        let abort = AtomicBool::new(false);
        for &(leaf, pm) in &[
            (256usize, 8192usize),
            (128, 4096),
            (128, 8192),
            (256, 16384),
        ] {
            let t = Instant::now();
            let sp = split_v3(0, 4_000_000 / 14, &abort, leaf, pm).unwrap();
            eprintln!(
                "4M split_v3 leaf={leaf} pm={pm}: {:?} (HWM {} MB)",
                t.elapsed(),
                hwm_mb()
            );
            drop(sp);
        }
        for &n in &[1_000_000usize, 4_000_000, 16_000_000] {
            let mut powers = HashMap::new();
            let t_all = Instant::now();
            let t = Instant::now();
            let sp = split_v3(0, n / 14 + 2, &abort, 128, 8192).unwrap();
            let t_split = t.elapsed();
            let precision = n + GUARD;
            let t = Instant::now();
            let scale = UBig::from(10u32).pow(precision);
            let sqrt_10005 = (scale.sqr() * 10_005u32).sqrt();
            drop(scale);
            let sqrt_10005 = sqrt_10005 * 426_880u32;
            let t_sqrt = t.elapsed();
            let t = Instant::now();
            let numerator = sqrt_10005 * &sp.d;
            let denominator = (&sp.t).unsigned_abs();
            drop(sp);
            let t_mul = t.elapsed();
            let t = Instant::now();
            let pi_scaled = numerator / denominator;
            let t_div = t.elapsed();
            let t = Instant::now();
            let pi_int = pi_scaled / UBig::from(10u32).pow(GUARD);
            let t_guard = t.elapsed();
            let t = Instant::now();
            let s1 = pi_int.to_string();
            let t_serial = t.elapsed();
            let t = Instant::now();
            let s2 = to_decimal_borrow(&pi_int, n + 1, &mut powers, &abort, 2048).unwrap();
            let t_par = t.elapsed();
            assert_eq!(s1, s2);
            assert!(s2.starts_with(KNOWN_PI));
            eprintln!("n={n}: split {t_split:?}, sqrt {t_sqrt:?}, mul {t_mul:?}, div {t_div:?}, guard {t_guard:?}, serial fmt {t_serial:?}, par fmt {t_par:?}, total(with serial) {:?}, HWM {} MB",
                t_all.elapsed(), hwm_mb());
        }
    }
}
