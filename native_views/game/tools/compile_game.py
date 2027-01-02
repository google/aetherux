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

"""Turns an app's `src/game/` into what `<GameView>` and the gym load.

Aether's build runs it (`asset_compilers` in the manifest):

  python3 tools/compile_game.py --app APP --out OUT

  src/game/game.ts              game.js               the rules, as one script
  src/game/models/*.model.ts    prefabs/*.glb, .usdz  one model each
  src/game/models/*.glb         prefabs/*.glb, .usdz  <name>.json has its body and collider
  src/game/levels/*.level.ts    levels/*.json         where everything is, for the simulation
                                levels/*.glb, .usdz   scenery: the level's own meshes
                                game.json             what there is
                                runtime.js            runs the rules

Models and levels are Three.js. They run once, here, in Three-Live's sandbox, and never on a
phone. Every problem is reported, as `<file>:<line>: error: ...` where the line is known.
"""

from __future__ import annotations

import argparse
from concurrent import futures
import difflib
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
from typing import Any

HERE = os.path.dirname(os.path.abspath(__file__))
BODIES = ("none", "static", "dynamic", "character", "trigger")
EVENTS = ("enter", "exit", "jump", "land", "fell", "spawned")
RULES = ("state", "goal", "start", "tick", "on", "commands")
MODEL = ("root", "body", "collider", "speed", "jumpHeight")
LEVEL = (
    "root",
    "gravity",
    "seed",
    "fallHeight",
    "capacity",
    "camera",
    "background",
)
# More than this is slow on phones when there are many copies.
MAX_TRIANGLES = 20000
# Not available while rules run, or different on every run.
UNAVAILABLE = re.compile(
    r"\b(Date|setTimeout|setInterval|requestAnimationFrame|fetch)\s*[.(]"
)
# Random in a way that can't be made to repeat.
UNREPEATABLE = re.compile(r"\b(?:MathUtils\.(?:randFloatSpread|randFloat|randInt)|randomDirection|Date\.now|new Date)\b")
# The prefab that holds a level's own meshes. Not a name a model file can have.
SCENERY = "(scenery)"


class GameError(Exception):
  """What to fix in the game, one problem per line."""


# Runs before a model or level, so that results don't depend on when or where it was compiled.
REPEATABLE = """
(() => {
  // The sandbox's own Math can't be changed, so the script gets one of its own.
  const Math = ((real) => {
    const own = {};
    for (const key of Object.getOwnPropertyNames(real)) own[key] = real[key];
    let n = 0x2545f491;
    own.random = () => {
      n = (n + 0x6d2b79f5) | 0;
      let t = real.imul(n ^ (n >>> 15), 1 | n);
      t = (t + real.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
    return own;
  })(globalThis.Math);
"""

MODEL_SCRIPT = """
;(() => {
  const model = globalThis.__aether_model__;
  if (typeof model !== 'function') throw new Error('export default defineModel(({THREE}) => ({root, ...}))');
  const made = model({THREE});
  if (!made || !made.root || !made.root.isObject3D) throw new Error('a model must return {root, ...}, where root is a THREE.Object3D');
  const {root, ...rest} = made;
  const holder = new THREE.Group();
  holder.userData.aetherResult = JSON.stringify(rest);
  holder.add(root);
  scene.add(holder);
})();
"""

