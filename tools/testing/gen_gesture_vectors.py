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
"""Generates conformance/testdata/gesture_vectors.json (STATE_SEMANTICS.md §31).

The Apple family's fling projection is stepped one millisecond at a time
(UIScrollView keeps 0.998 of its velocity every millisecond) rather than taken
from the geometric-series closed form the clients use. The Material family's
is Android's spline fling distance (OverScroller), written from its platform
constants.

Usage: gen_gesture_vectors.py [out.json]   (default: stdout)
"""

import json
import math
import sys

RUBBER_BAND_COEFFICIENT = 0.55
RUBBER_BAND_DEFAULT_DIMENSION = 400.0
SCALE_RUBBER_BAND_DIMENSION = math.log(2)
ROTATION_RUBBER_BAND_DIMENSION = 90.0
APPLE_DECELERATION_RATE = 0.998
MATERIAL_SCROLL_FRICTION = 0.015
MATERIAL_INFLEXION = 0.35
# Gravity · inches per meter · 160 dpi · 0.84, for one dp.
MATERIAL_PHYSICAL_COEFF = 9.80665 * 39.37 * 160.0 * 0.84
MATERIAL_DECELERATION = math.log(0.78) / math.log(0.9)

CLAMP, RUBBER_BAND, PLATFORM_DEFAULT, UNSPECIFIED = 2, 3, 1, 0
FAMILIES = ('material', 'apple')


def apple_fling(v):
  """Steps UIScrollView's deceleration one millisecond at a time."""
  pos, vel = 0.0, v / 1000.0  # dp per ms
  while abs(vel) > 1e-9:
    vel *= APPLE_DECELERATION_RATE
    pos += vel
  return pos


def material_fling(v):
  """Android's spline fling distance (OverScroller.getSplineFlingDistance), in
  dp, as ViewConfiguration's friction and physical coefficient define it."""
  if v == 0:
    return 0.0
  fc = MATERIAL_SCROLL_FRICTION * MATERIAL_PHYSICAL_COEFF
  l = math.log(MATERIAL_INFLEXION * abs(v) / fc)
  total = fc * math.exp(MATERIAL_DECELERATION / (MATERIAL_DECELERATION - 1.0) * l)
  return math.copysign(total, v)


def fling(v, family):
  return apple_fling(v) if family == 'apple' else material_fling(v)


def rubber(behavior, family):
  if behavior == CLAMP:
    return False
  if behavior == RUBBER_BAND:
    return True
  return family == 'apple'


def band_dimension(measured, lo, hi):
  if measured is not None and measured >= 1:
    return measured
  if lo is not None and hi is not None and hi - lo >= 1:
    return hi - lo
  return RUBBER_BAND_DEFAULT_DIMENSION


def bounded(value, lo, hi, behavior, coefficient, family, measured=None):
  return bounded_with(value, lo, hi, rubber(behavior, family), coefficient,
                      band_dimension(measured, lo, hi))


def bounded_with(value, lo, hi, is_rubber, coefficient, d):
  c = coefficient if coefficient and coefficient > 0 else RUBBER_BAND_COEFFICIENT

  def band(x):
    return (1 - 1 / (x * c / d + 1)) * d

  if lo is not None and value < lo:
    return lo - band(lo - value) if is_rubber else lo
  if hi is not None and value > hi:
    return hi + band(value - hi) if is_rubber else hi
  return value


def transform_rubber(behavior):
  # Both families' photo viewers over-scale and spring back (iOS Photos;
  # Android's Google Photos and PhotoView): only an explicit CLAMP clamps.
  return behavior != CLAMP


def bounded_scale(start, gesture, lo, hi, behavior):
  s = start * gesture
  if not transform_rubber(behavior):
    if hi is not None:
      s = min(s, hi)
    if lo is not None:
      s = max(s, lo)
    return s
  llo = math.log(lo) if lo else None
  lhi = math.log(hi) if hi else None
  d = (lhi - llo) if llo is not None and lhi is not None and lhi - llo > 1e-6 else (
      SCALE_RUBBER_BAND_DIMENSION)
  return math.exp(bounded_with(math.log(s), llo, lhi, True, None, d))


def bounded_rotation(start, delta, lo, hi, behavior):
  d = (hi - lo) if lo is not None and hi is not None and hi - lo >= 1 else (
      ROTATION_RUBBER_BAND_DIMENSION)
  return bounded_with(start + delta, lo, hi, transform_rubber(behavior), None, d)


def settle(value, lo, hi):
  if lo is not None and value < lo:
    return lo
  if hi is not None and value > hi:
    return hi
  return None


def release(pos, vel, snaps, lo, hi, family):
  if snaps:
    p = pos + fling(vel, family)
    if lo is not None:
      p = max(p, lo)
    if hi is not None:
      p = min(p, hi)
    best = min(range(len(snaps)), key=lambda i: (abs(snaps[i] - p), i))
    return {'target': snaps[best], 'index': best}
  if lo is not None and pos < lo:
    return {'target': lo, 'index': None}
  if hi is not None and pos > hi:
    return {'target': hi, 'index': None}
  return None


