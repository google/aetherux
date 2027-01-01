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

# `@aetherux/web`

Standalone `<aether-host>` Web Component for embedding compiled Aether surfaces
in any web app (plain HTML, React 19, Vue, Svelte, Angular, Lit) with
iframe sandbox isolation, `MessageChannel` RPC, auto-resizing, and typed events.
Zero runtime dependencies (`< 5 KiB` gzipped).

## Install

```bash
npm install @aetherux/web
```

## Embed a hosted route

```js
import '@aetherux/web/define';

const host = document.querySelector('aether-host');
host.data = { tier: 'enterprise' };
host.hostFunctions = {
  'checkout.submit': async (args) => {
    const res = await fetch('/api/checkout', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(args),
    });
    return res.json();
  },
};
host.addEventListener('aether-ready', (e) => console.log('ready', e.detail));
host.addEventListener('aether-complete', (e) => console.log('done', e.detail.result));
host.addEventListener('aether-error', (e) => console.error(e.detail));
```

```html
<aether-host
  server-url="https://sdui.example.com"
  route="/checkout-flow"
  trust="untrusted"
  auto-resize
></aether-host>
```

> **CORS for untrusted routes:** By default (`trust="untrusted"`), `<aether-host>`
> renders an opaque (`null`-origin) `sandbox="allow-scripts allow-forms"` iframe.
> Serve route scripts and `/_aether/scripts/routes/*.sandbox.js` with
> `Access-Control-Allow-Origin: *`.

## Embed inline / ephemeral HTML (`srcdoc`, untrusted only)

For LLM-generated UI streamed over SSE/WebSocket without persisting a URL on a
server, assign the JS-only `html` property:

```js
host.html = compiledSsrHtml; // renders via iframe.srcdoc (requires trust="untrusted")
```

Setting `html` with `trust="trusted"` throws (because `srcdoc` +
`allow-same-origin` would inherit the host page's origin).

## React 18 note

React 19+ binds custom element properties and events directly (`<aether-host>`
JSX types are included). On React 18, assign `data`, `html`, and
`hostFunctions` via a `ref` and attach event listeners with `addEventListener`.

## Guest bridge (`@aetherux/web/guest`)

Inside the embedded surface, load the guest bridge (`import { installAetherHostGuest } from '@aetherux/web/guest'`
or `<script src=".../guest.min.js">`) to complete the `MessageChannel`
handshake, report `ResizeObserver` height changes, and expose
`window.AetherHostBridge` (`invoke`, `complete`, `emit`, `error`, `getData`,
`onData`, `onEvent`).
