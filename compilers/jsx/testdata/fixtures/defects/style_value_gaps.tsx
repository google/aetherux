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

// @expect: AE1067 AE1068
// @forbid: AE1048 AE1049
// @outcome: ok
// Stage 1.15. A typed style key given a value its field cannot carry is
// `warning[AE1067]`: nothing is written to the field, web renders the
// declaration from css_passthrough, Android and iOS ignore it. A value the
// field carries only as a stand-in is `warning[AE1068]`, naming what mobile
// does not get. Neither is silent, neither defaults the field, and neither
// becomes a component prop. The exact forms next to them (`auto` margins,
// `direction: rtl` as the writing direction, `column-reverse` as typed
// `flex_reverse`, `calc()` over literal lengths, a `var()` with a fallback
// inside a shorthand) lower without a word.
export default function App() {
  return (
    <Box id="root">
      <Box id="centred" style={{margin: '0 auto', width: 320}}>
        <Text id="c1">centred on every platform</Text>
      </Box>
      <Text id="pushed" style={{marginBottom: 'auto'}}>
        pushed down on every platform
      </Text>
      <Text id="fit" style={{width: 'fit-content', fontFamily: 'inherit'}}>
        fits its text on web only
      </Text>
      <Box id="rtl" style={{direction: 'rtl'}}>
        <Text id="r1">right to left</Text>
      </Box>
      <Box id="reversed" style={{flexDirection: 'column-reverse'}}>
        <Text id="v1">bottom first on every platform</Text>
      </Box>
      <Box
        id="scaled"
        style={{
          width: 'calc(941px * 0.62)',
          height: 'calc(100vh - var(--header-height))',
        }}>
        <Text id="s1">scaled</Text>
      </Box>
      <Box
        id="clamped"
        style={{
          padding: '0 var(--space-2, 8px)',
          fontSize: 'clamp(1rem, 2vw, 3rem)',
        }}>
        <Text id="k1">clamped</Text>
      </Box>
    </Box>
  );
}
