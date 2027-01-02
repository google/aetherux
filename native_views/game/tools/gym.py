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

"""Plays a game without a screen, so that an agent can test what it wrote.

  aether gym check                         can every goal be reached, and if not, why?
  aether gym play --steps '[...]'          plays from the start and reports what happened
  aether gym inspect                       where everything starts

Steps run in order, each from where the last one ended:

  {"toward": "gem", "jump": true, "ticks": 300}   walks straight there, jumping at every chance
  {"move": [1, 0], "ticks": 60}                   X is right, Z is toward the camera
  {"send": "useAbility", "payload": {...}}        as the screen's game.send()
  {"ticks": 60}                                   waits
  {"inspect": true}                               lists every entity

A step stops early when the game ends or its target is gone. There are 60 ticks in a second. The
same steps always give the same result, so add to the list and play again.

Options: --level NAME, --shot FILE.png (the 3D scene at the end, with the screen over it),
--screen src/index.tsx, --engine boa|node (or THREE_LIVE_ENGINE).

`boa` is what phones run. `node` is faster for long games. Both give the same result. The npm
package three-live-simulation only has what `node` needs, so `boa` is the default only if
THREE_LIVE_SIMULATION_DIST names a folder that has the simulation built for this computer too.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from typing import Any

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import compile_game  # pylint: disable=g-import-not-at-top,wrong-import-position

HERE = os.path.dirname(os.path.abspath(__file__))
WIDTH, HEIGHT = 390, 844
LIMITS = '{"callCeilingMs": 5000, "loadCeilingMs": 5000, "loopIterations": 1000000}'
# One call stays well below the engine's time limit, however long a step is.
TICKS_PER_CALL = 600
# Above this, playing is slow enough to mention that there is a faster engine.
SLOW_TICK_MS = 1.0


class Host:
  """The rules and simulation, in the chosen engine."""

  def __init__(self, engine: str, game: str, app: str = "."):
    if not engine:
      engine = "boa" if _simulation("native", app) else "node"
    simulation = _simulation("native" if engine == "boa" else "web", app)
    if engine in ("node", "v8"):
      node = shutil.which(os.environ.get("THREE_LIVE_NODE_BIN", "node"))
      if not node:
        raise compile_game.GameError("playing with the node engine needs Node.js")
      if not simulation:
        raise compile_game.GameError(
            "playing needs the simulation package. Run `npm install --save-dev three-live-simulation`."
        )
      command = [node, os.path.join(HERE, "node_host.mjs"), simulation, game]
    elif engine == "boa":
      tool = os.environ.get("AETHER_TOOL")
      if not tool:
        raise compile_game.GameError("AETHER_TOOL is not set; run this with `aether gym`")
      if not simulation:
        raise compile_game.GameError(
            "--engine boa needs the simulation built for this computer, which isn't published."
            " Leave it out to use node, which gives the same result, or run `simulation/build.sh"
            " host` in a three-live checkout and set THREE_LIVE_SIMULATION_DIST to its"
            " simulation/dist folder."
        )
      names = ",".join(f"three_live_sim_kernel_{n}" for n in ("table", "abi_version", "free"))
      command = [
          tool, "script-host", "--limits", LIMITS,
          "--kernels", f"three-live-simulation={simulation},{names}",
          "--source", os.path.join(game, "runtime.js"),
          "--source", os.path.join(game, "game.js"),
      ]  # fmt: skip
    else:
      raise compile_game.GameError(f"--engine must be boa or node, not '{engine}'")
    self.engine = engine
    self.seconds, self.ticks = 0.0, 0
    self.process = subprocess.Popen(
        command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
    )

  def call(self, function: str, *args: Any) -> Any:
    self.process.stdin.write(json.dumps({"call": f"__aether_game__.{function}", "args": args}) + "\n")
    self.process.stdin.flush()
    line = self.process.stdout.readline()
    if not line:
      raise compile_game.GameError("the script engine stopped; see its message above")
    answer = json.loads(line)
    if "error" in answer:
      raise compile_game.GameError(answer["error"])
    return answer.get("value")

  def gym(self, request: dict[str, Any]) -> dict[str, Any]:
    return json.loads(self.call("gym", json.dumps(request)))

  def close(self) -> None:
    self.process.stdin.close()
    self.process.stdout.close()
    self.process.wait()


def _simulation(kind: str, app: str) -> str | None:
  """The simulation's library for this computer, or the folder with its web build."""
  given = os.environ.get("THREE_LIVE_SIMULATION_DIST")
  if kind == "native":
    ending = "dylib" if sys.platform == "darwin" else "so"
    found = os.path.join(given or "", "host", f"libthree_live_sim.{ending}")
    return found if given and os.path.exists(found) else None
  folders = [given] if given else []
  folder = os.path.abspath(app)
  while not given:
    folders.append(os.path.join(folder, "node_modules", "three-live-simulation", "dist"))
    parent = os.path.dirname(folder)
    if parent == folder:
      break
    folder = parent
  return next((f for f in folders if os.path.exists(os.path.join(f, "three_live_sim.wasm"))), None)


