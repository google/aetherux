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

"""Regenerates the universal Aether shared Brotli dictionary (aether_v1.dict).

Produces a deterministic, RFC 9827 / RFC 7932 compliant shared compression dictionary
of exactly 40,960 bytes (40 KiB) containing high-frequency HTML templates, runtime scripts,
CSS design tokens and utility classes, canonical SDUI directives, and visual element
tracking attributes.
"""

import os
import shutil
import sys

import re

TARGET_SIZE = 40960  # Exactly 40 KiB


def is_hash_or_app_specific(line: str) -> bool:
  """Detects dynamic content hashes, expression hashes, and app-specific tokens."""
  # Content-hashed asset paths like aether.<hash>.css or aether.<hash>.js
  if re.search(r"aether\.[0-9a-fA-F]{6,}\.", line):
    return True
  if re.search(r"aether\.[a-zA-Z0-9_\-]+\.(?:css|js)", line):
    if not any(
        fw in line
        for fw in [
            "aether-base.web.css",
            "aether-components.web.css",
            "aether-docs.web.css",
            "aether-docs-theme.web.css",
            "aether-camera.css",
            "aether-lightbox.css",
            "aether.js",
            "aether.css",
            "aether_v1.dict",
        ]
    ):
      return True

  # Dynamic expression hashes like e_cd56127e
  if re.search(r"\be_[0-9a-zA-Z]{6,}\b", line):
    return True

  # Standalone 8+ char hex hashes (e.g. style/token hashes: c7bff7f2, 0fd56c3d, etc.)
  if re.search(r"\b[0-9a-fA-F]{8,}\b", line):
    return True

  # Dynamic template markers with app-specific node IDs and expression hashes
  if re.search(r"!--ae-(?:attr|s):", line) or re.search(r"!--/ae-s:", line):
    return True

  # External sample URLs from demo apps
  if "images.unsplash.com" in line:
    return True

  return False


def generate_dictionary(output_path: str, base_dict_path: str | None = None) -> bytes:
  """Builds the 40 KiB dictionary with purely canonical framework tokens."""
  if base_dict_path is None:
    base_dict_path = output_path

  with open(base_dict_path, "rb") as f:
    orig = f.read()

  # Split existing dictionary into text vocabulary (0..11161) and binary payload
  orig_text_boundary = 11161
  part1 = orig[:orig_text_boundary].decode("utf-8", errors="replace")
  part2 = orig[orig_text_boundary:]

  # Map obsolete framework names to current canonical names
  replacements = [
      ("ae-screen-root", "ae-screen"),
      ("ae-scrollview", "ae-scroll"),
      ("ae-vertical\\\\", "ae-col\\\\"),
      ("ae-vertical", "ae-col"),
      ("ae-horizontal\\\\", "ae-row\\\\"),
      ("ae-horizontal", "ae-row"),
      ('data-ae-route="', 'ae-route="'),
      ('data-ae-bind="', 'ae-bind="'),
      ('data-ae-click="', 'ae-click="'),
      ('data-ae-input="', 'ae-input="'),
      ('data-ae-change="', 'ae-change="'),
      ("data-ae-item", "ae-item"),
      ('data-ae-index="', 'ae-index="'),
      ('data-ae-slot="', 'ae-slot="'),
      ('data-ae-styles="', 'ae-styles="'),
      ('data-ae-id="', 'id="'),
      ("aether.v1.dict", "aether_v1.dict"),
  ]

  new_part1 = part1
  for old, new in replacements:
    new_part1 = new_part1.replace(old, new)

  # Filter out any hash strings, app-specific node IDs, or content hashes
  filtered_lines = [
      l for l in new_part1.splitlines() if not is_hash_or_app_specific(l)
  ]

  # Fresh canonical tokens introduced in current revision
  additional_tokens = [
      'data-track-id="',
      'data-track-desc="',
      'data-track-click="',
      'ae-to="',
      'ae-route="',
      'ae-route-active="',
      'ae-route-style="',
      'ae-history="',
      'ae-prefetch="',
      'ae-initial="',
      'ae-bind="',
      'ae-click="',
      'ae-input="',
      'ae-change="',
      'ae-slot="',
      'ae-double-tap="',
      'ae-press="',
      'ae-drag-start="',
      'ae-drag-end="',
      'ae-drop="',
      'ae-lazy="',
      'ae-styles="',
      'ae-channels="',
      'ae-layout="',
      'ae-component="',
      'ae-props="',
      'ae-entity="',
      'ae-field="',
      'ae-col',
      'ae-row',
      'ae-screen',
      'ae-scroll',
      '.ae-col',
      '.ae-row',
      '.ae-screen',
      '.ae-scroll',
      '.ae-box',
      '.ae-stack',
      '.ae-text',
      '.ae-button',
      '.ae-button-primary',
      '.ae-button-secondary',
      '.ae-button-outline',
      '.ae-button-ghost',
      '.ae-button-danger',
      'rel="stylesheet" href="/_aether/styles/aether.',
      '<script id="__AE_RUNTIME__" src="/_aether/scripts/aether.',
  ]

  final_text = "\n".join(filtered_lines + additional_tokens) + "\n"
  final_text_bytes = final_text.encode("utf-8")

  new_part2 = part2.replace(b"ae-vertical", b"ae-col").replace(b"ae-horizontal", b"ae-row")

  remaining = TARGET_SIZE - len(final_text_bytes)
  if remaining < 0:
    raise ValueError(f"Text section too large: {len(final_text_bytes)} > {TARGET_SIZE}")

  final_dict = final_text_bytes + new_part2[:remaining]
  if len(final_dict) < TARGET_SIZE:
    final_dict += b"\x00" * (TARGET_SIZE - len(final_dict))

  assert len(final_dict) == TARGET_SIZE, f"Expected {TARGET_SIZE}, got {len(final_dict)}"

  # Validate strict exclusion of hash strings
  assert final_dict.count(b"c7bff7f2") == 0, "Found c7bff7f2"
  assert final_dict.count(b"75d8c64f") == 0, "Found 75d8c64f"
  assert final_dict.count(b"0fd56c3d") == 0, "Found 0fd56c3d"
  assert final_dict.count(b"6b7c2680") == 0, "Found 6b7c2680"
  assert len(re.findall(rb"\be_[0-9a-zA-Z]{6,}\b", final_dict)) == 0, "Found e_ expression hashes"
  assert len(re.findall(rb"aether\.[0-9a-fA-F]{6,}\.", final_dict)) == 0, "Found aether.<hash>."
  assert len(re.findall(rb"\b[0-9a-fA-F]{8,}\b", final_dict)) == 0, "Found 8-char hex strings"

  os.makedirs(os.path.dirname(os.path.abspath(output_path)), exist_ok=True)
  with open(output_path, "wb") as f:
    f.write(final_dict)

  return final_dict