def resolve_snaps(points, fractions, size):
  dim = size if math.isfinite(size) and size > 0 else 0.0
  return list(points) + [f * dim + 0.0 for f in fractions]


# (points dp, fractions, measured size): snap_fractions_x / _y resolved at drag
# start (§31.3). Dp points come first; snap_index_key counts in that order.
SNAP_FRACTIONS = [
    ([0.0, -300.0], [], 360.0),
    ([], [0.0, -0.5, -1.0], 360.0),
    ([24.0], [-0.5], 200.0),
    ([], [0.5, 1.0], 0.0),
    ([], [-0.5], 0.0),
    ([], [], 360.0),
]


def r6(x):
  return round(x, 6)


BOUNDS = [
    (120.0, 0.0, 300.0, PLATFORM_DEFAULT, None),
    (-40.0, 0.0, 300.0, PLATFORM_DEFAULT, None),
    (-40.0, 0.0, 300.0, UNSPECIFIED, None),
    (-40.0, 0.0, 300.0, CLAMP, None),
    (-40.0, 0.0, 300.0, RUBBER_BAND, None),
    (-400.0, 0.0, 300.0, RUBBER_BAND, None),
    (380.0, 0.0, 300.0, RUBBER_BAND, None),
    (380.0, 0.0, 300.0, RUBBER_BAND, 0.3),
    (-25.0, 0.0, None, RUBBER_BAND, None),
    (500.0, None, 200.0, PLATFORM_DEFAULT, None),
    (-10.0, 0.0, 0.0, RUBBER_BAND, None),
    (50.0, None, None, RUBBER_BAND, None),
    # Measured node size along the axis (the rubber band's dimension).
    (-40.0, 0.0, 300.0, RUBBER_BAND, None, 120.0),
    (-40.0, 0.0, None, RUBBER_BAND, None, 120.0),
    (380.0, 0.0, 300.0, PLATFORM_DEFAULT, None, 900.0),
    # Below 1 dp the measurement falls back to the span.
    (-40.0, 0.0, 300.0, RUBBER_BAND, None, 0.5),
]

# (kind, start, gesture delta, min, max, transform behavior)
TRANSFORM = [
    ('scale', 1.0, 2.0, 0.5, 4.0, PLATFORM_DEFAULT),
    ('scale', 1.0, 6.0, 0.5, 4.0, PLATFORM_DEFAULT),
    ('scale', 1.0, 6.0, 0.5, 4.0, UNSPECIFIED),
    ('scale', 1.0, 6.0, 0.5, 4.0, CLAMP),
    ('scale', 1.0, 0.2, 0.5, 4.0, RUBBER_BAND),
    ('scale', 1.0, 0.2, 0.5, 4.0, CLAMP),
    ('scale', 2.0, 3.0, 1.0, None, PLATFORM_DEFAULT),
    ('scale', 1.0, 0.5, 1.0, None, PLATFORM_DEFAULT),
    ('scale', 1.0, 3.0, None, None, PLATFORM_DEFAULT),
    ('rotation', 0.0, 30.0, -45.0, 45.0, PLATFORM_DEFAULT),
    ('rotation', 0.0, 80.0, -45.0, 45.0, PLATFORM_DEFAULT),
    ('rotation', 10.0, -80.0, -45.0, 45.0, CLAMP),
    ('rotation', 0.0, 120.0, None, 90.0, RUBBER_BAND),
    ('rotation', 0.0, 400.0, None, None, PLATFORM_DEFAULT),
]

PROJECTION = [
    (0.0, 0.0),
    (100.0, 250.0),
    (0.0, 1000.0),
    (0.0, -1000.0),
    (-300.0, 3000.0),
    (0.0, 8000.0),
]

# (position, velocity, snap points, min, max, same index across families)
RELEASE = [
    (-120.0, 0.0, [0.0, -300.0, -600.0], -600.0, 0.0, True),
    (-160.0, 0.0, [0.0, -300.0, -600.0], -600.0, 0.0, True),
    (-40.0, -1500.0, [0.0, -300.0, -600.0], -600.0, 0.0, False),
    (-100.0, -3000.0, [0.0, -300.0, -600.0], -600.0, 0.0, True),
    (-40.0, -9000.0, [0.0, -300.0, -600.0], -600.0, 0.0, True),
    (-350.0, 900.0, [0.0, -300.0, -600.0], -600.0, 0.0, False),
    (-150.0, 0.0, [0.0, -300.0, -600.0], -600.0, 0.0, True),
    (20.0, 300.0, [0.0, 120.0, 400.0], None, None, False),
    (-30.0, 0.0, [], 0.0, 300.0, True),
    (330.0, 0.0, [], 0.0, 300.0, True),
    (150.0, 2000.0, [], 0.0, 300.0, True),
]

