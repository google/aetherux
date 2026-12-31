#!/usr/bin/env python3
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

"""Guards source-tree and template hygiene across AetherUX."""

import json
import os
import re
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_PROJECT_ROOT = os.path.abspath(os.path.join(_THIS_DIR, "..", ".."))
_CANONICAL_DIR = os.path.join(_PROJECT_ROOT, "client", "web", "runtime")
_APPS_DIR = os.path.join(_PROJECT_ROOT, "apps")
_TEMPLATES_DIR = os.path.join(_APPS_DIR, "templates")
_SCAFFOLDER = os.path.join(_PROJECT_ROOT, "tools", "scaffolder.py")

# The default theme (`core/styles/aether-theme*.css`) and the copies of it that
# apps start from (`src/styles/theme*.css`).
_THEME_SOURCES = {
    "theme.css": os.path.join(
        _PROJECT_ROOT, "core", "styles", "aether-theme.css"
    ),
    "theme.web.css": os.path.join(
        _PROJECT_ROOT, "core", "styles", "aether-theme.web.css"
    ),
}
_THEME_COPIES = (
    os.path.join(_TEMPLATES_DIR, "blank", "src", "styles"),
    os.path.join(_APPS_DIR, "aetherux", "src", "styles"),
)

# Installed by the scaffolder from _CANONICAL_DIR. Must not be duplicated.
_CANONICAL_FILES = ("aether.d.ts", "ambient.d.ts", "tsconfig.json")

_ALLOWED_APP_TOP_FILES = frozenset({
    "AGENTS.md",
    "BUILD",
    "README.md",
    "aether_app_config.json",
    "client_versions.json",
})


