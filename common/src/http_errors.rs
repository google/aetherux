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

//! Canonical action-error messages (STATE_SEMANTICS §5).
//!
//! When a `SERVER_ACTION` or `FETCH_RESOURCE` fails, every runtime writes the
//! same text to the error key:
//!
//! * A non-2xx HTTP response gives `HTTP <status> <phrase>`, for example `HTTP 404 Not Found`, and
//!   `<errorStateKey>_status = <status>`. The phrase comes from [`reason_phrase`], never from the
//!   wire: HTTP/2 and HTTP/3 have no reason phrase, and iOS localizes the one it synthesizes. A
//!   code that is not in the table gives `HTTP <status>`.
//! * A failure before any response gives `Network error: <kind>` (see [`NetworkErrorKind`]) and
//!   `<errorStateKey>_status = 0`.
//! * The client-side refusals below give their fixed message and status `0`.
//!
//! The message never carries the URL, query string or body: authors render
//! `err.message` in the UI and URLs can carry tokens. The raw platform error
//! goes to the dev log instead.
//!
//! Callers: the Rust core re-exports these to Android (JNI) and iOS (UniFFI);
//! the web SSR runtime and the browser runtime keep a copy in
//! `client/web/runtime/src/plugins/http_errors.ts`, which
//! `client/web/ssr` tests against this table byte for byte.

/// Suffix of the state key that holds the HTTP status of a failed action
/// (`0` when there was no HTTP response).
pub const ERROR_STATUS_SUFFIX: &str = "_status";

/// The resolved URL was malformed or used a disallowed scheme.
pub const INVALID_URL_MESSAGE: &str = "Invalid URL";
/// An untrusted route asked for plain `http` outside dev mode.
pub const INSECURE_URL_MESSAGE: &str = "Insecure URL";
/// The platform returned something that is not an HTTP response.
pub const INVALID_RESPONSE_MESSAGE: &str = "Invalid response";
/// A 2xx body the layout cannot consume (not UTF-8, not JSON, refused proto).
pub const UNDECODABLE_BODY_MESSAGE: &str = "Undecodable response body";
/// The request body could not be encoded.
pub const INVALID_REQUEST_MESSAGE: &str = "Invalid request";

/// Every code in the IANA HTTP Status Code Registry that has a reason phrase,
/// sorted by code. "(Unused)" entries are omitted.
pub const REASON_PHRASES: &[(u16, &str)] = &[
    (100, "Continue"),
    (101, "Switching Protocols"),
    (102, "Processing"),
    (103, "Early Hints"),
    (200, "OK"),
    (201, "Created"),
    (202, "Accepted"),
    (203, "Non-Authoritative Information"),
    (204, "No Content"),
    (205, "Reset Content"),
    (206, "Partial Content"),
    (207, "Multi-Status"),
    (208, "Already Reported"),
    (226, "IM Used"),
    (300, "Multiple Choices"),
    (301, "Moved Permanently"),
    (302, "Found"),
    (303, "See Other"),
    (304, "Not Modified"),
    (305, "Use Proxy"),
    (307, "Temporary Redirect"),
    (308, "Permanent Redirect"),
    (400, "Bad Request"),
    (401, "Unauthorized"),
    (402, "Payment Required"),
    (403, "Forbidden"),
    (404, "Not Found"),
    (405, "Method Not Allowed"),
    (406, "Not Acceptable"),
    (407, "Proxy Authentication Required"),
    (408, "Request Timeout"),
    (409, "Conflict"),
    (410, "Gone"),
    (411, "Length Required"),
    (412, "Precondition Failed"),
    (413, "Content Too Large"),
    (414, "URI Too Long"),
    (415, "Unsupported Media Type"),
    (416, "Range Not Satisfiable"),
    (417, "Expectation Failed"),
    (421, "Misdirected Request"),
    (422, "Unprocessable Content"),
    (423, "Locked"),
    (424, "Failed Dependency"),
    (425, "Too Early"),
    (426, "Upgrade Required"),
    (428, "Precondition Required"),
    (429, "Too Many Requests"),
    (431, "Request Header Fields Too Large"),
    (451, "Unavailable For Legal Reasons"),
    (500, "Internal Server Error"),
    (501, "Not Implemented"),
    (502, "Bad Gateway"),
    (503, "Service Unavailable"),
    (504, "Gateway Timeout"),
    (505, "HTTP Version Not Supported"),
    (506, "Variant Also Negotiates"),
    (507, "Insufficient Storage"),
    (508, "Loop Detected"),
    (510, "Not Extended"),
    (511, "Network Authentication Required"),
];

