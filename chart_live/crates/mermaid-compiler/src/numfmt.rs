// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Compact, `libm`-free and `flt2dec`/`dec2flt`-free numeric & XML helpers.
//!
//! Keeps WebAssembly builds tiny without sacrificing IEEE-754 rounding or SVG
//! byte-for-byte determinism.

use std::fmt;

const FRAC_2_PI: f64 = std::f64::consts::FRAC_2_PI;
const PIO2_HI: f64 = std::f64::consts::FRAC_PI_2; // 0x3ff921fb54442d18
const PIO2_LO: f64 = 6.123_233_995_736_766e-17; // 0x3c91a62633145c07

/// Exact IEEE-754 round-half-away-from-zero (`f64::round` without `libm`).
/// Uses `trunc`, `abs`, and `copysign`, which compile to single-byte Wasm opcodes.
#[inline]
pub fn round_half_away(v: f64) -> f64 {
    if !v.is_finite() {
        return v;
    }
    let t = v.trunc();
    if (v - t).abs() >= 0.5 {
        t + 1.0_f64.copysign(v)
    } else {
        t
    }
}

/// Largest integer power of 10 `<= v` for finite `v > 0.0` (replaces
/// `10f64.powf(v.log10().floor())`).
#[inline]
pub fn pow10_floor(v: f64) -> f64 {
    if !(v.is_finite() && v > 0.0) {
        return 1.0;
    }
    let mut mag = 1.0_f64;
    if v >= 1.0 {
        while mag * 10.0 <= v && mag < 1e300 {
            mag *= 10.0;
        }
    } else {
        while mag > v && mag > 1e-300 {
            mag *= 0.1;
        }
        // Guard against binary 0.1 drift overshooting `v`.
        if mag > v {
            mag *= 0.1;
        }
    }
    mag
}

#[inline]
fn sin_kernel(x: f64) -> f64 {
    let x2 = x * x;
    let mut p = -1.0 / 1_307_674_368_000.0;
    p = p * x2 + 1.0 / 6_227_020_800.0;
    p = p * x2 - 1.0 / 39_916_800.0;
    p = p * x2 + 1.0 / 362_880.0;
    p = p * x2 - 1.0 / 5_040.0;
    p = p * x2 + 1.0 / 120.0;
    p = p * x2 - 1.0 / 6.0;
    x + x * x2 * p
}

#[inline]
fn cos_kernel(x: f64) -> f64 {
    let x2 = x * x;
    let mut p = -1.0 / 87_178_291_200.0;
    p = p * x2 + 1.0 / 479_001_600.0;
    p = p * x2 - 1.0 / 3_628_800.0;
    p = p * x2 + 1.0 / 40_320.0;
    p = p * x2 - 1.0 / 720.0;
    p = p * x2 + 1.0 / 24.0;
    1.0 - 0.5 * x2 + x2 * x2 * p
}

