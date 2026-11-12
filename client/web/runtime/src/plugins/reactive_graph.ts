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

interface ReactiveNode {
  key: string;
  getter?: (state: any) => any;
  sources: Set<ReactiveNode>;
  observers: Set<ReactiveNode>;
  state: 'CLEAN' | 'CHECK' | 'DIRTY';
  val: any;
}

const graph = new Map<string, ReactiveNode>();

export function initReactiveGraph(ctx?: any): void {
  const win = window as any;
  graph.clear();

  win.Aether = win.Aether ?? {};

  win.Aether.createComputed = (
    key: string,
    deps: string[],
    getter: (state: any) => any,
  ) => {
    let node = graph.get(key);
    if (!node) {
      node = {
        key,
        getter,
        sources: new Set(),
        observers: new Set(),
        state: 'DIRTY',
        val: undefined,
      };
      graph.set(key, node);
    } else {
      node.getter = getter;
      node.state = 'DIRTY';
    }

    for (const depKey of deps) {
      if (!graph.has(depKey)) {
        graph.set(depKey, {
          key: depKey,
          sources: new Set(),
          observers: new Set(),
          state: 'CLEAN',
          val: win.Aether?.state?.[depKey],
        });
      }
      const depNode = graph.get(depKey)!;
      node.sources.add(depNode);
      depNode.observers.add(node);
    }

    const s = win.Aether?.state;
    if (s) {
      try {
        node.val = getter(s);
        s[key] = node.val;
        node.state = 'CLEAN';
      } catch (err) {
        console.debug('🕸️ [Aether Reactive Graph]', `Error computing initial value for "${key}":`, err);
      }
    }
  };

  if (win.__ae_reactive_graph_init) return;
  win.__ae_reactive_graph_init = true;

  win.Aether.stateChangeListeners = win.Aether.stateChangeListeners ?? [];
  win.Aether.stateChangeListeners.push(
    (delta: Record<string, any>, currentState: Record<string, any>) => {
      if (graph.size === 0) return;

      const queue: ReactiveNode[] = [];

      // 1. Mark root mutations DIRTY and downstream observers CHECK
      for (const key of Object.keys(delta)) {
        const rootNode = graph.get(key);
        if (rootNode) {
          rootNode.val = delta[key];
          rootNode.state = 'CLEAN';
          rootNode.observers.forEach((obs) => markDIRTY(obs, queue));
        }
      }

      function markDIRTY(node: ReactiveNode, q: ReactiveNode[]) {
        if (node.state !== 'DIRTY') {
          node.state = 'DIRTY';
          q.push(node);
          node.observers.forEach((obs) => {
            if (obs.state === 'CLEAN') obs.state = 'CHECK';
          });
        }
      }

      // 2. Topological evaluation
      const updates: Record<string, any> = {};
      let iterations = 0;
      while (queue.length > 0 && iterations++ < 10000) {
        const curr = queue.shift()!;
        const allSourcesClean = Array.from(curr.sources).every(
          (s) => s.state === 'CLEAN',
        );

        if (allSourcesClean && curr.getter) {
          try {
            const newVal = curr.getter(currentState);
            if (curr.val !== newVal) {
              curr.val = newVal;
              updates[curr.key] = newVal;
              curr.observers.forEach((obs) => markDIRTY(obs, queue));
            }
          } catch (err) {
            console.debug('🕸️ [Aether Reactive Graph]', `Error recomputing DAG node "${curr.key}":`, err);
          }
          curr.state = 'CLEAN';
        } else if (!allSourcesClean) {
          queue.push(curr);
        }
      }

      if (Object.keys(updates).length > 0 && win.Aether?.state) {
        console.debug(
          '🕸️ [Aether Reactive Graph]',
          'Emitting topologically sorted derived state slice:',
          updates,
        );
        Object.assign(win.Aether.state, updates);
      }
    },
  );
}

const reactiveGraphPlugin = {
  name: 'reactive_graph',
  init: initReactiveGraph,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.reactive_graph = reactiveGraphPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('reactive_graph', reactiveGraphPlugin);
  }
}