# Notes where each prefab ended up, then leaves only the level's own meshes in the scene.
LEVEL_SCRIPT = """
;(() => {
  const level = globalThis.__aether_level__;
  const known = __KNOWN__;
  if (typeof level !== 'function') throw new Error('export default defineLevel(({THREE, prefab}) => ({root, ...}))');
  const marks = new Map();
  const make = (name, line) => {
    if (!known.includes(name)) {
      throw new Error((line ? '@' + line + ' ' : '') + "there is no model '" + name + "'; models: " + known.join(', '));
    }
    const at = new THREE.Group();
    marks.set(at, {prefab: name, line});
    return at;
  };
  const prefab = (name) => make(name, 0);
  prefab.at = (line) => (name) => make(name, line);
  const made = level({THREE, prefab});
  if (!made || !made.root || !made.root.isObject3D) throw new Error('a level must return {root, ...}, where root is a THREE.Object3D');
  const {root, ...settings} = made;
  root.updateMatrixWorld(true);
  const items = [];
  const place = (object, item) => {
    const at = new THREE.Vector3(), rotation = new THREE.Quaternion(), scale = new THREE.Vector3();
    object.matrixWorld.decompose(at, rotation, scale);
    const again = new THREE.Matrix4().compose(at, rotation, scale);
    const off = again.elements.map((v, i) => Math.abs(v - object.matrixWorld.elements[i]));
    items.push({...item, name: object.name, at: at.toArray(), rotation: rotation.toArray(), scale: scale.toArray(), skew: Math.max(...off) > 1e-4});
  };
  let meshes = 0;
  root.traverse((object) => {
    const mark = marks.get(object);
    if (mark) return place(object, mark);
    if (object.isMesh) meshes++;
    const xr = (object.userData && object.userData.xr) || {};
    const solid = xr.collider || xr.rigidBody || xr.physics;
    if (!solid && !xr.zone) return;
    if (!object.isMesh) throw new Error("userData.xr on '" + object.name + "': put colliders and zones on a mesh, whose size they take");
    object.geometry.computeBoundingBox();
    const box = object.geometry.boundingBox;
    const size = box.getSize(new THREE.Vector3()), middle = box.getCenter(new THREE.Vector3());
    const wanted = typeof solid === 'object' ? solid.body || solid.mode || 'static' : solid;
    place(object, {shape: {size: size.toArray(), offset: middle.toArray()}, zone: !!xr.zone, body: wanted === true ? 'static' : wanted});
    if (xr.zone && xr.zone.visible !== true) object.visible = false;
  });
  const holder = new THREE.Group();
  holder.userData.aetherResult = JSON.stringify({settings, items, meshes});
  holder.add(root);
  scene.add(holder);
})();
"""

# Rules can't run here, but what they declare can be checked.
RULES_SCRIPT = """
;(() => {
  const rules = globalThis.__aether_game_rules__;
  const isRules = !!rules && typeof rules === 'object';
  const holder = new THREE.Group();
  holder.userData.aetherResult = JSON.stringify(isRules ? {
    keys: Object.keys(rules),
    events: Object.keys(rules.on || {}),
    goal: [].concat(rules.goal || []),
    state: rules.state || {},
  } : {});
  scene.add(holder);
})();
"""


def _suggest(word: str, known: Any) -> str:
  close = difflib.get_close_matches(word, list(known), 1)
  return f" Did you mean '{close[0]}'?" if close else ""


def read_glb(path: str) -> dict[str, Any]:
  """The JSON part of a GLB."""
  with open(path, "rb") as f:
    head = f.read(20)
    return json.loads(f.read(struct.unpack("<I", head[12:16])[0]))


def _times(a: list[float], b: list[float]) -> list[float]:
  return [
      sum(a[k * 4 + r] * b[c * 4 + k] for k in range(4))
      for c in range(4)
      for r in range(4)
  ]


def _matrix(node: dict[str, Any]) -> list[float]:
  if "matrix" in node:
    return node["matrix"]
  x, y, z, w = node.get("rotation", [0, 0, 0, 1])
  sx, sy, sz = node.get("scale", [1, 1, 1])
  tx, ty, tz = node.get("translation", [0, 0, 0])
  # fmt: off
  return [
      (1 - 2 * (y * y + z * z)) * sx, 2 * (x * y + w * z) * sx, 2 * (x * z - w * y) * sx, 0,
      2 * (x * y - w * z) * sy, (1 - 2 * (x * x + z * z)) * sy, 2 * (y * z + w * x) * sy, 0,
      2 * (x * z + w * y) * sz, 2 * (y * z - w * x) * sz, (1 - 2 * (x * x + y * y)) * sz, 0,
      tx, ty, tz, 1,
  ]
  # fmt: on


