# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

# Bazel targets for building Aether Studio workbench scripts and assets.

load("//:defs.bzl", "aether_runtime")
load("@rules_rust//rust:defs.bzl", "rust_library")

licenses(["notice"])

package(
    default_applicable_licenses = ["//:license"],
    default_visibility = ["//visibility:public"],
)

exports_files(["aether_app_config.json"])

# Aether Studio's own UI: an Aether app (app/index.tsx), compiled in-process by
# the server and by development builds, served at /_aether/studio.
filegroup(
    name = "studio_app_sources",
    srcs = glob(["app/**/*"]),
)

# Studio's web runtime, built from its own aether_app_config.json like any
# app's and embedded in the server, so Studio never depends on the runtime of
# the app it develops. Always a development build: Studio is a development tool.
aether_runtime(
    name = "studio_runtime",
    config = "aether_app_config.json",
    mode = "development",
    scripts_base = "/_aether/studio/scripts",
)

filegroup(
    name = "dist/scripts/host_bridge",
    srcs = ["dist/scripts/host_bridge.js"],
)

filegroup(
    name = "dist/scripts/dev_pill",
    srcs = ["dist/scripts/dev_pill.js"],
)

filegroup(
    name = "dist/styles/dev_pill",
    srcs = ["dist/styles/dev_pill.css"],
)

# Hermetic compilation of Studio TypeScript scripts
genrule(
    name = "compile_studio_ts",
    srcs = [
        "src/dev_pill.ts",
        "src/host_bridge.ts",
    ],
    outs = [
        "dist/scripts/dev_pill.js",
        "dist/scripts/host_bridge.js",
    ],
    cmd = """
mkdir -p $(@D)/dist/scripts && \
mkdir -p ./studio_src && \
cp $(execpath src/dev_pill.ts) ./studio_src/dev_pill.ts && \
cp $(execpath src/host_bridge.ts) ./studio_src/host_bridge.ts && \
$(execpath //third_party/golang/esbuild/cmd/esbuild:esbuild) ./studio_src/dev_pill.ts --bundle --minify --target=es2020 --outfile=$(execpath dist/scripts/dev_pill.js) && \
$(execpath //third_party/golang/esbuild/cmd/esbuild:esbuild) ./studio_src/host_bridge.ts --bundle --minify --target=es2020 --outfile=$(execpath dist/scripts/host_bridge.js) && \
rm -rf ./studio_src
""",
    tools = ["//third_party/golang/esbuild/cmd/esbuild"],
)

