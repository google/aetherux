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

"""AetherUX Multiplatform App Icon & Static Asset Generator.

Generates all required icon sizes, density buckets, vector/raster formats,
and platform catalog descriptors for Web (PWA, Favicon), Android (Legacy,
Round, Adaptive), and iOS (Asset Catalog AppIcon.appiconset) from a single
canonical SVG icon (`src/icon.svg`).

Design Rules:
  - Source files in `src/` are immutable and NEVER modified by this tool.
  - All outputs are emitted to `dist/`, `android/res/`, and `ios/Assets.xcassets/`.
"""

import json
import math
import os
import re
import shutil
import struct
import subprocess
import sys
from typing import Optional
import xml.etree.ElementTree as ET
import zlib


def find_convert_bin() -> Optional[str]:
  """Locate ImageMagick `magick` or `convert` binary."""
  for cmd in ["magick", "convert"]:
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


def _parse_svg_hex_color(raw: str) -> Optional[tuple[int, int, int, int]]:
  """Parses `#RGB`, `#RRGGBB`, `#RRGGBBAA`, `black`, `white`, or `none` into RGBA."""
  val = (raw or "").strip()
  if not val:
    return None
  low = val.lower()
  if low == "none" or low == "transparent":
    return (0, 0, 0, 0)
  if low == "black":
    return (0, 0, 0, 255)
  if low == "white":
    return (255, 255, 255, 255)
  if val.startswith("#"):
    h = val[1:]
    try:
      if len(h) == 3:
        return (int(h[0] * 2, 16), int(h[1] * 2, 16), int(h[2] * 2, 16), 255)
      if len(h) == 6:
        return (int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16), 255)
      if len(h) == 8:
        return (
            int(h[0:2], 16),
            int(h[2:4], 16),
            int(h[4:6], 16),
            int(h[6:8], 16),
        )
    except ValueError:
      return None
  return None


_SVG_TOKEN_RE = re.compile(
    r"[MmLlHhVvCcSsQqTtAaZz]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?"
)


def _flatten_svg_subpaths(d: str) -> list[list[tuple[float, float]]]:
  """Flattens an SVG path `d` string into closed polyline subpaths."""
  tokens = _SVG_TOKEN_RE.findall(d)
  subpaths: list[list[tuple[float, float]]] = []
  curr: list[tuple[float, float]] = []
  idx = 0
  cx, cy = 0.0, 0.0
  sx, sy = 0.0, 0.0
  last_ctrl_x, last_ctrl_y = 0.0, 0.0
  cmd = ""

  def next_num() -> float:
    nonlocal idx
    v = float(tokens[idx])
    idx += 1
    return v

  def has_num() -> bool:
    return idx < len(tokens) and not tokens[idx].isalpha()

  while idx < len(tokens):
    if tokens[idx].isalpha():
      cmd = tokens[idx]
      idx += 1
    elif not cmd:
      break
    rel = cmd.islower()
    up = cmd.upper()

    if up == "M":
      x, y = next_num(), next_num()
      if rel:
        x += cx
        y += cy
      if len(curr) >= 3:
        subpaths.append(curr)
      curr = [(x, y)]
      cx, cy = x, y
      sx, sy = x, y
      last_ctrl_x, last_ctrl_y = x, y
      cmd = "l" if rel else "L"
    elif up == "Z":
      if curr:
        curr.append((sx, sy))
        if len(curr) >= 3:
          subpaths.append(curr)
        curr = []
      cx, cy = sx, sy
      last_ctrl_x, last_ctrl_y = cx, cy
    elif up == "L":
      x, y = next_num(), next_num()
      if rel:
        x += cx
        y += cy
      curr.append((x, y))
      cx, cy = x, y
      last_ctrl_x, last_ctrl_y = x, y
    elif up == "H":
      x = next_num()
      if rel:
        x += cx
      curr.append((x, cy))
      cx = x
      last_ctrl_x, last_ctrl_y = cx, cy
    elif up == "V":
      y = next_num()
      if rel:
        y += cy
      curr.append((cx, y))
      cy = y
      last_ctrl_x, last_ctrl_y = cx, cy
    elif up in ("C", "S"):
      if up == "C":
        x1, y1 = next_num(), next_num()
        if rel:
          x1 += cx
          y1 += cy
      else:
        x1 = 2.0 * cx - last_ctrl_x
        y1 = 2.0 * cy - last_ctrl_y
      x2, y2 = next_num(), next_num()
      x, y = next_num(), next_num()
      if rel:
        x2 += cx
        y2 += cy
        x += cx
        y += cy
      steps = 12
      for s in range(1, steps + 1):
        t = s / steps
        mt = 1.0 - t
        px = (
            mt * mt * mt * cx
            + 3.0 * mt * mt * t * x1
            + 3.0 * mt * t * t * x2
            + t * t * t * x
        )
        py = (
            mt * mt * mt * cy
            + 3.0 * mt * mt * t * y1
            + 3.0 * mt * t * t * y2
            + t * t * t * y
        )
        curr.append((px, py))
      last_ctrl_x, last_ctrl_y = x2, y2
      cx, cy = x, y
    elif up in ("Q", "T"):
      if up == "Q":
        x1, y1 = next_num(), next_num()
        if rel:
          x1 += cx
          y1 += cy
      else:
        x1 = 2.0 * cx - last_ctrl_x
        y1 = 2.0 * cy - last_ctrl_y
      x, y = next_num(), next_num()
      if rel:
        x += cx
        y += cy
      steps = 10
      for s in range(1, steps + 1):
        t = s / steps
        mt = 1.0 - t
        px = mt * mt * cx + 2.0 * mt * t * x1 + t * t * x
        py = mt * mt * cy + 2.0 * mt * t * y1 + t * t * y
        curr.append((px, py))
      last_ctrl_x, last_ctrl_y = x1, y1
      cx, cy = x, y
    elif up == "A":
      for _ in range(5):
        _ = next_num()
      x, y = next_num(), next_num()
      if rel:
        x += cx
        y += cy
      curr.append((x, y))
      cx, cy = x, y
      last_ctrl_x, last_ctrl_y = x, y
    else:
      if has_num():
        _ = next_num()
      else:
        break

  if len(curr) >= 3:
    subpaths.append(curr)
  return subpaths


