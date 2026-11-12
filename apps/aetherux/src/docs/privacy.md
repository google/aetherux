---
# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
title: "Privacy Notice"
sidebar_title: "Privacy"
layout: "default"
---

AetherUX is an open-source multi-platform UI framework and developer tool: it
runs bundled interactive lessons and opens applications that developers are
building from their own development servers. It has no user accounts and no
analytics or telemetry, and it does not collect, sell, or share personal data.

> **Note:** AetherUX is an open-source project licensed under the Apache License
> 2.0. It is not an officially supported Google product.

## What stays on your device

By default, the AetherUX application runs bundled interactive lessons and
documentation locally on your device.

When you use AetherUX as a developer host to preview applications, the app
stores the following information locally on your device only:

*   Recent development server URLs that you opened via QR code or manual entry.
*   Whether each origin was opened in trusted or sandboxed mode.
*   Per-origin device permission grants that you approved.
*   Local application state saved by each opened origin.

Selecting **Forget opened apps** in the developer menu, or uninstalling
AetherUX, deletes all locally stored origin data.

## What is sent, and where

When you open an application by scanning a QR code or entering a server URL,
AetherUX connects directly to that development server address and to any network
endpoints that application itself calls.

*   Those servers belong to the developer of the application you chose to open,
    not to AetherUX. An application opened in developer mode may send
    diagnostics, such as errors and logs, to its own development server.
*   Each opened application origin gets its own isolated storage and its own
    cookies. It cannot read AetherUX's data or another origin's data.

## Camera, clipboard, and location

*   **Camera**: AetherUX uses the camera on your device to scan developer QR
    codes and to run user-initiated camera preview lessons. Camera frames used
    for QR code scanning are processed on-device and are not sent anywhere.
*   **Per-origin consent**: Any application you open asks you before it uses the
    camera, reads the clipboard, or requests your location, and you can decline
    or revoke access at any time.

## Links on `aetherux.dev`

*   A link such as `https://aetherux.dev/open#...` carries a development
    server's address after the `#` fragment, which your browser does not send to
    `aetherux.dev`.
*   The `aetherux.dev` pages load nothing from third-party sites and run no
    analytics. Like any static website, its host (GitHub Pages) may keep
    standard web server logs, such as IP addresses.

## Questions

Open an issue at
[github.com/google/aetherux](https://github.com/google/aetherux/issues).
