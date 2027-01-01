use dashu::base::{DivRem, SquareRoot, UnsignedAbs};
use dashu::integer::{fast_div::ConstDivisor, IBig, UBig};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

const C3_OVER_24: u64 = 10_939_058_860_032_000;
const GUARD: usize = 16;

struct Split {
    p: IBig,
    d: UBig,
    t: IBig,
}

fn split_merge(left: Split, right: Split) -> Split {
    let p = &left.p * &right.p;
    let mut t = left.t * &right.d;
    t += &left.p * right.t;
    let d = left.d * right.d;
    Split { p, d, t }
}

fn split_par(a: usize, b: usize, leaf: usize, pm: usize, abort: &AtomicBool) -> Result<Split, ()> {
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
            || split_par(a, m, leaf, pm, abort),
            || split_par(m, b, leaf, pm, abort),
        )
    } else {
        (
            split_par(a, m, leaf, pm, abort),
            split_par(m, b, leaf, pm, abort),
        )
    };
    let (left, right) = (left?, right?);
    if b - a >= pm {
        let (p, d) = rayon::join(|| &left.p * &right.p, || &left.d * &right.d);
        let (t1, t2) = rayon::join(|| &left.t * &right.d, || &left.p * &right.t);
        let mut t = t1;
        t += t2;
        Ok(Split { p, d, t })
    } else {
        Ok(split_merge(left, right))
    }
}

enum Divisor {
    Plain(UBig),
    Prepared(ConstDivisor),
}
impl Divisor {
    fn div_rem(&self, x: UBig) -> (UBig, UBig) {
        match self {
            Divisor::Plain(d) => x.div_rem(d),
            Divisor::Prepared(d) => x.div_rem(d),
        }
    }
}

fn fmt_div(x: UBig, n: usize, divs: &HashMap<usize, Divisor>, out: &mut [u8], leaf: usize) {
    if n <= leaf {
        let s = x.to_string();
        let b = s.as_bytes();
        let pad = n.saturating_sub(b.len());
        out[..pad].fill(b'0');
        let copy = (n - pad).min(b.len());
        out[pad..pad + copy].copy_from_slice(&b[b.len() - copy..]);
        return;
    }
    let right_n = n / 2;
    let left_n = n - right_n;
    let (q, r) = divs[&right_n].div_rem(x);
    let (lb, rb) = out.split_at_mut(left_n);
    rayon::join(
        || fmt_div(q, left_n, divs, lb, leaf),
        || fmt_div(r, right_n, divs, rb, leaf),
    );
}

fn to_decimal(
    x: &UBig,
    n: usize,
    leaf: usize,
    prep_mode: u32,
) -> (String, std::time::Duration, std::time::Duration) {
    let t0 = Instant::now();
    let mut sizes = Vec::new();
    fn collect(n: usize, leaf: usize, out: &mut Vec<usize>) {
        if n <= leaf {
            return;
        }
        let r = n / 2;
        out.push(r);
        collect(n - r, leaf, out);
        collect(r, leaf, out);
    }
    collect(n, leaf, &mut sizes);
    sizes.sort_unstable();
    sizes.dedup();
    // count occurrences (node counts) per size
    let mut all_sizes = Vec::new();
    collect(n, leaf, &mut all_sizes);
    let divs_map: HashMap<usize, Divisor> = {
        let mode = prep_mode;
        let all = &all_sizes;
        let pairs: Vec<(usize, Divisor)> = sizes
            .iter()
            .map(|&k| {
                let count = all.iter().filter(|&&c| c == k).count();
                let use_prep = match mode {
                    0 => false,      // all plain UBig
                    1 => count >= 8, // prepare reciprocal when >=8 nodes share this divisor
                    2 => true,       // all prepared
                    _ => count >= 32,
                };
                let p = UBig::from(10u32).pow(k);
                let d = if use_prep {
                    Divisor::Prepared(ConstDivisor::new_with_reciprocal(p))
                } else {
                    Divisor::Plain(p)
                };
                (k, d)
            })
            .collect();
        pairs.into_iter().collect()
    };
    let t1 = Instant::now();
    let mut buf = vec![0u8; n];
    fmt_div(x.clone(), n, &divs_map, &mut buf, leaf);
    let t2 = Instant::now();
    (String::from_utf8(buf).unwrap(), t1 - t0, t2 - t1)
}

fn rss_mb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
        })
        .unwrap_or(0)
        / 1024
}

fn main() {
    let abort = AtomicBool::new(false);
    eprintln!("rayon threads = {}", rayon::current_num_threads());
    for &n in &[1_000_000usize, 4_000_000, 16_000_000] {
        let precision = n + GUARD;
        let t_all = Instant::now();
        let t = Instant::now();
        let sp = split_par(0, precision / 14 + 2, 128, 4096, &abort).unwrap();
        let t_split = t.elapsed();

        let t = Instant::now();
        let scale = UBig::from(10u32).pow(precision);
        let t_pow = t.elapsed();

        let t = Instant::now();
        let sqrt_10005 = (10_005u32 * scale.sqr()).sqrt();
        let t_sqrt = t.elapsed();
        drop(scale);

        let t = Instant::now();
        let sqrt_c = sqrt_10005 * 426_880u32;
        let numerator = sqrt_c * &sp.d;
        let denominator = (&sp.t).unsigned_abs();
        let t_mul = t.elapsed();
        let denom_bits = dashu::base::BitTest::bit_len(&denominator);

        let t = Instant::now();
        let pi_scaled_reg = &numerator / &denominator;
        let t_div_reg = t.elapsed();
        drop(pi_scaled_reg);

        let t = Instant::now();
        let bar_div = ConstDivisor::new_with_reciprocal(denominator.clone());
        let t_barprep = t.elapsed();

        let t = Instant::now();
        let pi_scaled = &numerator / &bar_div;
        let t_div_bar = t.elapsed();
        drop(numerator);
        drop(bar_div);
        drop(denominator);
        drop(sp);

        let t = Instant::now();
        let pi_int = pi_scaled / UBig::from(10u32).pow(GUARD);
        let t_guard = t.elapsed();

        let s_ref = pi_int.to_string(); // also warms nothing; used for exactness check
        let mut res = Vec::new();
        for &(leaf, mode) in &[
            (2048usize, 0u32),
            (2048, 1),
            (2048, 3),
            (4096, 1),
            (1024, 1),
        ] {
            let (s, tp, tr) = to_decimal(&pi_int, n + 1, leaf, mode);
            assert_eq!(s, s_ref, "mismatch leaf={leaf} mode={mode}");
            res.push(format!("(l={leaf},m={mode}): prep {tp:?} rec {tr:?}"));
        }
        eprintln!(
            "n={n} (denom_bits={denom_bits}): split {t_split:?}, pow10 {t_pow:?}, sqrt {t_sqrt:?}, mul {t_mul:?}, div_reg {t_div_reg:?}, barprep {t_barprep:?} div_bar {t_div_bar:?}, guard {t_guard:?}, total(split..guard) {:?}",
            t_all.elapsed()
        );
        for line in res {
            eprintln!("   fmt {line}");
        }
        drop(pi_int);
        drop(s_ref);
        eprintln!("   RSS now {} MB", rss_mb());
    }
}
