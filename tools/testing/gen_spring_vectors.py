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
"""Generates conformance/testdata/spring_vectors.json (STATE_SEMANTICS.md §30).

Independent reference: positions and velocities come from fine-step RK4
integration of m·x'' = -k·(x - 1) - c·x', not from the closed-form solution the
clients use, so the vectors check the clients rather than restate them.

Usage: gen_spring_vectors.py [out.json]   (default: stdout)
"""

import json
import math
import sys

# Material 3 motion scheme springs (Android, and the web / Flutter "material"
# family): (damping ratio, stiffness), mass 1.
MATERIAL = {
    'platform_default': (0.9, 700.0),  # standard default spatial
    'snappy': (0.9, 1400.0),  # standard fast spatial
    'bouncy': (0.6, 800.0),  # expressive fast spatial
    'gentle': (0.9, 300.0),  # standard slow spatial
    'effects': (1.0, 1600.0),  # standard default effects
}


def _swiftui(response, bounce):
  """A SwiftUI `Spring(duration:bounce:)`: k = (2π / duration)², ζ = 1 - bounce."""
  return (1.0 - bounce, (2.0 * math.pi / response) ** 2)


# SwiftUI springs (iOS, and the web / Flutter "apple" family).
APPLE = {
    'platform_default': _swiftui(0.5, 0.0),  # .smooth
    'snappy': _swiftui(0.5, 0.15),  # .snappy
    'bouncy': _swiftui(0.5, 0.3),  # .bouncy
    'gentle': _swiftui(0.8, 0.0),  # .smooth(duration: 0.8)
    'effects': _swiftui(0.5, 0.0),  # .smooth
}

PRESET_CODES = {
    'platform_default': 1,
    'snappy': 2,
    'bouncy': 3,
    'gentle': 4,
    'effects': 5,
}
DEFAULT_REST = 0.001
MAX_SETTLE_MS = 10000


def trajectory(k, zeta, m, v0, ms_list, h=1e-5):
  """(t_ms, x, v) at each of the sorted ms_list."""
  out = []
  c = 2.0 * zeta * math.sqrt(k * m)

  def acc(x, v):
    return (-k * (x - 1.0) - c * v) / m

  x, v, t_ms = 0.0, v0, 0
  per_ms = int(round(1e-3 / h))
  for target in ms_list:
    while t_ms < target:
      for _ in range(per_ms):
        k1x, k1v = v, acc(x, v)
        k2x, k2v = v + h / 2 * k1v, acc(x + h / 2 * k1x, v + h / 2 * k1v)
        k3x, k3v = v + h / 2 * k2v, acc(x + h / 2 * k2x, v + h / 2 * k2v)
        k4x, k4v = v + h * k3v, acc(x + h * k3x, v + h * k3v)
        x += h / 6 * (k1x + 2 * k2x + 2 * k3x + k4x)
        v += h / 6 * (k1v + 2 * k2v + 2 * k3v + k4v)
      t_ms += 1
    out.append([target, round(x, 9), round(v, 9)])
  return out


def settle_ms(k, zeta, m, v0, rest, h=1e-5):
  """The first whole millisecond at which |x - 1| < rest and |v| < rest·ω0."""
  w0 = math.sqrt(k / m)
  c = 2.0 * zeta * math.sqrt(k * m)

  def acc(x, v):
    return (-k * (x - 1.0) - c * v) / m

  x, v = 0.0, v0
  per_ms = int(round(1e-3 / h))
  for t_ms in range(0, MAX_SETTLE_MS + 1):
    if abs(x - 1.0) < rest and abs(v) < rest * w0:
      return t_ms
    for _ in range(per_ms):
      k1x, k1v = v, acc(x, v)
      k2x, k2v = v + h / 2 * k1v, acc(x + h / 2 * k1x, v + h / 2 * k1v)
      k3x, k3v = v + h / 2 * k2v, acc(x + h / 2 * k2x, v + h / 2 * k2v)
      k4x, k4v = v + h * k3v, acc(x + h * k3x, v + h * k3v)
      x += h / 6 * (k1x + 2 * k2x + 2 * k3x + k4x)
      v += h / 6 * (k1v + 2 * k2v + 2 * k3v + k4v)
  return MAX_SETTLE_MS


def table(family):
  return {
      name: {'stiffness': round(k, 6), 'damping_ratio': round(z, 6)}
      for name, (z, k) in family.items()
  }


