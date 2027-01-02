/**
 * @license
 * Copyright 2026 Google LLC
 * SPDX-License-Identifier: Apache-2.0
 */

import {defineModel} from '@aether/game';

export default defineModel(({THREE}) => {
  const root = new THREE.Group();
  const body = new THREE.Mesh(
    new THREE.CapsuleGeometry(0.35, 0.8, 6, 12),
    new THREE.MeshStandardMaterial({color: 0xf97316}),
  );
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
