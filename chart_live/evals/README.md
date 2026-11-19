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

# Evals

A prompt set for models that write Mermaid for Mermaid-Live, scored by the
compiler itself.

-   [`prompts.jsonl`](prompts.jsonl): 12 requests across the 7 families, each
    with the expected kind and the nodes it must have.
-   [`reference.jsonl`](reference.jsonl): a reference answer for each.
-   [`score.mjs`](score.mjs): scores a file of answers (`{"id", "output"}` per
    line, `output` being the model's whole reply): compile rate, kind, required
    nodes and warnings.

```bash
(cd packages/mermaid-live && npm install && npm run build)
node evals/score.mjs evals/reference.jsonl   # 12 answers: compiled 100%, passed 100%
node evals/score.mjs my-model-answers.jsonl
```

To collect answers, send each prompt with the system prompt from
`MermaidAIEditor.SYSTEM_PROMPT` (Kotlin) or `MermaidAIEditor.systemPrompt`
(Swift) and save the replies. A repair round is measured the same way: send the
diagnostics back once and score the second reply.
