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

//! Dependency-free, `libm`-free and `flt2dec`/`dec2flt`-free numeric & XML helpers
//! for `chart-live-scene`.

const FRAC_2_PI: f64 = std::f64::consts::FRAC_2_PI;
const PIO2_HI: f64 = std::f64::consts::FRAC_PI_2;
const PIO2_LO: f64 = 6.123_233_995_736_766e-17;

#[inline]
pub(crate) fn round_half_away(v: f64) -> f64 {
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

#[inline]
pub(crate) fn sin_cos(angle: f64) -> (f64, f64) {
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
pub(crate) fn tan_f64(angle: f64) -> f64 {
    let (s, c) = sin_cos(angle);
    if c == 0.0 {
        0.0
    } else {
        s / c
    }
}

#[inline]
fn atan_unit(z: f64) -> f64 {
    let neg = z < 0.0;
    let mut x = z.abs();
    const TAN_PI_12: f64 = 0.267_949_192_431_122_7;
    const SQRT3: f64 = 1.732_050_807_568_877_2;
    const FRAC_PI_6: f64 = 0.523_598_775_598_298_8;
    let shifted = if x > TAN_PI_12 {
        x = (SQRT3 * x - 1.0) / (SQRT3 + x);
        true
    } else {
        false
    };
    let x2 = x * x;
    let mut q = -1.0 / 23.0;
    q = q * x2 + 1.0 / 21.0;
    q = q * x2 - 1.0 / 19.0;
    q = q * x2 + 1.0 / 17.0;
    q = q * x2 - 1.0 / 15.0;
    q = q * x2 + 1.0 / 13.0;
    q = q * x2 - 1.0 / 11.0;
    q = q * x2 + 1.0 / 9.0;
    q = q * x2 - 1.0 / 7.0;
    q = q * x2 + 1.0 / 5.0;
    q = q * x2 - 1.0 / 3.0;
    let mut res = x + x * x2 * q;
    if shifted {
        res += FRAC_PI_6;
    }
    if neg {
        -res
    } else {
        res
    }
}

#[inline]
pub(crate) fn atan2_f64(y: f64, x: f64) -> f64 {
    if x == 0.0 && y == 0.0 {
        return 0.0;
    }
    let ax = x.abs();
    let ay = y.abs();
    if ax >= ay {
        let a = atan_unit(y / x);
        if x < 0.0 {
            if y >= 0.0 {
                a + std::f64::consts::PI
            } else {
                a - std::f64::consts::PI
            }
        } else {
            a
        }
    } else {
        let a = atan_unit(x / y);
        if y > 0.0 {
            std::f64::consts::FRAC_PI_2 - a
        } else {
            -std::f64::consts::FRAC_PI_2 - a
        }
    }
}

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
                (val.abs().min(1e15) as u64).saturating_mul(scale)
            } else {
                (m << p_u).saturating_mul(scale)
            }
        } else {
            let k = (-p) as u32;
            if k >= 61 {
                0
            } else {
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
pub(crate) fn push_f0(out: &mut String, val: f64) {
    let mut buf = [0u8; 32];
    out.push_str(fixed_to_buf(val, 0, &mut buf));
}

#[inline]
pub(crate) fn push_f1(out: &mut String, val: f64) {
    let mut buf = [0u8; 32];
    out.push_str(fixed_to_buf(val, 1, &mut buf));
}

#[inline]
pub(crate) fn push_f2(out: &mut String, val: f64) {
    let mut buf = [0u8; 32];
    out.push_str(fixed_to_buf(val, 2, &mut buf));
}

#[inline]
pub(crate) fn push_xml_escaped(out: &mut String, s: &str) {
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

pub(crate) fn parse_f64(raw: &str) -> Option<f64> {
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

#[inline]
pub(crate) fn parse_f32(raw: &str) -> Option<f32> {
    parse_f64(raw).map(|v| v as f32).filter(|v| v.is_finite())
}