def resolve_cases():
  """Spec fields -> resolved (stiffness, damping_ratio, mass, rest) per family."""
  cases = []

  def add(name, spec, effects, want_active):
    for fam_name, fam in (('material', MATERIAL), ('apple', APPLE)):
      preset = spec.get('preset', 0)
      active = preset != 0 or 'stiffness' in spec or 'damping_ratio' in spec
      if not active:
        want = None
      else:
        key = next(
            (n for n, c in PRESET_CODES.items() if c == preset),
            'platform_default',
        )
        if effects and key == 'platform_default':
          key = 'effects'
        z, k = fam[key]
        want = {
            'stiffness': round(spec.get('stiffness', k), 6),
            'damping_ratio': round(spec.get('damping_ratio', z), 6),
            'mass': spec.get('mass', 1.0),
            'rest_threshold': spec.get('rest_threshold', DEFAULT_REST),
        }
      assert (want is not None) == want_active, name
      cases.append({
          'name': '%s (%s)' % (name, fam_name),
          'family': fam_name,
          'spec': spec,
          'effects_property': effects,
          'want': want,
      })

  add('unset spec is no spring', {}, False, False)
  add('mass alone is no spring', {'mass': 2.0}, False, False)
  add('platform default', {'preset': 1}, False, True)
  add('platform default on opacity is effects', {'preset': 1}, True, True)
  add('snappy on opacity stays snappy', {'preset': 2}, True, True)
  add('bouncy', {'preset': 3}, False, True)
  add('gentle', {'preset': 4}, False, True)
  add('effects', {'preset': 5}, False, True)
  add('explicit stiffness keeps preset damping', {
      'preset': 3,
      'stiffness': 380.0
  }, False, True)
  add('explicit values without a preset', {
      'stiffness': 380.0,
      'damping_ratio': 0.8
  }, False, True)
  add('mass and rest threshold', {
      'preset': 1,
      'mass': 2.0,
      'rest_threshold': 0.01
  }, False, True)
  add('unknown preset is platform default', {'preset': 99}, False, True)
  return cases


def main(out):
  ms = [0, 8, 16, 33, 50, 100, 150, 200, 300, 500, 800]
  regimes = [
      ('underdamped', 380.0, 0.5, 1.0, 0.0),
      ('underdamped with velocity', 700.0, 0.6, 1.0, 4.0),
      ('critically damped', 157.913670, 1.0, 1.0, 0.0),
      ('critically damped against velocity', 400.0, 1.0, 1.0, -3.0),
      ('overdamped', 300.0, 1.5, 1.0, 0.0),
      ('heavy mass', 300.0, 0.8, 2.5, 1.5),
  ]
  samples = []
  settles = []
  for name, k, z, m, v0 in regimes:
    samples.append({
        'name': name,
        'stiffness': k,
        'damping_ratio': z,
        'mass': m,
        'initial_velocity': v0,
        'samples': trajectory(k, z, m, v0, ms),
    })
    settles.append({
        'name': name,
        'stiffness': k,
        'damping_ratio': z,
        'mass': m,
        'initial_velocity': v0,
        'rest_threshold': DEFAULT_REST,
        'settle_ms': settle_ms(k, z, m, v0, DEFAULT_REST),
    })
  for fam_name, fam in (('material', MATERIAL), ('apple', APPLE)):
    for preset, (z, k) in fam.items():
      settles.append({
          'name': '%s %s' % (fam_name, preset),
          'stiffness': round(k, 6),
          'damping_ratio': z,
          'mass': 1.0,
          'initial_velocity': 0.0,
          'rest_threshold': DEFAULT_REST,
          'settle_ms': settle_ms(round(k, 6), z, 1.0, 0.0, DEFAULT_REST),
      })
  settles.append({
      'name': 'coarse rest threshold',
      'stiffness': 700.0,
      'damping_ratio': 0.9,
      'mass': 1.0,
      'initial_velocity': 0.0,
      'rest_threshold': 0.01,
      'settle_ms': settle_ms(700.0, 0.9, 1.0, 0.0, 0.01),
  })
  doc = {
      'description': (
          'Conformance vectors for physics springs (STATE_SEMANTICS.md §30). '
          'Generated by tools/testing/gen_spring_vectors.py from RK4 '
          'integration. Positions are normalized: the spring starts at 0 and '
          'settles at 1, velocity in travel per second. `presets` are the '
          'per-platform tables (material: Android, and the web / Flutter '
          'material family; apple: iOS, and the web / Flutter apple family). '
          'Run by common/src/spring.rs, the web runtime (spring_spec.ts), '
          'Android (TransitionsTest), iOS (SpringTest.swift) and Flutter. '
          'Tolerances: samples 1e-4, settle_ms ±1.'),
      'default_rest_threshold': DEFAULT_REST,
      'max_settle_ms': MAX_SETTLE_MS,
      'preset_codes': PRESET_CODES,
      'presets': {'material': table(MATERIAL), 'apple': table(APPLE)},
      'resolve': resolve_cases(),
      'samples': samples,
      'settle': settles,
  }
  text = json.dumps(doc, indent=2, ensure_ascii=False) + '\n'
  if out:
    with open(out, 'w', encoding='utf-8') as f:
      f.write(text)
  else:
    sys.stdout.write(text)


if __name__ == '__main__':
  main(sys.argv[1] if len(sys.argv) > 1 else None)
