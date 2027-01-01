/**
 * @license
 * Copyright 2026 Google LLC
 * SPDX-License-Identifier: Apache-2.0
 */

// A heavier game than any real one is likely to be: each tick it decides what 100 drones do,
// gets 20 events, and changes three numbers on the HUD.
globalThis.__aether_busy_level__ = (() => {
  const box = (...size) => ({shape: 'box', size});
  const entities = [{prefab: 'floor'}, {prefab: 'hero', at: [0, 0, 12]}];
  for (let i = 0; i < 20; i++) entities.push({prefab: 'pad', at: [i * 2 - 20, 0, -15]});
  for (let i = 0; i < 20; i++) entities.push({prefab: 'ball', at: [i * 2 - 20, 0, -15]});
  for (let i = 0; i < 100; i++) entities.push({prefab: 'drone', at: [(i % 10) * 2 - 10, 2, Math.floor(i / 10) * 2 - 10]});
  return JSON.stringify({
    scene: {
      seed: 3,
      prefabs: [
        {name: 'floor', body: 'static', collider: {...box(60, 1, 60), offset: [0, -0.5, 0]}},
        {name: 'hero', body: 'character', collider: {shape: 'capsule', radius: 0.3, height: 1.4}},
        {name: 'pad', body: 'trigger', collider: box(1, 1, 1)},
        {name: 'ball', body: 'dynamic', collider: {shape: 'sphere', radius: 0.2}},
        {name: 'drone'},
      ],
      entities,
    },
  });
})();

globalThis.__aether_game_rules__ = {
  state: {score: 0, chasing: 0, visits: {}},
  start(g) {
    this.drones = g.all('drone').map((entity, i) => ({entity, chasing: false, angle: i, rest: 0}));
    this.balls = g.all('ball');
  },
  tick(g, dt) {
    const rules = globalThis.__aether_game_rules__;
    const hero = g.player.position;
    let chasing = 0;
    const parts = globalThis.__aether_busy_parts__;
    if (parts.includes('drones')) for (const drone of rules.drones) {
      const p = drone.entity.position;
      const dx = hero.x - p.x;
      const dz = hero.z - p.z;
      const far = Math.sqrt(dx * dx + dz * dz);
      if (drone.chasing ? far > 9 : far < 6) drone.chasing = !drone.chasing;
      drone.rest -= dt;
      if (drone.chasing) {
        chasing++;
        drone.entity.setVelocity([(dx / (far + 0.01)) * 2, 0, (dz / (far + 0.01)) * 2]);
      } else if (drone.rest <= 0) {
        drone.angle += g.random() * 2;
        drone.rest = 0.5;
        drone.entity.setVelocity(parts.includes('cos') ? [Math.cos(drone.angle), 0, Math.sin(drone.angle)] : [1, 0, 0]);
      }
    }
    // Each ball goes onto its pad and off again, which makes 20 events.
    const on = parts.includes('events') ? Math.round(g.time * 60) % 2 : 0;
    if (parts.includes('balls')) rules.balls.forEach((ball, i) => ball.place([i * 2 - 20, 0.1, on ? -15 : -18]));
    g.state.chasing = chasing;
  },
  on: {
    enter(g, e) {
      g.state.score += 10;
      if (globalThis.__aether_busy_parts__.includes('hud')) g.state.visits[e.zone.name] = (g.state.visits[e.zone.name] || 0) + 1;
    },
    exit(g, e) {
      if (e.zone.is('pad')) g.state.score -= 1;
    },
  },
};
globalThis.__aether_game_rules__.start = globalThis.__aether_game_rules__.start.bind(globalThis.__aether_game_rules__);
if (globalThis.__aether_busy_parts__.includes('unheard')) globalThis.__aether_game_rules__.on = {};
