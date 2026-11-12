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

//! High-performance Base62 encoder and decoder for compact hashes, atomic CSS
//! classes, and deterministic identifiers.

use crate::{fnv1a_64, fnv1a_64_slices, Fnv1aHasher64};

/// Canonical Base62 alphabet (`0-9`, `a-z`, `A-Z`) shared across Aether compilers, Web SSR,
/// and bundlers for compact hashes, atomic CSS classes, and deterministic node/manifest IDs.
pub const BASE62_CHARS: &[u8; 62] =
    b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// Encodes an unsigned 64-bit integer into `buf` as Base62 ASCII bytes with zero heap allocation.
#[inline]
pub const fn encode_buf(mut num: u64, buf: &mut [u8; 11]) -> &[u8] {
    if num == 0 {
        buf[10] = b'0';
        return buf.split_at(10).1;
    }
    let mut idx = 11;
    while num > 0 {
        idx -= 1;
        buf[idx] = BASE62_CHARS[(num % 62) as usize];
        num /= 62;
    }
    buf.split_at(idx).1
}

/// Appends the Base62 ASCII encoding of `num` onto `out`.
#[inline]
pub fn encode_into(num: u64, out: &mut String) {
    let mut buf = [0u8; 11];
    let slice = encode_buf(num, &mut buf);
    if let Ok(s) = std::str::from_utf8(slice) {
        out.push_str(s);
    }
}

/// Encodes an unsigned 64-bit integer into a Base62 ASCII string.
pub fn encode(num: u64) -> String {
    let mut buf = [0u8; 11];
    let slice = encode_buf(num, &mut buf);
    // `BASE62_CHARS` is ASCII, so this can never fail. Validating anyway costs
    // a scan of at most 11 bytes and lets the whole crate `forbid(unsafe_code)`,
    // which is worth more than the check costs.
    String::from_utf8(slice.to_vec()).expect("base62 alphabet is ASCII")
}

/// Alias for [`encode`] matching `base62::encode_base62`.
#[inline]
pub fn encode_base62(num: u64) -> String {
    encode(num)
}

/// Encodes `num` modulo `62^6` (`56,800,235,584`, ~35.7 bits) into a fixed-width
/// 6-byte Base62 ASCII array (`[0-9a-zA-Z]{6}`).
#[inline]
pub const fn encode_6_buf(num: u64) -> [u8; 6] {
    let mut rem = num % 56_800_235_584;
    let mut buf = [b'0'; 6];
    let mut i = 6;
    while i > 0 {
        i -= 1;
        buf[i] = BASE62_CHARS[(rem % 62) as usize];
        rem /= 62;
    }
    buf
}

/// Encodes `num` modulo `62^6` (`56,800,235,584`, ~35.7 bits) as a fixed-width
/// 6-character Base62 ASCII string (`[0-9a-zA-Z]{6}`).
pub fn encode_6(num: u64) -> String {
    String::from_utf8(encode_6_buf(num).to_vec()).expect("base62 alphabet is ASCII")
}

/// Hashes `bytes` with 64-bit FNV-1a and encodes the digest as a fixed-width
/// 6-character Base62 string (`[0-9a-zA-Z]{6}`).
#[inline]
pub fn hash_to_base62_6(bytes: &[u8]) -> String {
    encode_6(fnv1a_64(bytes))
}

/// Hashes `input` with 64-bit FNV-1a and encodes the digest as Base62.
#[inline]
pub fn hash_to_base62(input: &str) -> String {
    hash62_64(input.as_bytes())
}

/// The 64-bit FNV-1a hash of `bytes` in Base62 (at most 11 characters): the hash for anything
/// that identifies content, such as a layout's LFH ([`crate::lfh`]). Base62 mixes cases, so a
/// hash that names a file uses hex instead ([`crate::fnv1a_64_hex`]): case-insensitive file
/// systems would merge two names that differ only in case.
#[inline]
pub fn hash62_64(bytes: &[u8]) -> String {
    encode(fnv1a_64(bytes))
}

/// The 32-bit FNV-1a hash of `bytes` in Base62 (at most 6 characters), for short names that are
/// unique within one build and are never used to look content up.
#[inline]
pub fn hash62_32(bytes: &[u8]) -> String {
    encode(u64::from(crate::fnv1a_32(bytes)))
}

