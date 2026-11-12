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

// @valid-js
// @outcome: ok
// @expect: AE1047
// @forbid: AE2102 AE2106
// Components bound with mutable `let` or `var` inside another component cannot
// be statically inlined, yet are still components: neither is hoisted into the
// module (their JSX would break it) and each tag says what to write instead.
export default function App() {
  let Chip = ({label}) => <Text id="chip">{label}</Text>;
  var Row = function ({n}) {
    return <Text id="row">{n}</Text>;
  };
  const [count, setCount] = useState(0);
  return (
    <Box id="root">
      <Chip label="x" />
      <Row n={count} />
      <Button id="b" onTap={() => setCount(count + 1)}>
        +
      </Button>
    </Box>
  );
}
