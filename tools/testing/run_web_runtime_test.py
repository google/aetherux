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

"""Source-tree invariant guards for Aether UX (kept lean per Phase 2 / Move 7).

Runtime behavior is verified by real compiled unit tests across Rust
(`//compilers/jsx:aether_compiler_test`,
`//client/web/ssr:aether_web_ssr_test`),
Android (`//client/android/compose:aether_client_android_test`),
and iOS (`//client/ios/swiftui:aether_client_ios_test`).
This script preserves only the repository content-scan and build-config
invariants
invoked by `bin/aether`.

The same checks run two ways. `bin/aether test web` (or running this file
directly) sees a full checkout. The Bazel target
`//tools:run_web_runtime_test` sees the
runfiles copy of the tree, which holds exactly the files that target declares as
`data`, so every input read here must be listed there; a missing one fails.
"""

import json
import math
import os
import re
import sys
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_PROJECT_ROOT = os.path.abspath(os.path.join(_THIS_DIR, "..", ".."))

# Floor for the retired-engine content scan. Under Bazel the scan sees only the
# files declared as `data`; if that list ever stops delivering the tree, the scan
# would pass over nothing, so it fails instead.
_MIN_SCANNED_FILES = 100


def _read(rel_path):
    """Returns the text of a project-root-relative file; a missing file is a failure."""
    path = os.path.join(_PROJECT_ROOT, rel_path)
    assert os.path.exists(path), f"{rel_path} must exist (looked under {_PROJECT_ROOT})"
    with open(path, "r", encoding="utf-8") as f:
        return f.read()


def _report(label, checked):
    """Prints the outcome of a fixed-input check. Seeing no input is a skip, not a pass."""
    if checked == 0:
        raise unittest.SkipTest(f"{label}: no inputs were checked")
    print(f"   ✅ [PASS] {label} ({checked} files)")


def test_camelcase_style_bindings_direct_cssom_assignment():
  # Style binding specs are emitted camelCase (style.backgroundColor). CSSOM
  # setProperty() requires kebab-case and silently ignores anything else, so
  # every path that applies a `style.*` binding must assign the property
  # directly.
  #
  # `attr_spec.ts` is where all three of the others now read a spec from; it
  # has to be listed or this guard covers nothing.
  style_binding_paths = [
      "client/web/runtime/src/attr_spec.ts",
      "client/web/runtime/src/aether.ts",
      "client/web/runtime/src/plugins/range_patching.ts",
      "client/web/runtime/src/plugins/state.ts",
  ]
  checked = 0
  for path in style_binding_paths:
    src = _read(path)
    checked += 1
    assert (
        "style.setProperty(attrName.slice" not in src
    ), f"{path} must not apply camelCase style specs via setProperty()"
    assert (
        "style.setProperty(targetSpec.slice" not in src
    ), f"{path} must not apply camelCase style specs via setProperty()"
    assert (
        "style.setProperty(prop," not in src
        or 'prop.startsWith("--")' in src
        or "prop.startsWith('--')" in src
    ), (
        f"{path} may only reach setProperty() for a custom property (--x), "
        "which is the one kind of style name that is never camelCase"
    )
  _report(
      "camelCase style bindings applied via direct CSSOM assignment verified",
      checked,
  )


def test_mobile_boa_runtime_and_security_guardrails():
  # 1. Guard against the retired script engines creeping back in.
  retired = {
        "quickjs": re.compile(r"quickjs", re.IGNORECASE),
        # `wasm3` must not match the `wasm32` target_arch, which is legitimate.
        "wasm3": re.compile(r"wasm3(?![0-9])", re.IGNORECASE),
    }
  scan_ext = (".rs", ".kt", ".swift", ".ts", ".tsx", ".js", ".py", ".md", ".toml", ".json")
  skip_dirs = {".git", "node_modules", "target", "dist", "__pycache__", ".cache", "build"}
  this_file = os.path.abspath(__file__)
  offenders = []
  scanned = 0
  for root, dirs, files in os.walk(_PROJECT_ROOT):
    dirs[:] = [d for d in dirs if d not in skip_dirs]
    for name in files:
      if not name.endswith(scan_ext):
        continue
      path = os.path.join(root, name)
      if os.path.abspath(path) == this_file:
        continue  # this guard names the retired engines on purpose
      try:
        with open(path, "r", encoding="utf-8") as f:
          content = f.read()
      except (UnicodeDecodeError, OSError):
        continue
      scanned += 1
      for engine, pattern in retired.items():
        hit = pattern.search(content)
        if hit:
          line_no = content.count("\n", 0, hit.start()) + 1
          offenders.append(
                        f"{os.path.relpath(path, _PROJECT_ROOT)}:{line_no} mentions '{engine}'"
                    )
  assert scanned >= _MIN_SCANNED_FILES, (
      f"Retired script-engine scan covered only {scanned} files under"
      f" {_PROJECT_ROOT} (expected at least {_MIN_SCANNED_FILES}). Under Bazel"
      " this means the `data` of //tools:run_web_runtime_test no longer"
      " delivers the source tree into runfiles, and the scan would pass"
      " vacuously."
  )
  assert not offenders, (
      "Retired script engines must not be referenced. Aether runs JavaScript on"
      " Boa: pure Rust, compiled into the core crate behind the `boa_scripting`"
      " cargo feature, with no wasm artifact and no C++ proxy. Offenders:\n  "
      + "\n  ".join(sorted(offenders))
  )

  # 2. Verify Boa budget enforcement and unwind panic recovery configuration.
  boa_content = _read("core/src/boa_runtime.rs")

  assert "max_buffer_size" in boa_content, (
        "SECURITY_SCRIPT_MAX_BUFFER_BYTES must be enforced via "
        "HostHooks::max_buffer_size in core/src/boa_runtime.rs"
    )
  assert "check_script_budget" in boa_content, (
        "core/src/boa_runtime.rs must enforce the execution ceiling and native "
        "work budget at the JS->Rust boundary"
    )
  assert "native_work_units" in boa_content, (
        "The native work counter must live in ActiveState (rebuilt per invocation)"
    )

  panic_strategy_sources = [
        "core/BUILD",
        "client/core/android/BUILD",
    ]
  checked = 0
  for rel_path in panic_strategy_sources:
    build_content = _read(rel_path)
    checked += 1
    assert '"-Cpanic=unwind"' in build_content or 'panic = "unwind"' in build_content, (
            f"{rel_path} must declare unwind panic strategy for host execution"
        )
  print(
        f"   ✅ [PASS] Retired script-engine content scan ({scanned} files) & Boa budget "
        "invariants verified"
    )
  _report("Boa unwind panic-strategy invariant verified", checked)


