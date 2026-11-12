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

import Leaf from './Leaf';

export default function Mid({val, slot}) {
  const x = 'mid';
  const n = 5;
  return (
    <Box id="mid">
      <Leaf v={val} unit="px" />
      <Text id="mid_x">{x}</Text>
      {slot}
      <Text id="mid_n">{n * 2}</Text>
    </Box>
  );
}
