/**
 * @license
 * Copyright 2026 Google LLC
 * SPDX-License-Identifier: Apache-2.0
 */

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
      {game.status === 'lost' && (
        <div style={{position: 'absolute', bottom: 200, left: 24, right: 24, alignItems: 'center'}}>
          <p style={{color: '#fff', fontSize: 40}}>You fell!</p>
          <button onClick={game.restart}>Try again</button>
        </div>
      )}
      {game.status === 'error' && (
        <p style={{position: 'absolute', bottom: 24, left: 24, color: '#f00'}}>{game.error}</p>
      )}
    </div>
  );
}