/// Simultaneous `(sin(angle), cos(angle))` accurate to `< 3e-15` without `libm`.
#[inline]
pub fn sin_cos(angle: f64) -> (f64, f64) {
    if !angle.is_finite() {
        return (0.0, 1.0);
    }
    let kf = (angle * FRAC_2_PI).round_ties_even();
    let r = (angle - kf * PIO2_HI) - kf * PIO2_LO;
    let s = sin_kernel(r);
    let c = cos_kernel(r);
    match (kf as i64) & 3 {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

#[inline]
pub fn sin_f64(angle: f64) -> f64 {
    sin_cos(angle).0
}

#[inline]
pub fn cos_f64(angle: f64) -> f64 {
    sin_cos(angle).1
}

/// Formats `n` into the end of `buf` and returns the UTF-8 slice.
#[inline]
fn u64_to_buf(mut n: u64, buf: &mut [u8; 32]) -> &str {
    let mut i = buf.len();
    if n == 0 {
        i -= 1;
        buf[i] = b'0';
    } else {
        while n > 0 {
            i -= 1;
            buf[i] = b'0' + (n % 10) as u8;
            n /= 10;
        }
    }
    std::str::from_utf8(&buf[i..]).unwrap_or("0")
}

/// Appends decimal `n` to `out`.
#[inline]
pub fn push_u64(out: &mut String, n: u64) {
    let mut buf = [0u8; 32];
    out.push_str(u64_to_buf(n, &mut buf));
}

/// Exact IEEE-754 round-ties-to-even fixed-point formatter for `dec` in `0..=2`.
/// Matches `format!("{val:.dec$}")` bit-for-bit without pulling in `core::num::flt2dec`.
fn fixed_to_buf(val: f64, dec: u8, buf: &mut [u8; 32]) -> &str {
    if val.is_nan() {
        return "NaN";
    }
    if val.is_infinite() {
        return if val.is_sign_negative() { "-inf" } else { "inf" };
    }
    let bits = val.to_bits();
    let neg = (bits >> 63) != 0;
    let exp = ((bits >> 52) & 0x7ff) as i32;
    let mant = bits & ((1u64 << 52) - 1);
    let scale: u64 = match dec {
        0 => 1,
        1 => 10,
        _ => 100,
    };

    let rounded: u64 = if exp == 0 {
        0
    } else {
        let m = (1u64 << 52) | mant;
        let p = exp - 1075;
        if p >= 0 {
            let p_u = p as u32;
            if p_u > 38 {
                let clamped = val.abs().min(1e15) as u64;
                clamped.saturating_mul(scale)
            } else {
                (m << p_u).saturating_mul(scale)
            }
        } else {
            let k = (-p) as u32;
            if k >= 61 {
                0
            } else {
                // m < 2^53 and scale <= 100 < 2^7 => m * scale < 2^60, fits in u64.
                let n = m * scale;
                let q = n >> k;
                let h = 1u64 << (k - 1);
                let r = n & ((1u64 << k) - 1);
                if r > h || (r == h && (q & 1) == 1) {
                    q + 1
                } else {
                    q
                }
            }
        }
    };

    let mut i = buf.len();
    let mut rem = rounded;
    for _ in 0..dec {
        i -= 1;
        buf[i] = b'0' + (rem % 10) as u8;
        rem /= 10;
    }
    if dec > 0 {
        i -= 1;
        buf[i] = b'.';
    }
    if rem == 0 {
        i -= 1;
        buf[i] = b'0';
    } else {
        while rem > 0 {
            i -= 1;
            buf[i] = b'0' + (rem % 10) as u8;
            rem /= 10;
        }
    }
    if neg {
        i -= 1;
        buf[i] = b'-';
    }
    std::str::from_utf8(&buf[i..]).unwrap_or("0")
}

#[inline]
pub fn push_f0(out: &mut String, val: f64) {
    let mut buf = [0u8; 32];
    out.push_str(fixed_to_buf(val, 0, &mut buf));
}

#[inline]
pub fn push_f1(out: &mut String, val: f64) {
    let mut buf = [0u8; 32];
    out.push_str(fixed_to_buf(val, 1, &mut buf));
}

#[inline]
pub fn push_f2(out: &mut String, val: f64) {
    let mut buf = [0u8; 32];
    out.push_str(fixed_to_buf(val, 2, &mut buf));
}

/// Appends finite `val` with at most 2 decimals (`12`, `12.5`, `12.35`), normalizing `-0` and
/// non-finite values to `0`.
#[inline]
pub fn push_trimmed_f2(out: &mut String, val: f64) {
    if !val.is_finite() {
        out.push('0');
        return;
    }
    let mut buf = [0u8; 32];
    let s = fixed_to_buf(val, 2, &mut buf);
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" || trimmed.is_empty() {
        out.push('0');
    } else {
        out.push_str(trimmed);
    }
}

#[inline]
pub fn fmt_trimmed_f2(val: f64) -> String {
    let mut out = String::with_capacity(12);
    push_trimmed_f2(&mut out, val);
    out
}

/// Zero-`flt2dec` `Display` wrapper equivalent to `{:.0}`.
#[derive(Clone, Copy)]
pub struct F0(pub f64);

impl fmt::Display for F0 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut buf = [0u8; 32];
        f.write_str(fixed_to_buf(self.0, 0, &mut buf))
    }
}

/// Zero-`flt2dec` `Display` wrapper equivalent to `{:.1}`.
#[derive(Clone, Copy)]
pub struct F1(pub f64);

impl fmt::Display for F1 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut buf = [0u8; 32];
        f.write_str(fixed_to_buf(self.0, 1, &mut buf))
    }
}

/// Zero-`flt2dec` `Display` wrapper equivalent to `{:.2}`.
#[derive(Clone, Copy)]
pub struct F2(pub f64);

impl fmt::Display for F2 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut buf = [0u8; 32];
        f.write_str(fixed_to_buf(self.0, 2, &mut buf))
    }
}

/// Appends XML-escaped `s` directly into `out` without allocating an intermediate `String`.
#[inline]
pub fn push_xml_escaped(out: &mut String, s: &str) {
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
}

const POW10_TABLE: [f64; 23] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
    1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
];

