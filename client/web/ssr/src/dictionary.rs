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

// client/web/ssr/src/dictionary.rs
// Universal Framework Shared Dictionary Generator for RFC 9827 Compression Dictionary Transport

/// Computes the universal Aether framework dictionary content.
/// Captures high-frequency structural JSON AST keys, HTML template markers,
/// SDUI action primitives, CSS tokens, and SSE event tokens.
pub fn generate_universal_web_dictionary() -> Vec<u8> {
    let mut dict = Vec::with_capacity(16 * 1024);

    // 1. JSON Schema, Layout Envelope, & State Delta Keys
    let json_keys = [
        "\"screenId\":",
        "\"root\":",
        "\"children\":",
        "\"attributes\":",
        "\"nodeType\":",
        "\"stateBindings\":",
        "\"classSelectors\":",
        "\"activeStyle\":",
        "\"hoverStyle\":",
        "\"state_delta\":",
        "\"op\":",
        "\"path\":",
        "\"value\":",
        "\"replace\"",
        "\"add\"",
        "\"remove\"",
        "\"move\"",
        "\"copy\"",
        "\"test\"",
        "\"dynamic_state\":",
        "\"visual_tree\":",
        "\"styles\":",
        "\"styles_hash\":",
        "\"tokens_hash\":",
        "\"state_version\":",
        "\"channels\":",
        "\"title\":",
        "\"description\":",
        "\"lfh\":",
        "\"target\":",
        "\"component\":",
        "\"route\":",
        "\"page_title\":",
        "\"html_content\":",
        "\"is_state_delta\":",
    ];

    // 2. HTML Structural Markers & Micro-Runtime Attributes
    let html_markers = [
        "<div class=\"ae-",
        "<span class=\"ae-",
        "<button class=\"ae-",
        "<input class=\"ae-",
        "<p class=\"ae-",
        "<h1 class=\"ae-",
        "<h2 class=\"ae-",
        "<h3 class=\"ae-",
        "<img class=\"ae-",
        "<svg class=\"ae-",
        "<!--ae-r:",
        "<!--/ae-r:",
        "<template id=\"ae-tpl:",
        "ae-bind=\"",
        "ae-click=\"",
        "ae-input=\"",
        "ae-change=\"",
        "ae-route=\"",
        "ae-to=\"",
        "ae-item",
        "ae-index=\"",
        "ae-slot=\"",
        "ae-styles=\"",
        "ae-double-tap=\"",
        "data-track-id=\"",
        "data-track-desc=\"",
        "data-track-click=\"",
        "class=\"ae-screen\"",
        "class=\"ae-scroll\"",
        "class=\"ae-box\"",
        "class=\"ae-stack\"",
        "class=\"ae-col\"",
        "class=\"ae-row\"",
        "class=\"ae-text\"",
        "class=\"ae-button\"",
    ];

    // 3. SDUI Action Verbs & Layout Component Primitives
    let action_verbs = [
        "setState",
        "toggleState",
        "delayed",
        "parallel",
        "serverAction",
        "dialogModal",
        "navigateRoute",
        "refreshViewport",
        "Box",
        "Stack",
        "ScrollView",
        "Text",
        "Button",
        "Image",
        "TextInput",
        "List",
        "Icon",
        "Row",
        "Column",
        "Card",
        "Divider",
        "Spacer",
    ];

    // 4. CSS Variable & Layout Utility Tokens
    let css_tokens = [
        "var(--color-",
        "var(--color-primary",
        "var(--color-surface",
        "var(--color-background",
        "var(--color-text",
        "var(--space-",
        "var(--radius-",
        "var(--font-",
        "display:flex",
        "flex-direction:column",
        "flex-direction:row",
        "align-items:center",
        "align-items:flex-start",
        "align-items:flex-end",
        "justify-content:center",
        "justify-content:space-between",
        "justify-content:flex-start",
        "box-sizing:border-box",
        "position:relative",
        "position:absolute",
        "overflow:hidden",
        "overflow:auto",
        "width:100%",
        "height:100%",
    ];

    // 5. SSE Streaming & Real-Time Event Protocol Keywords
    let sse_tokens = [
        "event: file_changed",
        "event: layout_update",
        "event: hot_reload",
        "event: ping",
        "event: state_delta",
        "data: {\"event\":",
        "data: {\"state_delta\":",
        "data: {\"route\":",
        "retry: 1000",
    ];

    for group in
        [&json_keys[..], &html_markers[..], &action_verbs[..], &css_tokens[..], &sse_tokens[..]]
    {
        for token in group {
            dict.extend_from_slice(token.as_bytes());
            dict.push(0); // Standard null delimiter between dictionary dictionary entries
        }
    }

    dict
}

/// Computes the 32-bit Base-62 content hash of the dictionary bytes.
pub fn compute_dictionary_base62_hash(dict_bytes: &[u8]) -> String {
    let hash = (crate::fnv1a_hash_bytes(dict_bytes) as u32) as u64;
    crate::base62::encode(hash)
}

/// Formats the standard application dictionary filename (e.g. `app.7kX9pQ.dict`).
pub fn get_dictionary_filename(dict_bytes: &[u8]) -> String {
    let hash_str = compute_dictionary_base62_hash(dict_bytes);
    format!("app.{}.dict", hash_str)
}

