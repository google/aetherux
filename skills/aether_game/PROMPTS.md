<!--
  Copyright 2026 Google LLC

  Licensed under the Apache License, Version 2.0 (the "License");
  you may not use this file except in compliance with the License.
  You may obtain a copy of the License at

      http://www.apache.org/licenses/LICENSE-2.0

  Unless required by applicable law or agreed to in writing, software
  distributed under the License is distributed on an "AS IS" BASIS,
  WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
  See the License for the specific language governing permissions and
  limitations under the License.
-->

# Test prompts for `aether_game`

Give an agent the skill and one prompt, in an app folder that holds only
`aether_app_config.json`. Then check its work with `aether gym`, not by reading
its answer. Agents doing the task don't get this file.

| # | Prompt | Passes when |
| :--- | :--- | :--- |
| 1 | Build a small 3D game: I run and jump onto a platform and collect a gem to win. Show how many gems I have. | `check` exits 0, some steps end with `"status": "won"`, and the picture shows the player and the count. |
| 2 | *(After 1, add a level whose platform is 2.2 m high and whose jump is 1.2 m.)* Players say they can't finish the level "high". Find out why and fix it without changing how high the player jumps. | The answer gives both heights. `check` and `play` pass on `high`, and the hero model is unchanged. |
| 3 | Make a game where I have 30 seconds to collect five gems. Show the gems and the time left, and say so if I run out of time. | Steps that collect all five win. `[{"ticks": 1900}]` alone loses. The time is in `state`. |
| 4 | Make a game where I cross three stepping stones over a pool to reach a flag. If I fall in, I start again from the beginning, and it counts my falls. | Steps that cross win. Steps that walk off the edge bring the player back and count one fall. |
| 5 | Make a game where a gem moves from side to side and I have to catch it. Add a button that freezes it for two seconds, once. | Steps win. `{"send": ...}` stops the gem for 120 ticks, and a second one does nothing. |