/// Formats a 64-bit FNV-1a hash as a fixed-width 8-byte compiler auto-ID `n_<6 base62 chars>`
/// into `buf` with zero heap allocation (matching `format!("n_{}", encode_6(hash))`).
#[inline]
pub const fn format_node_id(hash: u64, buf: &mut [u8; 8]) -> &str {
    let chars = encode_6_buf(hash);
    buf[0] = b'n';
    buf[1] = b'_';
    buf[2] = chars[0];
    buf[3] = chars[1];
    buf[4] = chars[2];
    buf[5] = chars[3];
    buf[6] = chars[4];
    buf[7] = chars[5];
    match std::str::from_utf8(buf) {
        Ok(s) => s,
        Err(_) => "n_000000",
    }
}

/// Computes the globally unique compiler auto-ID `n_<6 base62 chars>` for `(screen_id, tree_path)`
/// by hashing `"{screen_id}/{tree_path}"` with 64-bit FNV-1a into `buf` with zero heap allocation.
#[inline]
pub const fn node_id_path<'a>(screen_id: &[u8], tree_path: &[u8], buf: &'a mut [u8; 8]) -> &'a str {
    let hash = fnv1a_64_slices(&[screen_id, b"/", tree_path]);
    format_node_id(hash, buf)
}

/// Computes the globally unique compiler auto-ID `n_<6 base62 chars>` for `(screen_id, seq)`
/// by hashing `"{screen_id}/{seq}"` with 64-bit FNV-1a into `buf` with zero heap allocation.
#[inline]
pub const fn node_id_seq<'a>(screen_id: &[u8], seq: usize, buf: &'a mut [u8; 8]) -> &'a str {
    let mut hasher = Fnv1aHasher64::new();
    hasher.update(screen_id);
    hasher.update(b"/");
    let mut digits = [0u8; 20];
    let mut d_pos = 20;
    let mut n = seq;
    if n == 0 {
        d_pos -= 1;
        digits[d_pos] = b'0';
    } else {
        while n > 0 {
            d_pos -= 1;
            digits[d_pos] = b'0' + (n % 10) as u8;
            n /= 10;
        }
    }
    let (_, slice) = digits.split_at(d_pos);
    hasher.update(slice);
    format_node_id(hasher.digest(), buf)
}

/// Returns `true` when `id_bytes` (or its repeater-expanded suffix after the last `':'`)
/// matches the standardized compiler auto-ID format `n_<6 base62 chars>`.
#[inline]
pub const fn is_compiler_auto_id(id_bytes: &[u8]) -> bool {
    let mut start = 0;
    let mut i = 0;
    while i < id_bytes.len() {
        if id_bytes[i] == b':' {
            start = i + 1;
        }
        i += 1;
    }
    let len = id_bytes.len() - start;
    if len != 8 || id_bytes[start] != b'n' || id_bytes[start + 1] != b'_' {
        return false;
    }
    let mut j = start + 2;
    while j < id_bytes.len() {
        if !id_bytes[j].is_ascii_alphanumeric() {
            return false;
        }
        j += 1;
    }
    true
}

/// Decodes a Base62 ASCII string into an unsigned 64-bit integer.
pub fn decode(s: &str) -> Result<u64, String> {
    if s.is_empty() {
        return Err("empty base62 string".to_string());
    }
    let mut num: u64 = 0;
    for &b in s.as_bytes() {
        let val = match b {
            b'0'..=b'9' => (b - b'0') as u64,
            b'a'..=b'z' => (b - b'a' + 10) as u64,
            b'A'..=b'Z' => (b - b'A' + 36) as u64,
            _ => return Err(format!("invalid base62 character: '{}'", b as char)),
        };
        num = num
            .checked_mul(62)
            .ok_or_else(|| "base62 decode overflow".to_string())?
            .checked_add(val)
            .ok_or_else(|| "base62 decode overflow".to_string())?;
    }
    Ok(num)
}

