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

//! A verification cache in front of a network [`Authenticator`].
//!
//! - The key is the SHA-256 of the credential headers the verifier reads, so raw tokens and cookies
//!   are never held as map keys.
//! - Only answers are cached (signed in or anonymous). Errors (`401`, `403`, `503`) never are, so a
//!   fixed outage or a new sign-in takes effect at once.
//! - Concurrent misses on one key share a single verifier call.
//! - The map is bounded; when full, the entry closest to expiry is evicted.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::http::{HeaderMap, HeaderName};
use sha2::{Digest, Sha256};

use super::{AuthError, Authenticator, Principal};
use crate::config::AppConfig;

type Key = [u8; 32];

struct Entry {
    value: Option<Principal>,
    expires: Instant,
}

/// Caches the answers of `inner` for `ttl`, keyed by `key_headers`.
pub struct CachingAuthenticator {
    inner: Arc<dyn Authenticator>,
    key_headers: Vec<HeaderName>,
    ttl: Duration,
    max_entries: usize,
    entries: Mutex<HashMap<Key, Entry>>,
    inflight: Mutex<HashMap<Key, Arc<tokio::sync::Mutex<()>>>>,
}

impl CachingAuthenticator {
    pub fn new(
        inner: Arc<dyn Authenticator>,
        key_headers: Vec<HeaderName>,
        ttl: Duration,
        max_entries: usize,
    ) -> Self {
        Self {
            inner,
            key_headers,
            ttl,
            max_entries: max_entries.max(1),
            entries: Mutex::new(HashMap::new()),
            inflight: Mutex::new(HashMap::new()),
        }
    }

    /// The cache key for `headers`, or `None` when the request carries none of
    /// the credential headers (an anonymous request is never looked up).
    fn key(&self, headers: &HeaderMap) -> Option<Key> {
        let mut hasher = Sha256::new();
        let mut any = false;
        for name in &self.key_headers {
            for value in headers.get_all(name) {
                any = true;
                hasher.update(name.as_str().as_bytes());
                hasher.update([0u8]);
                hasher.update(value.as_bytes());
                hasher.update([0u8]);
            }
        }
        any.then(|| hasher.finalize().into())
    }

    fn lookup(&self, key: &Key) -> Option<Option<Principal>> {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        match entries.get(key) {
            Some(e) if e.expires > Instant::now() => Some(e.value.clone()),
            Some(_) => {
                entries.remove(key);
                None
            }
            None => None,
        }
    }

    fn store(&self, key: Key, value: Option<Principal>) {
        if self.ttl.is_zero() {
            return;
        }
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if entries.len() >= self.max_entries && !entries.contains_key(&key) {
            let now = Instant::now();
            entries.retain(|_, e| e.expires > now);
            if entries.len() >= self.max_entries {
                if let Some(oldest) = entries.iter().min_by_key(|(_, e)| e.expires).map(|(k, _)| *k)
                {
                    entries.remove(&oldest);
                }
            }
        }
        entries.insert(key, Entry { value, expires: Instant::now() + self.ttl });
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.lock().unwrap().len()
    }
}

#[async_trait::async_trait]
impl Authenticator for CachingAuthenticator {
    async fn authenticate(&self, headers: &HeaderMap) -> Result<Option<Principal>, AuthError> {
        let Some(key) = self.key(headers) else {
            return self.inner.authenticate(headers).await;
        };
        if let Some(hit) = self.lookup(&key) {
            return Ok(hit);
        }
        let gate = {
            let mut inflight = self.inflight.lock().unwrap_or_else(|e| e.into_inner());
            inflight.entry(key).or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))).clone()
        };
        let result = {
            let _turn = gate.lock().await;
            // Another request may have answered while this one waited.
            if let Some(hit) = self.lookup(&key) {
                Ok(hit)
            } else {
                let result = self.inner.authenticate(headers).await;
                if let Ok(ref value) = result {
                    self.store(key, value.clone());
                }
                result
            }
        };
        {
            let mut inflight = self.inflight.lock().unwrap_or_else(|e| e.into_inner());
            if Arc::strong_count(&gate) <= 2 {
                inflight.remove(&key);
            }
        }
        result
    }

    fn requires_auth(&self, route: &str, app_cfg: &AppConfig) -> bool {
        self.inner.requires_auth(route, app_cfg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header::{AUTHORIZATION, COOKIE};
    use axum::http::HeaderValue;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Counting {
        calls: AtomicUsize,
        fail: bool,
    }

    #[async_trait::async_trait]
    impl Authenticator for Counting {
        async fn authenticate(&self, headers: &HeaderMap) -> Result<Option<Principal>, AuthError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(20)).await;
            if self.fail {
                return Err(AuthError::unavailable("down"));
            }
            Ok(headers.get(COOKIE).map(|_| Principal::new("u_ada", "Ada")))
        }
    }

    fn cache(fail: bool) -> (Arc<Counting>, CachingAuthenticator) {
        let inner = Arc::new(Counting { calls: AtomicUsize::new(0), fail });
        let c = CachingAuthenticator::new(
            inner.clone(),
            vec![COOKIE, AUTHORIZATION],
            Duration::from_secs(30),
            2,
        );
        (inner, c)
    }

    fn cookie(v: &'static str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(COOKIE, HeaderValue::from_static(v));
        h
    }

    #[tokio::test]
    async fn caches_answers_and_shares_concurrent_misses() {
        let (inner, c) = cache(false);
        let h = cookie("sid=abc");
        let (a, b) = tokio::join!(c.authenticate(&h), c.authenticate(&h));
        assert_eq!(a.unwrap().unwrap().account_id, "u_ada");
        assert_eq!(b.unwrap().unwrap().account_id, "u_ada");
        assert_eq!(c.authenticate(&h).await.unwrap().unwrap().account_id, "u_ada");
        assert_eq!(inner.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn never_caches_errors_or_anonymous_lookups_and_stays_bounded() {
        let (inner, c) = cache(true);
        let h = cookie("sid=abc");
        assert!(c.authenticate(&h).await.is_err());
        assert!(c.authenticate(&h).await.is_err());
        assert_eq!(inner.calls.load(Ordering::SeqCst), 2);

        let (inner, c) = cache(false);
        assert_eq!(c.authenticate(&HeaderMap::new()).await.unwrap(), None);
        assert_eq!(c.authenticate(&HeaderMap::new()).await.unwrap(), None);
        assert_eq!(inner.calls.load(Ordering::SeqCst), 2);
        for v in ["sid=1", "sid=2", "sid=3"] {
            c.authenticate(&cookie(v)).await.unwrap();
        }
        assert_eq!(c.len(), 2);
    }

    #[test]
    fn keys_are_digests_not_credentials() {
        let (_, c) = cache(false);
        let key = c.key(&cookie("sid=SECRET_SESSION")).unwrap();
        assert_ne!(&key[..], b"sid=SECRET_SESSION".as_slice());
        assert_ne!(c.key(&cookie("sid=a")), c.key(&cookie("sid=b")));
        assert_eq!(c.key(&HeaderMap::new()), None);
    }
}
