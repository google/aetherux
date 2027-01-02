/**
 * @license
 * Copyright 2026 Google LLC
 * SPDX-License-Identifier: Apache-2.0
 */

// Plays the skill's game in Chrome, in an app built for the web.
//
//   node web_play.mjs http://localhost:8080/index [folder for pictures]
//
// Checks that keys move the player, that pausing stops time, that the screen follows the game, and
// that the same steps end with the same hash as `aether gym`, when GYM_HASH is set.

import {spawn} from 'node:child_process';
import {mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';

const [, , address, pictures] = process.argv;
const profile = mkdtempSync(join(tmpdir(), 'web-play-'));
const chrome = spawn(process.env.CHROME || 'google-chrome', [
  '--headless=new', '--no-sandbox', '--remote-debugging-port=0', `--user-data-dir=${profile}`,
  // Otherwise every page load waits for the desktop's keyring, which may be locked.
  '--password-store=basic',
  '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--window-size=390,844', 'about:blank',
]);
const browser = await new Promise((resolve, reject) => {
  let said = '';
  chrome.stderr.on('data', (data) => {
    said += data;
    const found = /DevTools listening on (\S+)/.exec(said);
    if (found) resolve(found[1]);
  });
  chrome.on('exit', () => reject(new Error(said)));
});

const pages = await (await fetch(`http://${new URL(browser).host}/json`)).json();
const socket = new WebSocket(pages.find((page) => page.type === 'page').webSocketDebuggerUrl);
await new Promise((resolve) => (socket.onopen = resolve));
const waiting = new Map();
let sent = 0;
socket.onmessage = ({data}) => {
  const message = JSON.parse(data);
  if (message.method === 'Runtime.exceptionThrown') {
    const {exceptionDetails: d} = message.params;
    console.error('page error:', d.exception?.description || d.text);
  }
  if (message.method === 'Log.entryAdded' && message.params.entry.level === 'error') {
    console.error('page log:', message.params.entry.text, message.params.entry.url || '');
  }
  const reply = typeof message.id === 'number' ? waiting.get(message.id) : null;
  if (typeof reply === 'function') reply(message);
  waiting.delete(message.id);
};
const send = (method, params = {}) => new Promise((resolve, reject) => {
  waiting.set(++sent, ({result, error}) => (error ? reject(new Error(error.message)) : resolve(result)));
  socket.send(JSON.stringify({id: sent, method, params}));
});
const run = async (expression) => {
  const {result, exceptionDetails} =
      await send('Runtime.evaluate', {expression, awaitPromise: true, returnByValue: true});
  if (exceptionDetails) throw new Error(exceptionDetails.exception?.description || exceptionDetails.text);
  return result.value;
};
const until = async (what, expression, seconds = 30) => {
  for (const end = Date.now() + seconds * 1000; Date.now() < end;) {
    if (await run(expression)) return;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error(`${what} never happened; the game says ${await run(`JSON.stringify({status: ${VIEW}?.status, error: ${VIEW}?.error, state: ${VIEW}?.state, text: document.body.innerText})`)}`);
};
const picture = async (name) => {
  if (!pictures) return;
  const {data} = await send('Page.captureScreenshot');
  writeFileSync(join(pictures, name), Buffer.from(data, 'base64'));
};
const key = (code, down) => run(`window.dispatchEvent(new KeyboardEvent('${down ? 'keydown' : 'keyup'}', {code: '${code}'}))`);
const expect = (what, right) => {
  if (!right) throw new Error(`failed: ${what}`);
  console.log(`ok: ${what}`);
};
const VIEW = "document.querySelector('ae-game-view')";
const gym = async (request) => JSON.parse(await run(`${VIEW}.call('gym', ${JSON.stringify(JSON.stringify(request))})`));

let failed = null;
try {
  await send('Runtime.enable');
  await send('Log.enable');
  await send('Page.enable');
  await send('Emulation.setDeviceMetricsOverride', {width: 390, height: 844, deviceScaleFactor: 2, mobile: true});
  await send('Page.navigate', {url: address});
  await until('playing', `${VIEW}?.status === 'playing'`);
  await until('the count', "document.body.innerText.includes('Gems: 0')");
  await picture('start.png');

  // However long it takes: a slow computer plays the game more slowly. The player is somewhere once
  // the first tick has run, which can be after the game says that it's playing.
  await until('the first tick', `${VIEW}.call('gym', '{"do": "inspect"}').then((text) => JSON.parse(text).tick > 0)`);
  const from = (await gym({do: 'inspect'})).player.at;
  let to = from;
  await key('KeyD', true);
  for (const end = Date.now() + 30000; to[0] <= from[0] + 0.2 && Date.now() < end;) {
    await new Promise((resolve) => setTimeout(resolve, 100));
    to = (await gym({do: 'inspect'})).player.at;
  }
  await key('KeyD', false);
  expect(`D moves the player right, from ${from[0]} to ${to[0]} m`, to[0] > from[0] + 0.2);

  await run(`${VIEW}.setAttribute('paused', 'true')`);
  await new Promise((resolve) => setTimeout(resolve, 300));
  const before = (await gym({do: 'inspect'})).tick;
  await new Promise((resolve) => setTimeout(resolve, 500));
  const after = (await gym({do: 'inspect'})).tick;
  expect('pausing stops time', before === after);

  // While paused, only these steps run, so they can be compared with the gym.
  await gym({do: 'reset'});
  const end = await gym({do: 'step', toward: 'gem', jump: true, ticks: 600});
  expect(`the gem can be collected (${end.status}, hash ${end.hash})`, end.status === 'won');
  if (process.env.GYM_HASH) expect('the gym got the same result', end.hash === process.env.GYM_HASH);
  await run(`${VIEW}.setAttribute('paused', 'false')`);
  await until('the win on screen', "/You win/.test(document.body.innerText) && /Gems: 1/.test(document.body.innerText)");
  await picture('won.png');

  await run("[...document.querySelectorAll('button')].find((b) => /again/i.test(b.innerText)).click()");
  await until('a new game', `${VIEW}.status === 'playing' && /Gems: 0/.test(document.body.innerText)`);
  console.log('ok: the button starts a new game');
} catch (error) {
  failed = error;
  console.error(`failed: ${error.message}`);
  await picture('failed.png').catch(() => {});
}
chrome.kill();
await new Promise((resolve) => chrome.on('exit', resolve));
try {
  // Chrome's other processes may still be writing for a moment.
  rmSync(profile, {recursive: true, force: true, maxRetries: 10, retryDelay: 200});
} catch {
  // It's in the temporary folder anyway.
}
process.exit(failed ? 1 : 0);
