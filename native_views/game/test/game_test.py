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

"""Builds and plays games end to end, including the one in the authoring skill.

Needs AETHER_TOOL, AETHER_COMPILER, THREE_LIVE_CLI_BIN and THREE_LIVE_SIMULATION_DIST (see
tools/gym.py).
"""

import contextlib
import io
import json
import os
import re
import shutil
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
PACKAGE = os.path.dirname(HERE)
SKILL = os.path.join(PACKAGE, "..", "..", "skills", "aether_game", "SKILL.md")
sys.path.insert(0, os.path.join(PACKAGE, "tools"))
import compile_game  # pylint: disable=g-import-not-at-top,wrong-import-position
import gym  # pylint: disable=g-import-not-at-top,wrong-import-position

PLATFORM = """import {defineModel} from '@aether/game';
export default defineModel(({THREE}) => {
  const root = new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1), new THREE.MeshStandardMaterial({color: 0x65a30d}));
  root.geometry.translate(0, 0.5, 0);
  return {root, body: 'static', collider: {shape: 'box', size: [1, 1, 1]}};
});
"""
GEM = """import {defineModel} from '@aether/game';
export default defineModel(({THREE}) => {
  const root = new THREE.Mesh(new THREE.OctahedronGeometry(0.3), new THREE.MeshStandardMaterial({color: 0x22d3ee}));
  root.geometry.translate(0, 0.5, 0);
  return {root, body: 'trigger', collider: {shape: 'sphere', radius: 0.4, offset: [0, 0.5, 0]}};
});
"""


def skill_files():
  """The files that the skill's examples say they are."""
  with open(SKILL, encoding="utf-8") as f:
    blocks = re.findall(r"```tsx?\n// (\S+)\n(.*?)```", f.read(), re.S)
  files = dict(blocks)
  files["src/game/models/platform.model.ts"] = PLATFORM
  files["src/game/models/gem.model.ts"] = GEM
  return files


