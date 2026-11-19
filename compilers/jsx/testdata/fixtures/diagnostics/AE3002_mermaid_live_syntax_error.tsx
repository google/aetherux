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

// @expect: AE3002
// `<MermaidLive>` validates static Mermaid diagram syntax at build time.
import {MermaidLive} from '@aether/mermaid-live';

/** Diagnostic fixture expecting AE3002 for invalid MermaidLive syntax. */
// tslint:disable-next-line:no-default-export
export default function App() {
  return <MermaidLive id="bad" code={'flowchar TD\n  A --> B'} />;
}