genrule(
    name = "compile_studio_vendor",
    srcs = [
        "//third_party/javascript/codemirror4:lib/codemirror.js",
        "//third_party/javascript/codemirror4:lib/codemirror.css",
        "//third_party/javascript/codemirror4:theme/monokai.css",
        "//third_party/javascript/codemirror4:mode/xml/xml.js",
        "//third_party/javascript/codemirror4:mode/javascript/javascript.js",
        "//third_party/javascript/codemirror4:mode/css/css.js",
        "//third_party/javascript/codemirror4:mode/htmlmixed/htmlmixed.js",
        "//third_party/javascript/codemirror4:mode/jsx/jsx.js",
        "//third_party/javascript/codemirror4:mode/clike/clike.js",
        "//third_party/javascript/codemirror4:mode/swift/swift.js",
        "//third_party/javascript/codemirror4:mode/dart/dart.js",
        "//third_party/javascript/codemirror4:addon/mode/overlay.js",
        "//third_party/javascript/codemirror4:mode/markdown/markdown.js",
        "//third_party/javascript/codemirror4:mode/gfm/gfm.js",
    ],
    outs = [
        "dist/vendor/codemirror/codemirror.js",
        "dist/vendor/codemirror/codemirror.css",
        "dist/vendor/codemirror/theme.css",
        "dist/vendor/codemirror/xml.js",
        "dist/vendor/codemirror/javascript.js",
        "dist/vendor/codemirror/css.js",
        "dist/vendor/codemirror/htmlmixed.js",
        "dist/vendor/codemirror/jsx.js",
        "dist/vendor/codemirror/clike.js",
        "dist/vendor/codemirror/swift.js",
        "dist/vendor/codemirror/dart.js",
        "dist/vendor/codemirror/overlay.js",
        "dist/vendor/codemirror/markdown.js",
        "dist/vendor/codemirror/gfm.js",
    ],
    cmd = "mkdir -p $(@D)/dist/vendor/codemirror && cp $(execpath //third_party/javascript/codemirror4:lib/codemirror.js) $(@D)/dist/vendor/codemirror/codemirror.js && cp $(execpath //third_party/javascript/codemirror4:lib/codemirror.css) $(@D)/dist/vendor/codemirror/codemirror.css && cp $(execpath //third_party/javascript/codemirror4:theme/monokai.css) $(@D)/dist/vendor/codemirror/theme.css && cp $(execpath //third_party/javascript/codemirror4:mode/xml/xml.js) $(@D)/dist/vendor/codemirror/xml.js && cp $(execpath //third_party/javascript/codemirror4:mode/javascript/javascript.js) $(@D)/dist/vendor/codemirror/javascript.js && cp $(execpath //third_party/javascript/codemirror4:mode/css/css.js) $(@D)/dist/vendor/codemirror/css.js && cp $(execpath //third_party/javascript/codemirror4:mode/htmlmixed/htmlmixed.js) $(@D)/dist/vendor/codemirror/htmlmixed.js && cp $(execpath //third_party/javascript/codemirror4:mode/jsx/jsx.js) $(@D)/dist/vendor/codemirror/jsx.js && cp $(execpath //third_party/javascript/codemirror4:mode/clike/clike.js) $(@D)/dist/vendor/codemirror/clike.js && cp $(execpath //third_party/javascript/codemirror4:mode/swift/swift.js) $(@D)/dist/vendor/codemirror/swift.js && cp $(execpath //third_party/javascript/codemirror4:mode/dart/dart.js) $(@D)/dist/vendor/codemirror/dart.js && cp $(execpath //third_party/javascript/codemirror4:addon/mode/overlay.js) $(@D)/dist/vendor/codemirror/overlay.js && cp $(execpath //third_party/javascript/codemirror4:mode/markdown/markdown.js) $(@D)/dist/vendor/codemirror/markdown.js && cp $(execpath //third_party/javascript/codemirror4:mode/gfm/gfm.js) $(@D)/dist/vendor/codemirror/gfm.js",
)

genrule(
    name = "compile_studio_styles",
    srcs = [
        "src/styles/dev_pill.css",
    ],
    outs = [
        "dist/styles/dev_pill.css",
    ],
    cmd = "mkdir -p $$(dirname $(execpath dist/styles/dev_pill.css)) && cp $(execpath src/styles/dev_pill.css) $(execpath dist/styles/dev_pill.css)",
)

genrule(
    name = "compile_studio_images",
    srcs = [
        "src/images/favicon.ico",
        "src/images/aetherux_icon_black.svg",
        "src/images/aetherux_icon_white.svg",
        "src/images/aetherux_logo_black.svg",
        "src/images/aetherux_logo_white.svg",
    ],
    outs = [
        "dist/images/favicon.ico",
        "dist/images/aetherux_icon_black.svg",
        "dist/images/aetherux_icon_white.svg",
        "dist/images/aetherux_logo_black.svg",
        "dist/images/aetherux_logo_white.svg",
    ],
    cmd = "mkdir -p $(@D)/dist/images && cp $(execpath src/images/favicon.ico) $(execpath dist/images/favicon.ico) && cp $(execpath src/images/aetherux_icon_black.svg) $(execpath dist/images/aetherux_icon_black.svg) && cp $(execpath src/images/aetherux_icon_white.svg) $(execpath dist/images/aetherux_icon_white.svg) && cp $(execpath src/images/aetherux_logo_black.svg) $(execpath dist/images/aetherux_logo_black.svg) && cp $(execpath src/images/aetherux_logo_white.svg) $(execpath dist/images/aetherux_logo_white.svg)",
)

filegroup(
    name = "studio_assets",
    srcs = [
        ":compile_studio_images",
        ":compile_studio_styles",
        ":compile_studio_ts",
        ":compile_studio_vendor",
    ],
)

