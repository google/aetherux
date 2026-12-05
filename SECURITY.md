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

## Report a vulnerability

Report security vulnerabilities at https://g.co/vulnz. Don't open a public
GitHub issue, discussion, or pull request for a suspected vulnerability.

We use https://g.co/vulnz for intake and triage. For valid issues, we coordinate
the fix and disclosure on GitHub, including GitHub Security Advisories when
appropriate. The Google Security Team processes reports within a day and
responds within a week, depending on severity.

Eligibility for the
[Google Open Source Software Vulnerability Rewards Program](https://bughunters.google.com/open-source-security)
is determined by the
[program rules](https://bughunters.google.com/about/rules/open-source/google-open-source-software-vulnerability-reward-program-rules).

## Supported versions

We fix security issues in the latest release and on `main`. Upgrade to the
newest release before reporting, and include the version (`aether --version` or
the `@aetherux/mcp` package version) in your report.

## Scope

These components are designed to run untrusted, AI-generated input and are in
scope:

*   **Compilers and tools** (`compilers/`, `tools/`, `@aetherux/mcp`): parsing,
    validating, rendering, fitting, and fixing `.kt`, `.swift`, `.tsx`, `.dart`,
    `.md`, and `.a2ui` sources.
*   **The untrusted capability sandbox** (`AetherHost`, `<aether-host>`):
    isolation of `sandbox.*` state, blocked host credentials, endpoint
    allowlists, and the Boa script sandbox in `core/`.
*   **The server** (`server/`): request handling, SSE streams, and server
    actions.

Issues that require a malicious app developer (rather than malicious content
rendered by an honest app) are generally out of scope.