#[inline]
fn sha256_compress_block(h: &mut [u32; 8], chunk: &[u8; 64]) {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut w = [0u32; 64];
    for i in 0..16 {
        w[i] = u32::from_be_bytes([
            chunk[i * 4],
            chunk[i * 4 + 1],
            chunk[i * 4 + 2],
            chunk[i * 4 + 3],
        ]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
    }

    let mut a = h[0];
    let mut b = h[1];
    let mut c = h[2];
    let mut d = h[3];
    let mut e = h[4];
    let mut f = h[5];
    let mut g = h[6];
    let mut h_val = h[7];

    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ ((!e) & g);
        let temp1 = h_val.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let temp2 = s0.wrapping_add(maj);

        h_val = g;
        g = f;
        f = e;
        e = d.wrapping_add(temp1);
        d = c;
        c = b;
        b = a;
        a = temp1.wrapping_add(temp2);
    }

    h[0] = h[0].wrapping_add(a);
    h[1] = h[1].wrapping_add(b);
    h[2] = h[2].wrapping_add(c);
    h[3] = h[3].wrapping_add(d);
    h[4] = h[4].wrapping_add(e);
    h[5] = h[5].wrapping_add(f);
    h[6] = h[6].wrapping_add(g);
    h[7] = h[7].wrapping_add(h_val);
}

/// Computes standard SHA-256 digest of input bytes with zero heap allocation.
pub fn compute_sha256(data: &[u8]) -> [u8; 32] {
    compute_sha256_slices(&[data])
}

/// Computes standard SHA-256 digest across multiple byte slices without concatenating them.
pub fn compute_sha256_slices(slices: &[&[u8]]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let mut total_len: u64 = 0;
    let mut buf = [0u8; 64];
    let mut buf_len = 0usize;

    for &slice in slices {
        total_len += slice.len() as u64;
        let mut s = slice;
        if buf_len > 0 {
            let need = 64 - buf_len;
            if s.len() < need {
                buf[buf_len..buf_len + s.len()].copy_from_slice(s);
                buf_len += s.len();
                continue;
            }
            buf[buf_len..64].copy_from_slice(&s[..need]);
            sha256_compress_block(&mut h, &buf);
            buf_len = 0;
            s = &s[need..];
        }
        let chunks = s.chunks_exact(64);
        let rem = chunks.remainder();
        for chunk in chunks {
            let block: &[u8; 64] = chunk.try_into().unwrap();
            sha256_compress_block(&mut h, block);
        }
        if !rem.is_empty() {
            buf[..rem.len()].copy_from_slice(rem);
            buf_len = rem.len();
        }
    }

    let bit_len = total_len * 8;
    buf[buf_len] = 0x80;
    buf_len += 1;
    if buf_len > 56 {
        buf[buf_len..64].fill(0);
        sha256_compress_block(&mut h, &buf);
        buf[..56].fill(0);
    } else {
        buf[buf_len..56].fill(0);
    }
    buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
    sha256_compress_block(&mut h, &buf);

    let mut out = [0u8; 32];
    for (i, val) in h.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&val.to_be_bytes());
    }
    out
}

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encodes byte slice into standard Base64 string (RFC 4648).
pub fn encode_base64(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    let mut i = 0;
    while i < data.len() {
        let b0 = data[i];
        let b1 = if i + 1 < data.len() { data[i + 1] } else { 0 };
        let b2 = if i + 2 < data.len() { data[i + 2] } else { 0 };

        let triple = ((b0 as u32) << 16) | ((b1 as u32) << 8) | (b2 as u32);

        out.push(BASE64_ALPHABET[((triple >> 18) & 0x3F) as usize] as char);
        out.push(BASE64_ALPHABET[((triple >> 12) & 0x3F) as usize] as char);

        if i + 1 < data.len() {
            out.push(BASE64_ALPHABET[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }

        if i + 2 < data.len() {
            out.push(BASE64_ALPHABET[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }

        i += 3;
    }
    out
}

/// Computes the Base64-encoded SHA-256 hash string for RFC 9827 dictionary negotiation.
pub fn compute_sha256_base64(data: &[u8]) -> String {
    let sha = compute_sha256(data);
    encode_base64(&sha)
}

/// Computes the Base64-encoded SHA-256 hash across multiple byte slices with zero intermediate
/// allocation.
pub fn compute_sha256_slices_base64(slices: &[&[u8]]) -> String {
    let sha = compute_sha256_slices(slices);
    encode_base64(&sha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_universal_web_dictionary() {
        let dict = generate_universal_web_dictionary();
        assert!(!dict.is_empty(), "Dictionary must not be empty");
        assert!(dict.len() > 200, "Dictionary should contain rich vocabulary");

        let hash_base62 = compute_dictionary_base62_hash(&dict);
        assert!(!hash_base62.is_empty());
        let filename = get_dictionary_filename(&dict);
        assert!(filename.starts_with("app."));
        assert!(filename.ends_with(".dict"));

        let sha256_b64 = compute_sha256_base64(&dict);
        assert_eq!(sha256_b64.len(), 44, "SHA-256 Base64 must be 44 chars");
    }

    #[test]
    fn test_sha256_known_vector() {
        let digest = compute_sha256(b"hello world");
        let b64 = encode_base64(&digest);
        // SHA-256("hello world") = b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9
        // Base64 = uU0nuZNNPgilLlLX2n2r+sSE7+N6U4DukIj3rOLvzek=
        assert_eq!(b64, "uU0nuZNNPgilLlLX2n2r+sSE7+N6U4DukIj3rOLvzek=");
    }
}