rust_library(
    name = "aether_studio_assets",
    srcs = [":src/embedded_studio_assets.rs"],
    edition = "2021",
)

genrule(
    name = "generate_embedded_studio_assets",
    srcs = [
        ":compile_studio_images",
        ":compile_studio_styles",
        ":compile_studio_ts",
        ":compile_studio_vendor",
        ":studio_app_sources",
        ":studio_runtime",
    ],
    outs = ["src/embedded_studio_assets.rs"],
    cmd = """
echo "// Auto-generated embedded studio assets" > $@
echo "" >> $@

for f in $(execpaths :compile_studio_styles); do
  case "$$f" in
    *dev_pill.css)
      printf '%s' "pub const EMBEDDED_DEV_PILL_CSS: &str = r####\\"" >> $@
      cat "$$f" >> $@
      echo "\\"####;" >> $@
      ;;
  esac
done
echo "" >> $@

for f in $(execpaths :compile_studio_ts); do
  case "$$f" in
    *host_bridge.js)
      printf '%s' "pub const EMBEDDED_HOST_BRIDGE_JS: &str = r####\\"" >> $@
      cat "$$f" >> $@
      echo "\\"####;" >> $@
      ;;
    *dev_pill.js)
      printf '%s' "pub const EMBEDDED_DEV_PILL_JS: &str = r####\\"" >> $@
      cat "$$f" >> $@
      echo "\\"####;" >> $@
      ;;
  esac
done
echo "" >> $@

for f in $(execpaths :compile_studio_vendor); do
  fname=$$(basename "$$f")
  fstem=$$(echo "$$fname" | tr '.' '_' | tr 'a-z' 'A-Z')
  printf '%s' "const VENDOR_$${fstem}: &str = r####\\"" >> $@
  cat "$$f" >> $@
  echo "\\"####;" >> $@
done
echo "" >> $@

for f in $(execpaths :compile_studio_images); do
  fname=$$(basename "$$f")
  case "$$fname" in
    *.svg)
      fstem=$$(echo "$$fname" | tr '.' '_' | tr 'a-z' 'A-Z')
      printf '%s' "const IMAGE_$${fstem}: &str = r####\\"" >> $@
      cat "$$f" >> $@
      echo "\\"####;" >> $@
      ;;
    *.ico)
      echo "pub const EMBEDDED_FAVICON_ICO: &[u8] = &[" >> $@
      hexdump -v -e '1/1 "0x%02x,"' "$$f" >> $@
      echo "];" >> $@
      ;;
  esac
done

echo "" >> $@
echo "pub const EMBEDDED_STUDIO_SOURCES: &[(&str, &str)] = &[" >> $@
for f in $(execpaths :studio_app_sources); do
  rel="$${f#*studio/app/}"
  printf '    ("%s", r####"' "$$rel" >> $@
  cat "$$f" >> $@
  echo '"####),' >> $@
done
echo "];" >> $@
echo "" >> $@

echo "/// Studio's web runtime (:studio_runtime): runtime.json, aether.<hash>.js and its" >> $@
echo "/// lazy chunks, by path under /_aether/studio/scripts/." >> $@
echo "pub const STUDIO_RUNTIME_FILES: &[(&str, &str)] = &[" >> $@
rt=$(execpath :studio_runtime)
for rel in $$(cd $$rt && find -L . -type f ! -name '*.gz' | sort); do
  rel="$${rel#./}"
  printf '    ("%s", r####"' "$$rel" >> $@
  cat "$$rt/$$rel" >> $@
  echo '"####),' >> $@
done
echo "];" >> $@
echo "" >> $@

cat << 'EOF' >> $@

/// A file of Studio's web runtime (`runtime.json`, `aether.<hash>.js`, `plugins/...`).
pub fn studio_runtime_file(rel: &str) -> Option<&'static str> {
    let clean = rel.trim_start_matches('/');
    STUDIO_RUNTIME_FILES.iter().find(|(k, _)| *k == clean).map(|(_, v)| *v)
}

pub fn get_embedded_studio_source(path: &str) -> Option<&'static str> {
    let clean = path.trim_start_matches('/');
    EMBEDDED_STUDIO_SOURCES.iter().find(|(k, _)| *k == clean).map(|(_, v)| *v)
}

pub fn get_embedded_studio_asset(path: &str) -> Option<(&'static str, &'static str)> {
    let clean = path.trim_start_matches('/');
    let stripped = clean.strip_prefix("scripts/").unwrap_or(clean);
    match clean {
        "components/editor.html" => get_embedded_studio_source("components/editor.html").map(|s| (s, "text/html; charset=utf-8")),
        "styles/studio.css" => get_embedded_studio_source("styles/studio.css").map(|s| (s, "text/css; charset=utf-8")),
        "scripts/host_bridge.js" | "host_bridge.js" => Some((EMBEDDED_HOST_BRIDGE_JS, "application/javascript; charset=utf-8")),
        "scripts/dev_pill.js" | "dev_pill.js" => Some((EMBEDDED_DEV_PILL_JS, "application/javascript; charset=utf-8")),
        "styles/dev_pill.css" | "dev_pill.css" => Some((EMBEDDED_DEV_PILL_CSS, "text/css; charset=utf-8")),
        "vendor/codemirror/codemirror.js" => Some((VENDOR_CODEMIRROR_JS, "application/javascript; charset=utf-8")),
        "vendor/codemirror/codemirror.css" => Some((VENDOR_CODEMIRROR_CSS, "text/css; charset=utf-8")),
        "vendor/codemirror/theme.css" => Some((VENDOR_THEME_CSS, "text/css; charset=utf-8")),
        "vendor/codemirror/xml.js" => Some((VENDOR_XML_JS, "application/javascript; charset=utf-8")),
        "vendor/codemirror/javascript.js" => Some((VENDOR_JAVASCRIPT_JS, "application/javascript; charset=utf-8")),
        "vendor/codemirror/css.js" => Some((VENDOR_CSS_JS, "application/javascript; charset=utf-8")),
        "vendor/codemirror/htmlmixed.js" => Some((VENDOR_HTMLMIXED_JS, "application/javascript; charset=utf-8")),
        "vendor/codemirror/jsx.js" => Some((VENDOR_JSX_JS, "application/javascript; charset=utf-8")),
        "vendor/codemirror/clike.js" => Some((VENDOR_CLIKE_JS, "application/javascript; charset=utf-8")),
        "vendor/codemirror/swift.js" => Some((VENDOR_SWIFT_JS, "application/javascript; charset=utf-8")),
        "vendor/codemirror/dart.js" => Some((VENDOR_DART_JS, "application/javascript; charset=utf-8")),
        "vendor/codemirror/overlay.js" => Some((VENDOR_OVERLAY_JS, "application/javascript; charset=utf-8")),
        "vendor/codemirror/markdown.js" => Some((VENDOR_MARKDOWN_JS, "application/javascript; charset=utf-8")),
        "vendor/codemirror/gfm.js" => Some((VENDOR_GFM_JS, "application/javascript; charset=utf-8")),
        "images/aetherux_icon_black.svg" => Some((IMAGE_AETHERUX_ICON_BLACK_SVG, "image/svg+xml")),
        "images/aetherux_icon_white.svg" => Some((IMAGE_AETHERUX_ICON_WHITE_SVG, "image/svg+xml")),
        "images/aetherux_logo_black.svg" => Some((IMAGE_AETHERUX_LOGO_BLACK_SVG, "image/svg+xml")),
        "images/aetherux_logo_white.svg" => Some((IMAGE_AETHERUX_LOGO_WHITE_SVG, "image/svg+xml")),
        _ => match stripped {
            "host_bridge.js" => Some((EMBEDDED_HOST_BRIDGE_JS, "application/javascript; charset=utf-8")),
            "dev_pill.js" => Some((EMBEDDED_DEV_PILL_JS, "application/javascript; charset=utf-8")),
            _ => None,
        },
    }
}

pub fn get_embedded_studio_asset_bytes(path: &str) -> Option<(&'static [u8], &'static str)> {
    let clean = path.trim_start_matches('/');
    match clean {
        "images/favicon.ico" | "favicon.ico" => Some((EMBEDDED_FAVICON_ICO, "image/x-icon")),
        _ => None,
    }
}
EOF
""",
)
