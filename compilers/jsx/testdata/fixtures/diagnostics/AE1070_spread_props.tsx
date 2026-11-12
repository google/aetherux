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

// @expect: AE1070
// @outcome: ok
// A spread of a state value on a component, and `...rest` in the component's props pattern: neither has properties the compiler can bind by name, so both are reported rather than dropped.
function Card({title, ...rest}) {
  return (
    <Box id="card">
      <Text id="t">{title}</Text>
    </Box>
  );
}

export default function App() {
  const [item] = useState({title: 'x'});
  return (
    <Box id="root">
      <Card {...item} />
    </Box>
  );
}
