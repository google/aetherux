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

//! Playground links: the diagram travels in the URL fragment, raw-DEFLATE compressed and
//! base64url encoded (`#code=z:...`), so the playground needs no server and the source never
//! reaches one.

use crate::qr::QrCode;

/// Where `mermaid-live link` points by default.
pub const DEFAULT_PLAYGROUND_URL: &str = "https://google.github.io/chart-live/mermaid/";

/// Longer links make QR codes too dense for a phone camera at terminal size.
pub const MAX_QR_URL_LEN: usize = 1150;

const BASE64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// RFC 4648 base64url without padding.
pub fn encode_base64url(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..=chunk.len() {
            out.push(BASE64URL[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

/// Decodes [`encode_base64url`] output; `None` on a character outside the alphabet.
pub fn decode_base64url(input: &str) -> Option<Vec<u8>> {
    let vals: Vec<u32> = input
        .bytes()
        .map(|b| BASE64URL.iter().position(|&c| c == b).map(|p| p as u32))
        .collect::<Option<_>>()?;
    if vals.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(vals.len() * 3 / 4);
    for chunk in vals.chunks(4) {
        let n = chunk.iter().enumerate().fold(0u32, |acc, (i, v)| acc | (v << (18 - 6 * i)));
        for i in 0..chunk.len() - 1 {
            out.push((n >> (16 - 8 * i)) as u8);
        }
    }
    Some(out)
}

/// Standard base64 with padding (MCP image content).
pub fn encode_base64(input: &[u8]) -> String {
    const STD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(STD[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The URL fragment payload for `code`: `z:` plus base64url raw DEFLATE.
pub fn encode_code_param(code: &str) -> String {
    let deflated = miniz_oxide::deflate::compress_to_vec(code.as_bytes(), 9);
    format!("z:{}", encode_base64url(&deflated))
}

/// Recovers the source from a [`encode_code_param`] payload.
pub fn decode_code_param(param: &str) -> Option<String> {
    let bytes = decode_base64url(param.strip_prefix("z:")?)?;
    let inflated = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes, 1 << 20).ok()?;
    String::from_utf8(inflated).ok()
}

/// A playground link and, when it is short enough, its QR code.
pub struct Link {
    pub url: String,
    pub qr: Option<QrCode>,
}

/// Builds the playground link for `code` under `base` (any existing fragment is replaced).
pub fn build_link(code: &str, base: &str) -> Link {
    let base = base.split('#').next().unwrap_or(base);
    let url = format!("{base}#code={}", encode_code_param(code));
    let qr = (url.len() <= MAX_QR_URL_LEN).then(|| QrCode::encode(url.as_bytes())).flatten();
    Link { url, qr }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_variants_match_rfc4648() {
        assert_eq!(encode_base64url(b""), "");
        assert_eq!(encode_base64url(b"f"), "Zg");
        assert_eq!(encode_base64url(b"foob"), "Zm9vYg");
        assert_eq!(encode_base64url(&[0xfb, 0xff]), "-_8");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(&[0xfb, 0xff]), "+/8=");
        for s in [&b""[..], b"a", b"ab", b"abc", b"\xff\x00\x10"] {
            assert_eq!(decode_base64url(&encode_base64url(s)).unwrap(), s);
        }
        assert!(decode_base64url("a$").is_none());
        assert!(decode_base64url("a").is_none());
    }

    #[test]
    fn links_round_trip_and_carry_a_qr_code_when_short() {
        let code = "flowchart LR\n  A[Client] --> B[API]\n";
        let link = build_link(code, "https://example.test/mermaid/#old");
        let param = link.url.strip_prefix("https://example.test/mermaid/#code=").unwrap();
        assert_eq!(decode_code_param(param).as_deref(), Some(code));
        assert!(link.qr.is_some());
        let long: String = (0..400).map(|i| format!("  N{i} --> N{}\n", i * 7919 % 1000)).collect();
        assert!(build_link(&format!("flowchart TD\n{long}"), DEFAULT_PLAYGROUND_URL).qr.is_none());
        assert!(decode_code_param("x:abc").is_none());
    }
}
