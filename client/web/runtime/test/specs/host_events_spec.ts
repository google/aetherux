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
import {installHostEvents} from '../../src/plugins/host_events';

/** A window with only what the plugin touches; `settle` runs its tasks. */
function fakeWindow(options: {trusted?: boolean; early?: unknown[]} = {}) {
  const tasks: Array<() => void> = [];
  const handlers: Record<string, Array<() => void>> = {};
  const win: any = {
    Aether: {isCurrentRouteTrusted: () => win.trusted},
    trusted: options.trusted ?? true,
    setTimeout: (fn: () => void) => tasks.push(fn),
    addEventListener: (name: string, fn: () => void) =>
      (handlers[name] ??= []).push(fn),
    __ae_host_events: options.early,
  };
  installHostEvents(win);
  const fire = (name: string) => handlers[name].forEach((fn) => fn());
  return {
    win,
    Aether: win.Aether,
    settle: () => {
      while (tasks.length) tasks.shift()!();
    },
    /** Loads a route, whose `script` runs before the navigation completes. */
    go: (script = () => {}) => {
      fire('aether:navigation');
      script();
      fire('aether:navigation-complete');
    },
    /** Moves within the page: a hash, an in-page route. */
    moveWithin: () => fire('aether:navigation'),
  };
}

describe('host events', () => {
  it('delivers an event to every listener of its type, in order', () => {
    const {Aether, settle} = fakeWindow();
    const log: string[] = [];
    spyOn(console, 'error');
    // Two are sent before anyone listens; `other` stays held.
    expect(Aether.emitHostEvent('open', {uri: 'a'})).toBe(true);
    expect(Aether.emitHostEvent('other')).toBe(true);
    expect(Aether.emitHostEvent('open', {uri: 'b'})).toBe(true);
    Aether.onHostEvent('open', (e: any) => {
      log.push(`first ${e.uri}`);
      e.uri = 'changed';
      throw new Error('ignored');
    });
    const stop = Aether.onHostEvent('open', (e: any) =>
      log.push(`second ${e.uri}`),
    );
    expect(log).toEqual([]);
    settle();
    expect(log).toEqual(['first a', 'second a', 'first b', 'second b']);

    stop();
    stop();
    Aether.emitHostEvent('open', {uri: 'c'});
    settle();
    expect(log.slice(4)).toEqual(['first c']);
    Aether.onHostEvent('other', (e: any) => log.push(`other ${e}`));
    settle();
    expect(log.slice(5)).toEqual(['other null']);
  });

  it('takes over the events pushed before it loaded', () => {
    const {win, Aether, settle} = fakeWindow({early: [['open', 1], 'junk']});
    const seen: unknown[] = [];
    Aether.onHostEvent('open', (e: unknown) => seen.push(e));
    win.__ae_host_events.push(['open', 2]);
    settle();
    expect(seen).toEqual([1, 2]);
  });

  it('refuses what native refuses, and drops the oldest past the limits', () => {
    const {Aether, settle} = fakeWindow();
    const nest = (n: number): unknown => (n ? [nest(n - 1)] : 0);
    const cycle: any = {};
    cycle.self = cycle;
    for (const [type, payload] of [
      ['', 1],
      ['t'.repeat(257), 1],
      [7, 1],
      ['t', 'x'.repeat(256 * 1024)],
      ['t', nest(17)],
      ['t', cycle],
      ['t', BigInt(1)],
    ] as Array<[any, unknown]>) {
      expect(Aether.emitHostEvent(type, payload)).toBe(false);
    }
    expect(Aether.emitHostEvent('ok', 'x'.repeat(256 * 1024 - 2))).toBe(true);
    expect(Aether.emitHostEvent('ok', nest(16))).toBe(true);

    const warn = spyOn(console, 'warn');
    for (let i = 0; i < 70; i++) Aether.emitHostEvent('n', i);
    expect(warn).toHaveBeenCalledTimes(8);
    const seen: number[] = [];
    Aether.onHostEvent('n', (e: number) => seen.push(e));
    settle();
    expect(seen.length).toBe(64);
    expect(seen[0]).toBe(6);
  });

  it('keeps events, not listeners, when the page changes', () => {
    const {Aether, go, moveWithin, settle} = fakeWindow();
    const log: string[] = [];
    Aether.onHostEvent('open', (e: string) => log.push(`old ${e}`));
    moveWithin();
    Aether.emitHostEvent('open', '1');
    settle();
    Aether.emitHostEvent('later', '2');
    go(() => {
      Aether.onHostEvent('later', (e: string) => log.push(`new ${e}`));
    });
    Aether.emitHostEvent('open', '3');
    settle();
    expect(log).toEqual(['old 1', 'new 2']);
  });

  it('gives nothing to an untrusted route or an MCP App', () => {
    const {win, Aether, go, settle} = fakeWindow({trusted: false});
    const log: string[] = [];
    Aether.onHostEvent('t', () => log.push('untrusted'));
    expect(Aether.emitHostEvent('t', 1)).toBe(true);
    settle();
    win.trusted = true;
    go(() => Aether.onHostEvent('t', () => log.push('trusted')));
    settle();
    expect(log).toEqual(['trusted']);

    win.__AE_MCP_APP__ = true;
    expect(Aether.emitHostEvent('t', 1)).toBe(false);
  });
});
