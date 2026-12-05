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
// @forbid: AE1069
// @forbid: AE1059
export default function App() {
  const [label, setLabel] = useState('[1,2]');
  const [note, setNote] = useState('{}');
  const [nested, setNested] = useState('{"a":[1]}');
  const [bracket, setBracket] = useState('[not json');
  const [prose, setProse] = useState('a [b] c');
  const [plan, setPlan] = useState('{\n  "kind": "plan2d",\n  "walls": []\n}');
  const [recent] = useSession('["a","b"]');
  return (
    <Box id="root">
      <Text id="t1">{label}</Text>
      <Text id="t2">{note}</Text>
      <Text id="t3">{nested}</Text>
      <Text id="t4">{bracket}</Text>
      <Text id="t5">{prose}</Text>
      <textarea
        id="editor"
        value={plan}
        onChange={(e) => setPlan(e.target.value)}
      />
      <Text id="t6">{recent}</Text>
    </Box>
  );
}