def test_oss_cleanliness():
  oss_files = [
        "tools/build_app.py",
        "tools/scaffolder.py",
        "settings.gradle.kts",
        "client/android/harness/settings.gradle.kts",
        "client/android/harness/app/build.gradle.kts",
        "client/ios/harness/Package.swift",
    ]
  checked = 0
  for path in oss_files:
    content = _read(path)
    checked += 1
    assert (
        "google" + "3"
    ) not in content, f"{path} must not contain internal workspace references"
    assert (
        "bl" + "aze-bin"
    ) not in content, (
        f"{path} must not contain internal output directory references"
    )
    assert (
        "experimental/" + "users"
    ) not in content, f"{path} must not contain internal depot paths"
  _report("Open-Source Cleanliness verified", checked)


def test_web_runtime_boot_contract():
    # The runtime side of the web boot contract (docs/web.md, "Boot sequence").
    # `__AE_RUNTIME__` is a definition bundle: while it evaluates it installs
    # the `Aether` API and nothing else. The initial hydration is started only
    # by the page's `__AE_BOOT__` tag calling `Aether.boot()`, exactly once.
    # The SSR side (tag order, one boot tag, no legacy trailer) is pinned by
    # `test_engine_chunk_phase_order_is_identical_for_warm_and_cold` in
    # client/web/ssr/src/web.rs; this guard pins the runtime.
    path = "client/web/runtime/src/aether.ts"
    src = _read(path)

    # D4 -- boot is explicit and singular.
    boot_fn = re.search(r"\n  function boot\(\): void \{\n(.*?)\n  \}\n", src, re.DOTALL)
    assert boot_fn, f"{path} must define `function boot(): void` at the IIFE top level"
    boot_body = boot_fn.group(1)
    assert "throw new Error('[Aether Engine] Aether.boot() was called twice')" in boot_body, (
        f"{path}: a second boot() call must throw, not return"
    )
    assert "init(document.body)" in boot_body, f"{path}: boot() must be what calls init(document.body)"
    assert src.count("init(document.body)") == 1, (
        f"{path}: init(document.body) may appear only inside boot(); the runtime never "
        "starts the initial hydration on its own"
    )
    assert "win.Aether.ready = true" in boot_body and src.count("win.Aether.ready = true") == 1, (
        f"{path}: `Aether.ready` flips only inside boot()"
    )
    assert "ready: false," in src, (
        f"{path}: the API must be installed with `ready: false`; plugins initialise inside "
        "the first init(), after state hydration"
    )
    assert re.search(r"\n    boot: boot,\n", src), f"{path}: `boot` must be exposed on the Aether API"

    # No self-boot and no legacy pre-boot queue. Each of these was a way for
    # the runtime to decide *when* the page boots; that decision now belongs
    # to the document.
    for banned, why in (
        ("__ae_q", "the pre-boot callback queue is gone; companions listen for aether:init-complete"),
        ("DOMContentLoaded", "the boot module runs at readyState 'interactive' by construction"),
        ("readyState", "no readyState scheduling: __AE_BOOT__ is a deferred module script"),
        ("queueMicrotask(() => boot", "boot is never scheduled by the runtime"),
        ("function bootstrap(", "the bootstrap() wrapper was replaced by boot()"),
    ):
        assert banned not in src, f"{path} must not contain `{banned}`: {why}"

    # D1 -- the runtime does not observe the program bundle while evaluating.
    # `Aether.helpers` is read at call time (executeAction) and never captured
    # by a top-level statement; the module's tag and manifest key are not the
    # runtime's business at all.
    for banned in ("ID_MODULE", "__ae_expr_manifest"):
        assert banned not in src, (
            f"{path} must not reference `{banned}`: the runtime must not look at the "
            "program bundle while it evaluates"
        )
    top_level_helper_reads = [
        f"{path}:{i}: {line.strip()}"
        for i, line in enumerate(src.splitlines(), 1)
        if re.match(r"  \S", line) and ".helpers" in line
    ]
    assert not top_level_helper_reads, (
        "Aether.helpers must not be read by an IIFE top-level statement (it is filled by "
        "the route script, which may evaluate later):\n  " + "\n  ".join(top_level_helper_reads)
    )
    _report("Web runtime boot contract (explicit, singular boot; no self-boot; no eval-time module reads) verified", 1)


# The kernel is `src/aether.ts` plus the two leaf modules it imports. It must
# stay small and dependency-free: every page pays for it before any plugin
# loads, and the plugins build on its contract. A new capability goes in a
# plugin (README.md, "Where code goes"): a plugin can claim its own comment tag
# during the kernel's walk (`claims`), bind its markup (`hydrate`), register an
# attribute handler (`Aether.attributeHandlers`) and read the kernel's slot
# registry (`Aether._slotRegistry`), so the kernel needs no new code for it.
#
# Each file maps to the only modules it may import, and to a ceiling on its
# code lines (comments and blank lines are free, so documenting it is never
# penalized). A ceiling is a ratchet: lower it when a file shrinks; raising it
# needs a reason the owner signs off on, stated in the commit message.
# `range_patching.ts` is a plugin, but every page with a list loads it, so it
# is held to the same discipline.
_RUNTIME_FOOTPRINT = {
    "client/web/runtime/src/aether.ts": ({"./attr_spec", "./constants"}, 1208),
    "client/web/runtime/src/attr_spec.ts": ({"./constants"}, 201),
    # A const enum and pure tables, erased or inlined at build time.
    "client/web/runtime/src/constants.ts": (set(), None),
    "client/web/runtime/src/plugins/range_patching.ts": (
        {"../attr_spec", "../constants", "../trusted_types"},
        2224,
    ),
}

_IMPORT_SPECIFIER = re.compile(
    r"""^\s*(?:import|export)\b[^;]*?\bfrom\s+['"]([^'"]+)['"]|"""
    r"""^\s*import\s+['"]([^'"]+)['"]|\bimport\(\s*['"]([^'"]+)['"]""",
    re.MULTILINE | re.DOTALL,
)


def _code_line_count(src):
    """Lines that are neither blank nor only a comment."""
    src = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), src, flags=re.DOTALL)
    return sum(
        1 for line in src.splitlines() if line.strip() and not line.strip().startswith("//")
    )


