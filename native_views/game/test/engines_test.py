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

"""Plays games in both engines and checks that they behave the same.

The gym is only useful if its results hold on phones, which run rules in Boa with the native
simulation, and on the web, which runs them in the browser's engine with WebAssembly. Needs
AETHER_TOOL and THREE_LIVE_SIMULATION_DIST (see tools/gym.py), and Node.js.
"""

import json
import os
import random
import shutil
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
PACKAGE = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(PACKAGE, "tools"))
import compile_game  # pylint: disable=g-import-not-at-top,wrong-import-position
import gym  # pylint: disable=g-import-not-at-top,wrong-import-position

ENGINES = ("boa", "node")

BOX = {"shape": "box", "size": [1, 1, 1]}
LEVEL = {
    "scene": {
        "seed": 5,
        "prefabs": [
            {"name": "ground", "body": "static", "collider": {"shape": "box", "size": [30, 1, 30], "offset": [0, -0.5, 0]}},
            {"name": "hero", "body": "character", "collider": {"shape": "capsule", "radius": 0.3, "height": 1.4}},
            {"name": "gem", "body": "trigger", "collider": BOX},
            {"name": "crate", "body": "dynamic", "collider": BOX},
            {"name": "drone"},
        ],
        "entities": [
            {"prefab": "ground"},
            {"prefab": "hero"},
            {"prefab": "gem", "at": [3, 0, 0]},
            {"prefab": "gem", "at": [-3, 0, 0], "name": "last"},
            {"prefab": "drone", "at": [0, 3, 0]},
        ],
    }
}

# Uses everything that differs between JavaScript engines: trigonometry, powers, and random numbers.
BUSY = """
globalThis.__aether_game_rules__ = {
  state: {score: 0, angle: 0, seen: {}},
  tick(g, dt) {
    const drone = g.find('drone');
    const angle = g.time * 1.7 + g.random();
    drone.setVelocity([Math.cos(angle) * 2, Math.sin(angle * 3), Math.atan2(angle, 2)]);
    g.state.angle = Math.pow(Math.abs(Math.sin(angle)), 1.3) + Math.exp(-angle) + Math.log(1 + angle) + Math.hypot(angle, 2);
    const crates = g.all('crate');
    if (Math.random() < 0.05) {
      const crate = g.spawn('crate', {at: [g.random() * 10 - 5, 6, Math.tan(g.random())]});
      crate.setVelocity([g.random(), 0, g.random()]);
    }
    if (crates.length > 30) crates[Math.floor(g.random() * crates.length)].remove();
  },
  on: {
    enter(g, e) { g.state.score += 1; g.state.seen[e.other.name] = e.at.x; },
    exit(g, e) { g.state.score -= 0.25; },
    fell(g, e) { if (e.entity === g.player) e.entity.place([0, 2, 0]); else e.entity.remove(); },
    land(g, e) { g.state.angle += e.speed; },
  },
};
"""


def game_folder(test, rules, level=None):
  folder = tempfile.mkdtemp()
  test.addCleanup(shutil.rmtree, folder)
  shutil.copy(os.path.join(PACKAGE, "js", "game_runtime.js"), os.path.join(folder, "runtime.js"))
  with open(os.path.join(folder, "game.js"), "w", encoding="utf-8") as f:
    f.write(rules)
  return folder, json.dumps(level or LEVEL)


