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

"""Adds U+25B6 (▶) and U+25C0 (◀) glyphs to the cross-platform test Roboto TTFs."""

from collections.abc import Mapping, Sequence
import math
import os
import struct
import sys


def calc_checksum(data: bytes) -> int:
  """Computes the big-endian 32-bit OpenType table checksum."""
  padded = data + b"\x00" * ((4 - len(data) % 4) % 4)
  total = 0
  for (word,) in struct.iter_unpack(">I", padded):
    total = (total + word) & 0xFFFFFFFF
  return total


def make_triangle_glyf(right_pointing: bool) -> bytes:
  """Builds a simple TrueType contour for U+25B6 (right) or U+25C0 (left)."""
  x_min, y_min, x_max, y_max = 104, 180, 1486, 1310
  y_mid = (y_min + y_max) // 2
  if right_pointing:
    pts = [(x_min, y_min), (x_min, y_max), (x_max, y_mid)]
  else:
    pts = [(x_max, y_min), (x_max, y_max), (x_min, y_mid)]
  header = struct.pack(">hhhhh", 1, x_min, y_min, x_max, y_max)
  end_pts = struct.pack(">H", 2)
  instr_len = struct.pack(">H", 0)
  flags = bytes([0x01, 0x01, 0x01])
  xs = [pts[0][0], pts[1][0] - pts[0][0], pts[2][0] - pts[1][0]]
  ys = [pts[0][1], pts[1][1] - pts[0][1], pts[2][1] - pts[1][1]]
  body = (
      header
      + end_pts
      + instr_len
      + flags
      + struct.pack(">hhh", *xs)
      + struct.pack(">hhh", *ys)
  )
  while len(body) % 4 != 0:
    body += b"\x00"
  return body


def read_cmap_format12(cmap_data: bytes) -> dict[int, int]:
  """Extracts the codepoint-to-glyph-ID mapping from a Format 12 cmap subtable."""
  _, num_sub = struct.unpack(">HH", cmap_data[:4])
  for i in range(num_sub):
    _, _, rel_off = struct.unpack(">HHI", cmap_data[4 + i * 8 : 12 + i * 8])
    fmt = struct.unpack(">H", cmap_data[rel_off : rel_off + 2])[0]
    if fmt == 12:
      _, _, _, num_groups = struct.unpack(
          ">HIII", cmap_data[rel_off + 2 : rel_off + 16]
      )
      mapping: dict[int, int] = {}
      pos = rel_off + 16
      for _ in range(num_groups):
        start_cp, end_cp, start_gid = struct.unpack(
            ">III", cmap_data[pos : pos + 12]
        )
        for cp in range(start_cp, end_cp + 1):
          mapping[cp] = start_gid + (cp - start_cp)
        pos += 12
      return mapping
  raise RuntimeError("No Format 12 subtable in cmap")


def build_cmap(mapping: Mapping[int, int]) -> bytes:
  """Serializes Format 4 (BMP) and Format 12 (full Unicode) cmap subtables."""
  cps = sorted(mapping.keys())
  runs: list[tuple[int, int, int]] = []
  for cp in cps:
    gid = mapping[cp]
    if (
        runs
        and cp == runs[-1][1] + 1
        and gid == runs[-1][2] + (cp - runs[-1][0])
    ):
      runs[-1] = (runs[-1][0], cp, runs[-1][2])
    else:
      runs.append((cp, cp, gid))

  bmp_runs = [(s, min(e, 0xFFFE), g) for s, e, g in runs if s <= 0xFFFE]
  bmp_runs.append((0xFFFF, 0xFFFF, 0))
  seg_count = len(bmp_runs)
  seg_count_x2 = seg_count * 2
  search_range = 2 * (1 << int(math.log2(seg_count)))
  entry_selector = int(math.log2(seg_count))
  range_shift = seg_count_x2 - search_range
  end_codes = [e for _, e, _ in bmp_runs]
  start_codes = [s for s, _, _ in bmp_runs]
  id_deltas = [(1 if s == 0xFFFF else (g - s) & 0xFFFF) for s, _, g in bmp_runs]
  id_range_offsets = [0] * seg_count
  fmt4_len = 16 + seg_count * 8
  fmt4 = struct.pack(
      ">HHHHHHH",
      4,
      fmt4_len,
      0,
      seg_count_x2,
      search_range,
      entry_selector,
      range_shift,
  )
  fmt4 += struct.pack(f">{seg_count}H", *end_codes)
  fmt4 += struct.pack(">H", 0)
  fmt4 += struct.pack(f">{seg_count}H", *start_codes)
  fmt4 += struct.pack(f">{seg_count}H", *id_deltas)
  fmt4 += struct.pack(f">{seg_count}H", *id_range_offsets)

  fmt12_len = 16 + len(runs) * 12
  fmt12 = struct.pack(">HHIII", 12, 0, fmt12_len, 0, len(runs))
  fmt12 += b"".join(struct.pack(">III", s, e, g) for s, e, g in runs)

  header_len = 4 + 4 * 8
  off_fmt4 = header_len
  off_fmt12 = off_fmt4 + len(fmt4)
  header = struct.pack(
      ">HH" + "HHI" * 4,
      0,
      4,
      0,
      3,
      off_fmt4,
      0,
      4,
      off_fmt12,
      3,
      1,
      off_fmt4,
      3,
      10,
      off_fmt12,
  )
  return header + fmt4 + fmt12


