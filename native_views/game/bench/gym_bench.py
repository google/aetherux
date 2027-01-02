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

"""Times the gym as agents use it: starting up, whole episodes, and long runs, in each engine.

  python3 native_views/game/bench/gym_bench.py <app with a game>

Needs the environment that tools/gym.py describes.
"""

import json
import os
import shutil
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "tools"))
import gym  # pylint: disable=g-import-not-at-top,wrong-import-position


def timed(work):
  start = time.perf_counter()
  result = work()
  return time.perf_counter() - start, result


def busy_game(folder: str) -> tuple[str, str]:
  """The heavy game that frame_bench plays."""
  with open(os.path.join(HERE, "busy_game.js"), encoding="utf-8") as f:
    rules = "globalThis.__aether_busy_parts__ = 'drones,balls,events,cos,hud';" + f.read()
  with open(os.path.join(folder, "game.js"), "w", encoding="utf-8") as f:
    f.write(rules)
  shutil.copy(os.path.join(HERE, "..", "js", "game_runtime.js"), os.path.join(folder, "runtime.js"))
  return folder, "globalThis.__aether_busy_level__"


def main() -> None:
  app = os.path.abspath(sys.argv[1])
  compiling, (game, _) = timed(lambda: gym.compiled(app))
  print(f"compile, or find the cached result: {compiling:.2f} s")
  with open(os.path.join(game, "game.json"), encoding="utf-8") as f:
    level = json.load(f)["levels"][0]
  with open(os.path.join(game, "levels", level + ".json"), encoding="utf-8") as f:
    level = f.read()
  goal = {"do": "step", "toward": "gem", "jump": True, "ticks": 600}
  for engine in ("boa", "node"):
    def start(folder=game, text=level, name=engine):
      host = gym.Host(name, folder)
      host.call("load", text)
      return host

    starting, host = timed(start)
    first, result = timed(lambda: host.gym(goal))
    assert result["status"] == "won", result

    def episodes():
      for _ in range(200):
        host.gym({"do": "reset"})
        assert host.gym(goal)["status"] == "won"

    many, _ = timed(episodes)
    host.close()
    print(
        f"{engine}: start {starting * 1e3:.0f} ms, first episode {first * 1e3:.0f} ms,"
        f" then {200 / many:.0f} episodes/s ({200 * result['tick'] / many:,.0f} ticks/s)"
    )
    with tempfile.TemporaryDirectory() as folder:
      folder, source = busy_game(folder)
      # The level is made by the script, so the script loads it.
      with open(os.path.join(folder, "game.js"), "a", encoding="utf-8") as f:
        f.write("globalThis.__aether_load_busy__ = () => __aether_game__.load(" + source + ");")
      host = gym.Host(engine, folder)
      host.process.stdin.write('{"call": "__aether_load_busy__"}\n')
      host.process.stdin.flush()
      host.process.stdout.readline()
      long, _ = timed(lambda: [host.gym({"do": "step", "move": [1, 0], "ticks": 600}) for _ in range(6)])
      host.close()
      print(f"{engine}: 100 scripted entities: {3600 / long:,.0f} ticks/s, {60 / long:.0f}x real time")


if __name__ == "__main__":
  main()
