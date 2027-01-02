/**
 * @license
 * Copyright 2026 Google LLC
 * SPDX-License-Identifier: Apache-2.0
 */

import {defineLevel} from '@aether/game';

export default defineLevel(({THREE, prefab}) => {
  const root = new THREE.Group();

  const ground = new THREE.Mesh(
    new THREE.BoxGeometry(20, 1, 20),
    new THREE.MeshStandardMaterial({color: 0x86a873}),
  );
  ground.name = 'ground';
  ground.position.y = -0.5;
  ground.userData.xr = {collider: true};
  root.add(ground);

  root.add(prefab('hero'));

  const ledge = prefab('platform');
  ledge.name = 'ledge';
  ledge.scale.set(3, 0.9, 3);
  ledge.position.set(0, 0, -4);
  root.add(ledge);

  const gem = prefab('gem');
  gem.position.set(0, 0.9, -4);
  root.add(gem);

  return {root, background: '#9fd3ff'};
});
