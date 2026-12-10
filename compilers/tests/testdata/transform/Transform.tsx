// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

// Cross-dialect pinch / rotate fixture (transform_parity_test.rs): a photo that zooms within
// [0.5, 4] and rotates within [-45, 45] degrees, and counts finished pinches.
export default function PhotoViewer() {
  const [scale, setScale] = useState(1);
  const [angle, setAngle] = useState(0);
  const [ends, setEnds] = useState(0);
  return (
    <Box
      onPinch={(s: number) => setScale(s)}
      onRotate={(deg: number) => setAngle(deg)}
      minScale={0.5}
      maxScale={4}
      minRotation={-45}
      maxRotation={45}
      onPinchEnd={() => setEnds(ends + 1)}
      style={{ transform: `scale(${scale}) rotate(${angle}deg)` }}
    >
      <Text>Photo {ends}</Text>
    </Box>
  );
}
