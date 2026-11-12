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

use crate::handlers::Query;
use axum::{extract::State, response::IntoResponse};
use serde::Deserialize;

use crate::state::ServerState;

#[derive(Deserialize)]
pub struct WebLaunchQuery {
    pub route: String,
    pub theme: Option<String>,
    pub lang: Option<String>,
}

pub async fn handle_web_launch_request(
    headers: axum::http::HeaderMap,
    Query(query): Query<WebLaunchQuery>,
    State(_state): State<ServerState>,
) -> impl IntoResponse {
    let app_cfg = crate::config::get_cached_app_config();
    let app_locale = crate::handlers::layout::negotiate_request_locale(
        &headers,
        query.lang.as_deref(),
        &app_cfg.i18n,
    );
    // Negotiation returns a canonical supported tag, safe to put in the markup.
    let (safe_lang, resolved_dir) =
        crate::negotiate::resolve_screen_locale_and_dir(&app_cfg.i18n, &app_locale, None, None);
    let safe_dir = resolved_dir.as_str();

    let theme_val = query.theme.as_deref().unwrap_or("system");
    let html_shell = format!(
        r#"<!DOCTYPE html>
<html lang="{}" dir="{}">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>Aether Viewport Shell</title>
  <script>
    (function() {{
      var p = new URLSearchParams(window.location.search);
      var t = p.get('theme') || {:?};
      var isDark = t === 'dark' || (t === 'system' && window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches);
      if (isDark) {{
        document.documentElement.classList.add('theme-dark');
        document.documentElement.style.colorScheme = 'dark';
      }} else {{
        document.documentElement.classList.add('theme-light');
        document.documentElement.style.colorScheme = 'light';
      }}
      window.__AETHER_INITIAL_THEME__ = t;
    }})();
  </script>
</head>
<body>
  <div id="root"></div>
  <script type="module" src="/_aether_sdk/aether.js"></script>
  <script type="module">
    window.__AETHER_ROUTE__ = {:?};
    window.__AETHER_INITIAL_THEME__ = {:?};
  </script>
</body>
</html>"#,
        safe_lang, safe_dir, theme_val, query.route, theme_val
    );

    (axum::http::StatusCode::OK, [("Content-Type", "text/html; charset=utf-8")], html_shell)
        .into_response()
}
