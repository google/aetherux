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

from __future__ import annotations

"""AetherUX Universal Multi-Platform Image Optimizer.

Provides compile-time intrinsic dimension probing, progressive blur placeholder (LQIP)
generation, responsive WebP variant generation, Android density drawable scaling,
and iOS Assets.xcassets generation.

Design Rules:
  - Source files in `src/` are immutable and NEVER modified.
  - Generates `dist/image_metadata.json` for $O(1)$ server startup.
  - Zero required external dependencies (uses fast binary probing in pure Python,
    with optional ImageMagick `convert` delegation for pixel resampling).
"""

import json
import math
import os
import re
import shutil
import struct
import subprocess
import sys
from typing import Dict, List, Optional, Tuple


def find_convert_bin() -> Optional[str]:
  """Locates ImageMagick `convert` or `magick` binary for raster resampling."""
  for cmd in ["convert", "magick"]:
    found = shutil.which(cmd)
    if found:
      return found
  for cand in [
      "/usr/bin/convert",
      "/usr/local/bin/convert",
      "/opt/homebrew/bin/convert",
      "/opt/homebrew/bin/magick",
  ]:
    if os.path.exists(cand) and os.access(cand, os.X_OK):
      return cand
  return None


# =========================================================================
# Fast Zero-Allocation Binary Probing
# =========================================================================

def probe_png(data: bytes) -> Optional[Tuple[int, int]]:
  if len(data) >= 24 and data.startswith(b"\x89PNG\r\n\x1a\n") and data[12:16] == b"IHDR":
    w, h = struct.unpack(">II", data[16:24])
    return w, h
  return None


def probe_gif(data: bytes) -> Optional[Tuple[int, int]]:
  if len(data) >= 10 and (data.startswith(b"GIF87a") or data.startswith(b"GIF89a")):
    w, h = struct.unpack("<HH", data[6:10])
    return w, h
  return None


def probe_webp(data: bytes) -> Optional[Tuple[int, int]]:
  if len(data) < 16 or not data.startswith(b"RIFF") or data[8:12] != b"WEBP":
    return None
  chunk_type = data[12:16]
  if chunk_type == b"VP8 " and len(data) >= 30:
    if data[23:26] == b"\x9d\x01\x2a":
      w = struct.unpack("<H", data[26:28])[0] & 0x3FFF
      h = struct.unpack("<H", data[28:30])[0] & 0x3FFF
      return w, h
  elif chunk_type == b"VP8L" and len(data) >= 25:
    if data[20] == 0x2F:
      b0, b1, b2, b3 = data[21], data[22], data[23], data[24]
      w = 1 + (b0 | ((b1 & 0x3F) << 8))
      h = 1 + (((b1 >> 6) | (b2 << 2) | ((b3 & 0x0F) << 10)))
      return w, h
  elif chunk_type == b"VP8X" and len(data) >= 30:
    w = 1 + (data[24] | (data[25] << 8) | (data[26] << 16))
    h = 1 + (data[27] | (data[28] << 8) | (data[29] << 16))
    return w, h
  return None


def probe_jpeg(data: bytes) -> Optional[Tuple[int, int]]:
  if len(data) < 4 or data[0:2] != b"\xff\xd8":
    return None
  i = 2
  n = len(data)
  sof_markers = {
      0xC0, 0xC1, 0xC2, 0xC3, 0xC5, 0xC6, 0xC7,
      0xC9, 0xCA, 0xCB, 0xCD, 0xCE, 0xCF,
  }
  while i + 1 < n:
    if data[i] != 0xFF:
      i += 1
      continue
    while i < n and data[i] == 0xFF:
      i += 1
    if i >= n:
      break
    marker = data[i]
    i += 1
    if 0xD0 <= marker <= 0xD7 or marker == 0x01:
      continue
    if marker in (0xD9, 0xDA):
      break
    if i + 2 > n:
      break
    length = struct.unpack(">H", data[i:i + 2])[0]
    if length < 2:
      break
    if marker in sof_markers and i + 7 <= n:
      h, w = struct.unpack(">HH", data[i + 3:i + 7])
      return w, h
    i += length
  return None