def test_web_runtime_kernel_footprint():
    where = (
        "Put the code in a plugin instead (client/web/runtime/README.md, \"Where code "
        "goes\"); see client/web/runtime/AGENTS.md."
    )
    failures = []
    for path, (allowed, ceiling) in sorted(_RUNTIME_FOOTPRINT.items()):
        src = _read(path)
        imported = {
            next(g for g in m.groups() if g) for m in _IMPORT_SPECIFIER.finditer(src)
        }
        extra = sorted(imported - allowed)
        if extra:
            failures.append(
                f"{path} imports {extra}; it may import only {sorted(allowed) or 'nothing'}."
            )
        if ceiling is not None:
            lines = _code_line_count(src)
            if lines > ceiling:
                failures.append(
                    f"{path} has {lines} code lines, over its ceiling of {ceiling} "
                    f"(+{lines - ceiling})."
                )
            elif lines < ceiling:
                print(
                    f"   ℹ️  {path} is {ceiling - lines} code lines under its ceiling; "
                    f"lower _RUNTIME_FOOTPRINT to {lines}."
                )
    assert not failures, "\n".join(failures + [where])
    _report("Web runtime kernel footprint (imports and code-line ceilings)", len(_RUNTIME_FOOTPRINT))


# Floor for the sink scan, for the same reason as _MIN_SCANNED_FILES: as a
# bazel test the scan sees the `runtime_sources` filegroup, and if that ever
# stops delivering src/**/*.ts the ledger would be compared against nothing.
_MIN_RUNTIME_SOURCES = 30


def test_web_runtime_sink_ledger():
    # Ratchet on the runtime's script and HTML sinks (`Function(`, `eval(`,
    # `innerHTML =`, `createContextualFragment(`, `createElement('script')`,
    # `srcdoc =`, wildcard `postMessage`, ...). The ledger pins today's count
    # per file per pattern; the counts here must equal it exactly, so a new
    # sink cannot land silently and removing one means lowering its number in
    # the same change. The end state for `Function(` outside the sandbox
    # runner is zero.
    ledger_rel = "client/web/runtime/test/sink_ledger.json"
    ledger = json.loads(_read(ledger_rel))
    patterns = {name: re.compile(rx) for name, rx in ledger["patterns"].items()}
    expected = ledger["counts"]

    src_root = os.path.join(_PROJECT_ROOT, "client", "web", "runtime")
    sources = []
    for root, _dirs, files in os.walk(os.path.join(src_root, "src")):
        for name in files:
            if name.endswith(".ts"):
                sources.append(os.path.join(root, name))
    assert len(sources) >= _MIN_RUNTIME_SOURCES, (
        f"Sink scan found only {len(sources)} runtime sources under {src_root}/src "
        f"(expected at least {_MIN_RUNTIME_SOURCES}); as a bazel test this means the "
        "`runtime_sources` filegroup is no longer delivering them and the ledger would pass vacuously."
    )

    actual = {}
    for path in sorted(sources):
        with open(path, "r", encoding="utf-8") as f:
            content = f.read()
        row = {}
        for name, rx in patterns.items():
            hits = [m.start() for m in rx.finditer(content)]
            if hits:
                row[name] = len(hits)
        if row:
            actual[os.path.relpath(path, src_root).replace(os.sep, "/")] = row

    problems = []
    for rel in sorted(set(actual) | set(expected)):
        got, want = actual.get(rel, {}), expected.get(rel, {})
        for name in sorted(set(got) | set(want)):
            g, w = got.get(name, 0), want.get(name, 0)
            if g > w:
                problems.append(
                    f"{rel}: {g} x `{name}` but the ledger allows {w}. New sinks are not "
                    "accepted; use the existing safe path (ids into the expression "
                    "manifest, DOM construction, or the sandbox plugin)."
                )
            elif g < w:
                problems.append(
                    f"{rel}: {g} x `{name}` but the ledger still says {w}. Lower it in "
                    f"{ledger_rel} in this same change (delete the entry at zero)."
                )
    assert not problems, "Web runtime sink ledger is out of step:\n  " + "\n  ".join(problems)
    total = sum(sum(row.values()) for row in actual.values())
    _report(f"Web runtime sink ledger matches ({total} pinned sinks in {len(sources)} sources)", len(sources))


def _runtime_sources():
    """(project-relative path, text) for every client/web/runtime/src/**/*.ts."""
    src_root = os.path.join(_PROJECT_ROOT, "client", "web", "runtime", "src")
    out = []
    for root, _dirs, files in os.walk(src_root):
        for name in files:
            if name.endswith(".ts"):
                path = os.path.join(root, name)
                with open(path, "r", encoding="utf-8") as f:
                    out.append((os.path.relpath(path, _PROJECT_ROOT).replace(os.sep, "/"), f.read()))
    return sorted(out)


# The HTML-parsing sinks Trusted Types guards; the value has to be minted by
# `trustedHTML(` (src/trusted_types.ts) in the same statement.
_TT_HTML_SINKS = re.compile(
    r"\binnerHTML\s*=(?!=)|\bouterHTML\s*=(?!=)|\binsertAdjacentHTML\s*\(|"
    r"\bcreateContextualFragment\s*\(|\bsrcdoc\s*=(?!=)|\bparseFromString\s*\("
)
# `X = document.createElement('script')`: X's `.src` is a TrustedScriptURL sink.
_TT_SCRIPT_ELEMENT = re.compile(r"\b(\w+)\s*=\s*document\.createElement\(\s*['\"]script['\"]\s*\)")


