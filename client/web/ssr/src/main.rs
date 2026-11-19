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

use aether_web_ssr;
use std::io::{self, Read, Write};

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let parse_back = args.contains(&"--parse-back".to_string());
    let render_html = args.contains(&"--render-html".to_string());
    let render_package = args.contains(&"--render-package".to_string());

    if !parse_back && !render_html && !render_package {
        eprintln!("[Aether Web SSR] Edge engine initialized. Listening for dynamic layout packets on STDIN...");
    }

    // Read raw bytes from STDIN
    let mut buffer = Vec::new();
    io::stdin().read_to_end(&mut buffer)?;

    if buffer.is_empty() {
        eprintln!("[Aether Web SSR Error] Egress payload is empty. Shutting down.");
        std::process::exit(1);
    }

    if render_package {
        #[derive(serde::Deserialize)]
        struct PackageInput {
            template_base64: Option<String>,
            state: Option<serde_json::Value>,
            custom_css: Option<String>,
        }
        #[derive(serde::Serialize)]
        struct PackageOutput {
            html: String,
            style: String,
            script: String,
            state: serde_json::Value,
        }

        fn decode_b64(input: &str) -> Option<Vec<u8>> {
            let mut out = Vec::new();
            let mut buf: u32 = 0;
            let mut bits = 0;
            for &b in input.as_bytes() {
                let val = match b {
                    b'A'..=b'Z' => b - b'A',
                    b'a'..=b'z' => b - b'a' + 26,
                    b'0'..=b'9' => b - b'0' + 52,
                    b'+' => 62,
                    b'/' => 63,
                    b'=' | b'\r' | b'\n' | b' ' => continue,
                    _ => return None,
                } as u32;
                buf = (buf << 6) | val;
                bits += 6;
                if bits >= 8 {
                    bits -= 8;
                    out.push((buf >> bits) as u8);
                    buf &= (1 << bits) - 1;
                }
            }
            Some(out)
        }

        let (proto_bytes, state_val, custom_css_val) =
            match serde_json::from_slice::<PackageInput>(&buffer) {
                Ok(input) => {
                    let proto_b = if let Some(ref b64) = input.template_base64 {
                        match decode_b64(b64) {
                            Some(b) => b,
                            None => {
                                eprintln!(
                                    "[Aether Web SSR Error] Invalid base64 in template_base64"
                                );
                                std::process::exit(1);
                            }
                        }
                    } else {
                        buffer.clone()
                    };
                    (
                        proto_b,
                        input.state.unwrap_or(serde_json::json!({})),
                        input.custom_css.unwrap_or_default(),
                    )
                }
                Err(_) => (buffer.clone(), serde_json::json!({}), String::new()),
            };

        let screen = match aether_web_ssr::parse_upb_screen_from_bytes(&proto_bytes) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("[Aether Web SSR Error] Failed to parse Protobuf screen: {}", e);
                std::process::exit(1);
            }
        };

        let reg = aether_web_ssr::css::AtomicStyleRegistry::new(
            aether_web_ssr::css::CompilationMode::Development,
        )
        .freeze();
        let artifacts = match aether_web_ssr::transcode_upb_screen_direct(
            &screen,
            "",
            "",
            "",
            &serde_json::to_string(&state_val).unwrap_or_default(),
            true,
            &reg,
        ) {
            Ok(a) => a,
            Err(e) => {
                eprintln!("[Aether Web SSR Error] Transcoding failed: {}", e);
                std::process::exit(1);
            }
        };
        let html = artifacts.shell_root_html;

        let style_content = format!(
            "{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
            aether_web_ssr::get_aether_base_css(),
            aether_web_ssr::get_aether_components_css(),
            aether_web_ssr::get_aether_docs_css(),
            aether_web_ssr::get_aether_base_web_css(),
            aether_web_ssr::get_aether_components_web_css(),
            aether_web_ssr::get_aether_docs_web_css(),
            aether_web_ssr::get_aether_docs_theme_css(),
            aether_web_ssr::get_aether_docs_theme_web_css(),
            custom_css_val
        );

        let output =
            PackageOutput { html, style: style_content, script: String::new(), state: state_val };

        let out_str = serde_json::to_string(&output)?;
        io::stdout().write_all(out_str.as_bytes())?;
        io::stdout().flush()?;
        return Ok(());
    }

    if render_html {
        let screen = match aether_web_ssr::parse_upb_screen_from_bytes(&buffer) {
            Ok(s) => s,
            Err(e) => {
                eprintln!(
                    "[Aether Web SSR Error] Failed to parse UPB Protobuf screen from stdin: {}",
                    e
                );
                std::process::exit(1);
            }
        };
        let reg = aether_web_ssr::css::AtomicStyleRegistry::new(
            aether_web_ssr::css::CompilationMode::Development,
        )
        .freeze();
        let artifacts = match aether_web_ssr::transcode_upb_screen_direct(
            &screen, "", "", "", "{}", true, &reg,
        ) {
            Ok(a) => a,
            Err(e) => {
                eprintln!("[Aether Web SSR Error] Transcoding failed: {}", e);
                std::process::exit(1);
            }
        };
        let html = artifacts.shell_root_html;
        io::stdout().write_all(html.as_bytes())?;
        io::stdout().flush()?;
        return Ok(());
    }

    if parse_back {
        let start = std::time::Instant::now();
        let screen = match aether_web_ssr::parse_upb_screen_from_bytes(&buffer) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("[Aether Web SSR Error] Failed to parse UPB Protobuf: {}", e);
                std::process::exit(1);
            }
        };
        let decode_latency = start.elapsed().as_micros() as u64;
        let reg = aether_web_ssr::css::AtomicStyleRegistry::new(
            aether_web_ssr::css::CompilationMode::Development,
        )
        .freeze();
        let artifacts = match aether_web_ssr::transcode_upb_screen_direct(
            &screen, "", "", "", "{}", true, &reg,
        ) {
            Ok(a) => a,
            Err(e) => {
                eprintln!("[Aether Web SSR Error] Transcoding failed: {}", e);
                std::process::exit(1);
            }
        };
        let hex_string: String = buffer.iter().map(|b| format!("{:02x}", b)).collect();
        let telemetry_packet = serde_json::json!({
            "screen_id": screen.screen_id().to_str().unwrap_or(""),
            "decode_latency_us": decode_latency,
            "protobuf_size": buffer.len(),
            "html_size": artifacts.shell_root_html.len(),
            "protobuf_hex": hex_string
        });
        let out_str = serde_json::to_string(&telemetry_packet).unwrap();
        io::stdout().write_all(out_str.as_bytes())?;
        io::stdout().flush()?;
        return Ok(());
    }

    // Default flow: parse UPB screen and emit artifacts
    let screen = match aether_web_ssr::parse_upb_screen_from_bytes(&buffer) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[Aether Web SSR Error] Failed to parse UPB Protobuf screen: {}", e);
            std::process::exit(1);
        }
    };

    let reg = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    let artifacts =
        match aether_web_ssr::transcode_upb_screen_direct(&screen, "", "", "", "{}", true, &reg) {
            Ok(a) => a,
            Err(e) => {
                eprintln!("[Aether Web SSR Error] Transcoding failed: {}", e);
                std::process::exit(1);
            }
        };

    eprintln!(
        "[Aether Web SSR Success] Transcoded UPB Protobuf layout screen '{}'. Proto size: {}B, HTML size: {}B",
        screen.screen_id().to_str().unwrap_or(""),
        buffer.len(),
        artifacts.shell_root_html.len()
    );

    io::stdout().write_all(artifacts.shell_root_html.as_bytes())?;
    io::stdout().flush()?;

    Ok(())
}
