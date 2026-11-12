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

"""tools/build_app.py writes MCP App producer bundles (`dist/_aether/mcp_apps/`).

A route compiled with `UIScreen.mcp_app_meta` becomes one self-contained
`text/html;profile=mcp-app` document plus an entry in
`manifest.json`. These tests build a dist/ by hand: a
`LayoutResponse` `.pb` encoded here (the same wire format the bundler writes)
and a page shaped like the SSR's.
"""

import base64
import contextlib
import hashlib
import importlib.util
import io
import json
import os
import re
import shutil
import tempfile
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_TOOLS_DIR = os.path.dirname(_THIS_DIR)
_PROJECT_ROOT = os.path.dirname(_TOOLS_DIR)


def _load(name):
  spec = importlib.util.spec_from_file_location(
      name, os.path.join(_TOOLS_DIR, f"{name}.py")
  )
  if spec is None or spec.loader is None:
    raise ImportError(f"tools/{name}.py not found")
  module = importlib.util.module_from_spec(spec)
  spec.loader.exec_module(module)
  return module


build_app = _load("build_app")


# --- A minimal protobuf encoder (the inverse of build_app._pb_fields). ---


def _varint(n):
  out = bytearray()
  while True:
    b = n & 0x7F
    n >>= 7
    if n:
      out.append(b | 0x80)
    else:
      out.append(b)
      return bytes(out)


def _ld(field, payload):
  if isinstance(payload, str):
    payload = payload.encode("utf-8")
  return _varint(field << 3 | 2) + _varint(len(payload)) + payload


def _vi(field, value):
  return _varint(field << 3) + _varint(value)


def _meta_bytes(
    uri,
    connect=(),
    resource=(),
    frame=(),
    base_uri=(),
    prefers_border=None,
    visibility=(),
    permissions=(),
    domain="",
    entrypoints=(),
):
  out = _ld(1, uri)
  out += b"".join(_ld(2, d) for d in connect)
  out += b"".join(_ld(3, d) for d in resource)
  if prefers_border is not None:
    out += _vi(4, int(prefers_border))
  out += b"".join(_ld(5, v) for v in visibility)
  for ep in entrypoints:
    body = _ld(1, ep["type"])
    if ep.get("title"):
      body += _ld(2, ep["title"])
    if ep.get("icon"):
      body += _ld(3, ep["icon"])
    for k, v in ep.get("args", {}).items():
      body += _ld(4, _ld(1, k) + _ld(2, v))
    out += _ld(6, body)
  out += b"".join(_ld(7, d) for d in frame)
  out += b"".join(_ld(8, d) for d in base_uri)
  if domain:
    out += _ld(9, domain)
  out += b"".join(_ld(10, p) for p in permissions)
  return out


def _layout_response(meta=None):
  # A UIScreen with some unrelated fields around field 30 (`mcp_app_meta`).
  screen = _ld(1, "screen_id") + _vi(7, 3) + _ld(28, _ld(1, "scope"))
  if meta is not None:
    screen += _ld(30, meta)
  screen += _ld(31, _ld(1, "embed"))
  return _ld(1, "lfh_abc") + _ld(2, screen) + _ld(4, "body{}")


_CSP = (
    "script-src 'self' 'sha256-RUNTIMEHASH='; worker-src 'self' blob:;"
    " object-src 'none'; base-uri 'none'"
)


def _page(route="/seat_map", runtime_inline=False, extra_head="", body=""):
  if runtime_inline:
    runtime = (
        '<script type="module" id="__AE_RUNTIME__"'
        ' ae-hash="abc">/*rt*/</script>'
    )
  else:
    runtime = (
        '<script type="module" id="__AE_RUNTIME__"'
        ' src="/_aether/scripts/aether.abc.js" ae-hash="abc"></script>'
    )
  return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta http-equiv="Content-Security-Policy" content="{_CSP}">
  <title>Seat map</title>
  <link rel="icon" href="/favicon.svg" type="image/svg+xml">
  <link rel="apple-touch-icon" href="/apple-touch-icon.png">
  <link rel="canonical" href="https://app.example{route}">
  <style id="__AE_INLINE_STYLES__" ae-styles="app1">.inline{{}}</style><link id="__AE_STYLES__" rel="preload" href="/_aether/styles/aether.app1.css" as="style" ae-styles="app1"><link rel="compression-dictionary" href="/_aether/dict/v1.dict">
  <link rel="stylesheet" href="/_aether/styles/aether-camera.css">
  <link rel="modulepreload" href="/_aether/scripts/aether.abc.js">
  <link rel="modulepreload" href="/_aether/scripts/plugins/overlays.ov1.js">
  <script type="importmap">{{"imports":{{"aether/plugins/overlays":"/_aether/scripts/plugins/overlays.ov1.js"}}}}</script>
  {extra_head}