def probe_svg(data: bytes) -> Optional[Tuple[int, int]]:
  try:
    text = data.decode("utf-8", errors="ignore")
  except Exception:
    return None
  if "<svg" not in text:
    return None
  # Search viewBox="min-x min-y width height"
  vb_match = re.search(r'viewBox=["\']([0-9.\s,-]+)["\']', text)
  if vb_match:
    parts = re.split(r"[\s,]+", vb_match.group(1).strip())
    if len(parts) == 4:
      try:
        w, h = float(parts[2]), float(parts[3])
        if w > 0 and h > 0:
          return round(w), round(h)
      except ValueError:
        pass
  w_match = re.search(r'\bwidth=["\']([0-9.]+)(?:px)?["\']', text)
  h_match = re.search(r'\bheight=["\']([0-9.]+)(?:px)?["\']', text)
  if w_match and h_match:
    try:
      w, h = float(w_match.group(1)), float(h_match.group(1))
      if w > 0 and h > 0:
        return round(w), round(h)
    except ValueError:
      pass
  return None


def probe_image_file(file_path: str) -> Optional[Tuple[int, int, str]]:
  """Reads up to 4KB of an image file and returns (width, height, format)."""
  if not os.path.exists(file_path):
    return None
  try:
    with open(file_path, "rb") as f:
      head = f.read(4096)
  except Exception:
    return None

  dim = probe_png(head)
  if dim:
    return dim[0], dim[1], "png"
  dim = probe_jpeg(head)
  if dim:
    return dim[0], dim[1], "jpg"
  dim = probe_webp(head)
  if dim:
    return dim[0], dim[1], "webp"
  dim = probe_gif(head)
  if dim:
    return dim[0], dim[1], "gif"
  dim = probe_svg(head)
  if dim:
    return dim[0], dim[1], "svg"
  return None


def generate_lqip(width: int, height: int, hex_color: str = "#e2e8f0") -> str:
  """Generates lightweight SVG Gaussian blur placeholder (LQIP)."""
  w = width if width > 0 else 100
  h = height if height > 0 else 100
  enc_color = hex_color.replace("#", "%23")
  return (
      f"data:image/svg+xml;charset=utf-8,%3Csvg xmlns='http://www.w3.org/2000/svg' "
      f"viewBox='0 0 {w} {h}'%3E%3Cfilter id='b' color-interpolation-filters='sRGB'%3E"
      f"%3CfeGaussianBlur stdDeviation='20'/%3E%3C/filter%3E"
      f"%3Crect width='100%25' height='100%25' filter='url(%23b)' fill='{enc_color}'/%3E%3C/svg%3E"
  )


# =========================================================================
# Multiplatform Asset Emission
# =========================================================================

RESPONSIVE_WIDTHS = [640, 750, 828, 1080, 1200, 1920, 2048]

