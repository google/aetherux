/**
 * @license
 * Copyright 2026 Google LLC
 * SPDX-License-Identifier: Apache-2.0
 */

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
