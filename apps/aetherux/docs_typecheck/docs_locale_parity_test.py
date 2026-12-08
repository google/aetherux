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

"""Keeps the translated site docs in step with the English pages.

Every page in `apps/aetherux/src/docs/` has a translation in each locale
directory (`es/`, `ja/`, `ar/`, and any future one), and each translation has
the English page's shape: the same headings, at the same levels and in the same
order, and the same code blocks, in the same order and languages. Code is
never translated, so a block's body must match the English one exactly; only
Mermaid diagrams, whose labels are prose, may differ in their text. A section,
heading or snippet added to (or removed from) one language only fails here.
"""

import os
import re
import shutil
import tempfile
import unittest

_DOCS_REL = os.path.join("apps", "aetherux", "src", "docs")

_FENCE_RE = re.compile(r"^\s*(`{3,}|~{3,})(.*)$")
_HEADING_RE = re.compile(r"^(#{1,6})\s+\S")
# Code blocks whose text is prose a translation localizes.
_TRANSLATED_FENCES = ("mermaid",)


def _docs_dir() -> str:
  """The docs directory, from the test's runfiles or the source tree."""
  srcdir = os.environ.get("TEST_SRCDIR", "")
  workspace = os.environ.get("TEST_WORKSPACE", "")
  if srcdir:
    candidate = os.path.join(srcdir, workspace, _DOCS_REL)
    if os.path.isdir(candidate):
      return candidate
  here = os.path.dirname(os.path.abspath(__file__))
  return os.path.normpath(os.path.join(here, "..", "src", "docs"))


def page_shape(text: str):
  """A page's headings (levels) and code blocks (language, body), in order.

  The YAML front matter (license header, title) is skipped, and `#` lines
  inside code blocks are not headings.
  """
  lines = text.split("\n")
  start = 0
  if lines and lines[0].strip() == "---":
    for i in range(1, len(lines)):
      if lines[i].strip() == "---":
        start = i + 1
        break
  headings = []
  blocks = []
  fence = None
  info = ""
  body = []
  for line in lines[start:]:
    if fence is None:
      m = _FENCE_RE.match(line)
      if m:
        fence = m.group(1)
        info = m.group(2).strip()
        body = []
        continue
      h = _HEADING_RE.match(line)
      if h:
        headings.append(len(h.group(1)))
    elif line.strip().startswith(fence) and not line.strip().strip(fence[0]):
      blocks.append((info, "\n".join(body)))
      fence = None
    else:
      body.append(line)
  return headings, blocks


def check_docs(docs_dir: str) -> list:
  """Every way the translations differ from the English pages' shape."""
  errors = []
  english = sorted(
      f
      for f in os.listdir(docs_dir)
      if f.endswith(".md") and os.path.isfile(os.path.join(docs_dir, f))
  )
  locales = sorted(
      d for d in os.listdir(docs_dir) if os.path.isdir(os.path.join(docs_dir, d))
  )
  for loc in locales:
    for f in sorted(os.listdir(os.path.join(docs_dir, loc))):
      if f.endswith(".md") and f not in english:
        errors.append(f"{loc}/{f}: no English page {f}")
  for page in english:
    with open(os.path.join(docs_dir, page), encoding="utf-8") as fh:
      en_headings, en_blocks = page_shape(fh.read())
    for loc in locales:
      rel = f"{loc}/{page}"
      path = os.path.join(docs_dir, loc, page)
      if not os.path.isfile(path):
        errors.append(f"{rel}: missing (translate {page})")
        continue
      with open(path, encoding="utf-8") as fh:
        headings, blocks = page_shape(fh.read())
      if headings != en_headings:
        errors.append(
            f"{rel}: headings (levels) {headings} differ from {page}'s"
            f" {en_headings}; add or remove the same sections in every language"
        )
      if [b[0] for b in blocks] != [b[0] for b in en_blocks]:
        errors.append(
            f"{rel}: code blocks {[b[0] for b in blocks]} differ from"
            f" {page}'s {[b[0] for b in en_blocks]}"
        )
        continue
      for n, ((lang, body), (_, en_body)) in enumerate(
          zip(blocks, en_blocks), start=1
      ):
        if body != en_body and lang not in _TRANSLATED_FENCES:
          errors.append(
              f"{rel}: code block {n} ({lang or 'plain'}) differs from"
              f" {page}'s; code is not translated"
          )
  return errors


class DocsLocaleParityTest(unittest.TestCase):

  def test_translations_match_the_english_pages(self):
    docs = _docs_dir()
    self.assertTrue(os.path.isdir(docs), docs)
    errors = check_docs(docs)
    self.assertEqual(errors, [], "\n".join(errors))


class CheckDocsTest(unittest.TestCase):
  """The checker itself, on a small docs tree."""

  _PAGE = (
      "---\n# License\ntitle: \"{title}\"\n---\n\n{intro}\n\n## {h2}\n\n"
      "```kotlin\nval x = 1 // same\n```\n\n"
      "```mermaid\nflowchart LR\n  A[\"{label}\"] --> B\n```\n"
  )

  def setUp(self):
    super().setUp()
    self.dir = tempfile.mkdtemp()
    self.addCleanup(shutil.rmtree, self.dir)
    os.makedirs(os.path.join(self.dir, "es"))
    self._write("nav.md", title="Nav", intro="Intro", h2="Links", label="Req")
    self._write(
        "es/nav.md", title="Nav", intro="Intro", h2="Enlaces", label="Sol"
    )

  def _write(self, rel, extra="", **fields):
    with open(os.path.join(self.dir, rel), "w", encoding="utf-8") as fh:
      fh.write(self._PAGE.format(**fields) + extra)

  def test_translated_prose_and_diagram_labels_pass(self):
    self.assertEqual(check_docs(self.dir), [])

  def test_section_added_in_english_only_fails(self):
    self._write(
        "nav.md",
        extra="\n### In-page sub-routes\n\nText.\n",
        title="Nav",
        intro="Intro",
        h2="Links",
        label="Req",
    )
    errors = check_docs(self.dir)
    self.assertEqual(len(errors), 1, errors)
    self.assertIn("es/nav.md: headings", errors[0])

  def test_snippet_added_in_english_only_fails(self):
    self._write(
        "nav.md",
        extra="\n```tsx\nrouter.push('/details');\n```\n",
        title="Nav",
        intro="Intro",
        h2="Links",
        label="Req",
    )
    self.assertIn("es/nav.md: code blocks", check_docs(self.dir)[0])

  def test_changed_code_fails(self):
    path = os.path.join(self.dir, "es", "nav.md")
    with open(path, encoding="utf-8") as fh:
      text = fh.read()
    with open(path, "w", encoding="utf-8") as fh:
      fh.write(text.replace("val x = 1", "val x = 2"))
    self.assertIn("code block 1 (kotlin)", check_docs(self.dir)[0])

  def test_missing_translation_fails(self):
    self._write("other.md", title="O", intro="I", h2="H", label="L")
    self.assertEqual(
        check_docs(self.dir), ["es/other.md: missing (translate other.md)"]
    )

  def test_heading_inside_a_code_block_is_not_a_heading(self):
    self._write(
        "nav.md",
        extra="\n```bash\n# a comment\n```\n",
        title="Nav",
        intro="Intro",
        h2="Links",
        label="Req",
    )
    self._write(
        "es/nav.md",
        extra="\n```bash\n# a comment\n```\n",
        title="Nav",
        intro="Intro",
        h2="Enlaces",
        label="Sol",
    )
    self.assertEqual(check_docs(self.dir), [])


if __name__ == "__main__":
  unittest.main()