def generate_responsive_webp(
    convert_bin: Optional[str],
    src_path: str,
    dest_dir: str,
    rel_folder: str,
    base_stem: str,
    orig_w: int,
    orig_h: int,
) -> str:
  """Emits responsive WebP variants into dist/ and returns the srcset attribute string."""
  if not convert_bin or orig_w <= 0:
    return ""

  srcset_entries = []
  os.makedirs(dest_dir, exist_ok=True)

  # Check which target widths are smaller than or equal to the source
  target_widths = [w for w in RESPONSIVE_WIDTHS if w < orig_w]
  if not target_widths:
    target_widths = [orig_w]

  for tw in target_widths:
    out_filename = f"{base_stem}-{tw}.webp"
    out_path = os.path.join(dest_dir, out_filename)
    try:
      if not os.path.exists(out_path) or os.path.getmtime(src_path) > os.path.getmtime(out_path):
        subprocess.run(
            [
                convert_bin,
                src_path,
                "-resize",
                f"{tw}x",
                "-quality",
                "82",
                out_path,
            ],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
      rel_url = os.path.join("/images", rel_folder, out_filename).replace("\\", "/")
      srcset_entries.append(f"{rel_url} {tw}w")
    except Exception:
      pass

  # Full original size WebP
  full_out_filename = f"{base_stem}.webp"
  full_out_path = os.path.join(dest_dir, full_out_filename)
  try:
    if not os.path.exists(full_out_path) or os.path.getmtime(src_path) > os.path.getmtime(full_out_path):
      subprocess.run(
          [
              convert_bin,
              src_path,
              "-quality",
              "85",
              full_out_path,
          ],
          check=True,
          stdout=subprocess.DEVNULL,
          stderr=subprocess.DEVNULL,
      )
  except Exception:
    pass

  return ", ".join(srcset_entries)


def sync_android_drawables(
    convert_bin: Optional[str],
    src_path: str,
    android_res_dir: str,
    resource_name: str,
    orig_w: int,
    orig_h: int,
):
  """Generates Android density buckets (drawable-mdpi, -hdpi, -xhdpi, -xxhdpi, -xxxhdpi)."""
  if not convert_bin or orig_w <= 0 or not os.path.exists(android_res_dir):
    return

  densities = {
      "drawable-mdpi": 1.0,
      "drawable-hdpi": 1.5,
      "drawable-xhdpi": 2.0,
      "drawable-xxhdpi": 3.0,
      "drawable-xxxhdpi": 4.0,
  }

  # Treat original image as xxxhdpi (4.0x) base if large, or mdpi (1.0x)
  base_scale = 4.0 if orig_w >= 1080 else 1.0

  for folder, scale in densities.items():
    density_dir = os.path.join(android_res_dir, folder)
    os.makedirs(density_dir, exist_ok=True)
    dest_file = os.path.join(density_dir, f"{resource_name}.png")
    calc_w = max(1, round(orig_w * (scale / base_scale)))
    calc_h = max(1, round(orig_h * (scale / base_scale)))
    try:
      if not os.path.exists(dest_file) or os.path.getmtime(src_path) > os.path.getmtime(dest_file):
        subprocess.run(
            [
                convert_bin,
                src_path,
                "-resize",
                f"{calc_w}x{calc_h}",
                dest_file,
            ],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
    except Exception:
      pass


def sync_ios_imageset(
    convert_bin: Optional[str],
    src_path: str,
    ios_xcassets_dir: str,
    asset_name: str,
    orig_w: int,
    orig_h: int,
):
  """Generates iOS .imageset directory with 1x, 2x, and 3x representations and Contents.json."""
  if not os.path.exists(ios_xcassets_dir):
    return

  imageset_dir = os.path.join(ios_xcassets_dir, f"{asset_name}.imageset")
  os.makedirs(imageset_dir, exist_ok=True)

  # Scales for iOS
  scales = {"1x": 1.0 / 3.0, "2x": 2.0 / 3.0, "3x": 1.0}
  images_json = []

  for scale_key, factor in scales.items():
    fn = f"{asset_name}_{scale_key}.png"
    out_path = os.path.join(imageset_dir, fn)
    calc_w = max(1, round(orig_w * factor))
    calc_h = max(1, round(orig_h * factor))
    if convert_bin:
      try:
        if not os.path.exists(out_path) or os.path.getmtime(src_path) > os.path.getmtime(out_path):
          subprocess.run(
              [
                  convert_bin,
                  src_path,
                  "-resize",
                  f"{calc_w}x{calc_h}",
                  out_path,
              ],
              check=True,
              stdout=subprocess.DEVNULL,
              stderr=subprocess.DEVNULL,
          )
      except Exception:
        pass
    images_json.append({
        "idiom": "universal",
        "scale": scale_key,
        "filename": fn,
    })

  contents = {
      "images": images_json,
      "info": {"version": 1, "author": "aether"},
  }
  with open(os.path.join(imageset_dir, "Contents.json"), "w") as f:
    json.dump(contents, f, indent=2)


# =========================================================================
# Main Pipeline
# =========================================================================

def optimize_all_images(
    app_root: str,
    src_dir: Optional[str] = None,
    dist_dir: Optional[str] = None,
) -> Dict[str, dict]:
  """Scans, optimizes, and manifests all image assets in the application."""
  src_folder = src_dir if src_dir else os.path.join(app_root, "src")
  dist_folder = dist_dir if dist_dir else os.path.join(app_root, "dist")
  images_dist = os.path.join(dist_folder, "images")
  manifest_path = os.path.join(dist_folder, "image_metadata.json")

  convert_bin = find_convert_bin()
  android_res = os.path.join(app_root, "android", "app", "src", "main", "res")
  ios_xcassets = os.path.join(app_root, "ios", "Assets.xcassets")

  # Load existing manifest for fast incremental checks
  existing_manifest = {}
  if os.path.exists(manifest_path):
    try:
      with open(manifest_path, "r") as f:
        data = json.load(f)
        existing_manifest = data.get("images", {})
    except Exception:
      pass

  updated_images = dict(existing_manifest)
  valid_exts = {".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg"}

  search_dirs = [src_folder, os.path.join(app_root, "assets"), os.path.join(app_root, "images")]

  for s_dir in search_dirs:
    if not os.path.exists(s_dir):
      continue
    for root, _, files in os.walk(s_dir):
      for f in sorted(files):
        ext = os.path.splitext(f)[1].lower()
        if ext not in valid_exts:
          continue
        src_path = os.path.join(root, f)
        stat = os.stat(src_path)
        mtime = int(stat.st_mtime)
        size = stat.st_size

        rel_from_src = os.path.relpath(src_path, s_dir).replace("\\", "/")
        if s_dir == os.path.join(app_root, "assets"):
          canonical_route = "/assets/" + rel_from_src.lstrip("/")
        elif s_dir == os.path.join(app_root, "images"):
          canonical_route = "/images/" + rel_from_src.lstrip("/")
        else:
          canonical_route = "/" + rel_from_src.lstrip("/")

        # Check if unchanged using canonical route key
        cached = existing_manifest.get(canonical_route)
        if cached and cached.get("modified_secs") == mtime and cached.get("file_size") == size:
          continue

        probed = probe_image_file(src_path)
        if not probed:
          continue
        w, h, fmt = probed
        aspect = round(w / h, 5) if h > 0 else 1.0
        placeholder = generate_lqip(w, h)

        base_stem = os.path.splitext(os.path.basename(f))[0]
        rel_sub = os.path.dirname(rel_from_src)
        target_sub_dir = os.path.join(images_dist, rel_sub) if rel_sub else images_dist

        # Copy original to dist/
        dest_orig = os.path.join(target_sub_dir, f)
        os.makedirs(os.path.dirname(dest_orig), exist_ok=True)
        try:
          shutil.copy2(src_path, dest_orig)
        except Exception:
          pass

        # Generate responsive WebP variants
        srcset = ""
        if fmt != "svg":
          srcset = generate_responsive_webp(
              convert_bin, src_path, target_sub_dir, rel_sub, base_stem, w, h
          )
          # Clean resource identifier for Android/iOS (lowercase alphanumeric + _)
          clean_res_id = re.sub(r"[^a-zA-Z0-9_]+", "_", base_stem).lower().strip("_")
          if clean_res_id:
            sync_android_drawables(convert_bin, src_path, android_res, clean_res_id, w, h)
            sync_ios_imageset(convert_bin, src_path, ios_xcassets, clean_res_id, w, h)

        entry = {
            "width": w,
            "height": h,
            "aspect_ratio": aspect,
            "format": fmt.capitalize(),
            "placeholder": placeholder,
            "srcset": srcset,
            "file_size": size,
            "modified_secs": mtime,
        }

        # Store strictly under canonical route (e.g. /images/hero.png)
        updated_images[canonical_route] = entry

  # Write manifest
  os.makedirs(dist_folder, exist_ok=True)
  manifest_obj = {"version": 1, "images": updated_images}
  with open(manifest_path, "w") as f:
    json.dump(manifest_obj, f, indent=2)

  print(f"✨ [Image Optimizer] Processed image manifest with {len(updated_images)} routes in {manifest_path}")
  return updated_images


if __name__ == "__main__":
  target_root = sys.argv[1] if len(sys.argv) > 1 else os.getcwd()
  optimize_all_images(target_root)
