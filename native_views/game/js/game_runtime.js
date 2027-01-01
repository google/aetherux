/**
 * @license
 * Copyright 2026 Google LLC
 * SPDX-License-Identifier: Apache-2.0
 */

// Runs a game's rules on top of the simulation: input, physics, events, rules, commands.
//
// The same file runs in Aether's script engine on Android and iOS, in a worker on the web, and in
// the gym, so a game behaves the same everywhere. The host provides `__aether_game_sim__` on the
// web; elsewhere the simulation library's `__three_live_sim_*` functions are wrapped below.
// The game's own script runs next and sets `__aether_game_rules__` to what `defineGame` returned.
(function (global) {
  'use strict';

  // Layout of a tick's result (three-live `simulation/core/src/api.rs`, version 1).
  const SLOT_COUNT = 17;
  const EVENT_COUNT = 18;
  const CHARACTER = 20;
  const GROUNDED = 21;
  const SLOWED = 23;
  const HEADER = 32;
  const ENTITY = 12;
  const EVENT = 8;
  const COMMAND = 8;
  const MAX_COMMANDS = 256;
  const POSE = 12;
  const SPAWN = 1;
  const REMOVE = 2;
  const PLACE = 3;
  const SET_VELOCITY = 4;
  const ENTER = 5;
  const EXIT = 6;
  const SPAWNED = 9;
  const EVENT_NAMES = {1: 'jump', 2: 'land', 5: 'enter', 6: 'exit', 8: 'fell', 9: 'spawned'};
  const EVENT_LIST = Object.values(EVENT_NAMES);
  /** The low bits of an id are its slot plus one. */
  const SLOT_MASK = 8191;
  const TICK_SECONDS = 1 / 60;
  /** Most ticks run for one frame. Beyond that, game time slows down; no tick is skipped. */
  const MAX_TICKS = 4;

  const sim = global.__aether_game_sim__ || {
    create: (json) => JSON.parse(global.__three_live_sim_create(json)),
    advance: (handle, dt, most) => global.__three_live_sim_advance(handle, dt, most),
    tick: (handle, request) => new Float64Array(global.__three_live_sim_tick(handle, request).buffer),
    pose: (handle) => global.__three_live_sim_pose(handle),
    control: (handle, action) => global.__three_live_sim_control(handle, action),
    random: (handle, count) => new Float64Array(global.__three_live_sim_random(handle, count).buffer),
    math: (f, a, b) => new Float64Array(global.__three_live_sim_math(f, a, b).buffer)[0],
    frame: (handle, view, text) => global.__three_live_sim_frame(handle, view, text),
    inspect: (handle, request) => JSON.parse(global.__three_live_sim_inspect(handle, JSON.stringify(request))),
  };
  const RESET = 0;
  const DISPOSE = 3;

  /** The game being played, or null. */
  let game = null;

  // Results of these differ between JavaScript engines, so rules get versions that don't, and
  // random numbers and time that repeat.
  const functions = ['sin', 'cos', 'tan', 'asin', 'acos', 'atan', 'atan2', 'exp', 'log', 'pow'];
  functions.forEach((name, index) => {
    Math[name] = (a, b) => sim.math(index, +a, b === undefined ? 0 : +b);
  });
  Math.hypot = (...sides) => Math.sqrt(sides.reduce((sum, side) => sum + side * side, 0));
  Math.random = () => {
    if (!game) throw new Error('Math.random() only works while the game runs, not at the top of the file');
    return game.random();
  };
  for (const name of ['cbrt', 'cosh', 'sinh', 'tanh', 'acosh', 'asinh', 'atanh', 'expm1', 'log10', 'log1p', 'log2']) {
    delete Math[name];
  }
  delete global.Date;

  const round = (n) => Math.round(n * 1000) / 1000;

  // Rules run in an interpreter on phones, where a function call costs about as much as five
  // array reads. That's why the code rules reach many times per tick is written out flat.

  function badVector(what) {
    throw new Error(`${what} must be [x, y, z] or {x, y, z} in meters`);
  }

  /** Something in the scene. Positions are as of the latest tick. */
  class Entity {
    constructor(owner, prefab, name) {
      this._game = owner;
      this._id = 0;
      this._slot = -1;
      this._removed = false;
      this._waiting = null;
      this.prefab = prefab;
      this.name = name;
    }

    /** Whether this is the named entity, or an instance of the named prefab. */
    is(name) {
      return this.prefab === name || this.name === name;
    }

    /** False once removed. */
    get alive() {
      return !this._removed;
    }

    get position() {
      const data = this._game.data;
      const o = HEADER + this._slot * ENTITY;
      return {x: data[o + 2], y: data[o + 3], z: data[o + 4]};
    }

    get velocity() {
      const data = this._game.data;
      const o = HEADER + this._slot * ENTITY;
      return {x: data[o + 9], y: data[o + 10], z: data[o + 11]};
    }

    /** Moves it there at once. */
    place(at) {
      this._game.change(PLACE, this, at, 'place()');
    }

    setVelocity(velocity) {
      this._game.change(SET_VELOCITY, this, velocity, 'setVelocity()');
    }

    remove() {
      if (this._removed) return;
      this._game.change(REMOVE, this, [0, 0, 0], 'remove()');
      this._removed = true;
    }
  }

  class Game {
    constructor(scene, rules) {
      this.scene = scene;
      this.rules = rules;
      const made = sim.create(JSON.stringify(scene));
      if (made.error) throw new Error(made.error);
      this.handle = made.handle;
      this.prefabs = scene.prefabs.map((p) => p.name);
      this.begin();
    }

    /** Sets everything up as at the start of a game. */
    begin() {
      this.entities = [];
      this.spawned = new Map();
      this.token = 0;
      this.numbers = null;
      this.next = 0;
      this.tick = 0;
      this.status = 'playing';
      this.error = '';
      this.reported = {};
      this.sent = [];
      this.input = {move: {x: 0, z: 0}, jump: false};
      this.request = new Float64Array(4 + MAX_COMMANDS * COMMAND);
      this.count = 0;
      this.data = new Float64Array(HEADER);
      this.log = null;
      const taken = new Set(this.scene.entities.map((e) => e.name).filter(Boolean));
      this.scene.entities.forEach((placed, slot) => {
        // The simulation names unnamed entities the same way.
        let name = placed.name || placed.prefab;
        for (let n = 2; !placed.name && taken.has(name); n++) name = placed.prefab + n;
        taken.add(name);
        const entity = new Entity(this, placed.prefab, name);
        entity._slot = slot;
        this.entities[slot] = entity;
      });
      this.changed = true;
      this.starting = true;
      this.handlers = this.rules.on || {};
      this.api = this.makeApi();
    }

    /** What rules receive as `g`. */
    makeApi() {
      const self = this;
      return {
        state: JSON.parse(JSON.stringify(this.rules.state || {})),
        input: this.input,
        /** Seconds of game time. */
        get time() {
          return self.tick * TICK_SECONDS;
        },
        get player() {
          return self.player;
        },
        get grounded() {
          return self.data[GROUNDED] !== 0;
        },
        find: (name) => self.entities.find((e) => e && e.alive && e.name === name) || null,
        all: (prefab) => self.entities.filter((e) => e && e.alive && e.prefab === prefab),
        spawn: (prefab, options) => self.spawn(prefab, options),
        random: () => self.random(),
        win: () => self.finish('won'),
        lose: () => self.finish('lost'),
      };
    }

    get player() {
      return this.entities[(this.data[CHARACTER] & SLOT_MASK) - 1] || null;
    }

    random() {
      if (!this.numbers || this.next === this.numbers.length) {
        this.numbers = sim.random(this.handle, 64);
        this.next = 0;
      }
      return this.numbers[this.next++];
    }

    finish(status) {
      if (this.status === 'playing') this.status = status;
    }

    spawn(prefab, {at} = {}) {
      const index = this.prefabs.indexOf(prefab);
      if (index < 0) throw new Error(`spawn('${prefab}'): no such prefab; there are: ${this.prefabs.join(', ')}`);
      const entity = new Entity(this, prefab, prefab);
      const token = ++this.token;
      const where = at || [0, 0, 0];
      this.write(SPAWN, index, where, 'spawn() at', token);
      this.spawned.set(token, entity);
      return entity;
    }

    /** Asks for a change to an entity at the start of the next tick. */
    change(kind, entity, at, what) {
      if (entity._removed) return;
      if (entity._id === 0) {
        // Spawned this tick, so it doesn't exist until the next one.
        (entity._waiting = entity._waiting || []).push([kind, at, what]);
        return;
      }
      if (kind === REMOVE) this.changed = true;
      this.write(kind, entity._id, at, what, 0);
    }

    write(kind, target, at, what, token) {
      let x;
      let y;
      let z;
      if (at && at.length === 3) {
        x = at[0];
        y = at[1];
        z = at[2];
      } else if (at) {
        x = at.x;
        y = at.y;
        z = at.z;
      }
      // True only if all three are finite numbers.
      if (typeof x !== 'number' || typeof y !== 'number' || typeof z !== 'number' || (x + y + z) * 0 !== 0) {
        badVector(what);
      }
      if (this.count === MAX_COMMANDS) {
        throw new Error(`more than ${MAX_COMMANDS} changes (spawn, place, setVelocity, remove) in one tick`);
      }
      const o = 4 + this.count++ * COMMAND;
      const r = this.request;
      r[o] = kind;
      r[o + 1] = target;
      r[o + 2] = x;
      r[o + 3] = y;
      r[o + 4] = z;
      if (token) r[o + 5] = token;
    }

    step(moveX, moveZ, jump) {
      const playing = this.status === 'playing';
      const r = this.request;
      r[0] = this.input.move.x = playing ? moveX : 0;
      r[1] = this.input.move.z = playing ? moveZ : 0;
      r[2] = (this.input.jump = playing && jump) ? 1 : 0;
      r[3] = this.count;
      this.data = sim.tick(this.handle, r.subarray(0, 4 + this.count * COMMAND));
      this.count = 0;
      this.tick++;
      const data = this.data;
      const slots = data[SLOT_COUNT];
      if (this.changed) this.refresh(slots);
      this.runRules(data, HEADER + slots * ENTITY);
    }

    /** Matches entities with their slots after something was removed, or at the start. */
    refresh(slots) {
      this.changed = false;
      for (let slot = 0; slot < slots; slot++) {
        const entity = this.entities[slot];
        const id = this.data[HEADER + slot * ENTITY];
        if (!entity) continue;
        if (entity._id === 0) entity._id = id;
        else if (entity._id !== id) this.entities[slot] = undefined;
      }
    }

    /** Runs the rules for one tick. A mistake in one stops the game rather than going unnoticed. */
    runRules(data, events) {
      const rules = this.rules;
      const g = this.api;
      let where = 'start';
      try {
        if (this.starting) {
          this.starting = false;
          if (rules.start) rules.start(g);
        }
        if (this.sent.length) {
          for (const [name, payload] of this.sent.splice(0)) {
            where = 'commands.' + name;
            if (this.status === 'playing') rules.commands[name](g, payload);
          }
        }
        const end = events + data[EVENT_COUNT] * EVENT;
        for (let o = events; o < end; o += EVENT) {
          const kind = data[o];
          const name = EVENT_NAMES[kind];
          const entity = kind === SPAWNED ? this.born(data[o + 1], data[o + 6]) : this.entities[(data[o + 1] & SLOT_MASK) - 1];
          if (!entity || entity._removed) continue;
          const at = {x: data[o + 3], y: data[o + 4], z: data[o + 5]};
          let event;
          if (kind === ENTER || kind === EXIT) {
            const other = this.entities[(data[o + 2] & SLOT_MASK) - 1];
            // An earlier rule in this tick may have removed it.
            if (!other || other._removed) continue;
            event = {name, entity, zone: entity, other, at};
          } else {
            event = {name, entity, at, speed: data[o + 6]};
          }
          if (this.log) this.log.push(describe(this.tick, event));
          if (this.status !== 'playing') continue;
          const rule = this.handlers[name];
          if (rule) {
            where = name;
            rule(g, event);
          }
        }
        where = 'tick';
        if (rules.tick && this.status === 'playing') rules.tick(g, TICK_SECONDS);
      } catch (problem) {
        this.status = 'error';
        this.error = `${EVENT_LIST.includes(where) ? 'on.' + where : where}: ${(problem && problem.message) || problem}`;
      }
    }

    /** The entity that a spawn made, now that it exists. */
    born(id, token) {
      const entity = this.spawned.get(token);
      if (!entity) return null;
      this.spawned.delete(token);
      entity._id = id;
      entity._slot = (id & SLOT_MASK) - 1;
      this.entities[entity._slot] = entity;
      const waiting = entity._waiting || [];
      entity._waiting = null;
      const removed = entity._removed;
      entity._removed = false;
      for (const [kind, at, what] of waiting) this.change(kind, entity, at, what);
      entity._removed = removed;
      return entity;
    }

    /** What changed for the HUD since last asked, as JSON, or '' if nothing did. */
    changes() {
      const now = {status: this.status, error: this.error};
      for (const key in this.api.state) now['state.' + key] = this.api.state[key];
      let changed = null;
      for (const key in now) {
        const text = JSON.stringify(now[key]);
        if (text !== this.reported[key]) {
          this.reported[key] = text;
          if (text && text.indexOf('[') >= 0) this.rejectLists(now[key], key);
          (changed = changed || {})[key] = now[key];
        }
      }
      if (this.status !== now.status) {
        // A list was found just now.
        changed = {status: (this.reported.status = this.status), error: (this.reported.error = this.error)};
      }
      return changed ? JSON.stringify(changed) : '';
    }

    /** Screens can't be given lists on every platform, so no platform gets them. */
    rejectLists(value, path) {
      if (Array.isArray(value)) {
        this.status = 'error';
        this.error = `${path} is a list, and screens can't show those. Keep it outside \`state\`, or use an object such as {first: ..., second: ...}`;
      } else if (value && typeof value === 'object') {
        for (const key in value) this.rejectLists(value[key], path + '.' + key);
      }
    }

    send(name, payload) {
      const commands = this.rules.commands || {};
      if (!Object.prototype.hasOwnProperty.call(commands, name)) {
        throw new Error(`send('${name}'): the game defines no such command; it has: ${Object.keys(commands).join(', ') || 'none'}`);
      }
      this.sent.push([name, payload]);
    }

    restart() {
      sim.control(this.handle, RESET);
      this.begin();
    }

    dispose() {
      sim.control(this.handle, DISPOSE);
    }
  }

  function describe(tick, event) {
    const line = {tick, event: event.name};
    if (event.zone) {
      line.zone = event.zone.name;
      line.other = event.other.name;
    } else {
      line.entity = event.entity.name;
    }
    return line;
  }

  function current() {
    if (!game) throw new Error('no game is loaded');
    return game;
  }

  /** Where the camera goes and looks: it follows the player. */
  function aim(g) {
    const pose = sim.pose(g.handle);
    const offset = g.cameraOffset;
    const view = g.view;
    const slot = (g.data[CHARACTER] & SLOT_MASK) - 1;
    if (slot >= 0) {
      view[3] = pose[slot * POSE + 2];
      view[4] = pose[slot * POSE + 3] + 1;
      view[5] = pose[slot * POSE + 4];
    }
    view[0] = view[3] + offset[0];
    view[1] = view[4] + offset[1];
    view[2] = view[5] + offset[2];
    return view;
  }

  global.__aether_game__ = {
    /** Starts a game from its level (`{scene, camera}`) and the rules already in this realm. */
    load(levelJson) {
      const level = typeof levelJson === 'string' ? JSON.parse(levelJson) : levelJson;
      if (game) game.dispose();
      game = null;
      const rules = global.__aether_game_rules__;
      if (!rules) throw new Error('the game script must `export default defineGame({...})`');
      const loaded = new Game(level.scene, rules);
      // Far enough back to see a few meters to each side on an upright phone.
      const camera = {offset: [0, 6, 9], fieldOfView: 55, ...level.camera};
      loaded.cameraOffset = camera.offset;
      // Camera position, what it looks at, and its vertical field of view in degrees.
      loaded.view = new Float64Array([0, 0, 0, 0, 1, 0, camera.fieldOfView]);
      game = loaded;
      return true;
    },

    /**
     * Runs the ticks that are due and returns what to draw and what changed for the HUD, as one
     * block: `[1, bytes of state, number of pose floats]` as u32, 7 camera floats, the poses, and
     * the state as JSON.
     */
    frame(dt, moveX, moveZ, jump) {
      const g = current();
      const due = sim.advance(g.handle, dt, MAX_TICKS);
      for (let i = 0; i < due; i++) g.step(moveX, moveZ, jump && i === 0);
      return sim.frame(g.handle, aim(g), g.changes());
    },

    send(name, payloadJson) {
      current().send(name, payloadJson ? JSON.parse(payloadJson) : undefined);
      return true;
    },

    restart() {
      current().restart();
      return true;
    },

    dispose() {
      if (game) game.dispose();
      game = null;
      return true;
    },

    /**
     * Plays the game without a screen, for tests and agents. `request` is one of:
     * - `{do: 'step', ticks, move: [x, z] | toward: 'name', jump}`: plays on. `jump` jumps
     *   whenever the player is on the ground. Stops early when the game ends.
     * - `{do: 'check'}`: whether each goal can be reached, and why not.
     * - `{do: 'inspect'}`: every entity. `{do: 'reset'}`: starts over.
     */
    gym(requestJson) {
      const request = typeof requestJson === 'string' ? JSON.parse(requestJson) : requestJson;
      return JSON.stringify(gym(current(), request));
    },
  };

  function gym(g, request) {
    switch (request.do) {
      case 'step': {
        const ticks = Math.min(Math.max(Math.round(request.ticks || 1), 1), 36000);
        if (request.toward && !g.api.find(request.toward)) {
          throw new Error(`toward: no entity called '${request.toward}'; there are: ${names(g)}`);
        }
        g.log = [];
        const before = g.tick;
        for (let i = 0; i < ticks && g.status === 'playing'; i++) {
          let [x, z] = request.move || [0, 0];
          const target = request.toward && g.api.find(request.toward);
          if (request.toward && !target) break; // It's gone, for example collected.
          if (target && g.player) {
            const from = g.player.position;
            const to = g.tick ? target.position : from;
            x = to.x - from.x;
            z = to.z - from.z;
            const far = Math.sqrt(x * x + z * z);
            // Slows down on arrival instead of overshooting.
            const scale = far > 0.2 ? 1 / far : 1;
            x *= scale;
            z *= scale;
          }
          g.step(x, z, !!request.jump && (g.api.grounded || i === 0));
        }
        g.rejectLists(g.api.state, 'state');
        const events = g.log;
        g.log = null;
        return {...summary(g), ran: g.tick - before, events};
      }
      case 'check':
        return check(g);
      case 'view': {
        // For a picture: the camera, and what is drawn where. First lets the last changes happen,
        // such as removing what was just collected.
        if (g.count) g.step(0, 0, false);
        const pose = sim.pose(g.handle);
        const poses = [];
        for (let o = 0; o < pose.length; o += POSE) {
          if (pose[o] > 0) poses.push([pose[o] - 1, ...pose.subarray(o + 2, o + POSE)].map(round));
        }
        return {...summary(g), camera: [...aim(g)].map(round), poses};
      }
      case 'inspect':
        return {...summary(g), ...sim.inspect(g.handle, {get: 'entities'})};
      case 'reset':
        g.restart();
        return summary(g);
      default:
        throw new Error("gym: 'do' must be step, check, inspect, or reset");
    }
  }

  function names(g) {
    return g.entities.filter((e) => e && e.alive).map((e) => e.name).join(', ');
  }

  function summary(g) {
    const player = g.player;
    const out = {tick: g.tick, seconds: round(g.tick / 60), status: g.status, state: g.api.state};
    if (g.error) out.error = g.error;
    if (player) {
      const p = player.position;
      out.player = {at: [round(p.x), round(p.y), round(p.z)], grounded: g.api.grounded};
    }
    if (g.data[SLOWED]) out.slowedSeconds = round(g.data[SLOWED]);
    out.hash = sim.inspect(g.handle, {get: 'hash'}).hash;
    return out;
  }

  /** Looks for goals the player can't get to. */
  function check(g) {
    const wanted = [].concat(g.rules.goal || []);
    const goals = g.entities.filter((e) => e && e.alive && wanted.some((name) => e.is(name)));
    const results = goals.map((e) => sim.inspect(g.handle, {get: 'reach', target: e.name}));
    const missing = wanted.filter((name) => !goals.some((e) => e.is(name)));
    const problems = missing
      .map((name) => `The goal '${name}' isn't in the level.`)
      .concat(results.filter((r) => !r.reachable).map((r) => r.explanation || r.error));
    if (!wanted.length) problems.push("The game has no `goal`, so there's nothing to check. Name the prefab to reach.");
    return {
      completable: problems.length === 0 ? 'maybe' : false,
      explanation: problems.length
        ? `The level can't be completed. ${problems.join(' ')}`
        : 'Every goal is within jumping height and distance. Play it through to be sure.',
      goals: results,
    };
  }
})(globalThis);
