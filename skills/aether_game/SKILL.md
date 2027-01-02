---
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
name: aether_game
description: Builds a native 3D game with @aether/game. Models and levels are written in Three.js, rules in TypeScript, and the screen in Aether JSX. Includes playing it without a device to check that it can be completed. Use when asked for a 3D game, a playable level, or a change to one.
---

# Aether games

**Experimental.** One game per app. Games run on Android 14, iOS 26, and the web.

You write four kinds of files. Nothing else is needed: no game loop, no physics
code, no asset files.

```text
aether_app_config.json          what the app uses (below)
src/index.tsx                   the screen: score, messages, buttons
src/game/game.ts                the rules
src/game/models/<name>.model.ts one model per file
src/game/levels/<name>.level.ts one level per file
```

Create the app with `aether init`, and make sure that its
`aether_app_config.json` has all of these:

```json
{
  "sandbox": {"trusted_routes": ["index.tsx"]},
  "web": {"plugins": {"actions": true}},
  "native_views": {"@aether/game": "^0.1"}
}
```

Without the trusted route, the page shows without the game. Without `actions`,
`game.restart` and `game.send` do nothing on web.

Then, in the app's folder:

```bash
npm install --save-dev three-live three-live-simulation
```

**Units:** meters and seconds. Y is up. Models face +Z. The camera looks toward
-Z, so -Z is away from the player and +X is to the right.

## 1. Models

A model is a Three.js object with its feet at the origin, plus what it does.

```ts
// src/game/models/hero.model.ts
import {defineModel} from '@aether/game';

export default defineModel(({THREE}) => {
  const root = new THREE.Group();
  const body = new THREE.Mesh(
    new THREE.CapsuleGeometry(0.35, 0.8, 6, 12),
    new THREE.MeshStandardMaterial({color: 0xf97316}));
  body.position.y = 0.75;
  root.add(body);
  return {
    root,
    body: 'character',
    speed: 4,
    jumpHeight: 1.2,
    collider: {shape: 'capsule', radius: 0.35, height: 1.5},
  };
});
```

| `body` | Meaning |
| :--- | :--- |
| `character` | The player. Moving and jumping work by themselves. One per level, with a capsule collider. |
| `static` | Solid, and never moves: ground, platforms, walls. |
| `dynamic` | Pushed around by physics. |
| `trigger` | Reports what enters it: pickups, finish lines, hazards. |
| `none` (default) | Decoration. |

- Colliders are `{shape: 'box', size: [x, y, z]}`, `{shape: 'sphere', radius}`,
  or `{shape: 'capsule', radius, height}`. Sizes are full sizes. A collider
  stands on the origin unless `offset: [x, y, z]` moves its center.
- Make the collider match what the player sees. Make a trigger a bit larger.
- For platforms, make one model that is exactly 1 × 1 × 1 and scale it in the
  level. Only boxes can be scaled unevenly.
- Use plain materials and no lights. At most 20,000 triangles per model.

## 2. Levels

A level is a Three.js scene. `prefab('<model>')` places a model. Move, turn,
scale, group, and name it as any Three.js object. Meshes you make here are
scenery that never moves.

```ts
// src/game/levels/first.level.ts
import {defineLevel} from '@aether/game';

export default defineLevel(({THREE, prefab}) => {
  const root = new THREE.Group();

  const ground = new THREE.Mesh(
    new THREE.BoxGeometry(20, 1, 20),
    new THREE.MeshStandardMaterial({color: 0x86a873}));
  ground.name = 'ground';
  ground.position.y = -0.5;                // its top is at y = 0
  ground.userData.xr = {collider: true};   // solid
  root.add(ground);

  root.add(prefab('hero'));

  const ledge = prefab('platform');
  ledge.name = 'ledge';
  ledge.scale.set(3, 1, 3);                // its top is at y = 1
  ledge.position.set(3, 0, -3);
  root.add(ledge);

  const gem = prefab('gem');
  gem.position.set(3, 1, -3);              // standing on the ledge
  root.add(gem);

  return {root, background: '#9fd3ff'};
});
```

- A mesh with `userData.xr = {collider: true}` is solid, and one with
  `{zone: true}` is an invisible trigger. Both take the mesh's size. Without
  either, players walk through it.
- Give names to what rules or messages mention. Names are unique in a level.
- Also returned: `gravity` (9.81), `seed`, `fallHeight` (-20), and
  `camera: {offset: [0, 6, 9], fieldOfView: 55}`. The camera follows the player.
- Phones are held upright, so about 3 m to each side of the player is visible.
  Place things ahead (-Z) rather than far to the side.
- A jump rises `jumpHeight`, and crosses `speed * 2 * sqrt(2 * jumpHeight /
  gravity)` on the level: 1.2 m and 4 m for the hero above. Keep steps below 80%
  of that.

