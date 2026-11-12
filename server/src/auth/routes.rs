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

//! Route globs for `server.auth.{public_routes, protected_routes}`.
//!
//! A pattern is a route path. `*` matches one path segment and `**` any number
//! of segments (including none), so `/account/**` covers `/account` and every
//! route below it. Leading and trailing slashes are ignored.

/// A compiled route glob.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteGlob {
    pattern: String,
    segments: Vec<String>,
}

impl RouteGlob {
    /// Compiles `pattern`, or explains why it is not a route glob.
    pub fn parse(pattern: &str) -> Result<Self, String> {
        let trimmed = pattern.trim();
        if !trimmed.starts_with('/') {
            return Err(format!("route pattern \"{pattern}\" must start with '/'"));
        }
        if trimmed.contains(['?', '#']) || trimmed.contains("://") {
            return Err(format!("route pattern \"{pattern}\" must be a path"));
        }
        let segments: Vec<String> = split(trimmed).map(str::to_string).collect();
        for seg in &segments {
            if seg != "*" && seg != "**" && seg.contains('*') {
                return Err(format!(
                    "route pattern \"{pattern}\": '*' must be a whole segment (`/a/*` or `/a/**`)"
                ));
            }
        }
        Ok(Self { pattern: trimmed.to_string(), segments })
    }

    /// The pattern as written.
    pub fn as_str(&self) -> &str {
        &self.pattern
    }

    /// Whether `route` (with or without a leading `/`) matches.
    pub fn matches(&self, route: &str) -> bool {
        let parts: Vec<&str> = split(route).collect();
        matches_from(&self.segments, &parts)
    }
}

fn split(route: &str) -> impl Iterator<Item = &str> {
    route.split('/').filter(|s| !s.is_empty())
}

fn matches_from(pattern: &[String], parts: &[&str]) -> bool {
    match pattern.split_first() {
        None => parts.is_empty(),
        Some((head, rest)) if head == "**" => {
            (0..=parts.len()).any(|skip| matches_from(rest, &parts[skip..]))
        }
        Some((head, rest)) => match parts.split_first() {
            Some((part, tail)) if head == "*" || head == part => matches_from(rest, tail),
            _ => false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs_match_segments() {
        let g = |p: &str| RouteGlob::parse(p).unwrap();
        assert!(g("/watch").matches("watch"));
        assert!(g("/watch").matches("/watch/"));
        assert!(!g("/watch").matches("/watch/later"));
        assert!(g("/account/**").matches("/account"));
        assert!(g("/account/**").matches("/account/settings/privacy"));
        assert!(!g("/account/**").matches("/accounts"));
        assert!(g("/u/*/videos").matches("/u/ada/videos"));
        assert!(!g("/u/*/videos").matches("/u/videos"));
        assert!(g("/**").matches("/"));
        assert!(g("/").matches(""));
    }

    #[test]
    fn malformed_patterns_are_rejected() {
        for bad in ["watch", "/a*b", "/a?x=1", "https://x/y"] {
            assert!(RouteGlob::parse(bad).is_err(), "{bad}");
        }
    }
}
