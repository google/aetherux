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

// @expect: AE1077
// @outcome: ok
// A `className` given a `StyleSheet.create` entry. The entry is a set of style properties, so there is no class name in it to put in `class_selectors` -- unlike a list that depends on state, which is carried as `class_expr`. The fix is `style={styles.card}`.
const styles = StyleSheet.create({
  card: {padding: 8},
});

export default function App() {
  return (
    <Box id="root">
      <Box className={styles.card}>Ada</Box>
    </Box>
  );
}
