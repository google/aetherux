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

// An HTTP+JSON server-action backend with no dependencies (Node.js 18+).
//
//   node server.js [port]      # default 8081
//
// Routes (all POST, JSON body = the action's params):
//   /api/notes/add     {title}  -> state_delta appending to `notes`
//   /api/notes/clear   {}       -> state_delta replacing `notes` with []
//   /api/echo          {...}    -> the params themselves (stored under the
//                                  action's target key)
//
// Any non-2xx status runs the action's error path.

'use strict';

const http = require('http');

const ALLOWED_ORIGIN = process.env.ALLOWED_ORIGIN || '*';
const notes = [];

const routes = {
  '/api/notes/add': (params) => {
    const title = String(params.title || '').trim();
    if (!title) return [400, {error: 'title is required'}];
    const note = {id: `n${notes.length + 1}`, title};
    notes.push(note);
    return [
      200, {
        state_delta:
            {operations: [{op: 'add', state_path: 'notes', value: note}]}
      }
    ];
  },
  '/api/notes/clear': () => {
    notes.length = 0;
    return [
      200, {
        state_delta:
            {operations: [{op: 'replace', state_path: 'notes', value: []}]}
      }
    ];
  },
  '/api/echo': (params) => [200, params],
};

function send(res, status, body) {
  res.writeHead(status, {
    'Content-Type': 'application/json; charset=utf-8',
    'Access-Control-Allow-Origin': ALLOWED_ORIGIN,
    'Access-Control-Allow-Methods': 'POST',
    'Access-Control-Allow-Headers':
        'content-type, x-aether-rollback-id, x-aether-platform',
  });
  res.end(body === undefined ? '' : JSON.stringify(body));
}

const server = http.createServer((req, res) => {
  if (req.method === 'OPTIONS') return send(res, 204);
  const handler = routes[req.url.split('?')[0]];
  if (req.method !== 'POST' || !handler)
    return send(res, 404, {error: 'not found'});
  let raw = '';
  req.setEncoding('utf8');
  req.on('data', (chunk) => (raw += chunk));
  req.on('end', () => {
    let params;
    try {
      params = raw ? JSON.parse(raw) : {};
    } catch (_) {
      return send(res, 400, {error: 'body is not JSON'});
    }
    const [status, body] = handler(params || {});
    send(res, status, body);
  });
});

if (require.main === module) {
  const port = Number(process.argv[2] || process.env.PORT || 8081);
  server.listen(
      port, () => console.log(`HTTP+JSON actions on http://localhost:${port}`));
}

module.exports = {server};
