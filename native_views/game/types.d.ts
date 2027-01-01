/**
 * @license
 * Copyright 2026 Google LLC
 * SPDX-License-Identifier: Apache-2.0
 */

// Types of `@aether/game`. Distances are in meters, times in seconds, Y is up, and models face +Z.

export type Vector = [x: number, y: number, z: number];
export interface Point {
  x: number;
  y: number;
  z: number;
}

// ---- Rules: src/game/game.ts ----

/** Something in the level. */
export interface Entity {
  /** Its name in the level. */
  readonly name: string;
  /** The model file it was made from, without `.model.ts`. */
  readonly prefab: string;
  /** False once removed. */
  readonly alive: boolean;
  readonly position: Point;
  readonly velocity: Point;
  /** Whether this is the named entity, or an instance of the named prefab. */
  is(name: string): boolean;
  /** Moves it there at once. */
  place(at: Vector | Point): void;
  /** For `dynamic` bodies, and for `none`, which keep moving at this velocity. */
  setVelocity(velocity: Vector | Point): void;
  /** Takes it out of the level. */
  remove(): void;
}

/** What rules work with. Changes to the level happen on the next tick. */
export interface Game<State> {
  /** Shown by the screen as `game.state`. Numbers, text, booleans, and objects of those. */
  readonly state: State;
  /** The `character`, or null if there is none. Moving and jumping need no rules. */
  readonly player: Entity | null;
  readonly grounded: boolean;
  /** Seconds since the game started. Repeats exactly, unlike a real clock. */
  readonly time: number;
  /** What the player is asking for. -Z is away from the camera. */
  readonly input: {readonly move: {readonly x: number; readonly z: number}; readonly jump: boolean};
  find(name: string): Entity | null;
  all(prefab: string): Entity[];
  spawn(prefab: string, options?: {at?: Vector | Point}): Entity;
  /** From 0 up to but not including 1. Repeats with the level's `seed`. */
  random(): number;
  /** Ends the game. `game.status` becomes `won` or `lost`, and rules stop running. */
  win(): void;
  lose(): void;
}

export interface EntityEvent {
  readonly name: string;
  readonly entity: Entity;
  readonly at: Point;
}
export interface ZoneEvent extends EntityEvent {
  /** The `trigger`. */
  readonly zone: Entity;
  /** What entered or left it. */
  readonly other: Entity;
}

export interface Rules<State> {
  state: State;
  /**
   * Prefabs or entity names the player has to touch to finish. The gym uses it to find levels that
   * can't be completed. It doesn't end the game; call `g.win()` for that.
   */
  goal?: string | string[];
  /** Runs once, after the first tick. */
  start?(g: Game<State>): void;
  /** Runs 60 times per second of game time. `dt` is always 1/60. */
  tick?(g: Game<State>, dt: number): void;
  on?: {
    /** Something entered a `trigger`. */
    enter?(g: Game<State>, e: ZoneEvent): void;
    exit?(g: Game<State>, e: ZoneEvent): void;
    jump?(g: Game<State>, e: EntityEvent): void;
    land?(g: Game<State>, e: EntityEvent & {readonly speed: number}): void;
    /** Something fell below the level's `fallHeight`. */
    fell?(g: Game<State>, e: EntityEvent): void;
    spawned?(g: Game<State>, e: EntityEvent): void;
  };
  /** Run when the screen calls `game.send(name, payload)`. */
  commands?: {[name: string]: (g: Game<State>, payload: any) => void};
}

export declare function defineGame<State>(rules: Rules<State>): Rules<State>;

// ---- Models: src/game/models/<name>.model.ts ----

/** Sizes include everything; a shape stands on the origin unless `offset` moves its center. */
export type Collider =
  | {shape: 'box'; size: Vector; offset?: Vector}
  | {shape: 'sphere'; radius: number; offset?: Vector}
  | {shape: 'capsule'; radius: number; height: number; offset?: Vector};

export interface Model {
  /** A `THREE.Object3D` with its feet at the origin. */
  root: unknown;
  /**
   * - `static`: solid and never moves.
   * - `dynamic`: pushed around by physics.
   * - `character`: moved by the player. One per level; needs a capsule.
   * - `trigger`: reports what enters it, such as a pickup or a finish line.
   * - `none` (default): decoration.
   */
  body?: 'static' | 'dynamic' | 'character' | 'trigger' | 'none';
  /** Required unless `body` is `none`. */
  collider?: Collider;
  /** Top speed of a character. Default 4. */
  speed?: number;
  /** How high a character's feet rise in one jump. Default 1.2. */
  jumpHeight?: number;
}

/** `THREE` is Three.js without a renderer, as in Three-Live scene scripts. */
export declare function defineModel(model: (tools: {THREE: any}) => Model): (tools: {THREE: any}) => Model;

// ---- Levels: src/game/levels/<name>.level.ts ----

export interface Level {
  /**
   * A `THREE.Object3D` holding the level: what `prefab()` returned, and meshes, which are scenery.
   * On a mesh, `userData.xr = {collider: true}` makes it solid, and `{zone: true}` makes it an
   * invisible trigger.
   */
  root: unknown;
  /** Downward acceleration. Default 9.81. */
  gravity?: number;
  seed?: number;
  /** Falling below this height reports `fell`. Default -20. */
  fallHeight?: number;
  /** Most entities at once, including spawned ones. Default 256, at most 4096. */
  capacity?: number;
  /** Where the camera stays relative to the player, and its vertical field of view in degrees. */
  camera?: {offset?: Vector; fieldOfView?: number};
  /** Color behind everything, such as `#9fd3ff`. */
  background?: string;
}

/**
 * `prefab(name)` returns a `THREE.Object3D` standing for a model file, `<name>.model.ts`. Name,
 * move, turn, scale, and group it as any other object.
 */
type LevelTools = {THREE: any; prefab: (name: string) => any};
export declare function defineLevel(level: (tools: LevelTools) => Level): (tools: LevelTools) => Level;

// ---- Screens ----

export interface GameHandle<State> {
  /** The rules' state, as of the last frame. */
  state: State;
  status: 'loading' | 'playing' | 'won' | 'lost' | 'error';
  /** What went wrong when `status` is `error`. */
  error: string;
  /** Pass to `<GameView onChange={game.update}>`. */
  update(event: {state: State; status: string; error: string}): void;
  /** Runs `commands[name]` in the rules. */
  send(command: string, payload?: unknown): void;
  /** Starts the level again. */
  restart(): void;
}

export declare function useGame<State>(initial: State): GameHandle<State>;
