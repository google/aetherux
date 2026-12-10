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

// Cross-dialect scroll-link fixture (scroll_link_parity_test.rs): a header that fades as the
// feed below it scrolls.
export default function ScrollLink() {
  const offset = useScrollOffset('feed');
  return (
    <VStack>
      <Text style={{ opacity: 1 - offset / 200 }}>Header</Text>
      <ScrollView id="feed">
        <Text>Row 1</Text>
        <Text>Row 2</Text>
      </ScrollView>
    </VStack>
  );
}