/// The IANA reason phrase for `status`, or `None` for an unregistered code.
pub fn reason_phrase(status: u16) -> Option<&'static str> {
    REASON_PHRASES
        .binary_search_by_key(&status, |&(code, _)| code)
        .ok()
        .map(|i| REASON_PHRASES[i].1)
}

/// `HTTP <status> <phrase>`, or `HTTP <status>` when the code has no phrase.
///
/// Takes an `i64` so callers can pass whatever integer their platform uses;
/// a value outside `u16` has no phrase.
pub fn http_error_message(status: i64) -> String {
    match u16::try_from(status).ok().and_then(reason_phrase) {
        Some(phrase) => format!("HTTP {status} {phrase}"),
        None => format!("HTTP {status}"),
    }
}

/// Why a request failed before any HTTP response arrived. Each platform maps
/// its native errors onto this fixed set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkErrorKind {
    /// No connectivity, or the host refused or was unreachable.
    Offline,
    /// The request or connection timed out.
    Timeout,
    /// The host name did not resolve.
    Dns,
    /// TLS negotiation or certificate validation failed.
    Tls,
    /// The request was cancelled.
    Aborted,
    /// Anything else.
    Unknown,
}

impl NetworkErrorKind {
    /// All kinds, in declaration order.
    pub const ALL: [NetworkErrorKind; 6] = [
        NetworkErrorKind::Offline,
        NetworkErrorKind::Timeout,
        NetworkErrorKind::Dns,
        NetworkErrorKind::Tls,
        NetworkErrorKind::Aborted,
        NetworkErrorKind::Unknown,
    ];

    /// The wire token: `offline`, `timeout`, `dns`, `tls`, `aborted`, `unknown`.
    pub fn as_str(self) -> &'static str {
        match self {
            NetworkErrorKind::Offline => "offline",
            NetworkErrorKind::Timeout => "timeout",
            NetworkErrorKind::Dns => "dns",
            NetworkErrorKind::Tls => "tls",
            NetworkErrorKind::Aborted => "aborted",
            NetworkErrorKind::Unknown => "unknown",
        }
    }

    /// Parses a token from [`Self::as_str`]; anything else is `Unknown`.
    pub fn from_token(token: &str) -> NetworkErrorKind {
        Self::ALL.into_iter().find(|k| k.as_str() == token).unwrap_or(NetworkErrorKind::Unknown)
    }

    /// `Network error: <token>`.
    pub fn message(self) -> String {
        format!("Network error: {}", self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted_and_unique() {
        assert!(REASON_PHRASES.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn http_messages() {
        assert_eq!(http_error_message(404), "HTTP 404 Not Found");
        assert_eq!(http_error_message(500), "HTTP 500 Internal Server Error");
        assert_eq!(http_error_message(422), "HTTP 422 Unprocessable Content");
        assert_eq!(http_error_message(599), "HTTP 599");
        assert_eq!(http_error_message(418), "HTTP 418");
        assert_eq!(http_error_message(-1), "HTTP -1");
        assert_eq!(http_error_message(70000), "HTTP 70000");
    }

    #[test]
    fn network_messages() {
        assert_eq!(NetworkErrorKind::Timeout.message(), "Network error: timeout");
        for kind in NetworkErrorKind::ALL {
            assert_eq!(NetworkErrorKind::from_token(kind.as_str()), kind);
        }
        assert_eq!(NetworkErrorKind::from_token("bogus"), NetworkErrorKind::Unknown);
    }
}
