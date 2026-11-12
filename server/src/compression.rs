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

use axum::{
    body::Body,
    extract::{Request, State},
    http::{header, HeaderValue},
    middleware::Next,
    response::Response,
};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct CompressionDictionary {
    pub name: String,
    pub url_path: String,
    pub bytes: Arc<Vec<u8>>,
    pub sha256_hex: String,
    pub sha256_b64: String,
    pub etag: String,
    pub match_pattern: String,
    pub ttl_secs: u64,
}

pub fn compute_sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];

    let mut h = [
        0x6a09e667u32, 0xbb67ae85u32, 0x3c6ef372u32, 0xa54ff53au32,
        0x510e527fu32, 0x9b05688cu32, 0x1f83d9abu32, 0x5be0cd19u32,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0x00);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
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

    let mut out = [0u8; 32];
    for (i, val) in h.iter().enumerate() {
        let b = val.to_be_bytes();
        out[4 * i..4 * i + 4].copy_from_slice(&b);
    }
    out
}

pub fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{:02x}", b);
    }
    s
}

pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        let b1 = if i + 1 < bytes.len() { bytes[i + 1] } else { 0 };
        let b2 = if i + 2 < bytes.len() { bytes[i + 2] } else { 0 };

        let triple = ((b0 as u32) << 16) | ((b1 as u32) << 8) | (b2 as u32);
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);

        if i + 1 < bytes.len() {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }

        if i + 2 < bytes.len() {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }

        i += 3;
    }
    out
}

pub fn load_compression_dictionary(
    project_root: &Path,
    dist_dir: &Path,
    dict_setting: Option<&str>,
) -> Option<CompressionDictionary> {
    // If dict setting is omitted, empty, or null, no directory crawling.
    // That means: no compression dictionary.
    let rel_f = dict_setting?.trim();
    if rel_f.is_empty() {
        return None;
    }

    let p = PathBuf::from(rel_f);
    let resolved_path = if p.is_absolute() && p.is_file() {
        Some(p)
    } else if dist_dir.join(&p).is_file() {
        Some(dist_dir.join(&p))
    } else if dist_dir.join("_aether/dict").join(&p).is_file() {
        Some(dist_dir.join("_aether/dict").join(&p))
    } else if project_root.join(&p).is_file() {
        Some(project_root.join(&p))
    } else if project_root.join("protocol/dictionary").join(&p).is_file() {
        Some(project_root.join("protocol/dictionary").join(&p))
    } else {
        None
    };

    let dict_path = resolved_path?;
    let bytes = std::fs::read(&dict_path).ok()?;
    if bytes.is_empty() {
        return None;
    }

    let file_stem = dict_path.file_stem().and_then(|s| s.to_str()).unwrap_or("aether_v1");
    // The name is the file stem verbatim (no hyphen conversion).
    let name = file_stem.to_string();
    let file_name = dict_path.file_name().and_then(|s| s.to_str()).unwrap_or("aether_v1.dict");
    let url_path = format!("/_aether/dict/{}", file_name);

    let sha256_bytes = compute_sha256(&bytes);
    let sha256_hex = hex_encode(&sha256_bytes);
    let sha256_b64 = base64_encode(&sha256_bytes);
    let etag = format!("\"dict_{:016x}\"", aether_web_ssr::fnv1a_hash_bytes(&bytes));

    Some(CompressionDictionary {
        name,
        url_path,
        bytes: Arc::new(bytes),
        sha256_hex,
        sha256_b64,
        etag,
        match_pattern: "/*".to_string(),
        ttl_secs: 31536000,
    })
}

pub fn compress_brotli(data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut output = Vec::with_capacity(data.len() / 2);
    let mut writer = brotli::CompressorWriter::new(&mut output, 4096, 4, 22);
    writer.write_all(data)?;
    writer.flush()?;
    drop(writer);
    Ok(output)
}