class GameTest(unittest.TestCase):
  maxDiff = None

  def app(self, **changes):
    """An app with the skill's game, after replacing text in the named files."""
    app = tempfile.mkdtemp()
    self.addCleanup(shutil.rmtree, app)
    files = skill_files()
    for name, edits in changes.items():
      path = next(p for p in files if name in p)
      for old, new in edits.items():
        self.assertIn(old, files[path])
        files[path] = files[path].replace(old, new)
    for path, text in files.items():
      path = os.path.join(app, path)
      os.makedirs(os.path.dirname(path), exist_ok=True)
      with open(path, "w", encoding="utf-8") as f:
        f.write(text)
    return app

  def gym(self, app, *args):
    """Runs the gym and returns its exit code, standard output and standard error."""
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
      with mock.patch.object(sys, "argv", ["gym", *args, "--app", app]):
        code = gym.main()
    return code, out.getvalue(), err.getvalue()

  def problems(self, app):
    with self.assertRaises(compile_game.GameError) as caught:
      compile_game.compile_game(app, os.path.join(app, "out"))
    return str(caught.exception)

  def test_the_skills_game_can_be_won(self):
    app = self.app()
    code, out, err = self.gym(app, "check")
    self.assertEqual((code, err), (0, ""), out)
    self.assertEqual(json.loads(out)["completable"], "maybe")
    shot = os.path.join(app, "end.png")
    steps = [{"toward": "gem", "jump": True, "ticks": 600}]
    code, out, err = self.gym(app, "play", "--steps", json.dumps(steps), "--shot", shot)
    result = json.loads(out)
    self.assertEqual((code, result["status"], result["state"]), (0, "won", {"gems": 1}), err)
    with open(shot, "rb") as f:
      self.assertEqual(f.read(4), b"\x89PNG")

  def test_a_level_that_cant_be_completed_says_why(self):
    app = self.app(first={"ledge.scale.set(3, 1, 3)": "ledge.scale.set(3, 2.2, 3)", "(3, 1, -3)": "(3, 2.2, -3)"})
    code, out, _ = self.gym(app, "check")
    self.assertEqual(code, 1)
    text = json.loads(out)["explanation"]
    self.assertRegex(text, r"'ledge' \(first\.level\.ts:\d+\)")
    self.assertIn("2.20 m above 'ground', and the highest jump is 1.20 m", text)
    code, out, _ = self.gym(app, "play", "--steps", '[{"toward": "gem", "jump": true, "ticks": 600}]')
    self.assertEqual(json.loads(out)["status"], "playing")

  def test_mistakes_are_reported_together_with_lines(self):
    app = self.app(hero={"jumpHeight": "jumpheight"}, **{"game.ts": {"fell(g)": "fall(g)"}})
    text = self.problems(app)
    self.assertIn("hero.model.ts: error: unknown model setting 'jumpheight'. Did you mean 'jumpHeight'?", text)
    self.assertIn("game.ts: error: unknown event 'fall'. Did you mean 'fell'?", text)

  def test_mistakes_in_a_level(self):
    for edit, message in (
        ({"prefab('platform')": "prefab('platfrom')"}, r"first\.level\.ts:\d+: error: there is no model 'platfrom'; models: gem, hero, platform"),
        ({"ledge.name = 'ledge'": "ledge.name = 'ground'"}, r"first\.level\.ts:\d+: error: two objects are named 'ground'"),
        ({"root.add(ledge);": "const group = new THREE.Group(); group.scale.set(1, 1, 3); ledge.rotation.y = 0.5; group.add(ledge); root.add(group);"}, "'ledge' is skewed"),
        ({"background:": "backgruond:"}, "unknown level setting 'backgruond'. Did you mean 'background'?"),
        ({"prefab('gem')": "prefab('platform')"}, "the game's goal is 'gem', but this level has none"),
    ):
      with self.subTest(message):
        self.assertRegex(self.problems(self.app(first=edit)), message)

  def test_rules_cant_use_clocks_or_networks(self):
    app = self.app(**{"game.ts": {"g.state.gems += 1;": "g.state.gems += 1;\n      setTimeout(() => g.win(), 100);"}})
    self.assertRegex(self.problems(app), r"game\.ts:\d+: error: setTimeout isn't available here")

  def test_state_cant_hold_lists(self):
    app = self.app(**{"game.ts": {"state: {gems: 0}": "state: {gems: 0, seen: {}}", "g.state.gems += 1;": "g.state.gems += 1; g.state.seen.names = ['gem'];"}})
    code, out, _ = self.gym(app, "play", "--steps", '[{"toward": "gem", "jump": true, "ticks": 600}]')
    self.assertEqual(code, 1)
    self.assertIn("state.seen.names is a list", json.loads(out)["error"])

  def test_random_that_cant_repeat_is_refused(self):
    app = self.app(first={"(3, 0, -3)": "(THREE.MathUtils.randFloat(2, 3), 0, -3)"})
    self.assertRegex(self.problems(app), r"first\.level\.ts:\d+: error: MathUtils\.randFloat gives a different result")

  def test_a_collider_unlike_the_model_is_a_warning(self):
    app = self.app(hero={"height: 1.5": "height: 2.5"})
    _, warnings = compile_game.compile_game(app, os.path.join(app, "out"))
    self.assertRegex("\n".join(warnings), "hero.model.ts: warning: the collider covers .* y 0 to 2.5")

  def test_zones_and_repeated_builds(self):
    edit = {"  return {root,": """  const pit = new THREE.Mesh(new THREE.BoxGeometry(2, 1, 2));
  pit.name = 'pit';
  pit.position.set(Math.random() * 4, 0, 5);
  pit.userData.xr = {zone: true};
  root.add(pit);
  return {root,"""}
    app = self.app(first=edit)
    builds = []
    for name in ("one", "two"):
      out = os.path.join(app, name)
      compile_game.compile_game(app, out)
      with open(os.path.join(out, "levels", "first.json"), encoding="utf-8") as f:
        builds.append(json.load(f))
    self.assertEqual(builds[0], builds[1])
    scene = builds[0]["scene"]
    pit = next(e for e in scene["entities"] if e.get("name") == "pit")
    prefab = next(p for p in scene["prefabs"] if p["name"] == pit["prefab"])
    self.assertEqual((prefab["body"], prefab["collider"]["size"]), ("trigger", [2, 1, 2]))


if __name__ == "__main__":
  unittest.main()