## 3. Rules

```ts
// src/game/game.ts
import {defineGame} from '@aether/game';

export default defineGame({
  state: {gems: 0},
  goal: 'gem',
  on: {
    enter(g, e) {
      if (!e.zone.is('gem') || e.other !== g.player) return;
      e.zone.remove();
      g.state.gems += 1;
      if (g.all('gem').length === 0) g.win();
    },
    fell(g) {
      g.lose();
    },
  },
});
```

- `state` is what the screen shows: numbers, text, booleans, and objects of
  those. Not lists.
- `goal` names what the player must touch to win. The gym uses it to find
  levels that can't be completed.
- Events: `enter` and `exit` (`e.zone`, `e.other`), `jump`, `land` (`e.speed`),
  `fell` (below `fallHeight`), `spawned`. All have `e.entity` and `e.at`. Always
  check `e.other === g.player` on pickups placed on top of platforms, because a
  trigger resting on a solid body reports `enter` for that platform on tick 1.
- `tick(g, dt)` runs 60 times a second and `start(g)` once. `commands: {name(g,
  payload) {}}` run when the screen calls `game.send('name', payload)`.
- `g` has `state`, `player`, `grounded`, `time`, `input`, `find(name)`,
  `all(prefab)`, `spawn(prefab, {at: [x, y, z]})`, `random()`, `win()`, `lose()`.
- An entity has `name`, `prefab`, `is(nameOrPrefab)`, `position` and `velocity`
  (`{x, y, z}`), `place([x, y, z])`, `setVelocity([x, y, z])`, and `remove()`.
- No timers, `Date`, or `fetch`. Use `g.time`. `Math.random()` is fine: it
  repeats with the level's `seed`.
- No `enum`, `namespace`, or decorators. Use `as const` objects.

## 4. Screen

```tsx
// src/index.tsx
import {GameView, useGame} from '@aether/game';

export default function Screen() {
  const game = useGame({gems: 0});
  return (
    <div style={{position: 'relative', width: '100%', height: '100vh'}}>
      <GameView level="first" onChange={game.update} style={{width: '100%', height: '100%'}} />
      <div style={{position: 'absolute', top: 48, left: 24, padding: '8px 16px', borderRadius: 16, background: '#000000aa'}}>
        <span style={{color: '#fff', fontSize: 20}}>Gems: {game.state.gems}</span>
      </div>
      {game.status === 'won' && (
        <div style={{position: 'absolute', bottom: 200, left: 24, right: 24, alignItems: 'center'}}>
          <p style={{color: '#fff', fontSize: 40}}>You win!</p>
          <button onClick={game.restart}>Play again</button>
        </div>
      )}
      {game.status === 'error' && <p style={{position: 'absolute', bottom: 24, color: '#f00'}}>{game.error}</p>}
    </div>
  );
}
```

- Give `useGame` the same starting state as the rules, and always pass
  `onChange={game.update}`.
- `game.status` is `loading`, `playing`, `won`, `lost`, or `error`. Show
  something for `won`, `lost`, and `error`.
- A joystick and jump button appear on touch screens, at the bottom left and
  right. Keep your buttons away from those corners. `<GameView paused={...}>`
  pauses; it also pauses when the app is in the background.

## 5. Check it by playing

Always do this before you say that a game works.

```bash
aether gym check --level first     # can every goal be reached? exit code 1 if not
aether gym play --level first --steps '[{"toward": "gem", "jump": true, "ticks": 600}]' --shot end.png
aether gym inspect --level first   # where everything is
```

1. **`check` first.** It reports every mistake in the files, then compares the
   player's jump with heights and distances. When it says a level can't be
   completed, it names the objects, the file and line, and the numbers. Fix the
   level it names, or the model's `jumpHeight`, and check again.
2. **Then `play` until `"status": "won"`.** `check` doesn't look for walls or
   ceilings, so only playing proves a level can be completed. Steps run in order:

   | Step | |
   | :--- | :--- |
   | `{"toward": "gem", "jump": true, "ticks": 300}` | walks straight there and jumps whenever it can; stops when the target is gone |
   | `{"move": [1, 0], "ticks": 60}` | walks in a direction: `[x, z]`, each from -1 to 1 |
   | `{"send": "dash", "payload": {}}` | what the screen's `game.send` does |
   | `{"ticks": 60}` | waits |

   The same steps always give the same result. To try something else, change
   the list and play again. If the player gets stuck, `player.at` shows where.
3. **Look at the picture.** Check that the player and the goal are in view, and
   that the screen doesn't cover them.

If `"status"` is `"error"`, `error` names the rule that failed.
