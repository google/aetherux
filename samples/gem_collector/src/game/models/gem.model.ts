/**
 * @license
 * Copyright 2026 Google LLC
 * SPDX-License-Identifier: Apache-2.0
 */

import {defineModel} from '@aether/game';

export default defineModel(({THREE}) => {
  const root = new THREE.Mesh(
    new THREE.OctahedronGeometry(0.35),
    new THREE.MeshStandardMaterial({color: 0x22d3ee}),
  );
  root.geometry.translate(0, 0.5, 0);
  return {
    root,
    body: 'trigger',
    collider: {shape: 'sphere', radius: 0.5, offset: [0, 0.5, 0]},
  };
});
