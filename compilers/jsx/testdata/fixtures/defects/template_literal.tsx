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
export default function App() {
  const [count, setCount] = useState(5);
  const [a, setA] = useState(1);
  const [b, setB] = useState(2);
  return (
    <Box id="root">
      <Text id="t1">{`${count}`}</Text>
      <Text id="t2">{`${a}${b}`}</Text>
      <Text id="t3">{`${count}` === '5' ? 'yes' : 'no'}</Text>
      <Text id="t4">{`${count} items`}</Text>
      <Text id="t5">{`${a}/${b}`}</Text>
    </Box>
  );
}