def measure(glb: dict[str, Any]) -> dict[str, Any]:
  """A model's bounds in meters, and how heavy it is to draw."""
  low, high, triangles = [float("inf")] * 3, [float("-inf")] * 3, 0
  nodes = glb.get("nodes", [])
  identity = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
  scene = glb["scenes"][glb.get("scene", 0)] if glb.get("scenes") else {}
  todo = [(i, identity) for i in scene.get("nodes", [])]
  while todo:
    index, parent = todo.pop()
    node = nodes[index]
    world = _times(parent, _matrix(node))
    todo += [(child, world) for child in node.get("children", [])]
    if "mesh" not in node:
      continue
    for primitive in glb["meshes"][node["mesh"]]["primitives"]:
      points = glb["accessors"][primitive["attributes"]["POSITION"]]
      used = primitive.get("indices")
      count = points["count"] if used is None else glb["accessors"][used]["count"]
      triangles += count // 3
      for corner in range(8):
        p = [
            points["max" if corner >> axis & 1 else "min"][axis]
            for axis in range(3)
        ]
        for axis in range(3):
          v = sum(world[axis + 4 * k] * p[k] for k in range(3)) + world[12 + axis]
          low[axis] = min(low[axis], v)
          high[axis] = max(high[axis], v)
  return {
      "min": [round(v, 3) for v in low] if triangles else None,
      "max": [round(v, 3) for v in high] if triangles else None,
      "triangles": triangles,
      "materials": len(glb.get("materials", [])),
  }