def compiled(app: str) -> tuple[str, list[str]]:
  """The game's compiled files and any warnings, compiling only if something changed."""
  digest = hashlib.sha256()
  folders = [os.path.join(app, "src", "game"), os.path.join(app, "src", "lib"), HERE]
  folders.append(os.path.join(HERE, "..", "js"))
  for folder in folders:
    for base, dirs, files in os.walk(folder):
      dirs[:] = sorted(d for d in dirs if d != "__pycache__")
      for name in sorted(files):
        path = os.path.join(base, name)
        digest.update(os.path.relpath(path, folder).encode() + b"\0")
        with open(path, "rb") as f:
          digest.update(hashlib.sha256(f.read()).digest())
  cache = os.path.join(app, ".aether", "gym")
  out = os.path.join(cache, digest.hexdigest()[:16])
  notes = os.path.join(out, "warnings.json")
  if not os.path.exists(notes):
    shutil.rmtree(cache, ignore_errors=True)
    _, warnings = compile_game.compile_game(app, out)
    with open(notes, "w", encoding="utf-8") as f:
      json.dump(warnings, f)
  with open(notes, encoding="utf-8") as f:
    return out, json.load(f)


def play_step(host: Host, step: dict[str, Any]) -> dict[str, Any]:
  known = {"toward", "move", "jump", "ticks", "send", "payload", "inspect"}
  unknown = set(step) - known
  if unknown:
    raise compile_game.GameError(f"step: unknown {', '.join(sorted(unknown))}; known: {', '.join(sorted(known))}")
  if step.get("inspect"):
    return host.gym({"do": "inspect"})
  if "send" in step:
    payload = json.dumps(step["payload"]) if "payload" in step else ""
    host.call("send", step["send"], payload)
  left, result, events = int(step.get("ticks", 1)), {}, []
  request = {k: step[k] for k in ("toward", "move", "jump") if k in step}
  while left > 0:
    ticks = min(left, TICKS_PER_CALL)
    began = time.monotonic()
    result = host.gym({"do": "step", "ticks": ticks, **request})
    host.seconds += time.monotonic() - began
    events += result.pop("events")
    left -= ticks
    ran = result.pop("ran")
    host.ticks += ran
    # Stopped early, because the game ended or the target is gone.
    if ran < ticks:
      break
  return {**result, "events": events}


def screenshot(app: str, game: str, level: str, host: Host, screen: str, to: str) -> None:
  """Draws the scene as it is now, with the app's screen over it."""
  three_live = compile_game.Compiler(app, game, game).three_live
  with open(os.path.join(game, "levels", level + ".json"), encoding="utf-8") as f:
    data = json.load(f)
  view = json.loads(host.call("gym", json.dumps({"do": "view"})))
  drawn = data["drawn"]
  with tempfile.TemporaryDirectory(prefix="aether-shot-") as work:
    models = []
    for i, path in enumerate(drawn):
      shutil.copyfile(os.path.join(game, path + ".glb"), os.path.join(work, f"m{i}.glb"))
    for index, *numbers in view["poses"]:
      if index < len(drawn):
        models.append([f"m{index}", *numbers])
    script = f"""
const view = {json.dumps(view["camera"])};
for (const [id, x, y, z, qx, qy, qz, qw, sx, sy, sz] of {json.dumps(models)}) {{
  const at = new THREE.Group();
  at.userData.asset = {{id, fit: 'none', anchor: 'origin'}};
  at.position.set(x, y, z);
  at.quaternion.set(qx, qy, qz, qw);
  at.scale.set(sx, sy, sz);
  scene.add(at);
}}
camera.position.set(...view.slice(0, 3));
camera.fov = view[6];
camera.lookAt(...view.slice(3, 6));
const sun = new THREE.DirectionalLight(0xffffff, 2);
sun.position.set(4, 10, 6);
scene.add(sun, new THREE.AmbientLight(0xffffff, 1));
"""
    source = os.path.join(work, "scene.js")
    with open(source, "w", encoding="utf-8") as f:
      f.write(script)
    scene = os.path.join(work, "scene.png")
    command = three_live + ["render", source, "--asset-dir", work, "--view", "camera"]
    size = ["--width", str(WIDTH), "--height", str(HEIGHT)]
    done = subprocess.run(command + size + ["-o", scene], capture_output=True, text=True, check=False)
    if done.returncode:
      raise compile_game.GameError(f"can't draw the scene: {(done.stderr or done.stdout).strip()}")
    _draw_screen(app, screen, view, scene, to)


