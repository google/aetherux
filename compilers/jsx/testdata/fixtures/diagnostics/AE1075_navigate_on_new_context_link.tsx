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

// @expect: AE1075
// @outcome: ok
// A link that opens in a new context whose click handler also navigates: the clients honour `target="_blank"` only on the typed link path, which the handler's Navigate pre-empts, so the finding asks for one or the other.
export default function App() {
  const router = useRouter();
  return (
    <Box id="root">
      <a
        id="docs"
        href="/docs"
        target="_blank"
        rel="noreferrer"
        onClick={() => router.push('/elsewhere')}>
        Docs
      </a>
    </Box>
  );
}
