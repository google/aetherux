<!--
  Copyright 2026 Google LLC
  SPDX-License-Identifier: Apache-2.0
-->

# Gem Collector (M1 reference sample)

Minimal `@aether/game` sample: one player, one platform, one gem, one HUD, and one way to win.
Models and levels are authored in Three.js (`*.model.ts`, `*.level.ts`), rules in TypeScript
(`src/game/game.ts`), and the HUD in Aether JSX (`src/index.tsx`).

## Run in the gym (no device required)

```bash
aether gym check --level first
aether gym play --level first --steps '[{"toward": "gem", "jump": true, "ticks": 600}]' --shot end.png
# Compare against Node/V8 (produces the same state hash):
aether gym play --level first --engine node --steps '[{"toward": "gem", "jump": true, "ticks": 600}]'
```
