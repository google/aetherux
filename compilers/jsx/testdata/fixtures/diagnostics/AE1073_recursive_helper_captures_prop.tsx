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

// @expect: AE1073
// @outcome: ok
// `countdown` reads the prop `from` and calls itself. A helper that reads its component's props or constants is written out, with the instance's values, where it is called; a recursive one would have to be written out inside itself without end. The finding says to move it to the top level and pass `from` as a parameter.
function Countdown({from}) {
  const countdown = (n) => (n <= 0 ? 'go' : n + ' ' + countdown(n - 1) + from);
  return (
    <Button id="count" onTap={() => alert(countdown(from))}>
      <Text>{from}</Text>
    </Button>
  );
}

export default function App() {
  return (
    <Box id="root">
      <Countdown from={3} />
    </Box>
  );
}