def add_triangles(ttf_bytes: bytes) -> bytes:
  """Returns a copy of `ttf_bytes` with U+25B6 and U+25C0 appended."""
  sfnt_ver, num_tables, sr, es, rs = struct.unpack(">IHHHH", ttf_bytes[:12])
  tag_order: list[bytes] = []
  tables: dict[bytes, bytearray] = {}
  for i in range(num_tables):
    off = 12 + i * 16
    tag = ttf_bytes[off : off + 4]
    _, toff, tlen = struct.unpack(">III", ttf_bytes[off + 4 : off + 16])
    tag_order.append(tag)
    tables[tag] = bytearray(ttf_bytes[toff : toff + tlen])

  head = tables[b"head"]
  head[8:12] = b"\x00\x00\x00\x00"
  maxp = tables[b"maxp"]
  num_glyphs = struct.unpack(">H", maxp[4:6])[0]
  maxp[4:6] = struct.pack(">H", num_glyphs + 2)

  hhea = tables[b"hhea"]
  num_hm = struct.unpack(">H", hhea[34:36])[0]
  hhea[34:36] = struct.pack(">H", num_hm + 2)

  # Advance widths 1640 / 2048 em (▶) and 1590 / 2048 em (◀) match the web
  # reference fallback widths on the tutorial header's "◀ Previous" / "Next ▶"
  # pills across both 1x and 3x densities.
  tables[b"hmtx"] += struct.pack(">HhHh", 1640, 104, 1590, 104)

  glyf = tables[b"glyf"]
  loca = tables[b"loca"]
  last_off = struct.unpack(">I", loca[-4:])[0]
  g_right = make_triangle_glyf(True)
  g_left = make_triangle_glyf(False)
  glyf += g_right + g_left
  loca += struct.pack(
      ">II", last_off + len(g_right), last_off + len(g_right) + len(g_left)
  )

  post = tables[b"post"]
  ins = 34 + num_glyphs * 2
  tables[b"post"] = bytearray(
      bytes(post[:32])
      + struct.pack(">H", num_glyphs + 2)
      + bytes(post[34:ins])
      + struct.pack(">HH", 0, 0)
      + bytes(post[ins:])
  )

  cmap_map = read_cmap_format12(bytes(tables[b"cmap"]))
  cmap_map[0x25B6] = num_glyphs
  cmap_map[0x25C0] = num_glyphs + 1
  tables[b"cmap"] = bytearray(build_cmap(cmap_map))

  dir_size = 12 + num_tables * 16
  body = bytearray()
  dir_entries: list[bytes] = []
  head_offset_in_file = 0
  for tag in tag_order:
    tb = bytes(tables[tag])
    toff = dir_size + len(body)
    tlen = len(tb)
    if tag == b"head":
      head_offset_in_file = toff
    csum = calc_checksum(tb)
    dir_entries.append(struct.pack(">4sIII", tag, csum, toff, tlen))
    body += tb
    body += b"\x00" * ((4 - len(tb) % 4) % 4)

  out = bytearray(struct.pack(">IHHHH", sfnt_ver, num_tables, sr, es, rs))
  for de in dir_entries:
    out += de
  out += body
  adj = (0xB1B0AFBA - calc_checksum(bytes(out))) & 0xFFFFFFFF
  out[head_offset_in_file + 8 : head_offset_in_file + 12] = struct.pack(
      ">I", adj
  )
  return bytes(out)


def main(argv: Sequence[str]) -> None:
  if len(argv) < 3:
    raise SystemExit("Usage: patch_test_sans_fonts <out_dir> <src_ttf>...")
  out_dir = argv[1]
  os.makedirs(out_dir, exist_ok=True)
  for src in argv[2:]:
    with open(src, "rb") as f:
      patched = add_triangles(f.read())
    with open(os.path.join(out_dir, os.path.basename(src)), "wb") as f:
      f.write(patched)


if __name__ == "__main__":
  main(sys.argv)
