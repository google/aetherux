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

// Cross-dialect gestures fixture (gestures_parity_test.rs): a snapping, rubber-banded pager
// that also pinches.
export default function Gestures() {
  const [offsetX, setOffsetX] = useState(0);
  const [scale, setScale] = useState(1);
  const [page, setPage] = useState(0);
  return (
    <Box
      onDrag={(dx: number) => setOffsetX(dx)}
      onPinch={(s: number) => setScale(s)}
      minScale={0.5}
      maxScale={4}
      dragBounds={{ minX: -600, maxX: 0, behavior: 'rubberBand' }}
      snapPointsX={[0, -300, -600]}
      snapIndexKey="page"
      style={{ transform: `translateX(${offsetX}px) scale(${scale})` }}
    >
      <Text>Pager {page}</Text>
    </Box>
  );
}