class EngineTest(unittest.TestCase):
  maxDiff = None

  def both(self, rules, steps, level=None):
    """Plays `steps` in each engine, checks they agree, and returns the results."""
    folder, level = game_folder(self, rules, level)
    results = {}
    for engine in ENGINES:
      host = gym.Host(engine, folder)
      try:
        host.call("load", level)
        results[engine] = [gym.play_step(host, step) for step in steps]
      finally:
        host.close()
    self.assertEqual(results["boa"], results["node"])
    return results["boa"]

  def test_a_long_random_game_is_identical(self):
    pick = random.Random(20270101)
    steps = [
        {
            "move": [round(pick.uniform(-1, 1), 3), round(pick.uniform(-1, 1), 3)],
            "jump": pick.random() < 0.4,
            "ticks": pick.randint(1, 90),
        }
        for _ in range(400)
    ]
    results = self.both(BUSY, steps)
    self.assertGreater(results[-1]["tick"], 15000)
    self.assertEqual(results[-1]["status"], "playing")
    # Something happened, so that the comparison means something.
    self.assertGreater(len({r["hash"] for r in results}), 390)
    self.assertGreater(len(results[-1]["state"]["seen"]), 1)

  def test_the_same_game_twice_is_identical(self):
    steps = [{"move": [1, 0.5], "ticks": 500}]
    self.assertEqual(self.both(BUSY, steps), self.both(BUSY, steps))

  def test_collecting_and_winning(self):
    rules = """globalThis.__aether_game_rules__ = {
      state: {gems: 0},
      on: {enter(g, e) {
        if (!e.zone.is('gem') || e.other !== g.player) return;
        e.zone.remove();
        if (++g.state.gems === 2) g.win();
      }},
    };"""
    first, second = self.both(rules, [{"toward": "gem", "ticks": 600}, {"toward": "last", "ticks": 600}])
    self.assertEqual((first["status"], first["state"]), ("playing", {"gems": 1}))
    self.assertEqual((second["status"], second["state"]), ("won", {"gems": 2}))
    self.assertLess(second["tick"], 200)

  def test_a_spawned_entity_takes_changes_at_once(self):
    rules = """globalThis.__aether_game_rules__ = {
      state: {y: 0, alive: 0},
      start(g) {
        const drone = g.spawn('drone', {at: [1, 2, 3]});
        drone.setVelocity([0, 60, 0]);
        g.spawn('drone').remove();
      },
      tick(g) {
        const drones = g.all('drone');
        g.state.alive = drones.length;
        g.state.y = drones[drones.length - 1].position.y;
      },
    };"""
    (result,) = self.both(rules, [{"ticks": 10}])
    self.assertEqual(result["state"]["alive"], 2)
    # Spawned in tick 2 and moving from tick 3, one meter per tick.
    self.assertAlmostEqual(result["state"]["y"], 10, places=3)

  def test_commands_from_the_screen(self):
    rules = """globalThis.__aether_game_rules__ = {
      state: {score: 0}, commands: {add(g, {points}) { g.state.score += points; }},
    };"""
    sent = {"send": "add", "payload": {"points": 5}, "ticks": 1}
    self.assertEqual(self.both(rules, [sent, sent])[1]["state"], {"score": 10})
    with self.assertRaisesRegex(compile_game.GameError, "no such command; it has: add"):
      self.both(rules, [{"send": "ad"}])

  def test_a_mistake_in_a_rule_stops_the_game_and_says_where(self):
    rules = """globalThis.__aether_game_rules__ = {
      on: {land(g, e) { g.find('nobody').remove(); }},
    };"""
    folder, level = game_folder(self, rules)
    for engine in ENGINES:
      host = gym.Host(engine, folder)
      self.addCleanup(host.close)
      host.call("load", level)
      result = gym.play_step(host, {"jump": True, "ticks": 200})
      self.assertEqual(result["status"], "error")
      # The engines word the mistake differently.
      self.assertRegex(result["error"], "^on.land: ")

  def test_rules_cant_use_what_would_not_repeat(self):
    rules = """globalThis.__aether_game_rules__ = {
      state: {}, tick(g) { g.state.date = typeof Date; g.state.cbrt = typeof Math.cbrt; },
    };"""
    self.assertEqual(
        self.both(rules, [{"ticks": 1}])[0]["state"], {"date": "undefined", "cbrt": "undefined"}
    )

  def test_wrong_requests_say_what_is_possible(self):
    for step, message in (
        ({"toward": "coin"}, "no entity called 'coin'; there are: ground, hero"),
        ({"walk": 1}, "unknown walk; known: inspect, jump"),
    ):
      with self.assertRaisesRegex(compile_game.GameError, message):
        self.both(BUSY, [step])


if __name__ == "__main__":
  unittest.main()