</head>
<body>
<div id="ae-root">{body}<p>Seats</p></div>
<script id="__AE_STATE__" type="application/json">{{}}</script>
<script id="__AE_SYSTEM__" type="application/json">{{"is_trusted":true}}</script>
{runtime}
<script type="module" ae-route-script="/_aether/scripts/routes/seat_map.r1.js">
window.__ae_expr_manifest={{}};
</script>
<script type="module" id="__AE_BOOT__">window.Aether.boot();</script>
</body>
</html>
"""


def _write(path, content, mode="w"):
  os.makedirs(os.path.dirname(path), exist_ok=True)
  with open(path, mode) as f:
    f.write(content)


def _csp_hash(text):
  digest = hashlib.sha256(text.encode("utf-8")).digest()
  return "'sha256-" + base64.b64encode(digest).decode("ascii") + "'"


def _scripts(html):
  return re.findall(r"<script\b([^>]*)>(.*?)</script>", html, re.DOTALL)


GUEST_JS = "/*guest*/window.Aether.registerPlugin('mcp_app_guest',{});"


class McpAppBundleTest(unittest.TestCase):

  def setUp(self):
    super().setUp()
    self.app = tempfile.mkdtemp(prefix="aether_mcp_app_")
    self.addCleanup(shutil.rmtree, self.app, ignore_errors=True)
    self.dist = os.path.join(self.app, "dist")
    _write(
        os.path.join(self.dist, "_aether/scripts/aether.abc.js"),
        "/*runtime*/var s='</script>';",
    )
    _write(
        os.path.join(self.dist, "_aether/scripts/plugins/overlays.ov1.js"),
        "/*overlays*/",
    )
    _write(os.path.join(self.dist, "_aether/styles/aether.app1.css"), ".app{}")
    _write(
        os.path.join(self.dist, "_aether/styles/aether-camera.css"),
        ".cam{}",
    )

  def add_route(self, route, meta=None, page=None):
    _write(
        os.path.join(self.dist, route + ".pb"),
        _layout_response(meta),
        mode="wb",
    )
    if not isinstance(page, bool) or page:
      _write(
          os.path.join(self.dist, route + ".html"), page or _page("/" + route)
      )

  def sync(self):
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
      entries = build_app.sync_mcp_apps(
          _PROJECT_ROOT, self.app, "dist", guest_js=GUEST_JS
      )
    return entries, out.getvalue()

  def read(self, rel):
    with open(
        os.path.join(self.dist, "_aether", "mcp_apps", rel), encoding="utf-8"
    ) as f:
      return f.read()

  # --- metadata ---

  def test_decodes_mcp_app_meta_from_the_layout_response(self):
    meta = _meta_bytes(
        "ui://flights/seat-map",
        connect=["https://api.flights.example"],
        resource=["https://cdn.flights.example"],
        frame=["https://maps.example"],
        base_uri=["https://flights.example"],
        prefers_border=False,
        visibility=["model", "app"],
        permissions=["clipboardWrite", "camera"],
        domain="https://seat-map.flights.example",
        entrypoints=[{
            "type": "aux_pane",
            "title": "Seat map",
            "icon": "seat",
            "args": {"flightId": "UA123", "cabin": "j"},
        }],
    )
    path = os.path.join(self.dist, "x.pb")
    _write(path, _layout_response(meta), mode="wb")
    got = build_app.read_route_mcp_app_meta(path)
    self.assertEqual(got["resource_uri"], "ui://flights/seat-map")
    self.assertEqual(
        got["csp_connect_domains"], ["https://api.flights.example"]
    )
    self.assertEqual(got["csp_frame_domains"], ["https://maps.example"])
    self.assertEqual(got["csp_base_uri_domains"], ["https://flights.example"])
    self.assertIs(got["prefers_border"], False)
    self.assertEqual(got["permissions"], ["clipboardWrite", "camera"])
    self.assertEqual(got["domain"], "https://seat-map.flights.example")
    self.assertEqual(
        got["entrypoints"][0]["default_arguments"],
        {"flightId": "UA123", "cabin": "j"},
    )

  def test_routes_without_meta_or_malformed_pb_are_not_mcp_apps(self):
    plain = os.path.join(self.dist, "plain.pb")
    _write(plain, _layout_response(None), mode="wb")
    self.assertIsNone(build_app.read_route_mcp_app_meta(plain))
    broken = os.path.join(self.dist, "broken.pb")
    _write(broken, b"\x12\xff\xff\xff\xff\x0f", mode="wb")
    self.assertIsNone(build_app.read_route_mcp_app_meta(broken))
    not_ui = os.path.join(self.dist, "http.pb")
    _write(not_ui, _layout_response(_meta_bytes("https://x")), mode="wb")
    self.assertIsNone(build_app.read_route_mcp_app_meta(not_ui))

  # --- bundles and manifest ---

  def test_writes_the_bundle_and_manifest_for_mcp_app_routes(self):
    self.add_route(
        "flights/seat_map",
        _meta_bytes(
            "ui://flights/seat-map",
            connect=["https://api.example"],
            visibility=["app"],
            permissions=["camera", "geolocation"],
            prefers_border=True,
            entrypoints=[{"type": "inline", "args": {"b": "2", "a": "1"}}],
        ),
    )
    self.add_route("index")  # No mcp_app_meta.
    entries, _ = self.sync()
    self.assertEqual(len(entries), 1)
    with open(
        os.path.join(self.dist, "_aether", "mcp_apps", "manifest.json"),
        encoding="utf-8",
    ) as f:
      manifest = json.load(f)
    self.assertEqual(
        manifest,
        [{
            "uri": "ui://flights/seat-map",
            "mimeType": "text/html;profile=mcp-app",
            "path": "flights/seat_map.mcp_app.html",
            "route": "/flights/seat_map",
            "_meta": {
                "ui": {
                    "csp": {
                        "connectDomains": ["https://api.example"],
                        "resourceDomains": [],
                        "frameDomains": [],
                        "baseUriDomains": [],
                    },
                    "permissions": {"camera": {}, "geolocation": {}},
                    "prefersBorder": True,
                },
                "com.google.aetherux/variants": [{
                    "mimeType": "application/x-aether-pb;profile=mcp-app",
                    "path": "flights/seat_map.pb",
                }],
            },
            "tool_meta": {
                "ui": {
                    "resourceUri": "ui://flights/seat-map",
                    "visibility": ["app"],
                },
            },
            "entrypoints": [
                {"type": "inline", "defaultArguments": {"a": "1", "b": "2"}}
            ],
        }],
    )
    self.assertTrue(
        os.path.isfile(
            os.path.join(
                self.dist,
                "_aether",
                "mcp_apps",
                "flights/seat_map.mcp_app.html",
            )
        )
    )
    pb_out = os.path.join(
        self.dist, "_aether", "mcp_apps", "flights/seat_map.pb"
    )
    self.assertTrue(os.path.isfile(pb_out))
    with open(os.path.join(self.dist, "flights/seat_map.pb"), "rb") as src_pb:
      with open(pb_out, "rb") as dst_pb:
        self.assertEqual(dst_pb.read(), src_pb.read())
    self.assertFalse(
        os.path.exists(
            os.path.join(self.dist, "_aether", "mcp_apps", "index.mcp_app.html")
        )
    )
    self.assertFalse(
        os.path.exists(
            os.path.join(self.dist, "_aether", "mcp_apps", "index.pb")
        )
    )

  def test_bundle_is_self_contained(self):
    self.add_route("seat_map", _meta_bytes("ui://app/seat-map"))
    self.sync()
    html = self.read("seat_map.mcp_app.html")
    # No fetch-inducing reference to the app's own server is left.
    self.assertNotRegex(html, r"""(?:src|href)=["']/_aether/""")
    self.assertNotIn("importmap", html)
    self.assertNotIn("modulepreload", html)
    self.assertNotIn('rel="icon"', html)
    self.assertNotIn("compression-dictionary", html)
    # The SSR markup, the inline stylesheet and the inlined ones.
    self.assertIn("<p>Seats</p>", html)
    self.assertIn(".inline{}", html)
    # The preloaded copy of the already-inlined app sheet is dropped.
    self.assertNotIn(".app{}", html)
    self.assertIn(".cam{}", html)
    # The runtime, inlined in its own tag, with `</script` escaped.
    runtime = [
        body for attrs, body in _scripts(html) if 'id="__AE_RUNTIME__"' in attrs
    ]
    self.assertEqual(runtime, ["/*runtime*/var s='<\\/script>';"])
    # Page-level links that mean nothing inside a host's frame are dropped.
    self.assertNotIn('rel="canonical"', html)

  def test_flag_runs_first_and_plugins_run_before_boot(self):
    self.add_route("seat_map", _meta_bytes("ui://app/seat-map"))
    self.sync()
    html = self.read("seat_map.mcp_app.html")
    order = [
        html.index("window.__AE_MCP_APP__=true;"),
        html.index("/*runtime*/"),
        html.index('ae-mcp-plugin="overlays"'),
        html.index('ae-mcp-plugin="mcp_app_guest"'),
        html.index('id="__AE_BOOT__"'),
    ]
    self.assertEqual(order, sorted(order))
    self.assertLess(
        html.index("Content-Security-Policy"),
        html.index("window.__AE_MCP_APP__=true;"),
    )
    self.assertIn(GUEST_JS, html)

  def test_every_inline_script_is_allowed_by_the_page_csp(self):
    self.add_route("seat_map", _meta_bytes("ui://app/seat-map"))
    self.sync()
    html = self.read("seat_map.mcp_app.html")
    csp = re.search(
        r'http-equiv="Content-Security-Policy" content="([^"]*)"', html
    )
    assert csp is not None
    script_src = next(
        d for d in csp.group(1).split(";") if d.strip().startswith("script-src")
    )
    self.assertIn("'sha256-RUNTIMEHASH='", script_src)  # Kept.
    added = 0
    for attrs, body in _scripts(html):
      if (
          'type="application/json"' in attrs
          or "ae-route-script" in attrs
          or "__AE_BOOT__" in attrs
      ):
        continue  # Data, and scripts the SSR already hashed.
      self.assertIn(_csp_hash(body), script_src, attrs)
      added += 1
    self.assertEqual(added, 4)  # flag, runtime, overlays, guest.
    self.assertEqual(html.count("Content-Security-Policy"), 1)

  def test_page_csp_reflects_mcp_app_resource_and_base_uri_domains(self):
    self.add_route(
        "seat_map",
        _meta_bytes(
            "ui://app/seat-map",
            resource=["https://cdn.flights.example", "https://bad.example; x"],
            base_uri=["https://flights.example"],
        ),
    )
    self.sync()
    html = self.read("seat_map.mcp_app.html")
    csp = re.search(
        r'http-equiv="Content-Security-Policy" content="([^"]*)"', html
    )
    assert csp is not None
    directives = {
        d.strip().split()[0]: d.strip() for d in csp.group(1).split(";")
    }
    self.assertIn("https://cdn.flights.example", directives["script-src"])
    self.assertNotIn("bad.example", directives["script-src"])
    self.assertEqual(directives["base-uri"], "base-uri https://flights.example")

  def test_an_inline_runtime_keeps_its_ssr_hash(self):
    self.add_route(
        "seat_map", _meta_bytes("ui://app/seat-map"), _page(runtime_inline=True)
    )
    self.sync()
    html = self.read("seat_map.mcp_app.html")
    self.assertIn(">/*rt*/</script>", html)
    self.assertNotIn(_csp_hash("/*rt*/"), html)

  def test_markup_inside_scripts_is_not_rewritten(self):
    _write(
        os.path.join(self.dist, "_aether/scripts/aether.abc.js"),
        'var t=\'<link rel="stylesheet" href="/_aether/styles/missing.css">\';',
    )
    self.add_route("seat_map", _meta_bytes("ui://app/seat-map"))
    entries, log = self.sync()
    self.assertEqual(len(entries), 1, log)
    self.assertIn(
        'href="/_aether/styles/missing.css"', self.read("seat_map.mcp_app.html")
    )

  def test_a_missing_asset_skips_the_route(self):
    os.remove(os.path.join(self.dist, "_aether/styles/aether-camera.css"))
    self.add_route("seat_map", _meta_bytes("ui://app/seat-map"))
    self.add_route(
        "other",
        _meta_bytes("ui://app/other"),
        _page("/other").replace(
            '<link rel="stylesheet" href="/_aether/styles/aether-camera.css">',
            "",
        ),
    )
    entries, log = self.sync()
    self.assertEqual([e["uri"] for e in entries], ["ui://app/other"])
    self.assertIn("seat_map: Stylesheet /_aether/styles/aether-camera.css", log)

  def test_local_urls_cannot_escape_dist(self):
    outside = os.path.join(self.app, "secret.js")
    _write(outside, "/*secret*/")
    page = _page().replace(
        '/_aether/scripts/aether.abc.js" ae-hash', '/../secret.js" ae-hash'
    )
    self.add_route("seat_map", _meta_bytes("ui://app/seat-map"), page)
    entries, log = self.sync()
    self.assertEqual(entries, [])
    self.assertIn("/../secret.js is not in dist/", log)

  def test_duplicate_uris_and_missing_pages_are_reported(self):
    self.add_route("a", _meta_bytes("ui://app/same"))
    self.add_route("b", _meta_bytes("ui://app/same"))
    self.add_route("c", _meta_bytes("ui://app/c"), page=False)
    entries, log = self.sync()
    self.assertEqual([e["route"] for e in entries], ["/a"])
    self.assertIn("b: ui://app/same is already exported by a", log)
    self.assertIn("c: no SSR page", log)

  def test_untrusted_sandboxed_routes_and_relative_urls_warn(self):
    page = _page(body='<img src="/images/seat.png">').replace(
        '{"is_trusted":true}',
        '{"is_trusted":false,"sandbox_script":"/_aether/scripts/routes/x.js"}',
    )
    self.add_route("seat_map", _meta_bytes("ui://app/seat-map"), page)
    entries, log = self.sync()
    self.assertEqual(len(entries), 1)
    self.assertIn("sandboxed script handlers", log)
    self.assertIn("1 root-relative URL(s) remain", log)

  def test_rebuilds_replace_earlier_output_only(self):
    self.add_route("seat_map", _meta_bytes("ui://app/seat-map"))
    self.sync()
    out_dir = os.path.join(self.dist, "_aether", "mcp_apps")
    keep = os.path.join(out_dir, "README.txt")
    _write(keep, "not ours")
    _write(os.path.join(out_dir, "seat_map.mcp_app.html.gz"), "x")
    # The screen stops exporting an MCP App.
    self.add_route("seat_map", None)
    entries, _ = self.sync()
    self.assertEqual(entries, [])
    self.assertEqual(os.listdir(out_dir), ["README.txt"])
    os.remove(keep)
    self.sync()
    self.assertFalse(os.path.exists(out_dir))

  def test_routes_under_reserved_directories_are_ignored(self):
    _write(
        os.path.join(self.dist, "_aether", "x.pb"),
        _layout_response(_meta_bytes("ui://app/x")),
        mode="wb",
    )
    _write(
        os.path.join(self.dist, "tokens.android.abc.pb"),
        _layout_response(_meta_bytes("ui://app/t")),
        mode="wb",
    )
    self.assertEqual(build_app.find_mcp_app_routes(self.dist), [])

  def test_inline_text_escaping(self):
    self.assertEqual(
        build_app._inline_script_text("a='</SCRIPT>'", "x"), "a='<\\/SCRIPT>'"
    )
    with self.assertRaises(build_app.McpAppBundleError):
      build_app._inline_script_text("'<!--' + '<script>'", "x")
    self.assertEqual(
        build_app._inline_style_text("a{}</style>"), "a{}<\\/style>"
    )

  def test_real_ssr_golden_page(self):
    golden = os.path.join(
        _PROJECT_ROOT, "client/web/ssr/testdata/golden/blank/index.page.html"
    )
    if not os.path.isfile(golden):
      self.skipTest("SSR goldens are not in this test's runfiles")
    with open(golden, encoding="utf-8") as f:
      page = f.read()
    assets = {}

    def read_local(url):
      return assets.setdefault(url, f"/*{url}*/")

    html, _ = build_app.build_self_contained_mcp_app_html(
        page, read_local, GUEST_JS
    )
    self.assertNotIn("modulepreload", html)
    self.assertNotIn('type="importmap"', html)
    self.assertLess(html.index("__AE_RUNTIME__"), html.index("mcp_app_guest"))
    self.assertLess(html.index("mcp_app_guest"), html.index("__AE_BOOT__"))
    self.assertIn(_csp_hash(build_app._MCP_FLAG_SCRIPT), html)


if __name__ == "__main__":
  unittest.main()