def test_web_runtime_trusted_types_sinks():
  # CSP phase U6f: the server sends `require-trusted-types-for 'script';
  # trusted-types aether` (Report-Only now, enforced later). Every sink in
  # the runtime goes through the one `aether` policy (src/trusted_types.ts),
  # so that turning enforcement on breaks nothing and narrowing the policy
  # is a change in one file. A sink that bypasses it is a report today and
  # a thrown TypeError once enforced.
  policy_rel = "client/web/runtime/src/trusted_types.ts"
  sources = _runtime_sources()
  assert len(sources) >= _MIN_RUNTIME_SOURCES, (
      f"Trusted Types scan found only {len(sources)} runtime sources "
      f"(expected at least {_MIN_RUNTIME_SOURCES}); the "
      "`runtime_sources` filegroup is not delivering them."
  )
  offenders = []
  sinks = 0
  for rel, text in sources:
    if rel == policy_rel:
      continue
    lines = text.splitlines()
    for i, line in enumerate(lines, 1):
      stripped = line.strip()
      if stripped.startswith(("//", "*", "/*")):
        continue
      m = _TT_HTML_SINKS.search(line)
      if m:
        sinks += 1
        if "trustedHTML(" not in line[m.end() :]:
          offenders.append(
              f"{rel}:{i}: HTML sink without trustedHTML(): {stripped}"
          )
    for var in set(_TT_SCRIPT_ELEMENT.findall(text)):
      src_rx = re.compile(r"\b" + re.escape(var) + r"\.src\s*=(?!=)")
      for i, line in enumerate(lines, 1):
        m = src_rx.search(line)
        if m:
          sinks += 1
          if "trustedScriptURL(" not in line[m.end() :]:
            offenders.append(
                f"{rel}:{i}: script src without trustedScriptURL():"
                f" {line.strip()}"
            )
      text_rx = re.compile(
          r"\b" + re.escape(var) + r"\.(?:text|textContent|innerText)\s*=(?!=)"
      )
      for i, line in enumerate(lines, 1):
        if text_rx.search(line):
          offenders.append(
              f"{rel}:{i}: script text is never assigned (load it by URL):"
              f" {line.strip()}"
          )
  # The generic attribute binding sinks write attribute names they do not
  # know at the call site (a bound `srcdoc`, a script's `src`), except
  # attr_spec.ts which refuses `srcdoc` and script `src`/`href`/`xlink:href`
  # unless plugins/iframe.ts claims `srcdoc` via trustedAttrValue().
  attr_spec_text = _read("client/web/runtime/src/attr_spec.ts")
  if "trusted_types" in attr_spec_text or (
      'lowerAttr === "srcdoc"' not in attr_spec_text
      and "lowerAttr === 'srcdoc'" not in attr_spec_text
  ):
    offenders.append(
        "client/web/runtime/src/attr_spec.ts: must refuse unbound"
        " srcdoc/script URL sinks without importing trusted_types"
    )
  for rel, needle in (
      (
          "client/web/runtime/src/plugins/iframe.ts",
          "el.setAttribute('srcdoc', trustedAttrValue(el, 'srcdoc', strVal))",
      ),
      (
          "client/web/runtime/src/plugins/range_patching.ts",
          "el.setAttribute(bindAttr, trustedAttrValue(el, bindAttr,",
      ),
      (
          "client/web/runtime/src/plugins/entities.ts",
          (
              "el.setAttribute(targetProp, trustedAttrValue(el, targetProp,"
              " displayVal))"
          ),
      ),
  ):
    sinks += 1
    if needle not in _read(rel):
      offenders.append(
          f"{rel}: the generic setAttribute binding sink must go through"
          " trustedAttrValue()"
      )
  assert (
      sinks > 0
  ), "Trusted Types scan matched no sinks at all; patterns no longer fit"
  assert not offenders, (
      "Every Trusted Types sink must go through the `aether` policy "
      f"({policy_rel}: trustedHTML / trustedScriptURL / trustedAttrValue):\n  "
      + "\n  ".join(offenders)
  )
  _report(
      "Web runtime Trusted Types sinks all go through the aether policy"
      f" ({sinks} sinks)",
      len(sources),
  )


def test_web_runtime_sandbox_frame_has_no_inline_script():
    # The sandbox frame is `srcdoc` and inherits the page's CSP, whose
    # script-src is 'self' plus hashes of the page's own inline scripts. An
    # inline runner in the frame has no hash the page could list, so the
    # frame's document may only load its runner by URL
    # (src/sandbox_runner.ts), and the runner itself compiles no text.
    sandbox_rel = "client/web/runtime/src/plugins/sandbox.ts"
    runner_rel = "client/web/runtime/src/sandbox_runner.ts"
    sandbox = _read(sandbox_rel)
    runner = _read(runner_rel)

    tags = list(re.finditer(r"<script\b([^>]*)>", sandbox, re.IGNORECASE))
    assert tags, f"{sandbox_rel} must build the frame's document with a `<script src=...>` for the runner"
    for tag in tags:
        line_no = sandbox.count("\n", 0, tag.start()) + 1
        assert re.search(r"\bsrc\s*=", tag.group(1)), (
            f"{sandbox_rel}:{line_no}: the sandbox frame's markup may only contain `<script src=...>`, "
            "never an inline script"
        )
        assert sandbox.startswith("</script>", tag.end()), (
            f"{sandbox_rel}:{line_no}: a sandbox frame `<script src>` must have an empty body"
        )
    assert "sandboxRunnerUrl()" in sandbox and "SANDBOX_RUNNER_URL" in sandbox, (
        f"{sandbox_rel} must load the runner from sandboxRunnerUrl() (the build-defined SANDBOX_RUNNER_URL)"
    )
    assert "iframe.setAttribute('sandbox', 'allow-scripts')" in sandbox, (
        f"{sandbox_rel}: the frame must stay sandbox=allow-scripts (opaque origin)"
    )
    assert "window.parent.postMessage" not in sandbox, (
        f"{sandbox_rel}: the frame's code lives in {runner_rel}, not in a template string here"
    )

    # The runner is the frame's code: nothing in it compiles text, and it does
    # not pull in the host-side sandbox plugin.
    for banned, rx in (
        ("Function(", r"(?<![\w.$])Function\s*\("),
        ("eval(", r"(?<![\w.$])eval\s*\("),
        ("setTimeout(string)", r"\bsetTimeout\s*\(\s*['\"`]"),
    ):
        hit = re.search(rx, runner)
        assert not hit, (
            f"{runner_rel}:{runner.count(chr(10), 0, hit.start()) + 1}: the sandbox runner must not use `{banned}`"
        )
    assert not re.search(r"from\s+['\"]\./plugins/", runner), (
        f"{runner_rel} must not import the plugins (it is bundled on its own into the frame)"
    )
    assert "IPC_SANDBOX_READY" in runner, f"{runner_rel} must announce itself with IPC_SANDBOX_READY"

    # Guest code runs off the page's thread: the frame starts one worker, from a
    # blob of its own bootstrap whose only act is to importScripts the runner
    # (through a Trusted Types policy that accepts exactly that URL), and falls
    # back to its own window when no worker reports ready in time.
    assert len(re.findall(r"\bnew\s+Worker\s*\(", runner)) == 1 and (
        "new Worker(workerScriptURL(blobUrl), options)" in runner
    ), f"{runner_rel} must start exactly one worker, from the blob URL it made"
    assert "URL.createObjectURL(" in runner and "workerBootstrap(runnerUrl)" in runner, (
        f"{runner_rel}: the worker's script must be the runner's own bootstrap blob"
    )
    assert "throw new TypeError(" in runner and '"[Aether] the sandbox worker loads only its runner"' in runner, (
        f"{runner_rel}: the worker's Trusted Types policy must accept only the runner URL"
    )
    assert "AE.SANDBOX_WORKER_START_MS" in runner and "runHere()" in runner, (
        f"{runner_rel} must fall back to running in the frame when the worker does not start"
    )
    csp = _read("client/web/ssr/src/csp.rs")
    assert "worker-src 'self' blob:" in csp, (
        "client/web/ssr/src/csp.rs: the page policy must allow the sandbox worker (worker-src 'self' blob:)"
    )
    _report("Sandbox frame loads its runner by URL and runs guest code in a worker; no inline script", 3)