class Compiler:
  """Compiles one app's game, collecting every problem before giving up."""

  def __init__(self, app: str, out: str, work: str):
    self.app, self.out, self.work = app, out, work
    self.root = os.path.join(app, "src", "game")
    self.problems: list[str] = []
    self.warnings: list[str] = []
    self.aether = os.environ.get("AETHER_COMPILER", "")
    if not self.aether:
      raise GameError("AETHER_COMPILER is not set; run this with `aether build` or `aether gym`")
    self.three_live = self._find_three_live()

  def _find_three_live(self) -> list[str]:
    given = os.environ.get("THREE_LIVE_CLI_BIN")
    if given:
      return [given]
    folder = self.app
    while True:
      local = os.path.join(folder, "node_modules", ".bin", "three-live-cli")
      if os.path.exists(local):
        return [local]
      parent = os.path.dirname(folder)
      if parent == folder:
        break
      folder = parent
    found = shutil.which("three-live-cli")
    if found:
      return [found]
    raise GameError(
        "three-live is needed to compile models and levels. Run `npm install"
        " --save-dev three-live`, or set THREE_LIVE_CLI_BIN to its"
        " three-live-cli program."
    )

  def show(self, path: str) -> str:
    return os.path.relpath(path, self.app)

  def problem(self, path: str, text: str, line: int | None = None) -> None:
    where = self.show(path) + (f":{line}" if line else "")
    self.problems.append(f"{where}: error: {text}")

  def files(self, folder: str, ending: str) -> list[str]:
    folder = os.path.join(self.root, folder)
    if not os.path.isdir(folder):
      return []
    return [os.path.join(folder, f) for f in sorted(os.listdir(folder)) if f.endswith(ending)]

  def script(self, path: str, name: str) -> str | None:
    """Compiles a TypeScript file to a script that sets `globalThis.<name>`."""
    to = os.path.join(self.work, self.show(path).replace(os.sep, "_") + ".js")
    source = os.path.join(self.app, "src")
    command = [self.aether, "--input", path, "--emit-script", to, "--global", name]
    done = subprocess.run(
        command + ["--resolve-dir", source], capture_output=True, text=True, check=False
    )
    if done.returncode:
      self.problems.append((done.stderr or done.stdout).strip())
      return None
    with open(path, encoding="utf-8") as f:
      text = f.read()
    for match in UNAVAILABLE.finditer(re.sub(r"//.*", "", text)):
      line = text.count("\n", 0, text.find(match.group(0))) + 1
      self.problem(
          path,
          f"{match.group(1)} isn't available here. Rules can use g.time or count"
          " ticks, and network work belongs in the screen.",
          line,
      )
    with open(to, encoding="utf-8") as f:
      return f.read()

  def evaluate(self, path: str, script: str, to: str) -> tuple[Any, dict[str, Any]] | None:
    """Runs a script in Three-Live's sandbox. Returns what it reported, and the GLB it made."""
    with open(path, encoding="utf-8") as f:
      for number, line in enumerate(f, 1):
        found = UNREPEATABLE.search(line.split("//")[0])
        if found:
          self.problem(path, f"{found.group(0)} gives a different result on every build. Use Math.random(), which repeats.", number)
    source = os.path.join(self.work, self.show(path).replace(os.sep, "_") + ".scene.js")
    with open(source, "w", encoding="utf-8") as f:
      f.write(REPEATABLE + script + "\n})();\n")
    done = subprocess.run(
        self.three_live + ["convert", source, "-o", to],
        capture_output=True,
        text=True,
        check=False,
    )
    if done.returncode or not os.path.exists(to):
      text = (done.stderr or done.stdout).strip()
      # The sandbox reports its own file and wraps the message in its own words.
      found = re.search(r"Error: (?:Error: )?(?:@(\d+) )?(.*)", text)
      message = found.group(2) if found else text
      message = re.sub(r" \(\S+ at [^)]*\)$", "", message)
      line = int(found.group(1)) if found and found.group(1) else None
      self.problem(path, message.replace(source, self.show(path)), line)
      return None
    glb = read_glb(to)
    for node in glb.get("nodes", []):
      if "aetherResult" in node.get("extras", {}):
        return json.loads(node["extras"]["aetherResult"]), glb
    self.problem(path, "nothing came back from the sandbox")
    return None

  def convert_for_ios(self, glb: str, path: str) -> None:
    done = subprocess.run(
        self.three_live + ["convert", glb, "-o", glb[:-4] + ".usdz"],
        capture_output=True,
        text=True,
        check=False,
    )
    if done.returncode:
      self.problem(path, f"can't be converted for iOS: {(done.stderr or done.stdout).strip()}")

  def unknown(self, path: str, found: Any, known: tuple[str, ...], what: str) -> None:
    for key in found:
      if key not in known:
        self.problem(path, f"unknown {what} '{key}'.{_suggest(key, known)} Known: {', '.join(known)}.")

  # ---- Models ----

  def model(self, path: str) -> dict[str, Any] | None:
    name = os.path.basename(path).split(".")[0]
    to = os.path.join(self.out, "prefabs", name + ".glb")
    if path.endswith(".glb"):
      shutil.copyfile(path, to)
      spec, glb = {}, read_glb(to)
      settings = path[:-4] + ".json"
      if os.path.exists(settings):
        with open(settings, encoding="utf-8") as f:
          spec = json.load(f)
    else:
      script = self.script(path, "__aether_model__")
      made = script and self.evaluate(path, script + MODEL_SCRIPT, to)
      if not made:
        return None
      spec, glb = made
    size = measure(glb)
    self.check_model(path, spec, size)
    self.convert_for_ios(to, path)
    return {"path": path, "spec": {"name": name, **spec}, "size": size}

  def check_model(self, path: str, spec: dict[str, Any], size: dict[str, Any]) -> None:
    self.unknown(path, spec, MODEL, "model setting")
    body = spec.get("body", "none")
    if body not in BODIES:
      self.problem(path, f"body '{body}' isn't one of: {', '.join(BODIES)}")
    if not size["min"]:
      self.problem(path, "the model has no meshes")
      return
    if size["triangles"] > MAX_TRIANGLES:
      self.problem(path, f"{size['triangles']} triangles; the most is {MAX_TRIANGLES}")
    collider = spec.get("collider")
    if not collider:
      if body != "none":
        whole = [round(b - a, 2) for a, b in zip(size["min"], size["max"])]
        self.problem(path, f"body '{body}' needs a collider, such as {{shape: 'box', size: {whole}}}")
      return
    half = {
        "box": lambda: [v / 2 for v in collider["size"]],
        "sphere": lambda: [collider["radius"]] * 3,
        "capsule": lambda: [collider["radius"], collider["height"] / 2, collider["radius"]],
    }.get(collider.get("shape"))
    try:
      half = half()
      valid = len(half) == 3 and all(v > 0 for v in half)
    except (KeyError, TypeError):
      valid = False
    if not valid:
      self.problem(
          path,
          f"collider {json.dumps(collider)} must be {{shape: 'box', size: [x, y, z]}},"
          " {shape: 'sphere', radius}, or {shape: 'capsule', radius, height}",
      )
      return
    middle = collider.get("offset") or [0, half[1], 0]
    low = [m - h for m, h in zip(middle, half)]
    high = [m + h for m, h in zip(middle, half)]
    # Triggers are often made generous on purpose.
    limit = 1 if body == "trigger" else 0.25
    gaps = [max(abs(a - b), abs(c - d)) for a, b, c, d in zip(low, size["min"], high, size["max"])]
    if max(gaps) > limit:
      self.warnings.append(
          f"{self.show(path)}: warning: the collider covers {_span(low, high)}, but the model"
          f" covers {_span(size['min'], size['max'])}. What players see won't match what they"
          " bump into."
      )

  # ---- Rules ----

  def rules(self) -> dict[str, Any] | None:
    path = os.path.join(self.root, "game.ts")
    if not os.path.exists(path):
      self.problem(path, "not found; the rules go here, as `export default defineGame({...})`")
      return None
    script = self.script(path, "__aether_game_rules__")
    if not script:
      return None
    made = self.evaluate(path, script + RULES_SCRIPT, os.path.join(self.work, "rules.glb"))
    if not made:
      return None
    found = made[0]
    if "keys" not in found:
      self.problem(path, "must `export default defineGame({...})`")
      return None
    self.unknown(path, found["keys"], RULES, "rule")
    self.unknown(path, found["events"], EVENTS, "event")
    with open(os.path.join(self.out, "game.js"), "w", encoding="utf-8") as f:
      f.write(script)
    return found

  # ---- Levels ----

  def level(self, path: str, models: list[dict[str, Any]], goals: list[str]) -> str | None:
    name = os.path.basename(path).split(".")[0]
    script = self.script(path, "__aether_level__")
    if not script:
      return None
    known = [m["spec"]["name"] for m in models]
    script += LEVEL_SCRIPT.replace("__KNOWN__", json.dumps(known))
    to = os.path.join(self.out, "levels", name + ".glb")
    made = self.evaluate(path, self.with_lines(path, script), to)
    if not made:
      return None
    settings, items = made[0]["settings"], made[0]["items"]
    self.unknown(path, settings, LEVEL, "level setting")

    prefabs = [m["spec"] for m in models]
    drawn = ["prefabs/" + m["spec"]["name"] for m in models]
    entities = []
    # Drawn prefabs come first. The renderer skips the rest, which are only colliders.
    if made[0]["meshes"]:
      prefabs.append({"name": SCENERY})
      drawn.append("levels/" + name)
      entities.append({"prefab": SCENERY})
      self.convert_for_ios(to, path)
    else:
      os.remove(to)

    lines: dict[str, int] = {}
    for item in items:
      line = item.get("line") or None
      label = f"'{item['name'] or item.get('prefab', 'mesh')}'"
      if item["skew"]:
        self.problem(path, f"{label} is skewed, which happens when it turns inside a group that is scaled unevenly. Scale the object itself.", line)
      if item["name"]:
        if item["name"] in lines:
          first = lines[item["name"]]
          also = f" (also on line {first})" if first else ""
          self.problem(path, f"two objects are named {label}{also}", line)
        lines[item["name"]] = line or 0
      entity = {k: item[k] for k in ("at", "rotation", "scale")}
      if item["name"]:
        entity["name"] = item["name"]
      if line:
        entity["source"] = f"{os.path.basename(path)}:{line}"
      if "prefab" in item:
        entity["prefab"] = item["prefab"]
      else:
        if not item["zone"] and item["body"] != "static":
          self.problem(path, f"{label}: meshes in a level can only be static or a zone. Make it a model to have it move.")
        kind = f"({'zone' if item['zone'] else 'solid'} {len(prefabs)})"
        prefabs.append({"name": kind, "body": "trigger" if item["zone"] else "static", "collider": {"shape": "box", **item["shape"]}})
        entity["prefab"] = kind
        entity.setdefault("name", kind)
      entities.append(entity)
    names = {e.get("name") for e in entities} | {e["prefab"] for e in entities}
    for goal in goals:
      if goal not in names:
        self.problem(path, f"the game's goal is '{goal}', but this level has none")
    if not any(m["spec"].get("body") == "character" and m["spec"]["name"] in names for m in models):
      self.warnings.append(f"{self.show(path)}: warning: no model with body 'character' is in this level, so there is nobody to play as")

    camera = settings.pop("camera", None) or {}
    background = settings.pop("background", None) or ""
    level = {
        "scene": {**settings, "prefabs": prefabs, "entities": entities},
        "camera": camera,
        "background": background,
        "drawn": drawn,
    }
    with open(os.path.join(self.out, "levels", name + ".json"), "w", encoding="utf-8") as f:
      json.dump(level, f, separators=(",", ":"))
    return name

  def with_lines(self, path: str, script: str) -> str:
    """Tells each `prefab(...)` call its line, if calls in the source and script match up."""
    with open(path, encoding="utf-8") as f:
      text = f.read()
    # Keeps the length, so that positions still give the right line.
    code = re.sub(r"//[^\n]*|/\*.*?\*/", lambda m: re.sub(r"[^\n]", " ", m.group(0)), text, flags=re.S)
    calls = [text.count("\n", 0, m.start()) + 1 for m in re.finditer(r"(?<![\w.])prefab\s*\(", code)]
    own = script.index("\n;(() => {")
    pieces = re.split(r"(?<![\w.$])prefab\s*\(", script[:own])
    if len(pieces) != len(calls) + 1:
      return script
    joined = pieces[0]
    for line, piece in zip(calls, pieces[1:]):
      joined += f"prefab.at({line})({piece}"
    return joined + script[own:]

  # ---- Everything ----

  def run(self) -> dict[str, Any]:
    for folder in ("prefabs", "levels"):
      os.makedirs(os.path.join(self.out, folder), exist_ok=True)
    # On its first use, three-live's npm launcher downloads its program. Several at once would trip
    # over each other's download.
    subprocess.run([*self.three_live, "--version"], capture_output=True, check=False)
    with futures.ThreadPoolExecutor(8) as pool:
      rules = pool.submit(self.rules)
      paths = self.files("models", ".model.ts") + self.files("models", ".glb")
      models = [m for m in pool.map(self.model, paths) if m]
      models.sort(key=lambda m: m["spec"]["name"])
      for a, b in zip(models, models[1:]):
        if a["spec"]["name"] == b["spec"]["name"]:
          self.problem(b["path"], f"two models are called '{a['spec']['name']}'")
      found = rules.result()
      levels = []
      # A level can't be checked until every model works.
      if not self.problems:
        goals = found["goal"] if found else []
        paths = self.files("levels", ".level.ts")
        levels = list(pool.map(lambda p: self.level(p, models, goals), paths))
        if not paths:
          folder = os.path.join(self.root, "levels", "first.level.ts")
          self.problem(folder, "not found; a game needs at least one level")
    if self.problems:
      raise GameError("\n".join(self.problems))
    shutil.copyfile(
        os.path.join(HERE, "..", "js", "game_runtime.js"),
        os.path.join(self.out, "runtime.js"),
    )
    index = {
        "version": 1,
        "levels": levels,
        "state": found["state"],
        "models": [{"name": m["spec"]["name"], **m["size"]} for m in models],
    }
    with open(os.path.join(self.out, "game.json"), "w", encoding="utf-8") as f:
      json.dump(index, f, indent=1)
      f.write("\n")
    return index


def _span(low: list[float], high: list[float]) -> str:
  return ", ".join(f"{axis} {a:g} to {b:g}" for axis, a, b in zip("xyz", [round(v, 2) for v in low], [round(v, 2) for v in high]))


def compile_game(app: str, out: str) -> tuple[dict[str, Any], list[str]]:
  """Compiles `<app>/src/game` into `out`. Returns the index and warnings, or raises GameError."""
  with tempfile.TemporaryDirectory(prefix="aether-game-") as work:
    compiler = Compiler(os.path.abspath(app), os.path.abspath(out), work)
    return compiler.run(), compiler.warnings


def main() -> int:
  parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
  parser.add_argument("--app", required=True)
  parser.add_argument("--out", required=True)
  args = parser.parse_args()
  try:
    index, warnings = compile_game(args.app, args.out)
  except GameError as e:
    print(e, file=sys.stderr)
    return 1
  for warning in warnings:
    print(warning, file=sys.stderr)
  print(f"Game: {len(index['models'])} models, {len(index['levels'])} level(s)")
  return 0


if __name__ == "__main__":
  sys.exit(main())
