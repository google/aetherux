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

// @expect: AE2112
// @outcome: ok
// `aether_app_config.json` (next to `src/`) routes `/api/submit` to gRPC on
// web, so `<form action="/api/submit">` warns with AE2112 and drops `action`.
export default function App() {
  return (
    <Box id="root">
      <form
        id="f"
        action="/api/submit"
        onSubmit={() => serverAction('/api/submit', {})}>
        <Button id="submit" type="submit">
          Send
        </Button>
      </form>
    </Box>
  );
}