# Limits that Web and native both enforce on an untrusted script, as
# (native constant, Web file, Web constant). A value changed on one side only
# makes a script work on one platform and fail on another.
_SHARED_SCRIPT_LIMITS = (
    ("SECURITY_SCRIPT_MAX_VALUE_BYTES", "plugins/sandbox.ts", "MAX_HOST_VALUE_BYTES"),
    ("SECURITY_SCRIPT_MAX_VALUE_BYTES", "plugins/sandbox.ts", "MAX_BYTES_CAP"),
    ("SECURITY_MAX_HOST_FUNCTION_ID_BYTES", "plugins/sandbox.ts", "MAX_HOST_FN_ID_BYTES"),
    ("SECURITY_MAX_HOST_FUNCTION_ID_BYTES", "plugins/actions.ts", "MAX_HOST_FUNCTION_ID_BYTES"),
    ("SECURITY_MAX_HOST_FUNCTION_ID_BYTES", "sandbox_runner.ts", "MAX_HOST_FN_ID_BYTES"),
    ("SECURITY_SCRIPT_MAX_FETCH_TIMEOUT_MS", "plugins/sandbox.ts", "MAX_TIMEOUT"),
    ("SECURITY_MAX_FETCH_REQUEST_ID_BYTES", "plugins/sandbox.ts", "MAX_HOST_RPC_ID_LEN"),
    ("SECURITY_MAX_FETCH_RESPONSE_HEADERS", "plugins/sandbox.ts", "MAX_RESPONSE_HEADERS"),
    ("SECURITY_MAX_FETCH_RESPONSE_HEADER_BYTES", "plugins/sandbox.ts", "MAX_RESPONSE_HEADER_BYTES"),
    ("SECURITY_MIN_DELAY_MS_UNTRUSTED", "constants.ts", "SECURITY_MIN_DELAY_MS_UNTRUSTED"),
    ("SECURITY_CANVAS_EXECUTION_CEILING_MS", "constants.ts", "SECURITY_CANVAS_EXECUTION_CEILING_MS"),
    ("SECURITY_CANVAS_MAX_COMMANDS", "constants.ts", "SECURITY_CANVAS_MAX_COMMANDS"),
    ("SECURITY_CANVAS_MAX_GRADIENTS", "constants.ts", "SECURITY_CANVAS_MAX_GRADIENTS"),
    ("SECURITY_CANVAS_MAX_SAVE_DEPTH", "constants.ts", "SECURITY_CANVAS_MAX_SAVE_DEPTH"),
    ("SECURITY_CANVAS_MAX_BYTES", "constants.ts", "SECURITY_CANVAS_MAX_BYTES"),
    ("SECURITY_CANVAS_MAX_COST", "constants.ts", "SECURITY_CANVAS_MAX_COST"),
)


def _constant(src, name, where):
    """The value of a numeric constant: digits, `_`, and products of them."""
    found = re.findall(
        rf"\b{name}(?::\s*\w+)?\s*=\s*([\d_]+(?:\s*\*\s*[\d_]+)*)\s*[;,]", src
    )
    assert found, f"no numeric {name} in {where}"
    values = {
        math.prod(int(factor.strip().replace("_", "")) for factor in text.split("*"))
        for text in found
    }
    assert len(values) == 1, f"{name} has several values in {where}: {sorted(values)}"
    return values.pop()


def test_script_limits_match_native():
    native = _read("core/src/constants.rs") + _read("common/src/constants.rs")
    checked = set()
    for rust_name, web_file, web_name in _SHARED_SCRIPT_LIMITS:
        path = f"client/web/runtime/src/{web_file}"
        checked.add(path)
        web = _constant(_read(path), web_name, path)
        rust = _constant(native, rust_name, "constants.rs")
        assert web == rust, (
            f"{path} {web_name} is {web}, but {rust_name} is {rust}: untrusted "
            "scripts must meet the same limit on every platform"
        )
    _report("Untrusted script limits match between Web and native", len(checked))


