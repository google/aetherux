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

// Node tier: component lifecycle scopes (src/plugins/hooks.ts,
// STATE_SEMANTICS.md §11.1) against a fake store and action runner.

import {createLifecycle} from '../../src/plugins/hooks';

interface FakeSource {
  isConnected: boolean;
  textContent: string;
}

function fakeRoot(sources: FakeSource[]): Node {
  return {querySelectorAll: () => sources} as unknown as Node;
}

describe('lifecycle scopes', () => {
  let state: Record<string, unknown>;
  let ran: string[];
  let actions: Record<string, () => void>;
  let lifecycle: ReturnType<typeof createLifecycle>;

  const write = (key: string, value: unknown) => {
    state[key] = value;
    lifecycle.onStateChange();
  };

  beforeEach(() => {
    state = {open: false, sel: null};
    ran = [];
    actions = {};
    lifecycle = createLifecycle({
      // A guard id is the state key it reads; `!` negates it.
      evalExpr: (id) => (id.startsWith('!') ? !state[id.slice(1)] : state[id]),
      executeAction: (id) => {
        ran.push(id);
        actions[id]?.();
      },
      root: () => undefined,
    });
  });

  const scopes = (list: unknown[]): FakeSource => ({
    isConnected: true,
    textContent: JSON.stringify(list),
  });

  it('mounts unguarded and true scopes at load, shallowest first', () => {
    state['open'] = true;
    lifecycle.init(
      fakeRoot([
        scopes([
          {i: 'Child_0', d: 1, g: 'open', m: ['m_child'], u: [], t: []},
          {i: 'screen', d: 0, g: null, m: ['m_screen'], u: [], t: []},
          {i: 'Hidden_0', d: 1, g: '!open', m: ['m_hidden'], u: [], t: []},
        ]),
      ]),
    );
    expect(ran).toEqual(['m_screen', 'm_child']);
  });

  it('unmounts deepest first, then mounts, in the transaction', () => {
    lifecycle.init(
      fakeRoot([
        scopes([
          {i: 'A_0', d: 1, g: 'open', m: ['m_a'], u: ['u_a'], t: []},
          {i: 'A_0__B_0', d: 2, g: 'open', m: ['m_b'], u: ['u_b'], t: []},
          {i: 'C_0', d: 1, g: '!open', m: ['m_c'], u: ['u_c'], t: []},
        ]),
      ]),
    );
    expect(ran).toEqual(['m_c']);
    ran = [];
    write('open', true);
    expect(ran).toEqual(['u_c', 'm_a', 'm_b']);
    ran = [];
    write('open', false);
    expect(ran).toEqual(['u_b', 'u_a', 'm_c']);
  });

  it('settles writes its own actions make within the same call', () => {
    actions['m_a'] = () => {
      state['ready'] = true;
      lifecycle.onStateChange();
    };
    lifecycle.init(
      fakeRoot([
        scopes([
          {i: 'A_0', d: 1, g: 'open', m: ['m_a'], u: [], t: []},
          {i: 'B_0', d: 1, g: 'ready', m: ['m_b'], u: [], t: []},
        ]),
      ]),
    );
    write('open', true);
    expect(ran).toEqual(['m_a', 'm_b']);
  });

  it('runs only teardowns of live scopes when the screen leaves', () => {
    state['open'] = true;
    const first = scopes([
      {i: 'A_0', d: 1, g: 'open', m: ['m_a'], u: ['t_a', 'reset_a'], t: ['t_a']},
    ]);
    lifecycle.init(fakeRoot([first]));
    ran = [];
    first.isConnected = false;
    lifecycle.init(fakeRoot([]));
    expect(ran).toEqual(['t_a']);
    ran = [];
    write('open', false);
    expect(ran).toEqual([]);
  });

  it('stops a pass loop that never settles', () => {
    const errors: unknown[] = [];
    const original = console.error;
    console.error = (...args: unknown[]) => errors.push(args);
    try {
      actions['m_a'] = () => write('open', false);
      actions['m_b'] = () => write('open', true);
      lifecycle.init(
        fakeRoot([
          scopes([
            {i: 'A_0', d: 1, g: 'open', m: ['m_a'], u: [], t: []},
            {i: 'B_0', d: 1, g: '!open', m: ['m_b'], u: [], t: []},
          ]),
        ]),
      );
    } finally {
      console.error = original;
    }
    expect(errors.length).toBe(1);
  });
});
