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

// @expect: AE1090
// @outcome: ok
// A child component rendered inside a `.map` repeater declares `useState`: because components are inlined at compile time into one repeater template, all rows share one call-site state key (`AccordionRow_0__open`).
function AccordionRow({title}) {
  const [open, setOpen] = useState(false);
  return (
    <Box>
      <Button onTap={() => setOpen(!open)}>{title}</Button>
      {open && <Text>Details</Text>}
    </Box>
  );
}

export default function App() {
  const [items] = useState([{id: '1', title: 'Row 1'}]);
  return (
    <Box id="root">
      {items.map((item) => (
        <AccordionRow title={item.title} />
      ))}
    </Box>
  );
}