/// Generates a compact, deterministic atomic CSS class name for a property-value-pseudo
/// combination.
pub fn generate_atomic_class_name(
    property: &str,
    value: &str,
    pseudo: Option<&str>,
    is_dev: bool,
) -> String {
    let hash = match pseudo {
        Some(p) => {
            fnv1a_64_slices(&[property.as_bytes(), b":", value.as_bytes(), b":", p.as_bytes()])
        }
        None => fnv1a_64_slices(&[property.as_bytes(), b":", value.as_bytes()]),
    };

    let encoded_hash = encode_6(hash);
    if is_dev {
        let clean_prop = property.replace('-', "_");
        if let Some(p) = pseudo {
            format!("ae_{}_{}_{}", clean_prop, encoded_hash, p)
        } else {
            format!("ae_{}_{}", clean_prop, encoded_hash)
        }
    } else {
        format!("ae_{}", encoded_hash)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_atomic_class_name() {
        let cls_prod = generate_atomic_class_name("padding", "16px", None, false);
        assert!(cls_prod.starts_with("ae_") && cls_prod.len() == 9, "{cls_prod}");

        let cls_dev = generate_atomic_class_name("padding", "16px", None, true);
        assert!(cls_dev.starts_with("ae_padding_") && cls_dev.len() == 17, "{cls_dev}");

        let cls_hover_prod = generate_atomic_class_name("background", "#fff", Some("hover"), false);
        let cls_base_prod = generate_atomic_class_name("background", "#fff", None, false);
        assert!(cls_hover_prod.starts_with("ae_") && cls_hover_prod.len() == 9, "{cls_hover_prod}");
        assert_ne!(cls_hover_prod, cls_base_prod);

        let cls_hover_dev = generate_atomic_class_name("background", "#fff", Some("hover"), true);
        assert!(cls_hover_dev.starts_with("ae_background_") && cls_hover_dev.ends_with("_hover"));
    }

    #[test]
    fn test_encode_6_fixed_width() {
        assert_eq!(encode_6(0), "000000");
        assert_eq!(encode_6(61), "00000Z");
        assert_eq!(encode_6(62), "000010");
        assert_eq!(encode_6(u64::MAX).len(), 6);
    }

    #[test]
    fn test_node_id_matches_hash_to_base62_6_and_auto_id_detection() {
        let mut buf_seq = [0u8; 8];
        let mut buf_path = [0u8; 8];
        let id_seq = node_id_seq(b"/index", 42, &mut buf_seq);
        let id_path = node_id_path(b"/index", b"42", &mut buf_path);
        assert_eq!(id_seq, id_path);
        assert_eq!(id_seq, format!("n_{}", hash_to_base62_6(b"/index/42")));
        assert_eq!(id_seq.len(), 8);
        assert!(is_compiler_auto_id(id_seq.as_bytes()));

        let mut buf_other = [0u8; 8];
        let id_other_screen = node_id_seq(b"/settings", 42, &mut buf_other);
        assert_ne!(id_seq, id_other_screen);

        assert!(is_compiler_auto_id(b"each_0:k1:n_04A9zK"));
        assert!(!is_compiler_auto_id(b""));
        assert!(!is_compiler_auto_id(b"n_"));
        assert!(!is_compiler_auto_id(b"n_1"));
        assert!(!is_compiler_auto_id(b"n_12345"));
        assert!(!is_compiler_auto_id(b"n_heading"));
        assert!(!is_compiler_auto_id(b"n_hdr_01"));
        assert!(!is_compiler_auto_id(b"node_1"));
        assert!(!is_compiler_auto_id(b"hero_title"));
    }

    #[test]
    fn test_encode_zero() {
        assert_eq!(encode(0), "0");
        assert_eq!(decode("0").unwrap(), 0);
    }

    #[test]
    fn test_round_trip() {
        for n in [1, 61, 62, 100, 1000, 999999, u64::MAX] {
            let encoded = encode(n);
            let decoded = decode(&encoded).unwrap();
            assert_eq!(decoded, n, "failed round trip for {}", n);
        }
    }

    #[test]
    fn content_hashes_are_base62_fnv1a() {
        assert_eq!(decode(&hash62_64(b"abc")).unwrap(), fnv1a_64(b"abc"));
        assert_eq!(decode(&hash62_32(b"abc")).unwrap(), u64::from(crate::fnv1a_32(b"abc")));
        assert!(hash62_32(b"abc").len() <= 6);
        assert!(hash62_64(b"abc").len() <= 11);
        assert_eq!(hash_to_base62("abc"), hash62_64(b"abc"));
        let lfh = crate::lfh(b"abc");
        assert_eq!(lfh, format!("lfh_{}", hash62_64(b"abc")));
        assert_ne!(crate::lfh(b"abc"), crate::lfh(b"abd"));
    }
}