def test_web_runtime_plugin_order():
  # plugins.json is the one description of the runtime's plugins: its order is
  # the bundle's import order (hence plugin registration and every kernel hook)
  # and the SSR's lazy preload order; its `requires` / `optional` say which
  # other plugins each one reads.
  runtime_rel = "client/web/runtime"
  manifest_rel = f"{runtime_rel}/plugins.json"
  manifest = json.loads(_read(manifest_rel))
  plugins = manifest["plugins"]
  order = [p["name"] for p in plugins]
  assert len(order) == len(set(order)), f"{manifest_rel} lists a plugin twice"
  rank = {n: i for i, n in enumerate(order)}
  helpers = set(manifest.get("helpers", []))

  constraints = (
      ("common", "sandbox", "common helpers are used by every plugin"),
      ("sandbox", "state", "sandboxed handlers must be ready before state"),
      ("sandbox", "actions", "sandboxed handlers must be ready before actions"),
      ("storage", "state", "storage seeds persisted state before state"),
      ("range_patching", "state", "range_patching claims ae-r before state"),
      (
          "state",
          "mcp_app_guest",
          "mcp_app_guest writes the mcp.* keys through state",
      ),
      ("route_cache", "spa", "spa reads route_cache on navigation"),
      ("spa", "webmcp", "webmcp re-syncs its tools after spa navigates"),
      ("actions", "webmcp", "webmcp tools run their handlers through actions"),
      ("forms", "webmcp", "webmcp tools fill their linked forms"),
      ("spa", "offline", "offline must be the outermost fetch wrapper"),
      ("sse", "offline", "offline must be the outermost fetch wrapper"),
  )
  for before, after, why in constraints:
    assert before in rank and after in rank, (
        f"{manifest_rel} must list {before!r} and {after!r}"
    )
    assert rank[before] < rank[after], (
        f"{manifest_rel}: {before!r} must come before {after!r} ({why})"
    )
  assert order[-1] == "hooks", f"{manifest_rel}: 'hooks' must be last"

  plugins_dir = os.path.join(_PROJECT_ROOT, runtime_rel, "src", "plugins")
  on_disk = []
  if os.path.isdir(plugins_dir):
    on_disk = sorted(
        f[:-3]
        for f in os.listdir(plugins_dir)
        if f.endswith(".ts") and f[:-3] not in helpers
    )
  missing = [p for p in on_disk if p not in rank]
  assert not missing, (
      f"{manifest_rel} must list every plugin; missing: {missing}"
  )
  if on_disk:
    stale = [p for p in order if p not in on_disk]
    assert not stale, f"{manifest_rel} lists plugins with no source: {stale}"

  # Every plugin another plugin reads through `AetherPlugins.<name>` must be in
  # its `requires` (resolved into the app's runtime) or `optional` (read only
  # when present), so adding a cross-plugin read is a manifest decision.
  ref_re = re.compile(
      r"AetherPlugins\??\.(\w+)|AetherPlugins\[['\"](\w+)['\"]\]"
  )
  undeclared = []
  for p in plugins:
    name = p["name"]
    rel = f"{runtime_rel}/src/plugins/{name}.ts"
    if not os.path.exists(os.path.join(_PROJECT_ROOT, rel)):
      continue
    declared = set(p.get("requires", [])) | set(p.get("optional", []))
    for line in _read(rel).splitlines():
      code = line.split("//", 1)[0]
      for m in ref_re.finditer(code):
        ref = m.group(1) or m.group(2)
        if ref != name and ref in rank and ref not in declared:
          undeclared.append(f"{name} reads AetherPlugins.{ref}")
  assert not undeclared, (
      f"{manifest_rel}: add these to the plugin's `requires` or `optional`:"
      f" {sorted(set(undeclared))}"
  )

  # The lazy chunks the server serves and the bundler writes
  # (LAZY_PLUGIN_CHUNKS in the runtime's generated aether_web_assets) are the
  # manifest's lazy plugins; mcp_app_guest is served on its own.
  build = _read(f"{runtime_rel}/BUILD")
  chunks = set(
      re.findall(r'^\s*\("(\w+)", EMBEDDED_\w+\),$', build, re.MULTILINE)
  )
  assert chunks, f"{runtime_rel}/BUILD must define LAZY_PLUGIN_CHUNKS"
  lazy = {p["name"] for p in plugins if "lazy" in p["load"]} - {"mcp_app_guest"}
  assert chunks == lazy, (
      f"LAZY_PLUGIN_CHUNKS and {manifest_rel}'s lazy plugins differ:"
      f" only chunks {sorted(chunks - lazy)}, only manifest"
      f" {sorted(lazy - chunks)}"
  )
  _report(
      "Web runtime plugin manifest (order constraints, sources, cross-plugin"
      " reads, lazy chunks)",
      1 + len(on_disk),
  )


def test_eslint_prefer_format_number_rule_and_samples():
  rule_rel = "tools/eslint-plugin-aether-ux/src/rules/prefer-format-number.ts"
  index_rel = "tools/eslint-plugin-aether-ux/src/index.ts"
  entities_rel = "apps/aetherux/src/jsx/16_entities.tsx"
  map_fallback_rel = "native_views/maps/fallback.tsx"

  rule_src = _read(rule_rel)
  index_src = _read(index_rel)
  entities_src = _read(entities_rel)
  map_fallback_src = _read(map_fallback_rel)

  assert "name: 'prefer-format-number'" in rule_src, (
      f"{rule_rel} must declare ESLint rule 'prefer-format-number'"
  )
  assert "preferFormatNumber" in rule_src and "formatNumber" in rule_src, (
      f"{rule_rel} must warn to prefer formatNumber over toFixed in UI text"
  )
  assert "CSS_UNIT_SUFFIX_RE" in rule_src and "NON_UI_JSX_ATTRIBUTES" in rule_src, (
      f"{rule_rel} must exclude CSS unit concatenations and non-UI JSX attributes"
  )
  assert "'prefer-format-number': preferFormatNumber" in index_src, (
      f"{index_rel} must export 'prefer-format-number' in rules"
  )
  assert "'aether-ux/prefer-format-number': 'warn'" in index_src, (
      f"{index_rel} must enable 'aether-ux/prefer-format-number' in recommended config"
  )
  assert "toFixed" not in entities_src and "formatNumber(" in entities_src, (
      f"{entities_rel} must use formatNumber instead of toFixed concatenation"
  )
  assert "locale: 'en-US'" in entities_src, (
      f"{entities_rel} wire-format price mutations must pin locale: 'en-US' to match parser"
  )
  assert (
      "toFixed" not in map_fallback_src and "formatNumber(" in map_fallback_src
  ), f"{map_fallback_rel} must use formatNumber instead of toFixed"

  a11y_rule_rel = (
      "tools/eslint-plugin-aether-ux/src/rules/no-untranslated-a11y-attrs.ts"
  )
  a11y_rule_src = _read(a11y_rule_rel)
  assert "name: 'no-untranslated-a11y-attrs'" in a11y_rule_src, (
      f"{a11y_rule_rel} must declare ESLint rule 'no-untranslated-a11y-attrs'"
  )
  for attr_name in ("'a11yLabel'", "'a11yHint'", "'alt'", "'placeholder'", "'title'"):
    assert attr_name in a11y_rule_src, (
        f"{a11y_rule_rel} must inspect {attr_name} for untranslated string literals"
    )
  assert "'no-untranslated-a11y-attrs': noUntranslatedA11yAttrs" in index_src, (
      f"{index_rel} must export 'no-untranslated-a11y-attrs' in rules"
  )
  assert "'aether-ux/no-untranslated-a11y-attrs': 'warn'" in index_src, (
      f"{index_rel} must enable 'aether-ux/no-untranslated-a11y-attrs' in recommended config"
  )
  _report(
      "ESLint prefer-format-number & no-untranslated-a11y-attrs rules verified",
      5,
  )


