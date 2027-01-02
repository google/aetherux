/**
 * @license
 * Copyright 2026 Google LLC
 * SPDX-License-Identifier: Apache-2.0
 */

// What `@aether/game` exports besides `<GameView>`. Types are in `types.d.ts`.

/** Describes a game's rules. `export default` the result from `src/game/game.ts`. */
export function defineGame<Rules>(rules: Rules): Rules {
  return rules;
}

/** Describes a model. `export default` the result from `src/game/models/<name>.model.ts`. */
export function defineModel<Model>(model: Model): Model {
  return model;
}

/** Describes a level. `export default` the result from `src/game/levels/<name>.level.ts`. */
export function defineLevel<Level>(level: Level): Level {
  return level;
}

/**
 * Connects a screen to its `<GameView>`. Pass the same starting `state` as the rules, so that the
 * screen has something to show before the game has loaded.
 */
export function useGame<State>(initial: State) {
  const [state, setState] = useState<State>(initial);
  const [status, setStatus] = useState('loading');
  const [error, setError] = useState('');
  return {
    state,
    status,
    error,
    update: (event: {state: State; status: string; error: string}) => {
      setState(event.state);
      setStatus(event.status);
      setError(event.error);
    },
    send: (command: string, payload?: unknown) => Aether.host('game.send', {command, payload}),
    restart: () => Aether.host('game.restart', {}),
  };
}