def _parse_svg_shapes(
    src_svg: str,
) -> Optional[
    tuple[
        float,
        float,
        float,
        float,
        list[
            tuple[
                list[list[tuple[float, float]]], tuple[int, int, int, int], bool
            ]
        ],
    ]
]:
  """Extracts `(min_x, min_y, vb_w, vb_h, [(subpaths, rgba, even_odd), ...])` from an SVG."""
  try:
    tree = ET.parse(src_svg)
    root = tree.getroot()
  except (ET.ParseError, OSError):
    return None

  vb_raw = root.attrib.get("viewBox", "").strip()
  min_x, min_y, vb_w, vb_h = 0.0, 0.0, 0.0, 0.0
  if vb_raw:
    parts = [p for p in re.split(r"[\s,]+", vb_raw) if p]
    if len(parts) == 4:
      try:
        min_x, min_y, vb_w, vb_h = (float(p) for p in parts)
      except ValueError:
        pass
  if vb_w <= 0.0:
    try:
      vb_w = float(root.attrib.get("width", "32").rstrip("px"))
    except ValueError:
      vb_w = 32.0
  if vb_h <= 0.0:
    try:
      vb_h = float(root.attrib.get("height", str(vb_w)).rstrip("px"))
    except ValueError:
      vb_h = vb_w
  if vb_w <= 0.0 or vb_h <= 0.0:
    return None

  shapes: list[
      tuple[list[list[tuple[float, float]]], tuple[int, int, int, int], bool]
  ] = []
  root_fill = _parse_svg_hex_color(root.attrib.get("fill", "")) or (
      0,
      0,
      0,
      255,
  )
  for elem in root.iter():
    local = elem.tag.rsplit("}", 1)[-1]
    fill_rgba = _parse_svg_hex_color(elem.attrib.get("fill", "")) or root_fill
    if fill_rgba[3] == 0:
      continue
    even_odd = elem.attrib.get("fill-rule", "").strip().lower() == "evenodd"
    if local == "path":
      d = elem.attrib.get("d", "")
      if d:
        subs = _flatten_svg_subpaths(d)
        if subs:
          shapes.append((subs, fill_rgba, even_odd))
    elif local == "rect":
      try:
        x = float(elem.attrib.get("x", "0"))
        y = float(elem.attrib.get("y", "0"))
        w = float(elem.attrib.get("width", "0"))
        h = float(elem.attrib.get("height", "0"))
        if w > 0 and h > 0:
          shapes.append((
              [[(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)]],
              fill_rgba,
              False,
          ))
      except ValueError:
        pass
    elif local == "circle":
      try:
        ccx = float(elem.attrib.get("cx", "0"))
        ccy = float(elem.attrib.get("cy", "0"))
        r = float(elem.attrib.get("r", "0"))
        if r > 0:
          pts = [
              (
                  ccx + r * math.cos(2.0 * math.pi * i / 32),
                  ccy + r * math.sin(2.0 * math.pi * i / 32),
              )
              for i in range(33)
          ]
          shapes.append(([pts], fill_rgba, False))
      except ValueError:
        pass
  return (min_x, min_y, vb_w, vb_h, shapes)