_MIN_ANDROID_SDK_SOURCES = 15
_MIN_ANDROID_SDK_TRANSITIVE_DEPS = 20


def test_android_sdk_has_no_proto_lite():
  # 1. Build-graph rule check: `aether_client_android_sdk` in
  #    `client/android/compose/BUILD` must not depend on any `proto_lite` or
  #    `protobuf_lite` target.
  compose_build_rel = "client/android/compose/BUILD"
  compose_build = _read(compose_build_rel)
  sdk_rule_match = re.search(
      r'android_library\(\s*name\s*=\s*"aether_client_android_sdk",[\s\S]*?\n\)',
      compose_build,
  )
  assert sdk_rule_match, (
      f"{compose_build_rel} must define android_library"
      ' name = "aether_client_android_sdk"'
  )
  sdk_rule_block = sdk_rule_match.group(0)
  banned_build_tokens = (
      "protobuf",
      "proto_lite",
      "protobuf_lite",
      "protobuf-javalite",
      "layout_java_proto_lite",
      "expr_java_proto_lite",
  )
  for token in banned_build_tokens:
    assert token not in sdk_rule_block, (
        f"{compose_build_rel}: aether_client_android_sdk must not depend on"
        f" `{token}`"
    )

  # 2. Transitive Bazel `genquery` graph check: when running under Bazel test,
  #    `aether_client_android_sdk_deps_query` materializes the full transitive
  #    dependency closure of `aether_client_android_sdk`.
  query_rel = "client/android/compose/aether_client_android_sdk_deps_query"
  query_path = os.path.join(_PROJECT_ROOT, query_rel)
  in_bazel_test = bool(
      os.environ.get("TEST_SRCDIR") or os.environ.get("RUNFILES_DIR")
  )
  if in_bazel_test:
    assert os.path.exists(query_path), (
        f"{query_rel} must be present in runfiles so the transitive"
        " build-graph check cannot pass vacuously"
    )
  if os.path.exists(query_path):
    with open(query_path, "r", encoding="utf-8") as f:
      transitive_targets = [
          line.strip() for line in f.read().splitlines() if line.strip()
      ]
    assert len(transitive_targets) >= _MIN_ANDROID_SDK_TRANSITIVE_DEPS, (
        f"{query_rel} listed only {len(transitive_targets)} targets (expected"
        f" >= {_MIN_ANDROID_SDK_TRANSITIVE_DEPS})"
    )
    leaked_targets = [
        t
        for t in transitive_targets
        if any(tok in t for tok in banned_build_tokens)
    ]
    assert not leaked_targets, (
        "aether_client_android_sdk transitive dependency graph must not contain"
        " any proto_lite / protobuf_lite targets:\n  "
        + "\n  ".join(leaked_targets)
    )

  # 3. Gradle & ProGuard config check: neither the SDK nor the Android harness
  #    may reference `protobuf-javalite` or `GeneratedMessageLite`.
  config_paths = (
      "client/android/compose/sdk/build.gradle.kts",
      "client/android/compose/proguard-rules.pro",
      "client/android/harness/app/build.gradle.kts",
      "client/android/harness/app/proguard-rules.pro",
  )
  for cfg_rel in config_paths:
    cfg_text = _read(cfg_rel)
    for banned in (
        "protobuf-javalite",
        "protobuf_lite",
        "proto_lite",
        "GeneratedMessageLite",
    ):
      assert banned not in cfg_text, (
          f"{cfg_rel} must not reference `{banned}`; Android SDK uses UPB JNI"
          " bridges exclusively"
      )

  # 4. SDK Kotlin source check: no file under `client/android/compose/sdk/src/`
  #    may import `com.google.protobuf`, `com.google.aetherux.protocol`, or
  #    `com.google.api.expr`, or reference `GeneratedMessageLite`.
  sdk_src_root = os.path.join(
      _PROJECT_ROOT, "client", "android", "compose", "sdk", "src"
  )
  kt_files = []
  for root, _, files in os.walk(sdk_src_root):
    for name in files:
      if name.endswith(".kt"):
        kt_files.append(os.path.join(root, name))
  assert len(kt_files) >= _MIN_ANDROID_SDK_SOURCES, (
      f"Found only {len(kt_files)} Kotlin sources under {sdk_src_root}"
      f" (expected >= {_MIN_ANDROID_SDK_SOURCES}); check `sdk_sources` in data"
  )
  banned_kt_patterns = (
      re.compile(r"^\s*import\s+com\.google\.protobuf\b", re.MULTILINE),
      re.compile(r"^\s*import\s+dev\.aetherux\.protocol\b", re.MULTILINE),
      re.compile(r"^\s*import\s+com\.google\.api\.expr\b", re.MULTILINE),
      re.compile(r"\bGeneratedMessageLite\b"),
  )
  kt_offenders = []
  for kt_path in sorted(kt_files):
    with open(kt_path, "r", encoding="utf-8") as f:
      kt_text = f.read()
    rel_kt = os.path.relpath(kt_path, _PROJECT_ROOT)
    for rx in banned_kt_patterns:
      m = rx.search(kt_text)
      if m:
        kt_offenders.append(f"{rel_kt}: matches `{m.group(0).strip()}`")
  assert not kt_offenders, (
      "Android Compose SDK sources must remain 100% free of protobuf-lite"
      " imports:\n  "
      + "\n  ".join(kt_offenders)
  )

  # 5. Repo-wide BUILD check: no BUILD file in protocol/, client/, or
  #    compilers/compose/ may define or depend on `java_lite_proto_library`,
  #    `layout_java_proto_lite`, `expr_java_proto_lite`, or `protobuf_lite`.
  build_paths = (
      "protocol/BUILD",
      "client/android/compose/BUILD",
      "client/core/android/BUILD",
      "compilers/compose/BUILD",
  )
  for build_rel in build_paths:
    build_text = _read(build_rel)
    for banned_rule in (
        "java_lite_proto_library",
        "layout_java_proto_lite",
        "expr_java_proto_lite",
        "protobuf_lite",
    ):
      assert banned_rule not in build_text, (
          f"{build_rel} must not reference `{banned_rule}`; use UPB /"
          " `upb_kotlin_proto` instead"
      )

  _report(
      "Android Compose SDK & Kotlin compiler zero-proto-lite build-graph,"
      " ProGuard, Gradle & source invariant verified",
      len(build_paths) + len(config_paths) + len(kt_files),
  )


