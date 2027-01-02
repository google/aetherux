/**
 * @license
 * Copyright 2026 Google LLC
 * SPDX-License-Identifier: Apache-2.0
 */

import {defineModel} from '@aether/game';

export default defineModel(({THREE}) => {
  const root = new THREE.Mesh(
    new THREE.BoxGeometry(1, 1, 1),
    new THREE.MeshStandardMaterial({color: 0x64748b}),
  );
  root.geometry.translate(0, 0.5, 0);
  return {
    root,
    body: 'static',
    collider: {shape: 'box', size: [1, 1, 1]},
  };
});
