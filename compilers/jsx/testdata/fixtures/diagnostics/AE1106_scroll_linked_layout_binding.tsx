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

// @expect: AE1106
// The header's height follows the scroll offset: a layout property, which would relayout the
// screen on every scrolled frame. Only opacity, transform and colors may follow it.
/** A header that shrinks by changing its height as the feed scrolls. */
export default function App() {
  const y = useScrollOffset('feed');
  return (
    <VStack>
      <Box style={{ height: 200 - y }}>
        <Text>Header</Text>
      </Box>
      <ScrollView id="feed">
        <Text>Row</Text>
      </ScrollView>
    </VStack>
  );
}
