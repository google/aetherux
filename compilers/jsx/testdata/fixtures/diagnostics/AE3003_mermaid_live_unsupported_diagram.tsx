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

// @expect: AE3003
// Unsupported Mermaid diagram families warn with AE3003 and fall back to source text.
import {MermaidLive} from '@aether/mermaid-live';

/** Diagnostic fixture expecting AE3003 for unsupported Mermaid diagram type. */
// tslint:disable-next-line:no-default-export
export default function App() {
  return <MermaidLive id="gantt" code={'gantt\n  title Roadmap'} />;
}