PINCH = [
    (1.0, 2.0, None, None),
    (2.0, 0.5, None, None),
    (1.0, 6.0, 0.5, 4.0),
    (1.0, 0.2, 0.5, 4.0),
    (1.5, 1.2, 1.0, None),
]


def main():
  out = {
      'description':
          'Gesture physics (STATE_SEMANTICS.md §31). Generated by '
          'tools/testing/gen_gesture_vectors.py; do not edit by hand. Each '
          'client replays the cases with its platform family; `same_index` '
          'release cases must choose the same snap point in both families; '
          '`snap_fractions` cases resolve fractions of the measured size.',
      'constants': {
          'rubber_band_coefficient': RUBBER_BAND_COEFFICIENT,
          'scale_rubber_band_dimension': r6(SCALE_RUBBER_BAND_DIMENSION),
          'rotation_rubber_band_dimension': ROTATION_RUBBER_BAND_DIMENSION,
          'rubber_band_default_dimension': RUBBER_BAND_DEFAULT_DIMENSION,
          'apple_deceleration_rate': APPLE_DECELERATION_RATE,
          'material_scroll_friction': MATERIAL_SCROLL_FRICTION,
      },
      'platforms': {
          'android': 'material',
          'ios': 'apple',
          'web_material': 'material',
          'web_apple': 'apple',
          'flutter_android': 'material',
          'flutter_ios': 'apple',
          'flutter_macos': 'apple',
      },
      'default_bounds_behavior': {'material': 'clamp', 'apple': 'rubber_band'},
      'default_transform_behavior': {
          'material': 'rubber_band',
          'apple': 'rubber_band'
      },
      'tolerance': {'position': 0.01, 'projection': 0.5, 'transform': 1e-4},
      'bounds': [],
      'projection': [],
      'release': [],
      'snap_fractions': [],
      'pinch': [],
      'transform': [],
  }
  for value, lo, hi, behavior, coeff, *measured in BOUNDS:
    dim = measured[0] if measured else None
    case = {'value': value, 'behavior': behavior}
    if dim is not None:
      case['dimension'] = dim
    if lo is not None:
      case['min'] = lo
    if hi is not None:
      case['max'] = hi
    if coeff is not None:
      case['coefficient'] = coeff
    case['expected'] = {
        f: r6(bounded(value, lo, hi, behavior, coeff, f, dim)) for f in FAMILIES
    }
    out['bounds'].append(case)
  for pos, vel in PROJECTION:
    out['projection'].append({
        'position': pos,
        'velocity': vel,
        'expected': {f: r6(pos + fling(vel, f)) for f in FAMILIES},
    })
  for pos, vel, snaps, lo, hi, same in RELEASE:
    case = {'position': pos, 'velocity': vel, 'snap_points': snaps}
    if lo is not None:
      case['min'] = lo
    if hi is not None:
      case['max'] = hi
    case['same_index'] = same
    case['expected'] = {f: release(pos, vel, snaps, lo, hi, f) for f in FAMILIES}
    if same:
      a, b = case['expected']['material'], case['expected']['apple']
      assert (a is None) == (b is None), case
      assert a is None or a['index'] == b['index'], case
    out['release'].append(case)
  for points, fractions, size in SNAP_FRACTIONS:
    out['snap_fractions'].append({
        'points': points,
        'fractions': fractions,
        'size': size,
        'expected': [r6(x) for x in resolve_snaps(points, fractions, size)],
    })
  for start, scale, lo, hi in PINCH:
    s = start * scale
    if hi is not None:
      s = min(s, hi)
    if lo is not None:
      s = max(s, lo)
    case = {'start': start, 'gesture_scale': scale}
    if lo is not None:
      case['min'] = lo
    if hi is not None:
      case['max'] = hi
    case['expected'] = r6(s)
    out['pinch'].append(case)
  for kind, start, delta, lo, hi, behavior in TRANSFORM:
    case = {'kind': kind, 'start': start, 'delta': delta, 'behavior': behavior}
    if lo is not None:
      case['min'] = lo
    if hi is not None:
      case['max'] = hi
    fn = bounded_scale if kind == 'scale' else bounded_rotation
    value = fn(start, delta, lo, hi, behavior)
    target = settle(value, lo, hi)
    # Both families resolve the platform default to a rubber band.
    case['expected'] = {
        f: {'value': r6(value), 'settle': target} for f in FAMILIES
    }
    out['transform'].append(case)
  text = json.dumps(out, indent=2, ensure_ascii=False) + '\n'
  if len(sys.argv) > 1:
    with open(sys.argv[1], 'w', encoding='utf-8') as f:
      f.write(text)
  else:
    sys.stdout.write(text)


if __name__ == '__main__':
  main()