def main():
  curr_dir = os.path.dirname(os.path.abspath(__file__))
  root_dir = os.path.abspath(os.path.join(curr_dir, ".."))
  dict_path = os.path.join(curr_dir, "dictionary/aether_v1.dict")

  print(f"🗜️  Generating shared Brotli dictionary: {dict_path}")
  dict_bytes = generate_dictionary(dict_path)
  print(f"   ✓ Successfully generated {len(dict_bytes)} bytes dictionary.")

  # Synchronize across known asset copies in workspace
  extra_destinations = [
      os.path.join(root_dir, "apps/aetherux/dist/_aether/dict/aether_v1.dict"),
      os.path.join(root_dir, "apps/aetherux/dist/_aether/dict/aether.latest.dict"),
      os.path.join(root_dir, "apps/aetherux/ios/Resources/_aether/dict/aether_v1.dict"),
      os.path.join(root_dir, "apps/aetherux/ios/Resources/_aether/dict/aether.latest.dict"),
      os.path.join(root_dir, "apps/aetherux/android/app/src/main/assets/_aether/dict/aether_v1.dict"),
      os.path.join(root_dir, "apps/aetherux/android/app/src/main/assets/_aether/dict/aether.latest.dict"),
      os.path.join(root_dir, "apps/templates/blank/ios/Resources/_aether/dict/aether_v1.dict"),
      os.path.join(root_dir, "apps/templates/blank/ios/Resources/_aether/dict/aether.latest.dict"),
      os.path.join(root_dir, "apps/templates/blank/android/app/src/main/assets/_aether/dict/aether_v1.dict"),
      os.path.join(root_dir, "apps/templates/blank/android/app/src/main/assets/_aether/dict/aether.latest.dict"),
  ]

  for dest in extra_destinations:
    if os.path.exists(os.path.dirname(dest)):
      shutil.copyfile(dict_path, dest)
      print(f"   ✓ Synchronized to {os.path.relpath(dest, root_dir)}")


if __name__ == "__main__":
  main()