pub fn compress_brotli_with_dict(data: &[u8], dict: &[u8]) -> std::io::Result<Vec<u8>> {
    if dict.is_empty() {
        return compress_brotli(data);
    }
    let mut output = Vec::with_capacity(data.len() / 2);
    let mut input_slice = data;
    let mut input_buf = [0u8; 4096];
    let mut output_buf = [0u8; 4096];
    let mut params = brotli::enc::BrotliEncoderParams::default();
    params.quality = 4;
    params.lgwin = 22;

    let mut nop_callback = |_data: &mut brotli::enc::interface::PredictionModeContextMap<brotli::enc::interface::InputReferenceMut>,
                            _cmds: &mut [brotli::enc::interface::StaticCommand],
                            _mb: brotli::enc::interface::InputPair,
                            _m: &mut brotli::enc::StandardAlloc| ();

    brotli::BrotliCompressCustomIoCustomDict(
        &mut brotli_decompressor::io_wrappers::IoReaderWrapper(&mut input_slice),
        &mut brotli_decompressor::io_wrappers::IoWriterWrapper(&mut output),
        &mut input_buf[..],
        &mut output_buf[..],
        &params,
        brotli::enc::StandardAlloc::default(),
        &mut nop_callback,
        dict,
        std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "Unexpected EOF"),
    )?;
    Ok(output)
}

pub fn compress_brotli_q11(data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut output = Vec::with_capacity(data.len() / 2);
    let mut writer = brotli::CompressorWriter::new(&mut output, 4096, 11, 22);
    writer.write_all(data)?;
    writer.flush()?;
    drop(writer);
    Ok(output)
}

pub fn compress_gzip(data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut encoder = flate2::write::GzEncoder::new(
        Vec::with_capacity(data.len() / 2),
        flate2::Compression::default(),
    );
    encoder.write_all(data)?;
    encoder.finish()
}

pub fn compress_gzip_best(data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut encoder = flate2::write::GzEncoder::new(
        Vec::with_capacity(data.len() / 2),
        flate2::Compression::best(),
    );
    encoder.write_all(data)?;
    encoder.finish()
}

pub fn decompress_gzip_capped(data: &[u8], max_bytes: usize) -> std::io::Result<Vec<u8>> {
    let mut decoder = flate2::read::GzDecoder::new(data);
    let mut output = Vec::new();
    let mut buffer = [0u8; 8192];
    let mut total_read = 0;

    loop {
        let n = decoder.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        total_read += n;
        if total_read > max_bytes {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Gzip decompression exceeded maximum safety limit of {} bytes", max_bytes),
            ));
        }
        output.extend_from_slice(&buffer[..n]);
    }
    Ok(output)
}

pub fn decompress_brotli_capped(data: &[u8], max_bytes: usize) -> std::io::Result<Vec<u8>> {
    let mut reader = brotli::Decompressor::new(data, 4096);
    let mut output = Vec::new();
    let mut buffer = [0u8; 8192];
    let mut total_read = 0;

    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        total_read += n;
        if total_read > max_bytes {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Brotli decompression exceeded maximum safety limit of {} bytes", max_bytes),
            ));
        }
        output.extend_from_slice(&buffer[..n]);
    }
    Ok(output)
}

