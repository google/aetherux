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

// @outcome: ok
// @forbid: AE1058
// A call that is not `.map`, written as the child of a non-text parent,
// renders what it returns -- a text node bound to the call -- exactly as it
// would inside <Text>. It used to become an empty Box with no finding.
// `.map` is still a repeater.
export default function App() {
  const [items] = useState(['a', 'b']);
  const [name] = useState(' x ');
  return (
    <Box id="root">
      <Box id="b1">{name.trim()}</Box>
      <Box id="b2">{name.trim().toUpperCase()}</Box>
      <Box id="b3">
        {items.map((item) => (
          <Text>{item}</Text>
        ))}
      </Box>
      <Text id="t1">{name.trim()}</Text>
    </Box>
  );
}
