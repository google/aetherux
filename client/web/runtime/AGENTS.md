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

# Agent instructions for `client/web/runtime`

- **Do not add code to the kernel** (`src/aether.ts`, `src/attr_spec.ts`,
  `src/constants.ts` beyond new constants) or to `src/plugins/range_patching.ts`
  to implement a feature. Put it in the plugin that owns the feature, using the
  hooks in [README.md, "Where code goes"](README.md#where-code-goes): a claimed
  comment tag, `hydrate`, a slot in `Aether._slotRegistry`, or an
  `Aether.attributeHandlers` entry.
- **Do not add imports** to those files. The kernel imports only
  `./attr_spec` and `./constants`; `attr_spec` imports only `./constants`.
-   `test_web_runtime_kernel_footprint`
    (`tools/testing/run_web_runtime_test.py`) fails on a new import or on code
    lines over a file's ceiling. Do not raise a ceiling to make it pass; move
    the code. If a kernel change is truly needed by every plugin, ask the user
    first and state the reason in the commit message.
- A new constant goes in both `src/constants.ts` and
  `common/src/constants.rs` (the SSR's copy), with the same value.
