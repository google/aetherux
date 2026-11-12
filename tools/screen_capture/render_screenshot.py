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

# =========================================================================
# Headless Chrome Screen Capture CLI (tools/screen_capture/render_screenshot.py)
# =========================================================================
# Captures high-fidelity PNG viewport screenshots of compiled layout HTML.

import argparse
import os
import subprocess
import sys

# Viewport Preset Dimensions
VIEWPORTS = {
    "ios": {"width": 375, "height": 812},
    "android": {"width": 360, "height": 740},
    "web": {"width": 1280, "height": 800},
}


def main():
  parser = argparse.ArgumentParser(
      description="Headless Chrome screen capture CLI"
  )
  parser.add_argument(
      "--input", "-i", required=True, help="Path to input HTML file."
  )
  parser.add_argument("--output", "-o", help="Path to output PNG screenshot.")
  parser.add_argument(
      "--viewport",
      choices=["android", "ios", "web"],
      default="ios",
      help="Viewport size preset.",
  )
  parser.add_argument(
      "--width", type=int, help="Override viewport width in pixels."
  )
  parser.add_argument(
      "--height", type=int, help="Override viewport height in pixels."
  )

  args = parser.parse_args()

  abs_input_path = os.path.abspath(args.input)
  if not os.path.exists(abs_input_path):
    print(
        f"❌ Error: HTML input file not found: {abs_input_path}",
        file=sys.stderr,
    )
    sys.exit(1)

  # Determine target dimensions
  preset = VIEWPORTS[args.viewport]
  width = args.width or preset["width"]
  height = args.height or preset["height"]

  # Defaults output path to colocate next to input HTML with a .png extension
  target_output = args.output
  if not target_output:
    base_name, _ = os.path.splitext(abs_input_path)
    target_output = f"{base_name}.png"

  abs_output_path = os.path.abspath(target_output)

  # Format absolute file URL for local loading in Chrome
  file_url = f"file://{abs_input_path}"

  print("📸 Invoking Headless Google Chrome to render screenshot...")
  print(f"   - URL: {file_url}")
  print(f"   - Viewport: {args.viewport.upper()} ({width}x{height})")
  print(f"   - Output file: {abs_output_path}")

  chrome_cmd = [
      "google-chrome",
      "--headless",
      "--disable-gpu",
      f"--screenshot={abs_output_path}",
      f"--window-size={width},{height}",
      file_url,
  ]

  try:
    result = subprocess.run(
        chrome_cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE
    )
    if result.returncode == 0 and os.path.exists(abs_output_path):
      print(f"✅ Screen capture successful! Written to: {abs_output_path}")
      sys.exit(0)
    else:
      err_msg = result.stderr.decode("utf-8")
      print(
          f"❌ Chrome failed with exit code: {result.returncode}\n{err_msg}",
          file=sys.stderr,
      )
      sys.exit(1)
  except Exception as e:
    print(f"❌ Exception occurred running chrome: {e}", file=sys.stderr)
    sys.exit(1)


if __name__ == "__main__":
  main()