pub async fn compression_middleware(
    State(state): State<crate::state::ServerState>,
    req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path().to_string();
    let query_str = req.uri().query().unwrap_or("").to_string();

    let is_sse = path.contains("/subscribe")
        || req
            .headers()
            .get(header::ACCEPT)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.contains("text/event-stream"))
            .unwrap_or(false);

    if is_sse || path.starts_with("/_aether/dict/") || path.ends_with(".dict") {
        return next.run(req).await;
    }

    let accept_header = req
        .headers()
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    let accept_encoding = req
        .headers()
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    let avail_dict = req
        .headers()
        .get("sec-available-dictionary")
        .or_else(|| req.headers().get("available-dictionary"))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    let aether_dict = req
        .headers()
        .get("x-aether-dictionary")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    let res = next.run(req).await;

    let supports_dcb = accept_encoding.contains("dcb");
    let supports_br = accept_encoding.contains("br") || supports_dcb;
    let supports_gzip = accept_encoding.contains("gzip");

    if (!supports_br && !supports_gzip)
        || res.headers().contains_key(header::CONTENT_ENCODING)
    {
        return res;
    }

    let content_type = res
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    if content_type.contains("text/event-stream")
        || content_type.contains("event-stream")
        || content_type.contains("multipart/")
    {
        return res;
    }

    let is_json = content_type.contains("json")
        || path.ends_with(".json")
        || (content_type.is_empty() && accept_header.contains("application/json"));

    let is_protobuf = content_type.contains("protobuf")
        || path.ends_with(".pb")
        || query_str.contains("format=pb")
        || (content_type.contains("octet-stream")
            && (path.ends_with(".pb")
                || query_str.contains("format=pb")
                || accept_header.contains("protobuf")
                || accept_header.contains("application/octet-stream")));

    let is_html = content_type.contains("html")
        || (content_type.is_empty() && accept_header.contains("text/html"));

    let is_compressible_text = content_type.starts_with("text/")
        || content_type.contains("javascript")
        || content_type.contains("xml")
        || content_type.contains("svg");

    let should_compress = is_json || is_protobuf || is_html || is_compressible_text;

    if !should_compress {
        return res;
    }

    let (mut parts, body) = res.into_parts();
    let bytes = match axum::body::to_bytes(body, 50 * 1024 * 1024).await {
        Ok(b) => b,
        Err(_) => return Response::from_parts(parts, Body::empty()),
    };

    if bytes.len() < 256 {
        return Response::from_parts(parts, Body::from(bytes));
    }

    parts.headers.append(
        header::VARY,
        HeaderValue::from_static("Accept-Encoding"),
    );
    parts.headers.append(
        header::VARY,
        HeaderValue::from_static("Sec-Available-Dictionary"),
    );
    parts.headers.append(
        header::VARY,
        HeaderValue::from_static("Accept"),
    );
    parts.headers.remove(header::CONTENT_LENGTH);

    // Dictionary compression is strictly gated to JSON payloads
    if is_json {
        let (has_dict_match, has_mobile_dict_match, dict_ref) = match state.compression_dict {
            Some(ref dict) => {
                let web_match = !avail_dict.is_empty()
                    && (avail_dict.contains(&dict.sha256_hex)
                        || avail_dict.contains(&dict.sha256_b64)
                        || (dict.sha256_hex.len() >= 8 && avail_dict.contains(&dict.sha256_hex[..8])));
                let mobile_match = aether_dict == dict.name
                    || aether_dict == "latest"
                    || aether_dict == "aether.latest.dict"
                    || aether_dict == dict.url_path.trim_start_matches("/_aether/dict/");
                (web_match, mobile_match, Some(dict.clone()))
            }
            None => (false, false, None),
        };

        if supports_dcb && has_dict_match {
            if let Some(ref dict) = dict_ref {
                if let Ok(compressed) = compress_brotli_with_dict(&bytes, &dict.bytes) {
                    let mut framed = Vec::with_capacity(36 + compressed.len());
                    framed.extend_from_slice(&[0xff, 0x44, 0x43, 0x42]);
                    let dict_hash = compute_sha256(&dict.bytes);
                    framed.extend_from_slice(&dict_hash);
                    framed.extend_from_slice(&compressed);
                    parts.headers.insert(
                        header::CONTENT_ENCODING,
                        HeaderValue::from_static("dcb"),
                    );
                    return Response::from_parts(parts, Body::from(framed));
                }
            }
        } else if has_mobile_dict_match && supports_br {
            if let Some(ref dict) = dict_ref {
                if let Ok(compressed) = compress_brotli_with_dict(&bytes, &dict.bytes) {
                    parts.headers.insert(
                        header::CONTENT_ENCODING,
                        HeaderValue::from_static("br"),
                    );
                    if let Ok(val) = HeaderValue::from_str(&dict.name) {
                        parts.headers.insert(
                            axum::http::HeaderName::from_static("x-aether-dictionary"),
                            val,
                        );
                    }
                    return Response::from_parts(parts, Body::from(compressed));
                }
            }
        }
    }

    // Format-driven dynamic compression:
    // Protobuf -> Gzip Level 6 (fast CPU, predictable unpacking)
    // HTML / JSON without dict / Text -> Brotli Q4 (standard)
    if is_protobuf {
        if supports_gzip {
            if let Ok(compressed) = compress_gzip(&bytes) {
                parts.headers.insert(
                    header::CONTENT_ENCODING,
                    HeaderValue::from_static("gzip"),
                );
                return Response::from_parts(parts, Body::from(compressed));
            }
        } else if supports_br {
            if let Ok(compressed) = compress_brotli(&bytes) {
                parts.headers.insert(
                    header::CONTENT_ENCODING,
                    HeaderValue::from_static("br"),
                );
                return Response::from_parts(parts, Body::from(compressed));
            }
        }
    } else {
        if supports_br {
            if let Ok(compressed) = compress_brotli(&bytes) {
                parts.headers.insert(
                    header::CONTENT_ENCODING,
                    HeaderValue::from_static("br"),
                );
                return Response::from_parts(parts, Body::from(compressed));
            }
        } else if supports_gzip {
            if let Ok(compressed) = compress_gzip(&bytes) {
                parts.headers.insert(
                    header::CONTENT_ENCODING,
                    HeaderValue::from_static("gzip"),
                );
                return Response::from_parts(parts, Body::from(compressed));
            }
        }
    }

    Response::from_parts(parts, Body::from(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_sha256() {
        let empty_hash = compute_sha256(b"");
        assert_eq!(
            hex_encode(&empty_hash),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );

        let hello_hash = compute_sha256(b"hello");
        assert_eq!(
            hex_encode(&hello_hash),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
    }

    #[test]
    fn test_base64_encode() {
        let raw = b"hello";
        assert_eq!(base64_encode(raw), "aGVsbG8=");
    }

    #[test]
    fn test_brotli_compression_and_decompression() {
        let sample_data = b"{\"screen\":\"dashboard\",\"components\":[{\"type\":\"Box\",\"props\":{\"padding\":16}}]}".repeat(50);
        let compressed_q4 = compress_brotli(&sample_data).expect("compress_brotli failed");
        assert!(compressed_q4.len() < sample_data.len());
        let decompressed = decompress_brotli_capped(&compressed_q4, 1024 * 1024).expect("decompress_brotli failed");
        assert_eq!(decompressed, sample_data);

        let compressed_q11 = compress_brotli_q11(&sample_data).expect("compress_brotli_q11 failed");
        assert!(compressed_q11.len() < sample_data.len());
        let decompressed_q11 = decompress_brotli_capped(&compressed_q11, 1024 * 1024).expect("decompress_brotli failed");
        assert_eq!(decompressed_q11, sample_data);
    }

    #[test]
    fn test_gzip_compression() {
        let sample_data = b"{\"screen\":\"profile\",\"components\":[{\"type\":\"Text\",\"value\":\"Hello World\"}]}".repeat(50);
        let compressed_l6 = compress_gzip(&sample_data).expect("compress_gzip failed");
        assert!(compressed_l6.len() < sample_data.len());

        let compressed_l9 = compress_gzip_best(&sample_data).expect("compress_gzip_best failed");
        assert!(compressed_l9.len() <= compressed_l6.len());
    }

    #[test]
    fn test_brotli_with_dict() {
        let dict = b"\"screen\":\"dashboard\",\"components\":[{\"type\":";
        let sample_data = b"{\"screen\":\"dashboard\",\"components\":[{\"type\":\"Card\"},{\"type\":\"Text\"}]}";
        let compressed = compress_brotli_with_dict(sample_data, dict).expect("compress_brotli_with_dict failed");
        assert!(!compressed.is_empty());
    }
}