def _encode_png_bytes(
    raw_rows: bytearray, width: int, height: int, opaque_rgb24: bool
) -> bytes:
  """Encodes uncompressed row-filtered RGB24 (`color_type=2`) or RGBA32 (`color_type=6`) PNG."""

  def chunk(tag: bytes, payload: bytes) -> bytes:
    crc = zlib.crc32(tag + payload) & 0xFFFFFFFF
    return (
        struct.pack(">I", len(payload)) + tag + payload + struct.pack(">I", crc)
    )

  color_type = 2 if opaque_rgb24 else 6
  ihdr = struct.pack(">IIBBBBB", width, height, 8, color_type, 0, 0, 0)
  compressed = zlib.compress(bytes(raw_rows), level=6)
  return (
      b"\x89PNG\r\n\x1a\n"
      + chunk(b"IHDR", ihdr)
      + chunk(b"IDAT", compressed)
      + chunk(b"IEND", b"")
  )


def _rasterize_svg_pure_python(
    src_svg: str,
    dest_png: str,
    width: int,
    height: int,
    padding_pct: float = 0.0,
    round_mask: bool = False,
    opaque: bool = False,
) -> bool:
  """Pure-Python stdlib scanline SVG rasterizer (zero ImageMagick / CLI dependencies)."""
  parsed = _parse_svg_shapes(src_svg)
  if not parsed:
    return False
  min_x, min_y, vb_w, vb_h, shapes = parsed

  inset = max(0.1, min(1.0, 1.0 - padding_pct * 2.0))
  scale = min((width * inset) / vb_w, (height * inset) / vb_h)
  ox = (width - vb_w * scale) * 0.5 - min_x * scale
  oy = (height - vb_h * scale) * 0.5 - min_y * scale

  # Pre-transform edges `(y_min, y_max, x0, y0, inv_slope, direction)` per shape
  transformed_shapes = []
  for subpaths, rgba, even_odd in shapes:
    edges = []
    for sp in subpaths:
      pts = [(ox + px * scale, oy + py * scale) for px, py in sp]
      for i in range(len(pts) - 1):
        x0, y0 = pts[i]
        x1, y1 = pts[i + 1]
        if abs(y1 - y0) < 1e-9:
          continue
        if y0 < y1:
          edges.append((y0, y1, x0, y0, (x1 - x0) / (y1 - y0), 1))
        else:
          edges.append((y1, y0, x1, y1, (x0 - x1) / (y0 - y1), -1))
    if edges:
      transformed_shapes.append((edges, rgba, even_odd))

  bg_r, bg_g, bg_b, bg_a = (255, 255, 255, 255) if opaque else (0, 0, 0, 0)
  bpp = 3 if opaque else 4
  row_stride = 1 + width * bpp
  raw_rows = bytearray(height * row_stride)
  radius = min(width, height) * 0.5
  rcx, rcy = width * 0.5, height * 0.5
  r_sq = radius * radius

  for py in range(height):
    row_off = py * row_stride
    raw_rows[row_off] = 0  # PNG filter type 0 (None)
    sample_y = py + 0.5
    if bg_a == 255:
      # Initialize opaque white scanline
      for px in range(width):
        p_off = row_off + 1 + px * bpp
        raw_rows[p_off] = bg_r
        raw_rows[p_off + 1] = bg_g
        raw_rows[p_off + 2] = bg_b
        if bpp == 4:
          raw_rows[p_off + 3] = 255

    for edges, (sr, sg, sb, sa), even_odd in transformed_shapes:
      crossings: list[tuple[float, int]] = []
      for y_min, y_max, x0, y0, inv_slope, direction in edges:
        if y_min <= sample_y < y_max:
          crossings.append((x0 + (sample_y - y0) * inv_slope, direction))
      if len(crossings) < 2:
        continue
      crossings.sort(key=lambda item: item[0])

      spans: list[tuple[float, float]] = []
      if even_odd:
        for i in range(0, len(crossings) - 1, 2):
          spans.append((crossings[i][0], crossings[i + 1][0]))
      else:
        winding = 0
        span_start = 0.0
        for x_cross, direction in crossings:
          prev_w = winding
          winding += direction
          if prev_w == 0 and winding != 0:
            span_start = x_cross
          elif prev_w != 0 and winding == 0:
            spans.append((span_start, x_cross))

      for x_left, x_right in spans:
        px_start = max(0, int(x_left))
        px_end = min(width, int(math.ceil(x_right)))
        for px in range(px_start, px_end):
          sample_x = px + 0.5
          if not (x_left <= sample_x <= x_right):
            continue
          if round_mask:
            dx = sample_x - rcx
            dy = sample_y - rcy
            if dx * dx + dy * dy > r_sq:
              continue
          p_off = row_off + 1 + px * bpp
          if sa == 255 or (bpp == 4 and raw_rows[p_off + 3] == 0):
            raw_rows[p_off] = sr
            raw_rows[p_off + 1] = sg
            raw_rows[p_off + 2] = sb
            if bpp == 4:
              raw_rows[p_off + 3] = sa
          else:
            dr = raw_rows[p_off]
            dg = raw_rows[p_off + 1]
            db = raw_rows[p_off + 2]
            inv_a = 255 - sa
            raw_rows[p_off] = (sr * sa + dr * inv_a) // 255
            raw_rows[p_off + 1] = (sg * sa + dg * inv_a) // 255
            raw_rows[p_off + 2] = (sb * sa + db * inv_a) // 255
            if bpp == 4:
              da = raw_rows[p_off + 3]
              raw_rows[p_off + 3] = sa + (da * inv_a) // 255

  os.makedirs(os.path.dirname(dest_png), exist_ok=True)
  png_bytes = _encode_png_bytes(raw_rows, width, height, opaque)
  with open(dest_png, "wb") as f:
    f.write(png_bytes)
  os.chmod(dest_png, 0o644)
  return True


