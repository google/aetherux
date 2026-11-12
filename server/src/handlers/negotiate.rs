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

//! HTTP content negotiation between JSON (web) and protobuf (native SDKs).
//!
//! The rules are symmetric with standard HTTP semantics:
//!
//! * The request body encoding comes from `Content-Type`. Only an explicit protobuf media type
//!   selects [`BodyEncoding::Proto`]; anything else (including a missing header) is treated as
//!   JSON, which preserves the lenient behavior existing web callers rely on.
//! * The response encoding comes from `Accept`, via the same rule the layout endpoints already use
//!   (`is_protobuf_request`). JSON is the default.

use axum::http::{header, HeaderMap};

/// A wire encoding for an HTTP body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyEncoding {
    Json,
    Proto,
}

/// Media types that identify a protobuf-encoded request body.
const PROTO_MEDIA_TYPES: &[&str] =
    &["application/x-protobuf", "application/protobuf", "application/vnd.google.protobuf"];

/// Returns the encoding of the request body, from its `Content-Type` header.
pub fn request_encoding(headers: &HeaderMap) -> BodyEncoding {
    let Some(content_type) = headers.get(header::CONTENT_TYPE).and_then(|h| h.to_str().ok()) else {
        return BodyEncoding::Json;
    };
    // Drop media type parameters such as `; charset=utf-8`.
    let media_type = content_type.split(';').next().unwrap_or_default().trim();
    if PROTO_MEDIA_TYPES.iter().any(|t| media_type.eq_ignore_ascii_case(t)) {
        BodyEncoding::Proto
    } else {
        BodyEncoding::Json
    }
}

/// Returns the encoding the client asked for in its `Accept` header.
pub fn response_encoding(headers: &HeaderMap) -> BodyEncoding {
    if super::is_protobuf_request(headers, None) {
        BodyEncoding::Proto
    } else {
        BodyEncoding::Json
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn headers_with(name: header::HeaderName, value: &'static str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(name, HeaderValue::from_static(value));
        headers
    }

    #[test]
    fn request_encoding_defaults_to_json_without_content_type() {
        assert_eq!(request_encoding(&HeaderMap::new()), BodyEncoding::Json);
    }

    #[test]
    fn request_encoding_detects_protobuf_media_types() {
        for value in [
            "application/x-protobuf",
            "application/protobuf",
            "Application/X-Protobuf",
            "application/x-protobuf; charset=binary",
        ] {
            assert_eq!(
                request_encoding(&headers_with(header::CONTENT_TYPE, value)),
                BodyEncoding::Proto,
                "Content-Type: {value}"
            );
        }
    }

    #[test]
    fn request_encoding_treats_other_media_types_as_json() {
        for value in ["application/json", "application/json; charset=utf-8", "text/plain"] {
            assert_eq!(
                request_encoding(&headers_with(header::CONTENT_TYPE, value)),
                BodyEncoding::Json,
                "Content-Type: {value}"
            );
        }
    }

    #[test]
    fn response_encoding_follows_accept() {
        assert_eq!(response_encoding(&HeaderMap::new()), BodyEncoding::Json);
        assert_eq!(
            response_encoding(&headers_with(header::ACCEPT, "application/json")),
            BodyEncoding::Json
        );
        assert_eq!(
            response_encoding(&headers_with(header::ACCEPT, "application/x-protobuf")),
            BodyEncoding::Proto
        );
    }
}