_MIN_IOS_SDK_SOURCES = 15
_MIN_IOS_SDK_TRANSITIVE_DEPS = 10


def test_ios_sdk_has_no_swift_protobuf():
  # 1. Build-graph rule check: `aether_client_ios_sdk_lib` in
  #    `client/ios/swiftui/BUILD` must not depend on SwiftProtobuf or the
  #    generated `AetherProtocol` module. Tests may; the shipped SDK may not.
  swiftui_build_rel = "client/ios/swiftui/BUILD"
  swiftui_build = _read(swiftui_build_rel)
  sdk_rule_match = re.search(
      r'swift_library\(\s*name\s*=\s*"aether_client_ios_sdk_lib",[\s\S]*?\n\)',
      swiftui_build,
  )
  assert sdk_rule_match, (
      f"{swiftui_build_rel} must define swift_library"
      ' name = "aether_client_ios_sdk_lib"'
  )
  sdk_rule_block = sdk_rule_match.group(0)
  banned_build_tokens = ("swift_protobuf", "SwiftProtobuf", "AetherProtocol")
  for token in banned_build_tokens:
    assert token not in sdk_rule_block, (
        f"{swiftui_build_rel}: aether_client_ios_sdk_lib must not depend on"
        f" `{token}`; decode through ClientProtocol.swift instead"
    )

  # 2. Transitive `genquery` graph check: under Bazel test,
  #    `aether_client_ios_sdk_deps_query` materializes the full transitive
  #    dependency closure of `aether_client_ios_sdk_lib`.
  query_rel = "client/ios/swiftui/aether_client_ios_sdk_deps_query"
  query_path = os.path.join(_PROJECT_ROOT, query_rel)
  in_bazel_test = bool(
      os.environ.get("TEST_SRCDIR") or os.environ.get("RUNFILES_DIR")
  )
  if in_bazel_test:
    assert os.path.exists(query_path), (
        f"{query_rel} must be present in runfiles so the transitive"
        " build-graph check cannot pass vacuously"
    )
  if os.path.exists(query_path):
    with open(query_path, "r", encoding="utf-8") as f:
      transitive_targets = [
          line.strip() for line in f.read().splitlines() if line.strip()
      ]
    assert len(transitive_targets) >= _MIN_IOS_SDK_TRANSITIVE_DEPS, (
        f"{query_rel} listed only {len(transitive_targets)} targets (expected"
        f" >= {_MIN_IOS_SDK_TRANSITIVE_DEPS})"
    )
    leaked_targets = [
        t
        for t in transitive_targets
        if "swift_protobuf" in t or t.endswith("protocol:AetherProtocol")
    ]
    assert not leaked_targets, (
        "aether_client_ios_sdk_lib transitive dependency graph must not"
        " contain a Swift protobuf runtime:\n  "
        + "\n  ".join(leaked_targets)
    )

  # 3. SDK Swift source check: no file under `client/ios/swiftui/sdk/` may
  #    import SwiftProtobuf or AetherProtocol.
  sdk_src_root = os.path.join(_PROJECT_ROOT, "client", "ios", "swiftui", "sdk")
  swift_files = []
  for root, _, files in os.walk(sdk_src_root):
    for name in files:
      if name.endswith(".swift"):
        swift_files.append(os.path.join(root, name))
  assert len(swift_files) >= _MIN_IOS_SDK_SOURCES, (
      f"Found only {len(swift_files)} Swift sources under {sdk_src_root}"
      f" (expected >= {_MIN_IOS_SDK_SOURCES}); check `oss_sources` in data"
  )
  banned_swift = re.compile(
      r"^\s*(?:@\w+\s+)*import\s+(?:SwiftProtobuf|AetherProtocol)\b",
      re.MULTILINE,
  )
  swift_offenders = []
  for swift_path in sorted(swift_files):
    with open(swift_path, "r", encoding="utf-8") as f:
      m = banned_swift.search(f.read())
    if m:
      swift_offenders.append(
          f"{os.path.relpath(swift_path, _PROJECT_ROOT)}:"
          f" `{m.group(0).strip()}`"
      )
  assert not swift_offenders, (
      "iOS SDK sources must not import a Swift protobuf runtime:\n  "
      + "\n  ".join(swift_offenders)
  )

  _report(
      "iOS SwiftUI SDK zero-SwiftProtobuf build-graph & source invariant"
      " verified",
      1 + len(swift_files),
  )


class SourceGuardrailsTest(unittest.TestCase):
  """unittest entry point (used by the Bazel target); one method per guard above."""

  def test_camelcase_style_bindings_direct_cssom_assignment(self):
    test_camelcase_style_bindings_direct_cssom_assignment()

  def test_mobile_boa_runtime_and_security_guardrails(self):
    test_mobile_boa_runtime_and_security_guardrails()

  def test_oss_cleanliness(self):
    test_oss_cleanliness()

  def test_web_runtime_boot_contract(self):
    test_web_runtime_boot_contract()
  def test_web_runtime_kernel_footprint(self):
    test_web_runtime_kernel_footprint()

  def test_web_runtime_sink_ledger(self):
    test_web_runtime_sink_ledger()

  def test_web_runtime_trusted_types_sinks(self):
    test_web_runtime_trusted_types_sinks()

  def test_web_runtime_sandbox_frame_has_no_inline_script(self):
    test_web_runtime_sandbox_frame_has_no_inline_script()

  def test_script_limits_match_native(self):
    test_script_limits_match_native()

  def test_web_runtime_plugin_order(self):  # pylint: disable=bad-indentation
    test_web_runtime_plugin_order()  # pylint: disable=bad-indentation

  def test_eslint_prefer_format_number_rule_and_samples(self):
    test_eslint_prefer_format_number_rule_and_samples()

  def test_android_sdk_has_no_proto_lite(self):
    test_android_sdk_has_no_proto_lite()

  def test_ios_sdk_has_no_swift_protobuf(self):
    test_ios_sdk_has_no_swift_protobuf()


if __name__ == "__main__":
    # `bin/aether test all "$@"` forwards its arguments here as well as to cargo;
    # this script always ignored them, so keep them away from unittest's parser.
    result = unittest.main(argv=sys.argv[:1], exit=False).result
    if result.wasSuccessful():
        print("\n🏆 Aether Source Guardrails: ALL PASSED.")
    sys.exit(0 if result.wasSuccessful() else 1)