def _draw_screen(app: str, screen: str, view: dict[str, Any], scene: str, to: str) -> None:
  path = os.path.join(app, screen)
  tool = os.environ.get("AETHER_TOOL")
  if not tool or not os.path.exists(path):
    shutil.copyfile(scene, to)
    print(f"{to}: the scene only; there is no {screen} to draw over it", file=sys.stderr)
    return
  # What `useGame` keeps (game.tsx), under the names the compiler gives a hook's state.
  state = {
      "useGame_0__state": view["state"],
      "useGame_0__status": view["status"],
      "useGame_0__error": view.get("error", ""),
  }
  command = [
      tool, "--input", path, "--output", to, "--resolve-dir", os.path.join(app, "src"),
      "--viewport", f"{WIDTH}x{HEIGHT}", "--state", json.dumps(state),
      "--native-view-image", f"GameView={scene}",
  ]  # fmt: skip
  done = subprocess.run(command, capture_output=True, text=True, check=False)
  if done.returncode:
    raise compile_game.GameError(f"can't draw {screen}: {(done.stderr or done.stdout).strip()}")


def main() -> int:
  parser = argparse.ArgumentParser(
      description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
  )
  parser.add_argument("command", choices=("check", "play", "inspect"))
  parser.add_argument("--app", default=".")
  parser.add_argument("--level", default="")
  parser.add_argument("--steps", default="[]", help="JSON, or @file")
  parser.add_argument("--shot", default="")
  parser.add_argument("--screen", default="src/index.tsx")
  parser.add_argument("--engine", default=os.environ.get("THREE_LIVE_ENGINE", ""), help="boa or node")
  args = parser.parse_args()
  app = os.path.abspath(args.app)
  try:
    game, warnings = compiled(app)
    for warning in warnings:
      print(warning, file=sys.stderr)
    with open(os.path.join(game, "game.json"), encoding="utf-8") as f:
      levels = json.load(f)["levels"]
    level = args.level or levels[0]
    if level not in levels:
      raise compile_game.GameError(f"there is no level '{level}'; there are: {', '.join(levels)}")
    steps = args.steps
    if steps.startswith("@"):
      with open(steps[1:], encoding="utf-8") as f:
        steps = f.read()
    steps = json.loads(steps)
    host = Host(args.engine, game, app)
    try:
      with open(os.path.join(game, "levels", level + ".json"), encoding="utf-8") as f:
        host.call("load", f.read())
      code = 0
      if args.command == "check":
        result = host.gym({"do": "check"})
        print(json.dumps({"level": level, **result}, indent=1))
        code = 0 if result["completable"] else 1
      elif args.command == "inspect":
        print(json.dumps(host.gym({"do": "inspect"}), indent=1))
      for step in steps:
        result = play_step(host, step)
        print(json.dumps({"step": step, **result}))
        if result["status"] == "error":
          code = 1
          break
      if args.shot:
        screenshot(app, game, level, host, args.screen, args.shot)
        print(f"Saved {args.shot}", file=sys.stderr)
      average = host.seconds * 1000 / max(host.ticks, 1)
      if host.engine == "boa" and host.ticks >= 60 and average > SLOW_TICK_MS:
        print(f"note: {average:.1f} ms per tick with boa. --engine node is faster and gives the same result.", file=sys.stderr)
      return code
    finally:
      host.close()
  except (compile_game.GameError, json.JSONDecodeError) as e:
    print(e, file=sys.stderr)
    return 1


if __name__ == "__main__":
  sys.exit(main())