class TemplateHygieneTest(unittest.TestCase):

  def test_canonical_files_exist(self):
    """The scaffolder hard-fails without these; catch it here instead."""
    for name in _CANONICAL_FILES:
      path = os.path.join(_CANONICAL_DIR, name)
      self.assertTrue(
          os.path.exists(path),
          f"Canonical file missing: {path}. tools/scaffolder.py copies this "
          "into every new app and will refuse to scaffold without it.",
      )

  def test_theme_copies_match_the_default_theme(self):
    """The template and the showcase ship Aether's default theme unmodified."""
    for directory in _THEME_COPIES:
      for name, source in _THEME_SOURCES.items():
        copy = os.path.join(directory, name)
        rel = os.path.relpath(copy, _PROJECT_ROOT)
        self.assertTrue(os.path.exists(copy), f"{rel} is missing")
        with open(source, "rb") as f:
          expected = f.read()
        with open(copy, "rb") as f:
          actual = f.read()
        self.assertEqual(
            actual,
            expected,
            f"{rel} differs from {os.path.relpath(source, _PROJECT_ROOT)}. "
            "Edit the default theme in core/styles/ and copy it.",
        )

  def test_templates_do_not_duplicate_canonical_files(self):
    """A template copy is dead weight that can only drift."""
    offenders = []
    for root, _, files in os.walk(_TEMPLATES_DIR):
      for name in files:
        if name in _CANONICAL_FILES:
          offenders.append(
              os.path.relpath(os.path.join(root, name), _PROJECT_ROOT)
          )

    self.assertEqual(
        offenders,
        [],
        "These files duplicate canonical definitions in client/web/runtime/ "
        f"and are overwritten at scaffold time anyway: {offenders}. "
        "Delete them; tools/scaffolder.py installs the canonical versions.",
    )

  def test_tsconfig_include_list_is_satisfiable(self):
    """Every non-glob "include" entry must resolve in a scaffolded app."""
    tsconfig_path = os.path.join(_CANONICAL_DIR, "tsconfig.json")
    with open(tsconfig_path, "r") as f:
      tsconfig = json.load(f)

    includes = tsconfig.get("include", [])
    self.assertTrue(includes, f"{tsconfig_path} declares no 'include' list.")

    with open(_SCAFFOLDER, "r") as f:
      scaffolder_src = f.read()

    for entry in includes:
      if "*" in entry:
        continue
      self.assertTrue(
          os.path.exists(os.path.join(_CANONICAL_DIR, entry)),
          f"tsconfig.json includes '{entry}' but {_CANONICAL_DIR}/{entry} "
          "does not exist.",
      )
      self.assertIn(
          entry,
          scaffolder_src,
          f"tsconfig.json includes '{entry}', but tools/scaffolder.py never "
          f"installs it.",
      )

  def test_scaffolder_fails_loudly_on_missing_canonical_file(self):
    """A missing canonical file must raise, not be skipped."""
    with open(_SCAFFOLDER, "r") as f:
      scaffolder_src = f.read()

    self.assertIsNotNone(
        re.search(r"raise FileNotFoundError", scaffolder_src),
        "tools/scaffolder.py must raise when a canonical type definition is "
        "missing rather than silently producing an untyped project.",
    )

  def test_every_app_name_placeholder_is_substituted(self):
    """`aether init` must rewrite every template file that has {{APP_NAME}}."""
    with open(_SCAFFOLDER, "r", encoding="utf-8") as f:
      scaffolder_src = f.read()
    listed = {
        tuple(re.findall(r'"([^"]+)"', args))
        for args in re.findall(
            r"os\.path\.join\(abs_target, ([^)]*)\)", scaffolder_src
        )
    }
    template_root = os.path.join(_TEMPLATES_DIR, "blank")
    for dirpath, _, filenames in os.walk(template_root):
      for name in filenames:
        path = os.path.join(dirpath, name)
        try:
          with open(path, "r", encoding="utf-8") as f:
            if "{{APP_NAME}}" not in f.read():
              continue
        except UnicodeDecodeError:
          continue
        rel = tuple(os.path.relpath(path, template_root).split(os.sep))
        self.assertIn(
            rel,
            listed,
            f"{os.path.join(*rel)} has an APP_NAME placeholder, but "
            "tools/scaffolder.py doesn't list it in text_files_to_replace.",
        )

  def test_blank_template_includes_agents_md_and_skills_exist(self):
    """Blank template must include AGENTS.md and skills/ must exist for staging."""
    agents_md = os.path.join(_TEMPLATES_DIR, "blank", "AGENTS.md")
    self.assertTrue(
        os.path.isfile(agents_md),
        f"Expected blank template to include {agents_md}",
    )
    with open(agents_md, "r", encoding="utf-8") as f:
      content = f.read()
    self.assertIn("{{APP_NAME}}", content)

    for skill_name in (
        "aether_compose_genui",
        "aether_compose_design_to_code",
        "aether_compose_migrate",
        "aether_swiftui_genui",
        "aether_swiftui_design_to_code",
        "aether_swiftui_migrate",
        "aether_jsx_genui",
        "aether_jsx_design_to_code",
        "aether_flutter_genui",
        "aether_flutter_design_to_code",
        "aether_flutter_migrate",
        "aether_a2ui",
        "aether_app_architecture",
    ):
      skill_file = os.path.join(_PROJECT_ROOT, "skills", skill_name, "SKILL.md")
      self.assertTrue(
          os.path.isfile(skill_file),
          f"Expected skill file {skill_file} to exist",
      )

  def test_apps_and_templates_contain_no_mobile_or_build_dirs(self):
    """All apps/* and apps/templates/* must only contain src/ and app configs."""
    app_dirs = []
    if os.path.exists(_APPS_DIR):
      for entry in sorted(os.listdir(_APPS_DIR)):
        full = os.path.join(_APPS_DIR, entry)
        if not os.path.isdir(full):
          continue
        if entry == "templates":
          for tmpl in sorted(os.listdir(full)):
            t_full = os.path.join(full, tmpl)
            if os.path.isdir(t_full):
              app_dirs.append(t_full)
        else:
          app_dirs.append(full)

    offenders = []
    for app_dir in app_dirs:
      rel_app = os.path.relpath(app_dir, _PROJECT_ROOT)
      for item in sorted(os.listdir(app_dir)):
        item_path = os.path.join(app_dir, item)
        if os.path.isdir(item_path):
          if item != "src":
            offenders.append(f"{rel_app}/{item}/ (forbidden directory in app)")
        else:
          if item not in _ALLOWED_APP_TOP_FILES:
            offenders.append(f"{rel_app}/{item} (unexpected file in app root)")

    self.assertEqual(
        offenders,
        [],
        "Apps and templates under apps/ must only contain src/ and canonical "
        "app metadata (mobile harnesses and dist/ belong in AETHER_OUT_ROOT): "
        f"{offenders}",
    )

  def test_no_unreferenced_markdown_or_banned_artifacts(self):
    """Rejects .pid/.log/Cargo files and unreferenced .md files in BUILD packages."""
    offenders = []
    banned_dirs = {"dist", "build", "target", ".aether_cache", "node_modules"}
    banned_files = {"Cargo.toml", "Cargo.lock", "build.rs"}

    for root, dirs, files in os.walk(_PROJECT_ROOT):
      # Skip runfiles/git/cache internals
      dirs[:] = [
          d
          for d in dirs
          if d not in {".git", ".cache", "scratch", "__pycache__", ".gradle"}
      ]
      rel_root = os.path.relpath(root, _PROJECT_ROOT)

      for d in list(dirs):
        if d in banned_dirs:
          offenders.append(f"{os.path.join(rel_root, d)}/ (banned build output dir)")
          dirs.remove(d)

      build_file = os.path.join(root, "BUILD")
      build_text = ""
      if os.path.exists(build_file):
        with open(build_file, "r", encoding="utf-8") as bf:
          build_text = bf.read()

      is_doc_dir = (
          rel_root == "docs"
          or rel_root.startswith("docs/")
          or rel_root.endswith("/docs")
          or "/docs/" in rel_root
      )

      for f in sorted(files):
        rel_f = f if rel_root == "." else os.path.join(rel_root, f)
        if f in banned_files or f.endswith((".pid", ".log")):
          offenders.append(f"{rel_f} (banned artifact/runtime file)")
        elif f.endswith(".md") and not is_doc_dir and os.path.exists(build_file):
          allowed_md = {"README.md", "AGENTS.md", "SKILL.md"}
          if rel_root == ".":
            allowed_md.add("CONTRIBUTING.md")
          if f not in allowed_md and f not in build_text:
            offenders.append(
                f"{rel_f} (unreferenced markdown file in BUILD package)"
            )

    self.assertEqual(
        offenders,
        [],
        f"Source tree hygiene violations detected: {offenders}",
    )


if __name__ == "__main__":
  unittest.main()