/// Parses an ASCII floating-point literal (`"12"`, `"-3.5"`, `"1.25e4"`) without pulling in
/// `core::num::dec2flt`.
pub fn parse_f64(raw: &str) -> Option<f64> {
    let bytes = raw.trim().as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut i = 0;
    let mut neg = false;
    if bytes[i] == b'-' {
        neg = true;
        i += 1;
    } else if bytes[i] == b'+' {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }

    let mut mant: u64 = 0;
    let mut sig_digits: u32 = 0;
    let mut any_digits = false;
    let mut exp10: i32 = 0;

    while i < bytes.len() && bytes[i].is_ascii_digit() {
        any_digits = true;
        let d = (bytes[i] - b'0') as u64;
        if mant != 0 || d != 0 {
            if sig_digits < 19 {
                mant = mant * 10 + d;
                sig_digits += 1;
            } else {
                exp10 = exp10.saturating_add(1);
            }
        }
        i += 1;
    }

    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            any_digits = true;
            let d = (bytes[i] - b'0') as u64;
            if mant != 0 || d != 0 {
                if sig_digits < 19 {
                    mant = mant * 10 + d;
                    sig_digits += 1;
                    exp10 = exp10.saturating_sub(1);
                }
            } else {
                exp10 = exp10.saturating_sub(1);
            }
            i += 1;
        }
    }

    if !any_digits {
        return None;
    }

    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        i += 1;
        if i >= bytes.len() {
            return None;
        }
        let mut exp_neg = false;
        if bytes[i] == b'-' {
            exp_neg = true;
            i += 1;
        } else if bytes[i] == b'+' {
            i += 1;
        }
        if i >= bytes.len() || !bytes[i].is_ascii_digit() {
            return None;
        }
        let mut e_val: i32 = 0;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            e_val = e_val.saturating_mul(10).saturating_add((bytes[i] - b'0') as i32);
            i += 1;
        }
        exp10 = if exp_neg { exp10.saturating_sub(e_val) } else { exp10.saturating_add(e_val) };
    }

    if i != bytes.len() {
        return None;
    }

    if mant == 0 {
        return Some(if neg { -0.0 } else { 0.0 });
    }

    let mut val = mant as f64;
    let mut e = exp10;
    if e > 308 {
        return None;
    }
    if e < -340 {
        return Some(if neg { -0.0 } else { 0.0 });
    }
    while e > 0 {
        let step = (e as usize).min(22);
        val *= POW10_TABLE[step];
        e -= step as i32;
    }
    while e < 0 {
        let step = ((-e) as usize).min(22);
        val /= POW10_TABLE[step];
        e += step as i32;
    }
    if !val.is_finite() {
        return None;
    }
    Some(if neg { -val } else { val })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_matches_std_dragon_rounding() {
        for &v in &[
            0.0, -0.0, -0.001, 0.15, 0.25, 0.35, 1.25, 1.35, 12.345, 99.95, 99.995, -42.5, 12345.67,
        ] {
            assert_eq!(format!("{}", F0(v)), format!("{v:.0}"), "F0({v})");
            assert_eq!(format!("{}", F1(v)), format!("{v:.1}"), "F1({v})");
            assert_eq!(format!("{}", F2(v)), format!("{v:.2}"), "F2({v})");
        }
        assert_eq!(fmt_trimmed_f2(12.0), "12");
        assert_eq!(fmt_trimmed_f2(12.345), "12.35");
        assert_eq!(fmt_trimmed_f2(-0.001), "0");
        assert_eq!(fmt_trimmed_f2(f64::NAN), "0");
    }

    #[test]
    fn trig_and_round_and_parse_are_accurate() {
        for k in -200..=200 {
            let a = (k as f64) * 0.07;
            let (s, c) = sin_cos(a);
            assert!((s - a.sin()).abs() < 1e-14, "sin({a})");
            assert!((c - a.cos()).abs() < 1e-14, "cos({a})");
        }
        assert_eq!(round_half_away(0.49999999999999994), 0.0);
        assert_eq!(round_half_away(0.5), 1.0);
        assert_eq!(round_half_away(-0.5), -1.0);
        assert_eq!(round_half_away(127.5), 128.0);
        assert_eq!(round_half_away(-127.5), -128.0);
        assert_eq!(round_half_away(127.49), 127.0);
        assert_eq!(parse_f64("  -12.345 "), Some(-12.345));
        assert_eq!(parse_f64("1.5e3"), Some(1500.0));
        assert_eq!(parse_f64("abc"), None);
    }
}
