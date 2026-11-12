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


export default function LazyFeedItem(props: any) {
  return (
    <div
      style={{
        padding: 16,
        backgroundColor: 'var(--color-primary-subtle)',
        borderRadius: 12,
        border: '2px solid var(--color-primary)',
        gap: 8,
      }}>
      <VStack style={{gap: 6}}>
        <HStack style={{gap: 8, alignItems: 'center'}}>
          <div
            style={{
              padding: '2px 6px',
              backgroundColor: 'var(--color-primary)',
              borderRadius: 4,
              fontSize: 'var(--text-xs)',
              fontWeight: 'bold',
              color: 'var(--color-on-primary)',
            }}>
            Lazy loaded
          </div>
          <span
            style={{
              fontSize: 'var(--text-xs)',
              color: 'var(--color-primary)',
            }}>
            Featured subcomponent stream
          </span>
        </HStack>

        <h3 style={{
            fontSize: 'var(--text-base)',
            fontWeight: 'bold',
            color: 'var(--color-primary)',
          }}>Dynamic viewport component activated</h3>
        <p
          style={{fontSize: 'var(--text-xs)', color: 'var(--color-primary)', margin: 0}}>
          The application streamed and mounted this component bundle dynamically when you scrolled to the bottom of the feed.
        </p>
      </VStack>
    </div>
  );
}