def _build_ico_pure_python(
    png_layers: list[tuple[int, str]], dest_ico: str
) -> bool:
  """Packs PNG layers `(size, png_path)` into a standard Windows/Web `.ico` container."""
  entries: list[tuple[int, bytes]] = []
  for sz, p in png_layers:
    if os.path.isfile(p):
      with open(p, "rb") as f:
        entries.append((sz, f.read()))
  if not entries:
    return False
  header = struct.pack("<HHH", 0, 1, len(entries))
  offset = 6 + 16 * len(entries)
  dir_entries = bytearray()
  payloads = bytearray()
  for sz, data in entries:
    dim_byte = 0 if sz >= 256 else sz
    dir_entries.extend(
        struct.pack(
            "<BBBBHHII", dim_byte, dim_byte, 0, 0, 1, 32, len(data), offset
        )
    )
    payloads.extend(data)
    offset += len(data)
  os.makedirs(os.path.dirname(dest_ico), exist_ok=True)
  with open(dest_ico, "wb") as f:
    f.write(header)
    f.write(dir_entries)
    f.write(payloads)
  os.chmod(dest_ico, 0o644)
  return True


def rasterize_svg(
    convert_bin: Optional[str],
    src_svg: str,
    dest_png: str,
    width: int,
    height: int,
    padding_pct: float = 0.0,
    round_mask: bool = False,
    opaque: bool = False,
) -> bool:
  """Renders an SVG to PNG at exact pixel dimensions (ImageMagick if available, else pure Python)."""
  os.makedirs(os.path.dirname(dest_png), exist_ok=True)
  try:
    if os.path.exists(dest_png):
      os.chmod(dest_png, 0o644)
      os.remove(dest_png)
  except Exception:
    pass

  if not convert_bin:
    return _rasterize_svg_pure_python(
        src_svg,
        dest_png,
        width,
        height,
        padding_pct=padding_pct,
        round_mask=round_mask,
        opaque=opaque,
    )

  try:
    bg_opts = (
        [
            "-background",
            "white",
            "-alpha",
            "remove",
            "-alpha",
            "off",
            "-type",
            "TrueColor",
        ]
        if opaque
        else ["-background", "none"]
    )
    out_spec = f"PNG24:{dest_png}" if opaque else dest_png
    if padding_pct > 0.0:
      # Render scaled inside transparent/opaque canvas
      inner_w = int(width * (1.0 - padding_pct * 2))
      inner_h = int(height * (1.0 - padding_pct * 2))
      cmd = (
          [
              convert_bin,
              "-density",
              "384",
              src_svg,
              "-resize",
              f"{inner_w}x{inner_h}",
              "-gravity",
              "center",
              "-extent",
              f"{width}x{height}",
          ]
          + bg_opts
          + [out_spec]
      )
    else:
      cmd = (
          [
              convert_bin,
              "-density",
              "384",
              src_svg,
              "-resize",
              f"{width}x{height}!",
          ]
          + bg_opts
          + [out_spec]
      )

    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    if round_mask and os.path.exists(dest_png):
      # Apply circular alpha mask for round icons
      radius = min(width, height) // 2
      mask_cmd = [
          convert_bin,
          dest_png,
          "(",
          "+clone",
          "-threshold",
          "-1",
          "-draw",
          f"circle {radius},{radius} {radius},0",
          ")",
          "-channel",
          "Alpha",
          "-compose",
          "Dst_In",
          "-composite",
          dest_png,
      ]
      subprocess.run(mask_cmd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    if os.path.exists(dest_png):
      os.chmod(dest_png, 0o644)
      return True
  except (OSError, subprocess.SubprocessError):
    pass
  return _rasterize_svg_pure_python(
      src_svg,
      dest_png,
      width,
      height,
      padding_pct=padding_pct,
      round_mask=round_mask,
      opaque=opaque,
  )


def build_ico_container(
    convert_bin: Optional[str],
    png_layers: list[tuple[int, str]],
    dest_ico: str,
) -> bool:
  """Combines multiple `(size, png_path)` renders into a multi-resolution `.ico` file."""
  try:
    if os.path.exists(dest_ico):
      os.chmod(dest_ico, 0o644)
      os.remove(dest_ico)
  except Exception:
    pass

  if convert_bin:
    cmd = [convert_bin] + [p for _, p in png_layers] + [dest_ico]
    try:
      subprocess.run(
          cmd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
      )
      if os.path.exists(dest_ico):
        os.chmod(dest_ico, 0o644)
        return True
    except (OSError, subprocess.SubprocessError):
      pass
  return _build_ico_pure_python(png_layers, dest_ico)


def generate_web_icons(
    src_svg: str,
    dist_dir: str,
    app_name: str = "Aether App",
    theme_color: str = "#000000",
    bg_color: str = "#ffffff",
) -> None:
  """Generates all Web/PWA icon assets into dist/."""
  convert_bin = find_convert_bin()
  os.makedirs(dist_dir, exist_ok=True)

  # 1. dist/favicon.svg (vector)
  dist_favicon_svg = os.path.join(dist_dir, "favicon.svg")
  dist_icon_svg = os.path.join(dist_dir, "icon.svg")
  for target in [dist_favicon_svg, dist_icon_svg]:
    try:
      if os.path.exists(target):
        os.chmod(target, 0o644)
        os.remove(target)
      shutil.copy2(src_svg, target)
      os.chmod(target, 0o644)
    except (OSError, ValueError):
      pass

  # 2. Raster sizes for Web / PWA
  web_sizes = {
      "favicon-16.png": 16,
      "favicon-32.png": 32,
      "favicon-48.png": 48,
      "apple-touch-icon.png": 180,
      "icon-192.png": 192,
      "icon-512.png": 512,
  }

  rendered_pngs = {}
  scratch_dir = os.path.join(dist_dir, ".icon_scratch")
  os.makedirs(scratch_dir, exist_ok=True)

  for filename, size in web_sizes.items():
    dest_path = (
        os.path.join(scratch_dir, filename)
        if filename.startswith("favicon-")
        else os.path.join(dist_dir, filename)
    )
    if rasterize_svg(convert_bin, src_svg, dest_path, size, size):
      rendered_pngs[filename] = (size, dest_path)

  # 3. Assemble multi-resolution dist/favicon.ico (16, 32, 48)
  ico_layers = [
      rendered_pngs[f]
      for f in ["favicon-16.png", "favicon-32.png", "favicon-48.png"]
      if f in rendered_pngs
  ]
  if ico_layers:
    build_ico_container(convert_bin, ico_layers, os.path.join(dist_dir, "favicon.ico"))

  # Clean scratch files
  shutil.rmtree(scratch_dir, ignore_errors=True)

  # 4. Generate site.webmanifest
  manifest = {
      "name": app_name,
      "short_name": app_name,
      "icons": [
          {
              "src": "/favicon.svg",
              "sizes": "any",
              "type": "image/svg+xml",
              "purpose": "any",
          },
          {
              "src": "/icon-192.png",
              "sizes": "192x192",
              "type": "image/png",
              "purpose": "any maskable",
          },
          {
              "src": "/icon-512.png",
              "sizes": "512x512",
              "type": "image/png",
              "purpose": "any maskable",
          },
      ],
      "theme_color": theme_color,
      "background_color": bg_color,
      "display": "standalone",
  }

  manifest_path = os.path.join(dist_dir, "site.webmanifest")
  with open(manifest_path, "w") as f:
    json.dump(manifest, f, indent=2)
  os.chmod(manifest_path, 0o644)


def generate_android_icons(
    src_svg: str,
    res_dir: str,
    bg_color: str = "#202124",
) -> None:
  """Generates Android standard, round, and adaptive launcher icons."""
  convert_bin = find_convert_bin()

  densities = {
      "mipmap-mdpi": (48, 108),
      "mipmap-hdpi": (72, 162),
      "mipmap-xhdpi": (96, 216),
      "mipmap-xxhdpi": (144, 324),
      "mipmap-xxxhdpi": (192, 432),
  }

  for bucket, (launcher_sz, fg_sz) in densities.items():
    bucket_dir = os.path.join(res_dir, bucket)
    os.makedirs(bucket_dir, exist_ok=True)

    # 1. Standard ic_launcher.png
    rasterize_svg(
        convert_bin,
        src_svg,
        os.path.join(bucket_dir, "ic_launcher.png"),
        launcher_sz,
        launcher_sz,
    )

    # 2. Round ic_launcher_round.png
    rasterize_svg(
        convert_bin,
        src_svg,
        os.path.join(bucket_dir, "ic_launcher_round.png"),
        launcher_sz,
        launcher_sz,
        round_mask=True,
    )

    # 3. Adaptive Foreground ic_launcher_foreground.png (66.6% safe zone centered in 108dp canvas)
    rasterize_svg(
        convert_bin,
        src_svg,
        os.path.join(bucket_dir, "ic_launcher_foreground.png"),
        fg_sz,
        fg_sz,
        padding_pct=0.166,
    )

  # 4. Adaptive background & XML definitions
  drawable_dir = os.path.join(res_dir, "drawable")
  anydpi_dir = os.path.join(res_dir, "mipmap-anydpi-v26")
  os.makedirs(drawable_dir, exist_ok=True)
  os.makedirs(anydpi_dir, exist_ok=True)

  bg_xml = f"""<?xml version="1.0" encoding="utf-8"?>
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="108dp"
    android:height="108dp"
    android:viewportWidth="108"
    android:viewportHeight="108">
    <path
        android:fillColor="{bg_color}"
        android:pathData="M0,0h108v108h-108z" />
</vector>
"""
  with open(os.path.join(drawable_dir, "ic_launcher_background.xml"), "w") as f:
    f.write(bg_xml)

  adaptive_launcher_xml = """<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@drawable/ic_launcher_background" />
    <foreground android:drawable="@mipmap/ic_launcher_foreground" />
</adaptive-icon>
"""
  with open(os.path.join(anydpi_dir, "ic_launcher.xml"), "w") as f:
    f.write(adaptive_launcher_xml)
  with open(os.path.join(anydpi_dir, "ic_launcher_round.xml"), "w") as f:
    f.write(adaptive_launcher_xml)

  # 5. Play Store Icon (512x512)
  parent_android = os.path.dirname(res_dir.rstrip("/"))
  rasterize_svg(
      convert_bin,
      src_svg,
      os.path.join(parent_android, "playstore-icon.png"),
      512,
      512,
  )


def generate_ios_icons(
    src_svg: str,
    xcassets_appicon_dir: str,
) -> None:
  """Generates Apple Asset Catalog AppIcon.appiconset with Contents.json."""
  convert_bin = find_convert_bin()
  os.makedirs(xcassets_appicon_dir, exist_ok=True)

  # iOS AppIcon Specifications (idiom, size_pt, scale, pixel_dim, filename)
  ios_specs = [
      # iPhone Notification
      ("iphone", "20x20", "2x", 40, "icon-40.png"),
      ("iphone", "20x20", "3x", 60, "icon-60.png"),
      # iPhone Settings
      ("iphone", "29x29", "2x", 58, "icon-58.png"),
      ("iphone", "29x29", "3x", 87, "icon-87.png"),
      # iPhone Spotlight
      ("iphone", "40x40", "2x", 80, "icon-80.png"),
      ("iphone", "40x40", "3x", 120, "icon-120.png"),
      # iPhone App
      ("iphone", "60x60", "2x", 120, "icon-120.png"),
      ("iphone", "60x60", "3x", 180, "icon-180.png"),
      # iPad Notifications
      ("ipad", "20x20", "1x", 20, "icon-20.png"),
      ("ipad", "20x20", "2x", 40, "icon-40.png"),
      # iPad Settings
      ("ipad", "29x29", "1x", 29, "icon-29.png"),
      ("ipad", "29x29", "2x", 58, "icon-58.png"),
      # iPad Spotlight
      ("ipad", "40x40", "1x", 40, "icon-40.png"),
      ("ipad", "40x40", "2x", 80, "icon-80.png"),
      # iPad App
      ("ipad", "76x76", "1x", 76, "icon-76.png"),
      ("ipad", "76x76", "2x", 152, "icon-152.png"),
      # iPad Pro App
      ("ipad", "83.5x83.5", "2x", 167, "icon-167.png"),
      # App Store Marketing
      ("ios-marketing", "1024x1024", "1x", 1024, "icon-1024.png"),
  ]

  images_json = []
  rendered_files = set()

  for idiom, size_pt, scale, px_dim, filename in ios_specs:
    dest_path = os.path.join(xcassets_appicon_dir, filename)
    if filename not in rendered_files:
      # Apple App Store Connect (ITMS-90717) requires iOS app icons to be opaque
      # 24-bit RGB PNGs without an alpha channel.
      rasterize_svg(
          convert_bin, src_svg, dest_path, px_dim, px_dim, opaque=True
      )
      rendered_files.add(filename)

    images_json.append({
        "size": size_pt,
        "idiom": idiom,
        "filename": filename,
        "scale": scale,
    })

  contents = {
      "images": images_json,
      "info": {
          "version": 1,
          "author": "aether",
      },
  }

  contents_path = os.path.join(xcassets_appicon_dir, "Contents.json")
  with open(contents_path, "w") as f:
    json.dump(contents, f, indent=2)
  os.chmod(contents_path, 0o644)


def _resolve_app_icon_svg(app_root: str) -> Optional[str]:
  """Resolves the canonical app mark SVG (`app_icon` / deprecated `icon` in config, else `src/icon.svg`)."""
  cfg_path = os.path.join(app_root, "aether_app_config.json")
  if os.path.isfile(cfg_path):
    try:
      with open(cfg_path, "r", encoding="utf-8") as f:
        cfg = json.load(f)
      val = cfg.get("app_icon")
      if val is None and "icon" in cfg:
        print(
            f"⚠️  [Icon Generator] `{cfg_path}`: top-level `icon` is"
            " deprecated; rename it to `app_icon`.",
            file=sys.stderr,
        )
        val = cfg.get("icon")
      rel_svg = None
      if isinstance(val, str):
        rel_svg = val.strip()
      elif isinstance(val, dict):
        rel_svg = (val.get("light") or val.get("src") or "").strip()
      if rel_svg and rel_svg.lower().endswith(".svg"):
        cleaned = rel_svg.lstrip("/")
        for cand in (
            os.path.join(app_root, "src", cleaned),
            os.path.join(app_root, cleaned),
        ):
          if os.path.isfile(cand):
            return cand
    except (OSError, ValueError):
      pass
  fallback = os.path.join(app_root, "src", "icon.svg")
  return fallback if os.path.isfile(fallback) else None


def generate_all_icons(
    app_root: str,
    app_name: str = "Aether App",
    dist_dir_name: str = "dist",
    active_platforms: Optional[set[str]] = None,
) -> None:
  """Discovers the app mark SVG (`app_icon` or `src/icon.svg`) and generates all multiplatform icons."""
  src_icon = _resolve_app_icon_svg(app_root)
  if not src_icon:
    return

  if active_platforms is None:
    cfg_path = os.path.join(app_root, "aether_app_config.json")
    if os.path.isfile(cfg_path):
      try:
        with open(cfg_path, "r", encoding="utf-8") as f:
          cfg = json.load(f)
        raw_platforms = cfg.get("platforms")
        if isinstance(raw_platforms, list) and raw_platforms:
          active_platforms = {str(p).strip().lower() for p in raw_platforms}
      except (OSError, ValueError):
        pass

  dist_dir = (
      dist_dir_name
      if os.path.isabs(dist_dir_name)
      else (
          os.environ.get("AETHER_DIST_DIR")
          or os.path.join(app_root, dist_dir_name)
      )
  )

  # 1. Web icons in dist/
  if active_platforms is None or "web" in active_platforms:
    generate_web_icons(src_icon, dist_dir, app_name)

  out_app_dir = os.path.dirname(os.path.abspath(dist_dir.rstrip("/")))
  if os.path.abspath(out_app_dir) == os.path.abspath(app_root):
    project_root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    out_root = os.environ.get("AETHER_OUT_ROOT", os.path.join(project_root, "bazel-bin"))
    rel_app_dir = os.path.relpath(app_root, project_root)
    if rel_app_dir.startswith(".."):
      rel_app_dir = os.path.join("apps", os.path.basename(app_root))
    out_app_dir = os.path.join(out_root, rel_app_dir)

  # 2. Android icons in out_app_dir/android and dist/android/res
  if active_platforms is None or "android" in active_platforms:
    android_targets = [
        os.path.join(out_app_dir, "android", "app", "src", "main", "res"),
        os.path.join(dist_dir, "android", "res"),
    ]
    for target_res in android_targets:
      generate_android_icons(src_icon, target_res)

  # 3. iOS icons in out_app_dir/ios and dist/ios/Assets.xcassets
  if active_platforms is None or "ios" in active_platforms:
    ios_targets = [
        os.path.join(
            out_app_dir, "ios", "Assets.xcassets", "AppIcon.appiconset"
        ),
        os.path.join(dist_dir, "ios", "Assets.xcassets", "AppIcon.appiconset"),
    ]
    for target_appicon in ios_targets:
      generate_ios_icons(src_icon, target_appicon)

  print(f"✨ [Icon Generator] Multiplatform assets generated for '{app_name}' (Web, Android, iOS).")


if __name__ == "__main__":
  if len(sys.argv) < 2:
    print("Usage: python3 icon_generator.py <app_root_or_src_icon> [app_name]")
    sys.exit(1)

  target = sys.argv[1]
  name = sys.argv[2] if len(sys.argv) > 2 else "Aether App"

  if os.path.isdir(target):
    generate_all_icons(target, name)
  elif os.path.isfile(target):
    parent = os.path.dirname(os.path.dirname(os.path.abspath(target)))
    generate_all_icons(parent, name)
