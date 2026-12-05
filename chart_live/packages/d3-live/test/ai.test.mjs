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

import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import test from 'node:test';
import {compile, drop} from '../dist/d3-live.min.mjs';
import {
  buildRequest,
  checkConstraints,
  chatClient,
  editCode,
  editMessages,
  extractCode,
  installChartAI,
  parseResponse,
  runVoiceTool,
  selectByText,
} from '../dist/d3-live-ai.min.mjs';

const fixtureUrl = new URL('../../../crates/chart-ai/testdata/select_cases.json', import.meta.url);

test('talk-to-select matches the Rust core on every shared case', () => {
  const fixture = JSON.parse(readFileSync(fixtureUrl, 'utf8'));
  for (const c of fixture.cases) {
    const r = selectByText(fixture.picks[c.set], c.query);
    assert.deepEqual(r.ids, c.ids, c.query);
    assert.equal(r.mode, c.mode, c.query);
  }
});

test('builds and parses each provider wire format', () => {
  const msgs = [
    {role: 'system', content: 'be brief'},
    {role: 'user', content: [{text: 'hi'}, {image: {mime: 'image/png', base64: 'AAAA'}}]},
  ];
  const o = JSON.parse(buildRequest({model: 'm', apiKey: 'k'}, msgs).body);
  assert.equal(o.messages[1].content[1].image_url.url, 'data:image/png;base64,AAAA');
  const g = buildRequest({api: 'gemini-native', model: 'gm', apiKey: 'k'}, msgs);
  assert.match(g.url, /models\/gm:generateContent$/);
  assert.equal(JSON.parse(g.body).systemInstruction.parts[0].text, 'be brief');
  assert.equal(g.headers['x-goog-api-key'], 'k');
  const a = JSON.parse(buildRequest({api: 'anthropic', model: 'c'}, msgs).body);
  assert.equal(a.system, 'be brief');
  assert.equal(parseResponse('openai', '{"choices":[{"message":{"content":"ok"}}]}'), 'ok');
  assert.equal(parseResponse('anthropic', '{"content":[{"text":"ok"}]}'), 'ok');
  assert.throws(() => parseResponse('openai', '{"error":{"message":"quota"}}'), /quota/);
});

test('chatClient posts through a custom fetch', async () => {
  let seen;
  const chat = chatClient({
    model: 'm',
    endpoint: 'https://x.test/v1',
    fetch: async (url, init) => {
      seen = {url, body: JSON.parse(init.body)};
      return new Response('{"choices":[{"message":{"content":"pong"}}]}', {status: 200});
    },
  });
  assert.equal(await chat([{role: 'user', content: 'ping'}]), 'pong');
  assert.equal(seen.url, 'https://x.test/v1');
  assert.equal(seen.body.messages[0].content, 'ping');
});

const BARS = `svg.selectAll("rect").data(data, d => d.k).join("rect")
  .attr("id", d => "bar-" + d.k).attr("x", (d, i) => 20 + i * 60).attr("y", d => 100 - d.v)
  .attr("width", 40).attr("height", d => d.v).attr("fill", theme.accent);`;
const DATA = [{k: 'Q1', v: 40}, {k: 'Q2', v: 90}, {k: 'Q3', v: 65}];

function validate(code) {
  const res = compile({sceneId: 'probe', code, data: DATA, includeSvg: true});
  drop('probe');
  return {ok: res.ok, diagnostics: res.diagnostics, pickIds: res.scene?.picks.map((p) => p.id) ?? []};
}

test('prompts carry selection and data; edit repairs then applies', async () => {
  const m = editMessages({code: BARS, instruction: 'orange', data: DATA, selection: [{id: 'bar-Q2', kind: 'mark', datum: {k: 'Q2', v: 90}}]});
  assert.match(m[1].content, /mark `bar-Q2` datum \{"k":"Q2","v":90\}/);
  assert.match(m[1].content, /fields k: string, v: number/);
  assert.equal(extractCode('```javascript\nsvg.append("g");\n```\nDone.'), 'svg.append("g");\n');

  const replies = ['```js\nbroken(\n```', '```js\n' + BARS.replace('theme.accent', 'd => d.k === "Q2" ? theme.palette[1] : theme.accent') + '\n```\nHighlighted Q2.'];
  const prompts = [];
  const r = await editCode({
    chat: async (msgs) => {
      prompts.push(msgs.at(-1).content);
      return replies.shift();
    },
    validate,
    code: BARS,
    instruction: 'make this orange',
    data: DATA,
    constraints: {preservePicks: ['bar-Q2']},
  });
  assert.equal(r.applied, true, JSON.stringify(r));
  assert.equal(r.attempts, 2);
  assert.equal(r.summary, 'Highlighted Q2.');
  assert.match(prompts[1], /DL101/);
  assert.deepEqual(checkConstraints({preservePicks: ['x']}, {ok: true, diagnostics: [], pickIds: []}, {ok: true, diagnostics: [], pickIds: []}), ['These mark ids must still exist: x.']);
});

test('installChartAI selects, edits, undoes, redoes and stages on a host', async () => {
  const host = new EventTarget();
  let selected = [];
  Object.defineProperties(host, Object.getOwnPropertyDescriptors({
    code: BARS,
    data: DATA,
    state: {},
    get picks() {
      return compile({sceneId: 'host', code: this.code, data: DATA}).scene.picks;
    },
    get selectedMarks() {
      return selected;
    },
    setSelection(ids, opts) {
      selected = opts?.mode === 'add' ? [...selected, ...ids] : ids.slice();
      return selected;
    },
    validateCode: validate,
  }));
  const edited = BARS.replace('theme.accent', 'theme.palette[2]');
  const replies = ['```js\n' + edited + '\n```\nRecolored.', '```js\n' + BARS + '\n```\nBack.'];
  const ai = installChartAI(host, {chat: async () => replies.shift()});
  const sel = await host.selectByText('the highest bar');
  assert.deepEqual(sel.ids, ['bar-Q2']);
  assert.deepEqual(selected, ['bar-Q2']);
  const r = await host.editChart('recolor');
  assert.equal(r.applied, true);
  assert.equal(host.code, edited + '\n');
  assert.equal(ai.canUndo, true);
  assert.equal(host.undoEdit(), true);
  assert.equal(host.code, BARS);
  assert.equal(host.redoEdit(), true);
  assert.equal(host.code, edited + '\n');
  const staged = await host.editChart('back', {dryRun: true});
  assert.equal(staged.applied, true);
  assert.equal(host.code, edited + '\n', 'dry run leaves the chart alone');
  assert.equal(host.acceptEdit(), true);
  assert.equal(host.code, BARS + '\n');
  const described = await runVoiceTool(host, 'describe_selection', {});
  assert.equal(described.selection[0].datum.v, 90);
});
