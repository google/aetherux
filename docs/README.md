<!--
  Copyright 2026 Google LLC

  Licensed under the Apache License, Version 2.0 (the "License");
  you may not use this file except in compliance with the License.
  You may obtain a copy of the License at

      http://www.apache.org/licenses/LICENSE-2.0

  Unless required by applicable law or agreed to in writing, software
  distributed under the License is distributed on an "AS IS" BASIS,
  WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
  See the License for the specific language governing permissions and
  limitations under the License.
-->

<!-- disableFinding(LINK_RELATIVE_G3DOC) -->

# Aether documentation

Aether's developer documentation lives in
[`apps/aetherux/src/docs/`](../apps/aetherux/src/docs/) and is published at
[aetherux.dev/docs](https://aetherux.dev/docs).

*   **[Developer guides](../apps/aetherux/src/docs/index.md)**: Overview,
    headless MCP verification, host embedding guides, standalone multiplatform
    app guides, and API reference.
*   **[Local interactive portal](../apps/aetherux/src/docs/multiplatform_apps.md)**:
    Run `aether dev` and open `http://localhost:8080/_aether/docs` (or select
    **Documentation** in Aether Studio).
*   **[LLM codegen architecture](llm_codegen_plan.md)**: Background design
    notes for prompt-to-UI, design-to-code, and A2UI streaming workflows.
*   **[Package script benchmarks](package_script_benchmarks.md)**: Benchmarks
    for running native-view package JavaScript inside Aether's Boa runtime.
*   **[Known limitations](known_limitations.md)**: Behavior Aether knowingly
    leaves open, why, and the workaround. Add an entry when a PR leaves a gap;
    delete it when a PR fixes one.
