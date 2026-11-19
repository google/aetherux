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

# Security Policy

## Reporting security vulnerabilities

Please use https://g.co/vulnz to report security vulnerabilities.

We use https://g.co/vulnz for intake and triage. For valid issues we will
coordinate fixes and disclosure on GitHub (including using GitHub Security
Advisories when necessary).

The Google Security Team will process your report within a day, and respond
within a week (depending on the severity of the report).

## Design

Mermaid-Live is built to render diagrams from untrusted sources (users, models)
safely:

-   **No code runs.** Mermaid is a text language; nothing in a diagram is
    executed. `click` callbacks are names the host chooses to handle.
-   **Nothing is fetched or opened.** There are no images, fonts or links;
    `click ... href` is dropped (`ML302`).
-   **Bounded work.** Input over the limits (64 KiB, 2,000 statements, 500
    nodes, 1,000 edges, 64 levels of nesting) is refused before layout
    (`ML2xx`).
-   **Memory safety.** The compiler and the scene are `#![forbid(unsafe_code)]`
    with no dependencies. The FFI's `unsafe` is limited to reading the caller's
    buffers, and every entry point catches panics, returning null (or throwing
    on the JVM) instead of aborting the host.
-   **Inert output.** SVG output has no scripts, event handlers, external
    references or `foreignObject`; every attribute value is escaped.
