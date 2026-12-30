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

/**
 * client/web/runtime/src/plugins/actions.ts
 *
 * Aether Modular Action Engine & Local Execution Dispatcher.
 * Handles DOM event orchestration, action parsing, flow control (if, tryCatch, let,
 * local state mutations, and action combinators (delayed, parallel, sequence).
 */

import {AE, isForbiddenStateKey, StateWriteSource} from '../constants';
import {installAetherFetch} from '../fetch';
import {
  appendQueryParams,
  applyStateDeltaViaStatePlugin,
  filterActionRequestHeaders,
  hasTransientUserActivation,
  isRpcAllowed,
  isRuntimeRouteTrusted,
  navigateSafe,
} from './common';

// Build define: true only in production builds where every route is trusted.
declare const ALL_ROUTES_TRUSTED: boolean;
declare const HAS_BLOBS: boolean;

// The client-header `Aether.fetch` this plugin's requests go through.
installAetherFetch();

const ACTION_OPTS = {source: StateWriteSource.ServerAction};

function applySysDelta(win: any, delta: Record<string, unknown>): void {
  if (typeof win.Aether?.applyStateDelta === 'function') {
    applyStateDeltaViaStatePlugin(delta, {allowSys: true});
  } else if (win.Aether?.state) {
    Object.assign(win.Aether.state, delta);
  }
}

function applyActionTargets(
  targetKey: string | undefined,
  targetBinding: string | undefined,
  value: unknown,
): void {
  const targets: Record<string, unknown> = Object.create(null);
  if (targetKey && !isForbiddenStateKey(targetKey)) targets[targetKey] = value;
  if (targetBinding && !isForbiddenStateKey(targetBinding)) {
    targets[targetBinding] = value;
  }
  if (Object.keys(targets).length > 0) {
    applyStateDeltaViaStatePlugin(targets, ACTION_OPTS);
  }
}

/** A canonical patch operation (STATE_SEMANTICS.md §2), as `applyStateDelta` takes it. */
export interface MutationOperation {
  op: 'replace' | 'add' | 'remove';
  path: string;
  value?: unknown;
}

/**
 * Translates the `stateDelta` / `mutateResource` command's
 * `{op, targetKey | key, id, value}` into canonical patch operations on the
 * list at `targetKey` (`current` is its value now):
 *
 * - `append` -> `add` (a list value spreads).
 * - `prepend` -> `replace` with the value(s) inserted at the front.
 * - `remove` with `id` -> `remove` of each element whose `id` matches; without
 *   `id` -> `remove` of `value` (every deep-equal element), or of the key.
 * - `update` / `replace` with `id` -> `replace` of the list with the matching
 *   elements merged with (`update`) or replaced by (`replace`) `value`;
 *   without `id` -> `replace` of the key.
 */
export function mutationToOperations(
  cmd: any,
  current: unknown,
): MutationOperation[] {
  const path = String(cmd?.targetKey || cmd?.key || '');
  if (!path) return [];
  const op = String(cmd.op || 'replace').toLowerCase();
  const list: unknown[] = Array.isArray(current) ? current : [];
  const hasId = cmd.id !== undefined && cmd.id !== null && cmd.id !== '';
  const matches = (item: any) =>
    hasId &&
    item !== null &&
    typeof item === 'object' &&
    String(item.id) === String(cmd.id);
  switch (op) {
    case 'append':
    case 'add':
      return cmd.value === undefined
        ? []
        : [{op: 'add', path, value: cmd.value}];
    case 'prepend': {
      if (cmd.value === undefined) return [];
      const front = Array.isArray(cmd.value) ? cmd.value : [cmd.value];
      return [{op: 'replace', path, value: [...front, ...list]}];
    }
    case 'remove':
      if (hasId) {
        return list
          .filter(matches)
          .map((value) => ({op: 'remove', path, value}));
      }
      return cmd.value === undefined
        ? [{op: 'remove', path}]
        : [{op: 'remove', path, value: cmd.value}];
    case 'update':
    case 'replace':
      if (hasId) {
        const merge =
          op === 'update' &&
          cmd.value !== null &&
          typeof cmd.value === 'object';
        return [
          {
            op: 'replace',
            path,
            value: list.map((item: any) =>
              matches(item)
                ? merge
                  ? {...item, ...cmd.value}
                  : cmd.value
                : item,
            ),
          },
        ];
      }
      return [{op: 'replace', path, value: cmd.value}];
    default:
      return [];
  }
}

// ---------------------------------------------------------------------------
// Action Combinators
// ---------------------------------------------------------------------------

export function delayed(delayMs: number, action: any): any {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const isTrusted =
    typeof win?.Aether?.isCurrentRouteTrusted === 'function'
      ? win.Aether.isCurrentRouteTrusted()
      : (win?.[AE.ID_SYSTEM]?.is_trusted ?? false);
  const safeDelay =
    !isTrusted && delayMs < AE.SECURITY_MIN_DELAY_MS_UNTRUSTED
      ? AE.SECURITY_MIN_DELAY_MS_UNTRUSTED
      : delayMs;

  const actionObj = {
    __action_type: 'delayed',
    delayMs: safeDelay,
    command: action,
  };
  const fn = function () {
    setTimeout(() => {
      const currentWin = typeof window !== 'undefined' ? (window as any) : null;
      if (typeof action === 'function') {
        action();
      } else if (
        currentWin?.Aether?.executeAction &&
        typeof action === 'string'
      ) {
        currentWin.Aether.executeAction(action);
      } else if (
        typeof action === 'object' &&
        action?.__action_type === 'serverAction'
      ) {
        currentWin?.Aether?.dispatchAction?.(
          action.url,
          action.params,
          undefined,
          undefined,
          action.options,
        );
      }
    }, safeDelay);
  };
  Object.assign(fn, actionObj);
  return fn;
}

export function parallel(...actions: any[]): any {
  let list = actions.flat();
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const isTrusted =
    typeof win?.Aether?.isCurrentRouteTrusted === 'function'
      ? win.Aether.isCurrentRouteTrusted()
      : (win?.[AE.ID_SYSTEM]?.is_trusted ?? false);

  if (!isTrusted && list.length > AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED) {
    console.debug(
      '⚡ [Aether Actions]',
      `🛡️ [Security] Parallel combinator truncated to max ${AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED} commands on untrusted route (received ${list.length}).`,
    );
    list = list.slice(0, AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED);
  }

  const actionObj = {
    __action_type: 'parallel',
    commands: list,
  };
  const fn = function () {
    for (const a of list) {
      if (typeof a === 'function') a();
    }
  };
  Object.assign(fn, actionObj);
  return fn;
}

export const sequence = parallel;

export const Commands = {
  get serverAction() {
    const win = typeof window !== 'undefined' ? (window as any) : null;
    return win?.Aether?.serverAction;
  },
  delayed,
  parallel,
  sequence,
};

// ---------------------------------------------------------------------------
// Action Execution Dispatcher
// ---------------------------------------------------------------------------

/**
 * Applies an element's `ae-debounce` / `ae-throttle` to `fn` through the
 * `rate_limit` plugin (`Aether.runRateLimited`), which keeps one set of timers
 * for the kernel and every plugin. Returns true when the call was absorbed
 * and false when the caller should run it now (always, without the plugin).
 */
export function runRateLimited(
  el: HTMLElement | undefined,
  fallbackKey: string,
  eventType: string,
  fn: () => void,
): boolean {
  const limit =
    typeof window !== 'undefined'
      ? (window as any).Aether?.runRateLimited
      : undefined;
  return Boolean(el && limit?.(el, fallbackKey, eventType, fn));
}

// `Action.once` (STATE_SEMANTICS.md §12): the manifest ids each element has run.
const onceFired = new WeakMap<Element, Set<string>>();

// Keyed `once` (`Action.once_key`, §12): the key values that have run this
// session, oldest first, capped like Android's `OnceRegistry`.
const onceKeys = new Set<string>();
const ONCE_KEY_CAP = 10000;

/**
 * Claims a keyed `once`: true the first time `key` runs this session, false
 * after. A keyed action's compiled body calls it first.
 */
export function claimOnce(key: string): boolean {
  if (onceKeys.has(key)) return false;
  onceKeys.add(key);
  if (onceKeys.size > ONCE_KEY_CAP) {
    const oldest = onceKeys.values().next().value;
    if (oldest !== undefined) onceKeys.delete(oldest);
  }
  return true;
}

/** Whether `id` is an `ae-once` action of `el`. */
function isOnceAction(el: HTMLElement | undefined, id: string): boolean {
  const list = el?.getAttribute?.(AE.ATTR_ONCE);
  return !!list && list.split(' ').includes(id);
}

export function executeAction(
  actionInput: string | Record<string, any> | Array<Record<string, any>>,
  element?: HTMLElement,
  depthOrEvent: number | any = 0,
  maybeEvent?: any,
): boolean {
  if (!actionInput) return false;
  const depth = typeof depthOrEvent === 'number' ? depthOrEvent : 0;
  const event = typeof depthOrEvent === 'number' ? maybeEvent : depthOrEvent;
  // Checked before the rate limits; used up only when the action runs.
  if (
    typeof actionInput === 'string' &&
    element &&
    isOnceAction(element, actionInput)
  ) {
    let fired = onceFired.get(element);
    if (fired?.has(actionInput)) return true;
    const run = () => {
      fired = onceFired.get(element) ?? new Set<string>();
      if (fired.has(actionInput)) return;
      fired.add(actionInput);
      onceFired.set(element, fired);
      executeActionImmediate(actionInput, element, depth, event);
    };
    if (!runRateLimited(element, actionInput, event?.type || 'action', run)) {
      run();
    }
    return true;
  }
  const actionKey =
    typeof actionInput === 'string'
      ? actionInput
      : Array.isArray(actionInput)
        ? 'action'
        : actionInput?.__action_type || actionInput?.action_name || 'action';
  if (
    runRateLimited(element, actionKey, event?.type || 'action', () =>
      executeActionImmediate(actionInput, element, depth, event),
    )
  ) {
    return true;
  }
  return executeActionImmediate(actionInput, element, depth, event);
}

export function executeActionImmediate(
  actionInput: string | Record<string, any> | Array<Record<string, any>>,
  element?: HTMLElement,
  depthOrEvent: number | any = 0,
  maybeEvent?: any,
): boolean {
  if (!actionInput) return false;
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (!win) return false;

  const depth = typeof depthOrEvent === 'number' ? depthOrEvent : 0;
  const event = typeof depthOrEvent === 'number' ? maybeEvent : depthOrEvent;

  const isTrusted =
    typeof win?.Aether?.isCurrentRouteTrusted === 'function'
      ? win.Aether.isCurrentRouteTrusted()
      : (win?.[AE.ID_SYSTEM]?.is_trusted ?? false);

  // Fast-path: In-memory JavaScript command object or array of command objects
  if (typeof actionInput === 'object' && actionInput !== null) {
    if (Array.isArray(actionInput)) {
      const list =
        !isTrusted &&
        actionInput.length > AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED
          ? actionInput.slice(0, AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED)
          : actionInput;
      if (
        !isTrusted &&
        actionInput.length > AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED
      ) {
        console.debug(
          '⚡ [Aether Actions]',
          `🛡️ [Security] Action array truncated to max ${AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED} commands on untrusted route (received ${actionInput.length}).`,
        );
      }
      executeCommandChain(list, depth, element, event).catch((err) => {
        console.debug(
          '⚡ [Aether Actions]',
          '❌ [Action Engine] Command chain execution failed:',
          err,
        );
      });
      return true;
    } else if (
      actionInput.__action_type ||
      actionInput.action ||
      actionInput.command ||
      actionInput.type
    ) {
      executeSingleCommand(actionInput, depth, element, event).catch((err) => {
        console.debug(
          '⚡ [Aether Actions]',
          '❌ [Action Engine] Single command execution failed:',
          err,
        );
      });
      return true;
    }
  }

  if (typeof actionInput !== 'string') return false;
  const s = actionInput.trim();
  if (!s) return false;

  const manifest = win[AE.EXPANDO_EXPR_MANIFEST] || win.__ae_expr_manifest;
  if (manifest && s in manifest) {
    if (typeof win.Aether?.evalExpr === 'function') {
      const res = win.Aether.evalExpr(
        s,
        win.Aether?.state,
        element,
        undefined,
        event,
      );
      if (typeof res === 'function') {
        try {
          res(event || win.Aether, win.Aether);
        } catch (_) {}
      }
    } else if (typeof manifest[s] === 'function') {
      try {
        // Matches the closure signature emitted by the SSR compiler.
        //
        // This previously passed five arguments, of which the last two were
        // `win.Aether?.navigateTo` and `win.__ae_sys` -- neither of which is
        // assigned anywhere in the runtime, so both were always `undefined`.
        // Expressions reach navigation and platform info through `Aether`.
        manifest[s](win.Aether?.state, {}, win.Aether, event);
      } catch (_) {}
    } else {
      // Anything else is a `{sandbox: id}` marker (an untrusted route's
      // handler); only the core's `evalExpr` knows how to hand it to the
      // sandbox.
      throw new Error(
        `[Aether Actions] Handler ${s} needs the Aether core to run`,
      );
    }
    return true;
  }

  if (s.startsWith('[') && s.endsWith(']')) {
    try {
      const cmds = JSON.parse(s);
      if (Array.isArray(cmds)) {
        const list =
          !isTrusted && cmds.length > AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED
            ? cmds.slice(0, AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED)
            : cmds;
        if (
          !isTrusted &&
          cmds.length > AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED
        ) {
          console.debug(
            '⚡ [Aether Actions]',
            `🛡️ [Security] Action array truncated to max ${AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED} commands on untrusted route (received ${cmds.length}).`,
          );
        }
        executeCommandChain(list, depth, element, event).catch((err) => {
          console.debug(
            '⚡ [Aether Actions]',
            '❌ [Action Engine] Command chain execution failed:',
            err,
          );
        });
        return true;
      }
    } catch (e) {
      console.debug(
        '⚡ [Aether Actions]',
        '⚠️ Failed to parse action JSON command array:',
        e,
      );
    }
  }

  if (s.startsWith('{') && s.endsWith('}')) {
    try {
      const cmd = JSON.parse(s);
      if (
        cmd &&
        typeof cmd === 'object' &&
        (cmd.__action_type || cmd.action || cmd.command || cmd.type)
      ) {
        executeSingleCommand(cmd, depth, element, event).catch((err) => {
          console.debug(
            '⚡ [Aether Actions]',
            '❌ [Action Engine] Single command execution failed:',
            err,
          );
        });
        return true;
      }
    } catch (e) {
      console.debug(
        '⚡ [Aether Actions]',
        '⚠️ Failed to parse action JSON command object:',
        e,
      );
    }
  }

  // No script fallback: a string that is not a manifest id or a JSON command
  // is never evaluated, in the page or in the sandbox. Every handler the
  // compiler accepted is in the manifest, so a missing id is a bug.
  if (/^[eas]_[0-9a-zA-Z]{6}$/.test(s)) {
    throw new Error(
      `[Aether Actions] Handler ${s} is not in this page's expression manifest`,
    );
  }
  return false;
}

export async function executeCommandChain(
  cmds: unknown[],
  depth: number = 0,
  element?: HTMLElement,
  event?: unknown,
): Promise<void> {
  for (const cmd of cmds) {
    await executeSingleCommand(cmd, depth, element, event);
  }
}

async function ensureDevicePlugin(): Promise<void> {
  try {
    const spec = 'aether/plugins/device';
    await import(spec);
  } catch {
    // Import map unavailable or device plugin not configured.
  }
}

export async function executeSingleCommand(
  cmd: any,
  depth: number = 0,
  element?: HTMLElement,
  event?: unknown,
): Promise<void> {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (!win || !cmd || typeof cmd !== 'object') return;

  const isTrusted =
    typeof win?.Aether?.isCurrentRouteTrusted === 'function'
      ? win.Aether.isCurrentRouteTrusted()
      : (win?.[AE.ID_SYSTEM]?.is_trusted ?? false);

  const actionType = cmd.__action_type || cmd.action || cmd.command || cmd.type;
  switch (actionType) {
    case 'fetchResource': {
      const resId = cmd.resource_id ?? cmd.resourceId ?? '';
      const urlExpr = cmd.url_expr ?? cmd.urlExpr;
      const url =
        urlExpr !== undefined
          ? String(
              (typeof win.Aether?.evalExpr === 'function'
                ? win.Aether.evalExpr(
                    urlExpr,
                    win.Aether?.state,
                    element,
                    undefined,
                    event,
                  )
                : urlExpr) ?? '',
            )
          : cmd.url;
      const force = Boolean(cmd.force_refetch ?? cmd.forceRefetch);
      const targetBinding = cmd.target_binding ?? cmd.targetBinding ?? '';
      const errorStateKey = cmd.error_state_key ?? cmd.errorStateKey ?? '';
      const onSuccess = cmd.on_success ?? cmd.onSuccess;
      const onError = cmd.on_error ?? cmd.onError;
      const handlesErrors = Boolean(
        errorStateKey || (Array.isArray(onError) && onError.length > 0),
      );
      try {
        const result = await win.Aether?.fetchResource?.(resId, url, force);
        if (result !== undefined && targetBinding && win.Aether?.state) {
          win.Aether.state[targetBinding] = result;
        }
        if (Array.isArray(onSuccess) && onSuccess.length > 0) {
          await executeCommandChain(onSuccess, depth + 1, element, event);
        }
      } catch (err) {
        if (!handlesErrors) throw err;
        const message = String((err as Error)?.message ?? err);
        if (errorStateKey && win.Aether?.state) {
          win.Aether.state[errorStateKey] = message;
        }
        if (Array.isArray(onError) && onError.length > 0) {
          await executeCommandChain(onError, depth + 1, element, event);
        }
      }
      break;
    }
    case 'invalidateResources': {
      const patExpr = cmd.tag_pattern_expr ?? cmd.tagPatternExpr;
      const pat =
        patExpr !== undefined
          ? String(
              (typeof win.Aether?.evalExpr === 'function'
                ? win.Aether.evalExpr(
                    patExpr,
                    win.Aether?.state,
                    element,
                    undefined,
                    event,
                  )
                : patExpr) ?? '',
            )
          : (cmd.tag_pattern ?? cmd.tagPattern ?? '');
      win.Aether?.invalidateResources?.(pat);
      break;
    }
    case 'stateDelta':
    case 'mutateResource': {
      const path = cmd.targetKey || cmd.key;
      const operations = mutationToOperations(
        cmd,
        path ? win.Aether?._liveState?.[path] : undefined,
      );
      if (operations.length > 0) {
        applyStateDeltaViaStatePlugin({operations});
      }
      break;
    }
    case 'setState': {
      const keyExpr = cmd.key_expr ?? cmd.keyExpr;
      let key = cmd.key;
      if (keyExpr !== undefined) {
        const dynKey = String(
          (typeof win.Aether?.evalExpr === 'function'
            ? win.Aether.evalExpr(
                keyExpr,
                win.Aether?.state,
                element,
                undefined,
                event,
              )
            : keyExpr) ?? '',
        );
        if (dynKey.startsWith('storage.') || dynKey.startsWith('session.')) {
          key = dynKey;
        } else {
          break;
        }
      }
      if (key && !isForbiddenStateKey(key)) {
        const val =
          cmd.value_expr !== undefined || cmd.valueExpr !== undefined
            ? typeof win.Aether?.evalExpr === 'function'
              ? win.Aether.evalExpr(
                  cmd.value_expr ?? cmd.valueExpr,
                  win.Aether?.state,
                  element,
                  undefined,
                  event,
                )
              : (cmd.value_expr ?? cmd.valueExpr)
            : cmd.value;
        if (typeof win.Aether?.write === 'function') {
          win.Aether.write(key, val);
        } else if (win.Aether?.state) {
          win.Aether.state[key] = val;
        }
      }
      break;
    }
    case 'batch': {
      win.Aether?.beginBatch?.();
      try {
        const subCmds =
          cmd.commands || cmd.body_commands || cmd.bodyCommands || [];
        if (Array.isArray(subCmds)) {
          const list =
            !isTrusted &&
            subCmds.length > AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED
              ? subCmds.slice(0, AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED)
              : subCmds;
          await executeCommandChain(list, depth + 1, element, event);
        }
      } finally {
        win.Aether?.commitBatch?.();
      }
      break;
    }
    case 'conditional': {
      // Evaluated once; only boolean `true` (or its state string "true")
      // takes the then list, anything else -- a throw included -- the else
      // list (STATE_SEMANTICS.md §18). The depth cap is checked first.
      if (!isTrusted && depth >= AE.SECURITY_MAX_RECURSION_DEPTH_UNTRUSTED) {
        console.warn(
          `🛡️ [Security] Blocked nested conditional exceeding max depth ${AE.SECURITY_MAX_RECURSION_DEPTH_UNTRUSTED} on untrusted route (depth=${depth}).`,
        );
        break;
      }
      let cond: unknown = false;
      if (
        cmd.condition !== undefined &&
        typeof win.Aether?.evalExpr === 'function'
      ) {
        try {
          cond = win.Aether.evalExpr(
            cmd.condition,
            win.Aether?.state,
            element,
            undefined,
            event,
          );
        } catch (err) {
          console.warn('⚡ [Aether Actions] conditional: condition threw', err);
          cond = false;
        }
      }
      const taken = cond === true || cond === 'true';
      const branch = taken
        ? (cmd.then_commands ?? cmd.thenCommands)
        : (cmd.else_commands ?? cmd.elseCommands);
      if (Array.isArray(branch) && branch.length > 0) {
        const list =
          !isTrusted && branch.length > AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED
            ? branch.slice(0, AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED)
            : branch;
        await executeCommandChain(list, depth + 1, element, event);
      }
      break;
    }
    case 'serializeForm':
    case 'serialize_form': {
      const formId = cmd.form_node_id ?? cmd.formNodeId;
      let formData: Record<string, any> = {};
      if (typeof win.AetherPlugins?.forms?.serializeForm === 'function') {
        formData = win.AetherPlugins.forms.serializeForm(formId || element);
      } else if (typeof win.Aether?.serializeForm === 'function') {
        formData = win.Aether.serializeForm(formId || element);
      } else {
        let formEl: HTMLElement | null = null;
        if (formId && typeof document !== 'undefined') {
          formEl = document.getElementById(formId);
        }
        if (!formEl && element) {
          formEl = element.closest('form') || element;
        }
        if (
          formEl &&
          typeof HTMLFormElement !== 'undefined' &&
          formEl instanceof HTMLFormElement
        ) {
          const fd = new FormData(formEl);
          fd.forEach((val, key) => {
            formData[key] = val;
          });
        } else if (formEl) {
          const inputs = formEl.querySelectorAll('input, select, textarea');
          inputs.forEach((input: any) => {
            const name = input.name || input.id;
            if (name) {
              if (input.type === 'checkbox') formData[name] = input.checked;
              else if (input.type === 'radio') {
                if (input.checked) formData[name] = input.value;
              } else formData[name] = input.value;
            }
          });
        }
      }
      const targetBinding = cmd.target_binding ?? cmd.targetBinding ?? '$form';
      if (win.Aether?.state) {
        win.Aether.state[targetBinding] = formData;
      }
      const targetStateKey = cmd.target_state_key ?? cmd.targetStateKey;
      if (targetStateKey && win.Aether?.state) {
        win.Aether.state[targetStateKey] = formData;
      }
      break;
    }
    case 'toggleState':
      if (!isForbiddenStateKey(cmd.key) && win.Aether?.state) {
        win.Aether.state[cmd.key] = !win.Aether.state[cmd.key];
      }
      break;
    case 'setSession':
    case 'setStorage': {
      if (isForbiddenStateKey(cmd.key)) break;
      const prefix = actionType === 'setSession' ? 'session.' : 'storage.';
      const store =
        actionType === 'setSession' ? win.Aether?.session : win.Aether?.storage;
      if (!isTrusted) {
        const targetKey = AE.SECURITY_SANDBOX_PREFIX + prefix + cmd.key;
        if (win.Aether?.state) win.Aether.state[targetKey] = cmd.value;
      } else if (store) {
        store[cmd.key] = cmd.value;
      }
      break;
    }
    case 'navigate': {
      const historyDelta = cmd.history_delta ?? cmd.historyDelta;
      if (typeof historyDelta === 'number' && historyDelta !== 0) {
        if (historyDelta === -1 && win.Aether?.router?.back) {
          win.Aether.router.back();
        } else if (win.Aether?.navigate) {
          win.Aether.navigate(historyDelta);
        } else if (typeof history !== 'undefined') {
          history.go(historyDelta);
        }
        break;
      }
      let target = cmd.screen_id ?? cmd.screenId ?? cmd.url;
      const expr =
        cmd.screen_id_expr ?? cmd.screenIdExpr ?? cmd.url_expr ?? cmd.urlExpr;
      if (
        (!target || typeof target !== 'string' || target.trim().length === 0) &&
        expr !== undefined
      ) {
        target =
          typeof win.Aether?.evalExpr === 'function'
            ? win.Aether.evalExpr(expr, win.Aether.state, element)
            : expr;
      }
      const prefetchRaw =
        cmd.prefetch_strategy ?? cmd.prefetchStrategy ?? cmd.prefetch;
      const shouldPrefetch =
        prefetchRaw === 2 ||
        prefetchRaw === 3 ||
        prefetchRaw === 'hover' ||
        prefetchRaw === 'viewport' ||
        prefetchRaw === 'PREFETCH_STRATEGY_HOVER' ||
        prefetchRaw === 'PREFETCH_STRATEGY_VIEWPORT';
      if (target && shouldPrefetch) {
        const routeCache =
          win.AetherPlugins?.route_cache ?? win.Aether?.routeCache;
        routeCache?.prefetch?.(target);
      }
      if (target && typeof win.Aether?.navigate === 'function') {
        win.Aether.navigate(target, {
          replace: Boolean(cmd.replace),
          transition: cmd.transition,
          prefetchStrategy: prefetchRaw,
        });
      }
      break;
    }
    case 'focus':
    case 'focusNode':
    case 'focus_node': {
      const tidExpr = cmd.target_node_id_expr ?? cmd.targetNodeIdExpr;
      const rawTid =
        tidExpr !== undefined
          ? typeof win.Aether?.evalExpr === 'function'
            ? win.Aether.evalExpr(
                tidExpr,
                win.Aether?.state,
                element,
                undefined,
                event,
              )
            : tidExpr
          : (cmd.target_node_id ??
            cmd.targetNodeId ??
            cmd.targetId ??
            cmd.node_id ??
            '');
      const tid = String(rawTid ?? '').replace(/^#/, '');
      const selectAll = Boolean(cmd.select_all ?? cmd.selectAll);
      if (tid && typeof document !== 'undefined') {
        const el = document.getElementById(tid) as any;
        if (selectAll && typeof el?.select === 'function') {
          el.select();
        } else {
          el?.focus?.();
        }
      }
      break;
    }
    case 'blur':
    case 'blurNode':
    case 'blur_node': {
      const tidExpr = cmd.target_node_id_expr ?? cmd.targetNodeIdExpr;
      const rawTid =
        tidExpr !== undefined
          ? typeof win.Aether?.evalExpr === 'function'
            ? win.Aether.evalExpr(
                tidExpr,
                win.Aether?.state,
                element,
                undefined,
                event,
              )
            : tidExpr
          : (cmd.target_node_id ??
            cmd.targetNodeId ??
            cmd.targetId ??
            cmd.node_id ??
            '');
      const tid = String(rawTid ?? '').replace(/^#/, '');
      if (tid && typeof document !== 'undefined') {
        document.getElementById(tid)?.blur();
      } else if (typeof document !== 'undefined') {
        (document.activeElement as HTMLElement | null)?.blur?.();
      }
      break;
    }
    case 'scrollIntoView':
    case 'scroll_into_view': {
      const tidExpr = cmd.target_node_id_expr ?? cmd.targetNodeIdExpr;
      const rawTid =
        tidExpr !== undefined
          ? typeof win.Aether?.evalExpr === 'function'
            ? win.Aether.evalExpr(
                tidExpr,
                win.Aether?.state,
                element,
                undefined,
                event,
              )
            : tidExpr
          : (cmd.target_node_id ??
            cmd.targetNodeId ??
            cmd.targetId ??
            cmd.node_id ??
            '');
      const tid = String(rawTid ?? '').replace(/^#/, '');
      const behavior = (cmd.animated ? 'smooth' : 'auto') as ScrollBehavior;
      const block = (cmd.align_block ??
        cmd.alignBlock ??
        'start') as ScrollLogicalPosition;
      if (tid && typeof document !== 'undefined') {
        document.getElementById(tid)?.scrollIntoView({behavior, block});
      }
      break;
    }
    case 'scroll':
    case 'scrollNode':
    case 'scroll_node': {
      const tidExpr = cmd.target_node_id_expr ?? cmd.targetNodeIdExpr;
      const rawTid =
        tidExpr !== undefined
          ? typeof win.Aether?.evalExpr === 'function'
            ? win.Aether.evalExpr(
                tidExpr,
                win.Aether?.state,
                element,
                undefined,
                event,
              )
            : tidExpr
          : (cmd.target_node_id ??
            cmd.targetNodeId ??
            cmd.targetId ??
            cmd.node_id ??
            '');
      const tid = String(rawTid ?? '').replace(/^#/, '');
      const behavior = (cmd.animated ? 'smooth' : 'auto') as ScrollBehavior;
      const targetEl: any =
        tid && typeof document !== 'undefined'
          ? document.getElementById(tid)
          : window;
      // Index scroll (STATE_SEMANTICS.md §13).
      const itemIndex = cmd.item_index ?? cmd.itemIndex;
      if (tid && itemIndex !== undefined && itemIndex !== null) {
        (window as any).Aether?.scrollToItem?.(tid, Number(itemIndex), {
          align: String(cmd.align ?? ''),
          animated: Boolean(cmd.animated),
          interval: Number(
            cmd.auto_advance_interval_ms ?? cmd.autoAdvanceIntervalMs ?? 0,
          ),
          loop: Boolean(cmd.auto_advance_loop ?? cmd.autoAdvanceLoop),
          cancel:
            (cmd.auto_advance_cancel_on_interaction ??
              cmd.autoAdvanceCancelOnInteraction) !== false,
        });
        break;
      }
      const xExpr = cmd.x_expr ?? cmd.xExpr;
      const yExpr = cmd.y_expr ?? cmd.yExpr;
      const evalCoord = (expr: unknown, fallback: unknown) => {
        if (expr !== undefined) {
          const v =
            typeof win.Aether?.evalExpr === 'function'
              ? win.Aether.evalExpr(
                  expr,
                  win.Aether?.state,
                  element,
                  undefined,
                  event,
                )
              : expr;
          return Number(v) || 0;
        }
        return Number(fallback ?? 0) || 0;
      };
      if (cmd.relative) {
        const left = evalCoord(xExpr, cmd.delta_x ?? cmd.deltaX);
        const top = evalCoord(yExpr, cmd.delta_y ?? cmd.deltaY);
        targetEl?.scrollBy?.({left, top, behavior});
      } else {
        const left = evalCoord(xExpr, cmd.x ?? cmd.scroll_x ?? cmd.scrollX);
        const top = evalCoord(yExpr, cmd.y ?? cmd.scroll_y ?? cmd.scrollY);
        targetEl?.scrollTo?.({left, top, behavior});
      }
      break;
    }
    case 'mediaControl':
    case 'media_control': {
      const evalMediaField = (expr: unknown, fallback: unknown): unknown => {
        if (expr !== undefined && expr !== null && expr !== '') {
          return typeof win.Aether?.evalExpr === 'function'
            ? win.Aether.evalExpr(
                expr as string,
                win.Aether?.state,
                element,
                undefined,
                event,
              )
            : fallback;
        }
        return fallback;
      };
      const tidExpr = cmd.target_node_id_expr ?? cmd.targetNodeIdExpr;
      const rawTid = evalMediaField(
        tidExpr,
        cmd.target_node_id ??
          cmd.targetNodeId ??
          cmd.targetId ??
          cmd.node_id ??
          '',
      );
      const tid = String(rawTid ?? '').replace(/^#/, '');
      const seekExpr = cmd.seek_time_seconds_expr ?? cmd.seekTimeSecondsExpr;
      const seekSec =
        Number(
          evalMediaField(
            seekExpr,
            cmd.seek_time_seconds ?? cmd.seekTimeSeconds ?? cmd.seconds ?? 0,
          ),
        ) || 0;
      const mutedExpr = cmd.muted_expr ?? cmd.mutedExpr;
      const rawMuted = evalMediaField(mutedExpr, cmd.muted);
      const mutedVal =
        typeof rawMuted === 'string'
          ? rawMuted.trim().toLowerCase() === 'true' || rawMuted.trim() === '1'
          : Boolean(rawMuted);
      const volExpr = cmd.volume_expr ?? cmd.volumeExpr;
      // proto3 omits a zero `volume` on the wire, so absent means 0 (mute),
      // not full volume.
      const volVal = Math.max(
        0,
        Math.min(1, Number(evalMediaField(volExpr, cmd.volume ?? 0)) || 0),
      );
      const rateExpr = cmd.playback_rate_expr ?? cmd.playbackRateExpr;
      const rateVal = Math.max(
        0.25,
        Math.min(
          4.0,
          Number(
            evalMediaField(
              rateExpr,
              cmd.playback_rate ?? cmd.playbackRate ?? 1,
            ),
          ) || 1,
        ),
      );
      const rawMc = cmd.media_command ?? cmd.mediaCommand ?? cmd.command ?? '';
      const mc = String(rawMc).toLowerCase();
      const customCtrl = tid ? win.__aetherMediaControllers?.[tid] : null;
      const el =
        tid && typeof document !== 'undefined'
          ? (document.getElementById(tid) as HTMLMediaElement | null)
          : null;
      // `play()` rejects under autoplay policy; that is not a handler error.
      const playEl = () => {
        const p = el?.play?.();
        if (p && typeof (p as Promise<void>).catch === 'function') {
          (p as Promise<void>).catch(() => {});
        }
      };
      if (
        rawMc === 0 ||
        mc === '0' ||
        mc === 'play' ||
        mc === 'media_command_play'
      ) {
        if (customCtrl?.play) customCtrl.play();
        else playEl();
      } else if (
        rawMc === 1 ||
        mc === '1' ||
        mc === 'pause' ||
        mc === 'media_command_pause'
      ) {
        if (customCtrl?.pause) customCtrl.pause();
        else el?.pause?.();
      } else if (
        rawMc === 2 ||
        mc === '2' ||
        mc === 'stop' ||
        mc === 'media_command_stop'
      ) {
        if (customCtrl?.stop) customCtrl.stop();
        else if (el) {
          el.pause?.();
          el.currentTime = 0;
        }
      } else if (
        rawMc === 3 ||
        mc === '3' ||
        mc === 'seek' ||
        mc === 'media_command_seek'
      ) {
        if (customCtrl?.seekTo) customCtrl.seekTo(Math.max(0, seekSec));
        else if (el) el.currentTime = Math.max(0, seekSec);
      } else if (
        rawMc === 4 ||
        mc === '4' ||
        mc === 'setmuted' ||
        mc === 'set_muted' ||
        mc === 'media_command_set_muted'
      ) {
        if (customCtrl?.setMuted) customCtrl.setMuted(mutedVal);
        else if (el) el.muted = mutedVal;
      } else if (
        rawMc === 5 ||
        mc === '5' ||
        mc === 'setvolume' ||
        mc === 'set_volume' ||
        mc === 'media_command_set_volume'
      ) {
        if (customCtrl?.setVolume) customCtrl.setVolume(volVal);
        else if (el) el.volume = volVal;
      } else if (
        rawMc === 6 ||
        mc === '6' ||
        mc === 'setplaybackrate' ||
        mc === 'set_playback_rate' ||
        mc === 'media_command_set_playback_rate'
      ) {
        if (customCtrl?.setPlaybackRate) customCtrl.setPlaybackRate(rateVal);
        else if (el) el.playbackRate = rateVal;
      } else if (
        rawMc === 7 ||
        mc === '7' ||
        mc === 'toggleplay' ||
        mc === 'toggle_play' ||
        mc === 'media_command_toggle_play'
      ) {
        if (customCtrl?.togglePlay) customCtrl.togglePlay();
        else if (el) {
          if (el.paused) playEl();
          else el.pause?.();
        }
      } else if (
        rawMc === 8 ||
        mc === '8' ||
        mc === 'togglemute' ||
        mc === 'toggle_mute' ||
        mc === 'media_command_toggle_mute'
      ) {
        if (customCtrl?.toggleMute) customCtrl.toggleMute();
        else if (el) el.muted = !el.muted;
      } else if (
        rawMc === 9 ||
        mc === '9' ||
        mc === 'seekrelative' ||
        mc === 'seek_relative' ||
        mc === 'seekby' ||
        mc === 'seek_by' ||
        mc === 'media_command_seek_relative'
      ) {
        if (customCtrl?.seekBy) customCtrl.seekBy(seekSec);
        else if (el) {
          const dur = Number.isFinite(el.duration) ? el.duration : Infinity;
          el.currentTime = Math.max(
            0,
            Math.min(dur, (el.currentTime || 0) + seekSec),
          );
        }
      } else if (
        rawMc === 10 ||
        mc === '10' ||
        mc === 'enterfullscreen' ||
        mc === 'enter_fullscreen' ||
        mc === 'media_command_enter_fullscreen'
      ) {
        if (customCtrl?.enterFullscreen) customCtrl.enterFullscreen();
        else if (el) {
          const anyEl = el as any;
          (anyEl.requestFullscreen ?? anyEl.webkitEnterFullscreen)?.call(el);
        }
      } else if (
        rawMc === 11 ||
        mc === '11' ||
        mc === 'exitfullscreen' ||
        mc === 'exit_fullscreen' ||
        mc === 'media_command_exit_fullscreen'
      ) {
        if (customCtrl?.exitFullscreen) customCtrl.exitFullscreen();
        else if (
          typeof document !== 'undefined' &&
          document.fullscreenElement
        ) {
          document.exitFullscreen?.();
        }
      } else if (
        rawMc === 12 ||
        mc === '12' ||
        mc === 'togglefullscreen' ||
        mc === 'toggle_fullscreen' ||
        mc === 'media_command_toggle_fullscreen'
      ) {
        if (customCtrl?.toggleFullscreen) customCtrl.toggleFullscreen();
        else if (typeof document !== 'undefined') {
          if (document.fullscreenElement) {
            document.exitFullscreen?.();
          } else if (el) {
            const anyEl = el as any;
            (anyEl.requestFullscreen ?? anyEl.webkitEnterFullscreen)?.call(el);
          }
        }
      } else if (
        rawMc === 13 ||
        mc === '13' ||
        mc === 'enterpip' ||
        mc === 'enter_pip' ||
        mc === 'media_command_enter_pip'
      ) {
        // Through the media plugin, which clamps to the page's media policy
        // and the route's trust (STATE_SEMANTICS.md §23).
        if (tid) win.Aether?.mediaSession?.enterPip?.(tid);
      } else if (
        rawMc === 14 ||
        mc === '14' ||
        mc === 'exitpip' ||
        mc === 'exit_pip' ||
        mc === 'media_command_exit_pip'
      ) {
        if (tid) win.Aether?.mediaSession?.exitPip?.(tid);
      } else if (
        rawMc === 15 ||
        mc === '15' ||
        mc === 'requestremoteplayback' ||
        mc === 'request_remote_playback' ||
        mc === 'media_command_request_remote_playback'
      ) {
        if (tid) win.Aether?.mediaSession?.requestRemotePlayback?.(tid);
      }
      break;
    }
    case 'toggleClass':
    case 'toggle_class': {
      const tidExpr = cmd.target_node_id_expr ?? cmd.targetNodeIdExpr;
      const rawTid =
        tidExpr !== undefined
          ? typeof win.Aether?.evalExpr === 'function'
            ? win.Aether.evalExpr(
                tidExpr,
                win.Aether?.state,
                element,
                undefined,
                event,
              )
            : tidExpr
          : (cmd.target_node_id ??
            cmd.targetNodeId ??
            cmd.targetId ??
            cmd.node_id ??
            '');
      const tid = String(rawTid ?? '').replace(/^#/, '');
      const clsExpr = cmd.class_name_expr ?? cmd.classNameExpr;
      const rawCls =
        clsExpr !== undefined
          ? typeof win.Aether?.evalExpr === 'function'
            ? win.Aether.evalExpr(
                clsExpr,
                win.Aether?.state,
                element,
                undefined,
                event,
              )
            : clsExpr
          : (cmd.class_name ?? cmd.className ?? '');
      const cls = String(rawCls ?? '');
      const shouldToggle =
        cmd.toggle !== undefined ? Boolean(cmd.toggle) : true;
      if (tid && cls && typeof document !== 'undefined') {
        // `Aether.toggleClass` keeps the element's style case in step.
        const toggle = (window as any).Aether?.toggleClass;
        if (typeof toggle === 'function') {
          toggle(tid, cls, shouldToggle ? undefined : false);
        } else {
          const el = document.getElementById(tid);
          if (shouldToggle) {
            el?.classList.toggle(cls);
          } else {
            el?.classList.remove(cls);
          }
        }
      }
      break;
    }
    case 'setMetadata':
    case 'set_metadata': {
      const titleExpr = cmd.title_expr ?? cmd.titleExpr;
      const titleVal =
        titleExpr !== undefined
          ? typeof win.Aether?.evalExpr === 'function'
            ? win.Aether.evalExpr(
                titleExpr,
                win.Aether?.state,
                element,
                undefined,
                event,
              )
            : titleExpr
          : cmd.title;
      // The tab title is the host app's: an untrusted route does not set it,
      // as on Android, iOS and Flutter.
      if (
        isTrusted &&
        typeof document !== 'undefined' &&
        titleVal !== undefined
      ) {
        document.title = String(titleVal ?? '');
      }
      break;
    }
    case 'setLocale':
    case 'set_locale': {
      // A static tag (proto3 default '' clears the choice), or an expression
      // that must yield a string tag; any other result is ignored.
      const localeExpr = cmd.locale_expr ?? cmd.localeExpr;
      let nextLocale: unknown = cmd.locale ?? '';
      if (typeof localeExpr === 'string' && localeExpr.trim()) {
        nextLocale =
          typeof win.Aether?.evalExpr === 'function'
            ? win.Aether.evalExpr(
                localeExpr,
                win.Aether.state,
                element,
                undefined,
                event,
              )
            : undefined;
      }
      if (typeof nextLocale === 'string') {
        await win.Aether?.i18n?.changeLanguage?.(nextLocale);
      }
      break;
    }
    case 'patchEntities':
    case 'patch_entities': {
      if (!isTrusted) {
        break;
      }
      const patches = Array.isArray(cmd.patches) ? cmd.patches : [];
      win.Aether?.entities?.applyPatches?.(patches);
      break;
    }
    case 'haptic': {
      const pattern = cmd.pattern ?? cmd.type ?? 'impact';
      const durationMs = cmd.durationMs ?? cmd.duration_ms;
      const intensity = cmd.intensity;
      // The pattern played, whether or not the device can vibrate: the same
      // `sys.haptic.last_type` spellings as Android and iOS (STATE_SEMANTICS.md §24).
      applySysDelta(win, {'sys.haptic.last_type': String(pattern)});
      if (win.Aether?.haptics) {
        win.Aether.haptics(pattern, {durationMs, intensity});
      } else {
        const dur = Number(durationMs ?? 0);
        if (dur > 0 && typeof navigator !== 'undefined' && navigator.vibrate) {
          navigator.vibrate(dur);
        } else if (typeof navigator !== 'undefined' && navigator.vibrate) {
          navigator.vibrate(50);
        }
      }
      break;
    }
    case 'share': {
      // The share sheet hands content to arbitrary apps: an untrusted route
      // may open it only for a user gesture, as on Android and iOS
      // (`navigator.share` then consumes the activation).
      if (!isTrusted && !hasTransientUserActivation()) {
        console.debug(
          '🛡️ [SecurityError] share on an untrusted route needs a user gesture',
        );
        break;
      }
      const evalShareStr = (expr: unknown, fallback: unknown) =>
        String(
          (expr !== undefined
            ? typeof win.Aether?.evalExpr === 'function'
              ? win.Aether.evalExpr(
                  expr,
                  win.Aether?.state,
                  element,
                  undefined,
                  event,
                )
              : expr
            : fallback) ?? '',
        );
      const rawFiles = Array.isArray(cmd.files) ? cmd.files : undefined;
      const files = rawFiles?.map((f: any) => {
        const entry: Record<string, unknown> = {
          filename: evalShareStr(
            f?.filename_expr ?? f?.filenameExpr,
            f?.filename ?? f?.name ?? '',
          ),
          mimeType: evalShareStr(
            f?.mime_type_expr ?? f?.mimeTypeExpr,
            f?.mime_type ?? f?.mimeType ?? f?.type ?? '',
          ),
        };
        if (f?.data_expr !== undefined || f?.dataExpr !== undefined) {
          entry.data = evalShareStr(f.data_expr ?? f.dataExpr, '');
        } else if (f?.data !== undefined) {
          entry.data = f.data;
        }
        if (f?.url_expr !== undefined || f?.urlExpr !== undefined) {
          entry.url = evalShareStr(f.url_expr ?? f.urlExpr, '');
        } else if (f?.url !== undefined) {
          entry.url = String(f.url);
        }
        return entry;
      });
      const shareData: Record<string, unknown> = {
        title: evalShareStr(cmd.title_expr ?? cmd.titleExpr, cmd.title ?? ''),
        text: evalShareStr(cmd.text_expr ?? cmd.textExpr, cmd.text ?? ''),
        url: evalShareStr(cmd.url_expr ?? cmd.urlExpr, cmd.url ?? ''),
        dialogTitle: evalShareStr(
          cmd.dialog_title_expr ?? cmd.dialogTitleExpr,
          cmd.dialog_title ?? cmd.dialogTitle ?? '',
        ),
        ...(files && files.length > 0 ? {files} : {}),
      };
      if (typeof HAS_BLOBS === 'undefined' || HAS_BLOBS) {
        const rawBlobId = cmd.blob_id ?? cmd.blobId;
        if (typeof rawBlobId === 'string' && rawBlobId.length > 0) {
          if (!isTrusted || Boolean(win.Aether?.mcpApp?.isActive)) {
            console.debug(
              '🛡️ [SecurityError] share with blobId is blocked on untrusted route',
            );
            break;
          }
          shareData.blobId = rawBlobId;
          if (!win.Aether?.share) {
            await ensureDevicePlugin();
          }
          if (win.Aether?.share) {
            await win.Aether.share(shareData);
          }
          break;
        }
      }
      if (!win.Aether?.share && files && files.length > 0) {
        await ensureDevicePlugin();
      }
      if (win.Aether?.share) {
        await win.Aether.share(shareData);
      } else if (
        typeof navigator !== 'undefined' &&
        navigator.share &&
        !(files && files.length > 0)
      ) {
        await navigator.share(shareData as ShareData).catch(() => {});
      }
      break;
    }
    case 'camera': {
      if (!isTrusted) {
        console.debug(
          '🛡️ [SecurityError] camera action is blocked on untrusted route',
        );
        break;
      }
      const rawAction = cmd.action ?? 'scanQrCode';
      const actionStr = String(rawAction).toLowerCase();
      const targetStateKey = cmd.target_state_key ?? cmd.targetStateKey ?? '';
      const targetBinding = cmd.target_binding ?? cmd.targetBinding ?? '';
      const cameraOpts = {
        facing: cmd.facing ?? cmd.options?.facing,
        quality: cmd.quality ?? cmd.options?.quality,
        allowEditing: Boolean(
          cmd.allow_editing ?? cmd.allowEditing ?? cmd.options?.allowEditing,
        ),
        targetStateKey,
        targetBinding,
        ...(cmd.options || {}),
      };
      let action: string | undefined;
      if (
        rawAction === 0 ||
        actionStr === '0' ||
        actionStr === 'scan_qr' ||
        actionStr === 'scanqr' ||
        actionStr === 'scanqrcode'
      ) {
        action = 'scan_qr';
      } else if (
        rawAction === 1 ||
        actionStr === '1' ||
        actionStr === 'capture_photo' ||
        actionStr === 'capturephoto'
      ) {
        action = 'capture_photo';
      } else if (
        rawAction === 2 ||
        actionStr === '2' ||
        actionStr === 'pick_image' ||
        actionStr === 'pickimage'
      ) {
        action = 'pick_image';
      } else if (
        rawAction === 3 ||
        actionStr === '3' ||
        actionStr === 'request_permission' ||
        actionStr === 'requestpermission' ||
        actionStr === 'requestcamerapermissionsasync'
      ) {
        action = 'request_permission';
      }
      // The same `sys.camera.*` keys, with the same spellings, as Android and iOS.
      if (action) {
        const rawFacing = String(cameraOpts.facing ?? '').toLowerCase();
        const facing =
          rawFacing === '1' ||
          rawFacing === 'back' ||
          rawFacing === 'facing_back'
            ? 'back'
            : rawFacing === '2' ||
                rawFacing === 'front' ||
                rawFacing === 'facing_front'
              ? 'front'
              : 'default';
        // Spelled like Kotlin's and Swift's float `toString` ("85.0", "85.5").
        const quality = Number(cameraOpts.quality) || 0;
        const camDelta = {
          'sys.camera.action': action,
          'sys.camera.facing': facing,
          'sys.camera.quality': Number.isInteger(quality)
            ? quality.toFixed(1)
            : String(quality),
          'sys.camera.allow_editing': String(cameraOpts.allowEditing),
        };
        applySysDelta(win, camDelta);
      }
      // Exactly one continuation list runs, after the result or the error is
      // written, one level deeper (STATE_SEMANTICS.md §19). A dismissal is
      // an error whose message is "Cancelled".
      const errorStateKey = cmd.error_state_key ?? cmd.errorStateKey ?? '';
      const onSuccess = cmd.on_success ?? cmd.onSuccess;
      const onError = cmd.on_error ?? cmd.onError;
      // Without continuations or an error key, a failure propagates as before.
      const handlesErrors =
        Boolean(errorStateKey) ||
        (Array.isArray(onError) && onError.length > 0) ||
        (Array.isArray(onSuccess) && onSuccess.length > 0);
      let result: any = undefined;
      try {
        if (!win.Aether?.camera) {
          await ensureDevicePlugin();
        }
        if (action === 'scan_qr') {
          result = await win.Aether?.camera?.scanQrCode?.(cameraOpts);
        } else if (action === 'capture_photo') {
          result = await win.Aether?.camera?.capturePhoto?.(cameraOpts);
        } else if (action === 'pick_image') {
          result = await win.Aether?.camera?.pickImage?.(cameraOpts);
        } else if (action === 'request_permission') {
          result =
            await win.Aether?.camera?.requestCameraPermissionsAsync?.(
              cameraOpts,
            );
          // A denied permission is an error, as on Android and iOS.
          if (handlesErrors && result?.granted === false) {
            throw new Error('PermissionDenied');
          }
        }
        // No camera plugin (or an unknown action): not a dismissal.
        if (handlesErrors && result === undefined) {
          throw new Error('CameraUnavailable');
        }
      } catch (err) {
        if (!handlesErrors) throw err;
        const message = String((err as Error)?.message ?? err);
        if (errorStateKey && win.Aether?.state) {
          win.Aether.state[errorStateKey] = message;
        }
        if (Array.isArray(onError) && onError.length > 0) {
          await executeCommandChain(onError, depth + 1, element, event);
        }
        break;
      }
      if (result !== undefined && win.Aether?.state) {
        if (targetStateKey) win.Aether.state[targetStateKey] = result;
        if (targetBinding) win.Aether.state[targetBinding] = result;
      }
      if (Array.isArray(onSuccess) && onSuccess.length > 0) {
        await executeCommandChain(onSuccess, depth + 1, element, event);
      }
      break;
    }
    case 'clipboard': {
      const targetStateKey = cmd.target_state_key ?? cmd.targetStateKey ?? '';
      const targetBinding = cmd.target_binding ?? cmd.targetBinding ?? '';
      const errorStateKey = cmd.error_state_key ?? cmd.errorStateKey ?? '';
      const onSuccess = cmd.on_success ?? cmd.onSuccess;
      const onError = cmd.on_error ?? cmd.onError;
      const handlesErrors = Boolean(
        errorStateKey || (Array.isArray(onError) && onError.length > 0),
      );
      const isRead =
        cmd.action === 0 ||
        String(cmd.action).toLowerCase() === 'read' ||
        String(cmd.action).toLowerCase() === 'readtext' ||
        String(cmd.action).toLowerCase() === 'readclipboardtext';
      const writeText = isRead
        ? ''
        : String(
            ((cmd.text_expr ?? cmd.textExpr)
              ? typeof win.Aether?.evalExpr === 'function'
                ? win.Aether.evalExpr(
                    cmd.text_expr ?? cmd.textExpr,
                    win.Aether.state,
                    element,
                    undefined,
                    event,
                  )
                : (cmd.text_expr ?? cmd.textExpr)
              : cmd.text) ?? '',
          );
      // The clipboard is shared with other apps: an untrusted route may never
      // read it (it would see what other apps copied), may write it only right
      // after a user gesture, and may write at most
      // SECURITY_MAX_CLIPBOARD_CHARS_UNTRUSTED characters (a longer write is
      // refused, never truncated). Android and iOS apply the same rules
      // (STATE_SEMANTICS.md §6).
      const refusal = isTrusted
        ? ''
        : isRead
          ? 'clipboard.readText is blocked on untrusted route'
          : !hasTransientUserActivation()
            ? 'clipboard.writeText on an untrusted route needs a user gesture'
            : writeText.length > AE.SECURITY_MAX_CLIPBOARD_CHARS_UNTRUSTED
              ? `clipboard.writeText on an untrusted route is limited to ${AE.SECURITY_MAX_CLIPBOARD_CHARS_UNTRUSTED} characters`
              : '';
      if (refusal) {
        const message = refusal;
        console.debug(`🛡️ [SecurityError] ${message}`);
        // The refusal is the promise's rejection: an awaited call's `catch`
        // runs (`on_error`), as on Android and iOS.
        if (handlesErrors) {
          if (errorStateKey && win.Aether?.state) {
            win.Aether.state[errorStateKey] = message;
          }
          if (Array.isArray(onError) && onError.length > 0) {
            await executeCommandChain(onError, depth + 1, element, event);
          }
        }
        break;
      }
      try {
        if (isRead) {
          let result: any = null;
          if (win.Aether?.clipboard?.readText) {
            result = await win.Aether.clipboard.readText();
          } else if (
            typeof navigator !== 'undefined' &&
            navigator.clipboard?.readText
          ) {
            result = await navigator.clipboard.readText();
          }
          if (win.Aether?.state) {
            if (targetStateKey) win.Aether.state[targetStateKey] = result;
            if (targetBinding) win.Aether.state[targetBinding] = result;
          }
        } else {
          const text = writeText;
          if (win.Aether?.clipboard?.writeText) {
            await win.Aether.clipboard.writeText(text);
          } else if (
            typeof navigator !== 'undefined' &&
            navigator.clipboard?.writeText
          ) {
            await navigator.clipboard.writeText(text);
          }
        }
        if (Array.isArray(onSuccess) && onSuccess.length > 0) {
          await executeCommandChain(onSuccess, depth + 1, element, event);
        }
      } catch (err) {
        if (!handlesErrors) throw err;
        const message = String((err as Error)?.message ?? err);
        if (errorStateKey && win.Aether?.state) {
          win.Aether.state[errorStateKey] = message;
        }
        if (Array.isArray(onError) && onError.length > 0) {
          await executeCommandChain(onError, depth + 1, element, event);
        }
      }
      break;
    }
    case 'dialog':
    case 'alert':
    case 'confirm': {
      const tid =
        cmd.target_node_id ??
        cmd.targetNodeId ??
        cmd.targetId ??
        cmd.node_id ??
        '';
      const rawDialogType = cmd.dialog_type ?? cmd.dialogType;
      const dialogType =
        rawDialogType !== undefined
          ? String(rawDialogType).toLowerCase()
          : actionType;
      const isAlert =
        rawDialogType === 0 ||
        dialogType === '0' ||
        dialogType === 'alert' ||
        dialogType === 'dialog_type_alert';
      const isConfirm =
        rawDialogType === 1 ||
        dialogType === '1' ||
        dialogType === 'confirm' ||
        dialogType === 'dialog_type_confirm' ||
        Boolean(cmd.is_confirm);
      const isCustom =
        rawDialogType === 2 ||
        dialogType === '2' ||
        dialogType === 'custom' ||
        dialogType === 'dialog_type_custom';
      const targetStateKey = cmd.target_state_key ?? cmd.targetStateKey ?? '';
      const targetBinding = cmd.target_binding ?? cmd.targetBinding ?? '';
      const rawPres = cmd.presentation;
      if (!tid && cmd.open === false && !isAlert && !isConfirm) {
        if (rawPres !== undefined && rawPres !== 0 && rawPres !== '0') {
          if (typeof win.Aether?.overlays?.closeTopDialog === 'function') {
            win.Aether.overlays.closeTopDialog(rawPres);
          } else if (typeof document !== 'undefined') {
            const norm = String(rawPres).toLowerCase();
            const isSheet =
              norm === 'bottom_sheet' ||
              norm === 'dialog_presentation_bottom_sheet' ||
              norm === '2';
            const isModal =
              norm === 'modal' ||
              norm === 'dialog_presentation_modal' ||
              norm === '1';
            if (isSheet || isModal) {
              const sel = isSheet
                ? `dialog[open].${AE.CLASS_SHEET}`
                : `dialog[open]:not(.${AE.CLASS_SHEET})`;
              const matches = document.querySelectorAll<HTMLDialogElement>(sel);
              const top = matches[matches.length - 1];
              if (top) {
                try {
                  if (typeof top.close === 'function' && top.open) top.close();
                  else top.removeAttribute('open');
                } catch (_) {
                  top.removeAttribute('open');
                }
              }
            }
          }
        }
        break;
      }
      if (isCustom && !tid) {
        break;
      }
      if (
        tid &&
        typeof document !== 'undefined' &&
        (isCustom || (!isAlert && !isConfirm))
      ) {
        const dialogEl = document.getElementById(
          tid,
        ) as HTMLDialogElement | null;
        if (dialogEl) {
          if (cmd.open) {
            try {
              if (cmd.modal) {
                if (typeof dialogEl.showModal === 'function') {
                  dialogEl.showModal();
                } else {
                  dialogEl.setAttribute('open', '');
                }
              } else {
                if (typeof dialogEl.show === 'function') {
                  dialogEl.show();
                } else {
                  dialogEl.setAttribute('open', '');
                }
              }
            } catch (_) {
              dialogEl.setAttribute('open', '');
            }
          } else {
            try {
              if (typeof dialogEl.close === 'function' && dialogEl.open) {
                dialogEl.close();
              } else {
                dialogEl.removeAttribute('open');
              }
            } catch (_) {
              dialogEl.removeAttribute('open');
            }
          }
          win.Aether?.overlays?.notifyDialogState?.(dialogEl);
          break;
        }
      }
      const titleExpr = cmd.title_expr ?? cmd.titleExpr;
      const msgExpr = cmd.message_expr ?? cmd.messageExpr;
      const resolvedTitle = String(
        (titleExpr !== undefined
          ? typeof win.Aether?.evalExpr === 'function'
            ? win.Aether.evalExpr(
                titleExpr,
                win.Aether?.state,
                element,
                undefined,
                event,
              )
            : titleExpr
          : cmd.title) ?? '',
      );
      const resolvedMessage = String(
        (msgExpr !== undefined
          ? typeof win.Aether?.evalExpr === 'function'
            ? win.Aether.evalExpr(
                msgExpr,
                win.Aether?.state,
                element,
                undefined,
                event,
              )
            : msgExpr
          : cmd.message) ?? '',
      );
      if (
        !tid &&
        !isAlert &&
        !isConfirm &&
        !resolvedTitle &&
        !resolvedMessage &&
        (!cmd.buttons || !cmd.buttons.length)
      ) {
        break;
      }
      if (cmd.buttons && Array.isArray(cmd.buttons) && cmd.buttons.length > 0) {
        if (typeof win.Aether?.dialog?.present !== 'function') {
          await ensureDevicePlugin();
        }
        const showDialog =
          win.Aether?.dialog?.show ?? win.Aether?.overlays?.showDialog;
        if (showDialog) {
          showDialog(resolvedTitle, resolvedMessage, cmd.buttons);
        }
        break;
      }
      // `DialogParams` semantics: a confirm writes its answer, then the
      // button's list runs one level deeper; an untrusted route's dialog is a
      // notice that answers nothing (`present` resolves null).
      if (typeof win.Aether?.dialog?.present !== 'function') {
        await ensureDevicePlugin();
      }
      const present = win.Aether?.dialog?.present;
      if (typeof present !== 'function') break;
      const ok = await present({
        type: isConfirm ? 'confirm' : 'alert',
        title: resolvedTitle,
        message: resolvedMessage,
        confirmLabel: cmd.confirm_label ?? cmd.confirmLabel ?? '',
        cancelLabel: cmd.cancel_label ?? cmd.cancelLabel ?? '',
      });
      if (ok === null) break;
      if (isConfirm && win.Aether?.state) {
        if (targetStateKey) win.Aether.state[targetStateKey] = ok;
        if (targetBinding) win.Aether.state[targetBinding] = ok;
      }
      const list = ok
        ? (cmd.on_confirm ?? cmd.onConfirm)
        : (cmd.on_cancel ?? cmd.onCancel);
      if (Array.isArray(list) && list.length > 0) {
        await executeCommandChain(list, depth + 1, element);
      }
      break;
    }
    case 'server':
    case 'serverAction': {
      const evalField = (raw: unknown) =>
        raw !== undefined
          ? typeof win.Aether?.evalExpr === 'function'
            ? win.Aether.evalExpr(
                raw,
                win.Aether?.state,
                element,
                undefined,
                event,
              )
            : raw
          : undefined;
      const urlExpr = cmd.url_expr ?? cmd.urlExpr;
      const url = String(
        (urlExpr !== undefined ? evalField(urlExpr) : cmd.url) ?? '',
      );
      const paramsExpr = cmd.params_expr ?? cmd.paramsExpr;
      const evaluatedParams =
        paramsExpr !== undefined ? evalField(paramsExpr) : undefined;
      const params =
        evaluatedParams && typeof evaluatedParams === 'object'
          ? evaluatedParams
          : cmd.params || {};
      const headersExpr = cmd.headers_expr ?? cmd.headersExpr;
      const evaluatedHeaders =
        headersExpr !== undefined ? evalField(headersExpr) : cmd.headers;
      // Forbidden headers (cookie, authorization, ...) never leave a typed
      // action (STATE_SEMANTICS.md §6), as on Android and iOS.
      const headers = filterActionRequestHeaders(evaluatedHeaders);
      const bodyExpr = cmd.body_expr ?? cmd.bodyExpr;
      const rawBody =
        bodyExpr !== undefined ? String(evalField(bodyExpr) ?? '') : undefined;
      const responseMode = cmd.response_mode ?? cmd.responseMode;
      const method = cmd.method;
      const responseBinding = String(
        cmd.response_binding ?? cmd.responseBinding ?? '',
      );
      const httpErrorsSucceed = Boolean(
        cmd.http_errors_succeed ?? cmd.httpErrorsSucceed,
      );
      const responseAsText = Boolean(
        cmd.response_as_text ?? cmd.responseAsText,
      );
      const targetStateKey = cmd.target_state_key ?? cmd.targetStateKey ?? '';
      const targetBinding = cmd.target_binding ?? cmd.targetBinding ?? '';
      const errorStateKey = cmd.error_state_key ?? cmd.errorStateKey ?? '';
      const rollbackOnError = Boolean(
        cmd.rollback_on_error ?? cmd.rollbackOnError,
      );
      const rollbackId = cmd.rollback_id ?? cmd.rollbackId ?? '';
      const onSuccess = cmd.on_success ?? cmd.onSuccess;
      const onError = cmd.on_error ?? cmd.onError;
      const optimisticRaw = cmd.optimistic_state ?? cmd.optimisticState;
      const optimisticState =
        typeof optimisticRaw === 'string' &&
        typeof win.Aether?.evalExpr === 'function'
          ? win.Aether.evalExpr(optimisticRaw, win.Aether?.state, element)
          : optimisticRaw;

      const stateTarget = targetStateKey || targetBinding;
      const prevVal =
        stateTarget && win.Aether?.state
          ? win.Aether.state[stateTarget]
          : undefined;

      // `ServerActionParams.web_transport` (proto JSON enum name or number, or
      // the short `'grpc'`) routes the action through the lazy grpc plugin.
      const webTransport =
        cmd.web_transport ?? cmd.webTransport ?? cmd.transport;
      const isGrpc =
        webTransport === 'grpc' ||
        webTransport === 'ACTION_TRANSPORT_GRPC' ||
        webTransport === 2;

      if (win.Aether?.dispatchAction) {
        const res = await win.Aether.dispatchAction(
          url,
          params,
          undefined,
          undefined,
          {
            targetStateKey,
            targetBinding,
            errorStateKey,
            optimisticState,
            rollbackOnError,
            rollbackId,
            invalidateTags: cmd.invalidateTags ?? cmd.invalidate_tags,
            onSuccess,
            onError,
            responseMode,
            method,
            headers,
            rawBody,
            responseBinding,
            httpErrorsSucceed,
            responseAsText,
            auth: Number(cmd.auth ?? 0),
            ...(isGrpc
              ? {
                  transport: 'grpc',
                  grpcPath: cmd.grpc_path ?? cmd.grpcPath ?? '',
                  endpointOrigin:
                    cmd.endpoint_origin ?? cmd.endpointOrigin ?? '',
                  timeoutMs: Number(cmd.timeout_ms ?? cmd.timeoutMs ?? 0),
                }
              : {}),
          },
        );
        if (res !== undefined && win.Aether?.state) {
          applyActionTargets(targetStateKey, targetBinding, res);
        }
      } else {
        // Without the rpc plugin the request is made here, behind the same
        // allowlist an untrusted route's `dispatchAction` checks.
        if (!isTrusted && !isRpcAllowed(url)) {
          console.debug(
            '⚡ [Aether Actions]',
            `🛡️ [Security] Untrusted route blocked from dispatching unallowed action: '${url}'`,
          );
          if (errorStateKey && win.Aether?.state) {
            applyStateDeltaViaStatePlugin(
              {
                [errorStateKey]: `[Aether Security] Network request to '${url}' blocked. Untrusted routes may only dispatch allowlisted RPC endpoints.`,
              },
              ACTION_OPTS,
            );
          }
          break;
        }
        if (optimisticState !== undefined && win.Aether?.state && stateTarget) {
          applyStateDeltaViaStatePlugin(
            {[stateTarget]: optimisticState},
            ACTION_OPTS,
          );
        }
        let wroteResponseMeta = false;
        try {
          const fetchFn = win.Aether?.fetch || fetch;
          const methodStr =
            method === 1 || method === 'HTTP_METHOD_GET' || method === 'GET'
              ? 'GET'
              : method === 3 || method === 'HTTP_METHOD_PUT' || method === 'PUT'
                ? 'PUT'
                : method === 4 ||
                    method === 'HTTP_METHOD_PATCH' ||
                    method === 'PATCH'
                  ? 'PATCH'
                  : method === 5 ||
                      method === 'HTTP_METHOD_DELETE' ||
                      method === 'DELETE'
                    ? 'DELETE'
                    : method === 6 ||
                        method === 'HTTP_METHOD_HEAD' ||
                        method === 'HEAD'
                      ? 'HEAD'
                      : 'POST';
          const hasBody =
            rawBody !== undefined ||
            (methodStr !== 'GET' && methodStr !== 'HEAD');
          // A GET or HEAD has no body: its parameters ride on the query
          // string, as on Android and iOS.
          const r = await fetchFn(
            hasBody ? url : appendQueryParams(url, params),
            {
              method: methodStr,
              headers: {
                ...(hasBody && rawBody === undefined
                  ? {'Content-Type': 'application/json'}
                  : {}),
                ...(headers || {}),
              },
              ...(hasBody
                ? {
                    body:
                      rawBody !== undefined ? rawBody : JSON.stringify(params),
                  }
                : {}),
              ...(isTrusted ? {} : {credentials: 'omit' as RequestCredentials}),
              aetherAuth: {
                kind: 'server_action',
                endpointAuth: Number(cmd.auth ?? 0),
                trusted: isTrusted,
              },
            } as RequestInit,
          );
          if (responseBinding && win.Aether?.state) {
            applyStateDeltaViaStatePlugin(
              {[responseBinding]: {ok: r.ok, status: r.status}},
              ACTION_OPTS,
            );
            wroteResponseMeta = true;
          }
          if (!r.ok && !httpErrorsSucceed) {
            const endpointAuth = Number(cmd.auth ?? 0);
            const isAuthAction =
              endpointAuth > 1 ||
              Boolean(win.Aether?.auth?.isAuthEnabledForAction?.(endpointAuth));
            if (r.status === 401 && isAuthAction) {
              win.Aether?.auth?.markSignedOut?.();
              throw new Error('unauthenticated');
            }
            throw new Error(String(r.status));
          }
          const text = await r.text();
          let data: unknown = text;
          if (!responseAsText) {
            try {
              data = JSON.parse(text);
            } catch {
              data = text;
            }
          }
          if (win.Aether?.state) {
            applyActionTargets(targetStateKey, targetBinding, data);
          }
          if (onSuccess) {
            if (Array.isArray(onSuccess)) {
              await executeCommandChain(onSuccess, depth + 1, element);
            } else {
              executeAction(onSuccess, element, depth + 1);
            }
          }
        } catch (err: any) {
          // `<r>` is written once a response arrives; without one it reads
          // `{ok: false, status: 0}` (STATE_SEMANTICS.md §6).
          if (win.Aether?.state) {
            const errDelta: Record<string, unknown> = {};
            if (responseBinding && !wroteResponseMeta) {
              errDelta[responseBinding] = {ok: false, status: 0};
            }
            if (rollbackOnError && stateTarget && prevVal !== undefined) {
              errDelta[stateTarget] = prevVal;
            }
            if (errorStateKey) {
              errDelta[errorStateKey] = String(err?.message || err);
            }
            if (Object.keys(errDelta).length > 0) {
              applyStateDeltaViaStatePlugin(errDelta, ACTION_OPTS);
            }
          }
          if (onError) {
            if (Array.isArray(onError)) {
              await executeCommandChain(onError, depth + 1, element);
            } else {
              executeAction(onError, element, depth + 1);
            }
          }
        }
      }
      break;
    }
    case 'delayed': {
      const delayExpr = cmd.delay_ms_expr ?? cmd.delayMsExpr;
      const rawDelay = Math.max(
        0,
        Number(
          delayExpr !== undefined
            ? typeof win.Aether?.evalExpr === 'function'
              ? win.Aether.evalExpr(
                  delayExpr,
                  win.Aether?.state,
                  element,
                  undefined,
                  event,
                )
              : delayExpr
            : (cmd.delay_ms ?? cmd.delayMs ?? 0),
        ) || 0,
      );
      const safeDelay =
        !isTrusted && rawDelay < AE.SECURITY_MIN_DELAY_MS_UNTRUSTED
          ? AE.SECURITY_MIN_DELAY_MS_UNTRUSTED
          : rawDelay;
      if (!isTrusted && depth >= AE.SECURITY_MAX_RECURSION_DEPTH_UNTRUSTED) {
        console.debug(
          '⚡ [Aether Actions]',
          `🛡️ [Security] Blocked nested delayed command exceeding max depth ${AE.SECURITY_MAX_RECURSION_DEPTH_UNTRUSTED} on untrusted route (depth=${depth}).`,
        );
        break;
      }
      setTimeout(() => {
        if (cmd.command) {
          if (Array.isArray(cmd.command)) {
            const subList =
              !isTrusted &&
              cmd.command.length > AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED
                ? cmd.command.slice(0, AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED)
                : cmd.command;
            for (const sub of subList) {
              executeSingleCommand(sub, depth + 1, element);
            }
          } else if (typeof cmd.command === 'string') {
            executeAction(cmd.command, undefined, depth + 1);
          } else if (typeof cmd.command === 'object') {
            executeSingleCommand(cmd.command, depth + 1, element);
          }
        }
      }, safeDelay);
      break;
    }
    case 'setTimer':
    case 'cancelTimer': {
      // The timer registry below (`setTimer`), which applies the untrusted
      // minimum interval and ends a screen's timers with it
      // (STATE_SEMANTICS.md §11.2).
      const evalField = (value: unknown) =>
        typeof win.Aether?.evalExpr === 'function'
          ? win.Aether.evalExpr(
              value,
              win.Aether?.state,
              element,
              undefined,
              event,
            )
          : value;
      const idExpr = cmd.timer_id_expr ?? cmd.timerIdExpr;
      const id =
        idExpr !== undefined
          ? String(evalField(idExpr) ?? '')
          : String(cmd.timer_id ?? cmd.timerId ?? '');
      if (actionType === 'cancelTimer') {
        win.Aether?.cancelTimer?.(id);
        break;
      }
      if (!isTrusted && depth >= AE.SECURITY_MAX_RECURSION_DEPTH_UNTRUSTED) {
        console.debug(
          '⚡ [Aether Actions]',
          `🛡️ [Security] Blocked nested timer exceeding max depth ${AE.SECURITY_MAX_RECURSION_DEPTH_UNTRUSTED} on untrusted route (depth=${depth}).`,
        );
        break;
      }
      const msExpr = cmd.interval_ms_expr ?? cmd.intervalMsExpr;
      const ms =
        msExpr !== undefined
          ? evalField(msExpr)
          : (cmd.interval_ms ?? cmd.intervalMs ?? 0);
      const list: any[] = Array.isArray(cmd.commands) ? cmd.commands : [];
      const capped =
        !isTrusted && list.length > AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED
          ? list.slice(0, AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED)
          : list;
      win.Aether?.setTimer?.(id, ms, Boolean(cmd.repeat), () => {
        void executeCommandChain(capped, depth + 1, element);
      });
      break;
    }
    case 'parallel': {
      const errorStateKey = cmd.error_state_key ?? cmd.errorStateKey ?? '';
      const onSuccess = cmd.on_success ?? cmd.onSuccess;
      const onError = cmd.on_error ?? cmd.onError;
      const handlesErrors = Boolean(
        errorStateKey || (Array.isArray(onError) && onError.length > 0),
      );
      try {
        if (Array.isArray(cmd.commands)) {
          const list =
            !isTrusted &&
            cmd.commands.length > AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED
              ? cmd.commands.slice(0, AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED)
              : cmd.commands;
          if (
            !isTrusted &&
            cmd.commands.length > AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED
          ) {
            console.debug(
              '⚡ [Aether Actions]',
              `🛡️ [Security] Parallel batch truncated to max ${AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED} commands on untrusted route (received ${cmd.commands.length}).`,
            );
          }
          await Promise.all(
            list.map((sub: any) => executeSingleCommand(sub, depth, element)),
          );
        }
        if (Array.isArray(onSuccess) && onSuccess.length > 0) {
          await executeCommandChain(onSuccess, depth + 1, element, event);
        }
      } catch (err) {
        if (!handlesErrors) throw err;
        const message = String((err as Error)?.message ?? err);
        if (errorStateKey && win.Aether?.state) {
          win.Aether.state[errorStateKey] = message;
        }
        if (Array.isArray(onError) && onError.length > 0) {
          await executeCommandChain(onError, depth + 1, element, event);
        }
      }
      break;
    }
    case 'sequence': {
      if (Array.isArray(cmd.commands)) {
        const list =
          !isTrusted &&
          cmd.commands.length > AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED
            ? cmd.commands.slice(0, AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED)
            : cmd.commands;
        await executeCommandChain(list, depth, element);
      }
      break;
    }
    case 'invokeHostFunction':
    case 'invoke_host_function': {
      const functionId = String(cmd.function_id ?? cmd.functionId ?? '');
      const instanceId = String(cmd.instance_id ?? cmd.instanceId ?? '');
      const payload = String(cmd.payload ?? '');
      const payloadType = String(cmd.payload_type ?? cmd.payloadType ?? '');
      const rawArgs = cmd.args && typeof cmd.args === 'object' ? cmd.args : {};
      const args: Record<string, unknown> = {};
      for (const [k, v] of Object.entries(rawArgs)) {
        if (
          typeof v === 'string' &&
          typeof win.Aether?.evalExpr === 'function'
        ) {
          args[k] = win.Aether.evalExpr(
            v,
            win.Aether?.state,
            element,
            undefined,
            event,
          );
        } else {
          args[k] = v;
        }
      }
      const passEvent = Boolean(cmd.pass_event ?? cmd.passEvent);
      host.invoke(
        {
          functionId,
          instanceId,
          args,
          payload,
          payloadType,
          ...(passEvent ? {event} : {}),
        },
        event,
      );
      break;
    }
    case 'auth': {
      const rawOp = cmd.op ?? 0;
      const opStr = String(rawOp).toLowerCase();
      let opName: 'sign_in' | 'sign_out' | 'switch_account' | 'refresh' =
        'sign_in';
      if (
        rawOp === 1 ||
        opStr === '1' ||
        opStr === 'sign_out' ||
        opStr === 'signout' ||
        opStr === 'auth_op_sign_out'
      ) {
        opName = 'sign_out';
      } else if (
        rawOp === 2 ||
        opStr === '2' ||
        opStr === 'switch_account' ||
        opStr === 'switchaccount' ||
        opStr === 'auth_op_switch_account'
      ) {
        opName = 'switch_account';
      } else if (
        rawOp === 3 ||
        opStr === '3' ||
        opStr === 'refresh' ||
        opStr === 'auth_op_refresh'
      ) {
        opName = 'refresh';
      }
      const accountIdExpr = cmd.account_id_expr ?? cmd.accountIdExpr;
      const accountId = String(
        (accountIdExpr !== undefined
          ? typeof win.Aether?.evalExpr === 'function'
            ? win.Aether.evalExpr(
                accountIdExpr,
                win.Aether?.state,
                element,
                undefined,
                event,
              )
            : ''
          : (cmd.account_id ?? cmd.accountId)) ?? '',
      );
      const loginHint = String(cmd.login_hint ?? cmd.loginHint ?? '');
      const onSuccess = cmd.on_success ?? cmd.onSuccess;
      const onError = cmd.on_error ?? cmd.onError;
      const dispatch = win.Aether?.auth?._dispatch;
      if (typeof dispatch === 'function') {
        await dispatch({
          op: opName,
          accountId,
          loginHint,
          trusted: isTrusted,
          // §22 rule 5: only a real gesture counts (an `onAppear` or timer
          // event carries an event object but no activation).
          userActivated: hasTransientUserActivation(),
          onSuccess: Array.isArray(onSuccess)
            ? () => executeCommandChain(onSuccess, depth + 1, element, event)
            : undefined,
          onError: Array.isArray(onError)
            ? (errCode: string) =>
                executeCommandChain(onError, depth + 1, element, {
                  ...(event && typeof event === 'object' ? event : {}),
                  error: errCode,
                })
            : undefined,
        });
      }
      break;
    }
    case 'notifications': {
      const rawOp = cmd.op ?? 0;
      const opStr = String(rawOp).toLowerCase();
      let opName: 'request_permission' | 'register' | 'unregister' =
        'request_permission';
      if (
        rawOp === 1 ||
        opStr === '1' ||
        opStr === 'register' ||
        opStr === 'notifications_op_register'
      ) {
        opName = 'register';
      } else if (
        rawOp === 2 ||
        opStr === '2' ||
        opStr === 'unregister' ||
        opStr === 'notifications_op_unregister'
      ) {
        opName = 'unregister';
      }
      const onSuccess = cmd.on_success ?? cmd.onSuccess;
      const onError = cmd.on_error ?? cmd.onError;
      const dispatch =
        win.Aether?.notifications?._dispatch ??
        defaultDispatchNotificationsCommand;
      await dispatch({
        op: opName,
        trusted: isTrusted,
        userActivated: hasTransientUserActivation(),
        onSuccess: Array.isArray(onSuccess)
          ? () => executeCommandChain(onSuccess, depth + 1, element, event)
          : undefined,
        onError: Array.isArray(onError)
          ? (errCode: string) =>
              executeCommandChain(onError, depth + 1, element, {
                ...(event && typeof event === 'object' ? event : {}),
                error: errCode,
              })
          : undefined,
      });
      break;
    }
    default:
      break;
  }
}

// ---------------------------------------------------------------------------
// Data-bound commands (`Action.commands_ref`)
// ---------------------------------------------------------------------------

/** Manifest id of the page's `{key: handlerId}` command table (SSR `COMMAND_TABLE_MANIFEST_ID`). */
export const COMMAND_TABLE_MANIFEST_ID = 'e_command_table';

/**
 * Per-window delta-time overrides for the command table (`StatePatchOperation.command_key`).
 * A `null` entry marks a key that was explicitly removed by a `PATCH_OP_REMOVE` delta op
 * (shadowing any SSR `e_command_table` entry of the same name).
 */
const commandTableOverrides = new WeakMap<
  object,
  Map<string, Array<Record<string, any>> | null>
>();

function getCommandTableOverrides(
  win: any,
): Map<string, Array<Record<string, any>> | null> | null {
  if (!win || typeof win !== 'object') return null;
  let map = commandTableOverrides.get(win);
  if (!map) {
    map = new Map();
    commandTableOverrides.set(win, map);
  }
  return map;
}

function unwrapProtoLiteralValue(v: any): any {
  if (v === null || v === undefined || typeof v !== 'object') return v;
  if (Array.isArray(v)) return v.map(unwrapProtoLiteralValue);
  if ('string_value' in v) return v.string_value;
  if ('stringValue' in v) return v.stringValue;
  if ('double_value' in v) return v.double_value;
  if ('doubleValue' in v) return v.doubleValue;
  if ('bool_value' in v) return v.bool_value;
  if ('boolValue' in v) return v.boolValue;
  if ('int_value' in v) return Number(v.int_value);
  if ('intValue' in v) return Number(v.intValue);
  if ('list_value' in v || 'listValue' in v) {
    // `LiteralList.items`.
    const lv = v.list_value ?? v.listValue;
    const items = Array.isArray(lv) ? lv : lv?.items;
    return Array.isArray(items) ? items.map(unwrapProtoLiteralValue) : [];
  }
  if ('struct_value' in v || 'structValue' in v) {
    const sv = v.struct_value ?? v.structValue;
    const fields = sv?.fields && typeof sv.fields === 'object' ? sv.fields : sv;
    const out: Record<string, any> = {};
    if (fields && typeof fields === 'object') {
      for (const [k, fv] of Object.entries(fields)) {
        // Server data: `__proto__` must not become a prototype assignment.
        if (isForbiddenStateKey(k)) continue;
        out[k] = unwrapProtoLiteralValue(fv);
      }
    }
    return out;
  }
  // An unset `LiteralValue` (`{}`) is null, as in the core. Anything else is
  // already a plain JS value.
  return Object.keys(v).length === 0 ? null : v;
}

const HAPTIC_PATTERN_NAMES: Record<string | number, string> = {
  0: 'selection',
  1: 'light',
  2: 'medium',
  3: 'heavy',
  4: 'success',
  5: 'warning',
  6: 'error',
  7: 'custom',
  HAPTIC_PATTERN_SELECTION: 'selection',
  HAPTIC_PATTERN_IMPACT_LIGHT: 'light',
  HAPTIC_PATTERN_IMPACT_MEDIUM: 'medium',
  HAPTIC_PATTERN_IMPACT_HEAVY: 'heavy',
  HAPTIC_PATTERN_NOTIFICATION_SUCCESS: 'success',
  HAPTIC_PATTERN_NOTIFICATION_WARNING: 'warning',
  HAPTIC_PATTERN_NOTIFICATION_ERROR: 'error',
  HAPTIC_PATTERN_CUSTOM: 'custom',
};

/**
 * The expression fields of each `Command` params message (layout.proto), by
 * their proto-JSON (snake_case) names. `LET` / `FOR_EACH` are absent: they
 * exist only to bind expressions, so they are always refused. Mirrors
 * core/src/server_commands.rs; conformance/server_commands_test.rs checks
 * both against layout.proto.
 */
const SERVER_COMMAND_EXPR_FIELDS: Record<string, readonly string[]> = {
  set_state_params: ['value_expr', 'key_expr'],
  navigate_params: ['screen_id_expr'],
  delayed_command_params: ['delay_ms_expr'],
  server_action_params: [
    'optimistic_state',
    'url_expr',
    'params_expr',
    'headers_expr',
    'body_expr',
  ],
  fetch_resource_params: ['url_expr'],
  invalidate_resources_params: ['tag_pattern_expr'],
  focus_node_params: ['target_node_id_expr'],
  blur_node_params: ['target_node_id_expr'],
  scroll_into_view_params: ['target_node_id_expr'],
  scroll_node_params: [
    'item_index_expr',
    'target_node_id_expr',
    'x_expr',
    'y_expr',
  ],
  dialog_params: ['message_expr', 'title_expr'],
  toggle_class_params: ['target_node_id_expr', 'class_name_expr'],
  set_metadata_params: ['title_expr'],
  clipboard_params: ['text_expr'],
  share_params: ['title_expr', 'text_expr', 'url_expr', 'dialog_title_expr'],
  set_locale_params: ['locale_expr'],
  invoke_host_function_params: ['args'],
  conditional_params: ['condition'],
  set_timer_params: ['timer_id_expr', 'interval_ms_expr'],
  cancel_timer_params: ['timer_id_expr'],
  media_control_params: [
    'target_node_id_expr',
    'seek_time_seconds_expr',
    'volume_expr',
    'muted_expr',
    'playback_rate_expr',
  ],
  auth_params: ['account_id_expr'],
};

/** The fields of a params message that hold nested commands. */
const NESTED_COMMAND_LISTS = [
  'commands',
  'on_success',
  'on_error',
  'on_confirm',
  'on_cancel',
  'then_commands',
  'else_commands',
] as const;

function snakeToCamel(name: string): string {
  return name.replace(/_([a-z])/g, (_, c: string) => c.toUpperCase());
}

/** Reads `name` from a proto-JSON object in either spelling. */
function field(obj: Record<string, any>, name: string): any {
  return obj[name] ?? obj[snakeToCamel(name)];
}

/** Whether an expression field holds a value. */
function isSetExpr(v: unknown): boolean {
  return v !== undefined && v !== null;
}

/**
 * Whether a server-sent command (a `command_key` delta's, decoded from
 * proto-JSON or the wire) carries an expression anywhere, nested commands
 * included, or is a `LET` / `FOR_EACH`. Server-sent commands take fixed values
 * only on every client (STATE_SEMANTICS.md §8): such a command is dropped
 * whole, as the core drops it.
 */
export function serverCommandCarriesExpr(raw: unknown): boolean {
  if (!raw || typeof raw !== 'object') return false;
  const cmd = raw as Record<string, any>;
  if (field(cmd, 'for_each_params') || field(cmd, 'let_params')) return true;
  if (isSetExpr(field(cmd, 'once_key'))) return true;
  const nested = (list: unknown) =>
    Array.isArray(list) && list.some((c) => serverCommandCarriesExpr(c));
  for (const [paramsName, exprFields] of Object.entries(
    SERVER_COMMAND_EXPR_FIELDS,
  )) {
    const p = field(cmd, paramsName);
    if (!p || typeof p !== 'object') continue;
    for (const f of exprFields) {
      const v = field(p, f);
      if (f === 'args') {
        if (v && typeof v === 'object' && Object.keys(v).length > 0)
          return true;
      } else if (isSetExpr(v)) {
        return true;
      }
    }
  }
  const patches = field(cmd, 'patch_entities_params')?.patches;
  if (Array.isArray(patches)) {
    for (const patch of patches) {
      if (!patch || typeof patch !== 'object') continue;
      if (isSetExpr(field(patch, 'entity_id_expr'))) return true;
      const fields = patch.fields;
      if (
        Array.isArray(fields) &&
        fields.some((f) => f && isSetExpr(field(f, 'value_expr')))
      ) {
        return true;
      }
    }
  }
  const shareFiles = field(cmd, 'share_params')?.files;
  if (Array.isArray(shareFiles)) {
    for (const sf of shareFiles) {
      if (!sf || typeof sf !== 'object') continue;
      if (
        isSetExpr(field(sf, 'filename_expr')) ||
        isSetExpr(field(sf, 'mime_type_expr')) ||
        isSetExpr(field(sf, 'data_expr')) ||
        isSetExpr(field(sf, 'url_expr'))
      ) {
        return true;
      }
    }
  }
  for (const paramsName of [
    ...Object.keys(SERVER_COMMAND_EXPR_FIELDS),
    'parallel_command_params',
    'camera_params',
    'batch_params',
    'notifications_params',
  ]) {
    const p = field(cmd, paramsName);
    if (!p || typeof p !== 'object') continue;
    for (const listName of NESTED_COMMAND_LISTS) {
      if (nested(field(p, listName))) return true;
    }
    const single = field(p, 'command');
    if (
      single &&
      typeof single === 'object' &&
      serverCommandCarriesExpr(single)
    ) {
      return true;
    }
  }
  return false;
}

/**
 * A normalized command for `executeSingleCommand`. The discriminator is set as
 * `__action_type`, which `executeSingleCommand` reads first, so a param that is
 * itself named `type`, `action` or `command` (`ClipboardParams.action`,
 * `MediaControlParams.command`, ...) keeps its meaning instead of being taken
 * for the command kind.
 */
function kinded(
  kind: string,
  params: Record<string, any>,
  extra?: Record<string, any>,
): Record<string, any> {
  return {...params, ...extra, __action_type: kind};
}

/**
 * Normalizes either a flat `executeSingleCommand` object (`{type: 'setState', key: 'x', value: 1}`)
 * or a protobuf-JSON / wire-decoded `Command` (`{type: 'COMMAND_TYPE_TOGGLE_STATE', toggle_state_params: {key: 'b'}}`)
 * into the flat shape consumed by `executeSingleCommand`. Returns null for a
 * command that carries an expression ([serverCommandCarriesExpr]).
 */
export function normalizeProtoCommand(raw: any): Record<string, any> | null {
  if (!raw || typeof raw !== 'object') return null;
  if (serverCommandCarriesExpr(raw)) {
    console.warn(
      '⚡ [Aether Actions]',
      '⚠️ Dropped a server-sent command that carries an expression; server-sent commands take fixed values only.',
    );
    return null;
  }
  // A wire-decoded command (`decodeCommand` in grpc.ts) carries `LiteralValue`s
  // as JS values already; proto-JSON carries them as `{string_value: ...}`.
  const literal = (v: unknown) =>
    raw.__wire === true ? (v ?? null) : unwrapProtoLiteralValue(v ?? null);
  const params = (snake: string, camel: string) => {
    const p = raw[snake] ?? raw[camel];
    return p && typeof p === 'object' ? (p as Record<string, any>) : null;
  };

  const pToggle = params('toggle_state_params', 'toggleStateParams');
  if (pToggle) return kinded('toggleState', pToggle);

  const pSetState = params('set_state_params', 'setStateParams');
  if (pSetState) {
    // An unset `value` writes null, as in the core; it never deletes.
    return kinded('setState', pSetState, {value: literal(pSetState.value)});
  }

  const pNav = params('navigate_params', 'navigateParams');
  if (pNav) return kinded('navigate', pNav);

  const pFocus = params('focus_node_params', 'focusNodeParams');
  if (pFocus) return kinded('focusNode', pFocus);
  const pBlur = params('blur_node_params', 'blurNodeParams');
  if (pBlur) return kinded('blurNode', pBlur);
  const pScrollIntoView = params(
    'scroll_into_view_params',
    'scrollIntoViewParams',
  );
  if (pScrollIntoView) return kinded('scrollIntoView', pScrollIntoView);
  const pScrollNode = params('scroll_node_params', 'scrollNodeParams');
  if (pScrollNode) return kinded('scrollNode', pScrollNode);
  // `command` here is the `MediaCommand` enum.
  const pMedia = params('media_control_params', 'mediaControlParams');
  if (pMedia) return kinded('mediaControl', pMedia);
  const pToggleClass = params('toggle_class_params', 'toggleClassParams');
  if (pToggleClass) return kinded('toggleClass', pToggleClass);
  const pMeta = params('set_metadata_params', 'setMetadataParams');
  if (pMeta) return kinded('setMetadata', pMeta);

  const pLocale = params('set_locale_params', 'setLocaleParams');
  if (pLocale) return kinded('setLocale', pLocale);

  const pConditional = params('conditional_params', 'conditionalParams');
  if (pConditional) {
    // A server-sent conditional has no condition (it would be an
    // expression), so it always runs its else list.
    const condition = pConditional.condition;
    const thenCmds = pConditional.then_commands ?? pConditional.thenCommands;
    const elseCmds = pConditional.else_commands ?? pConditional.elseCommands;
    return kinded(
      'conditional',
      {},
      {
        condition,
        then_commands: normalizeCommandList(thenCmds),
        else_commands: normalizeCommandList(elseCmds),
      },
    );
  }

  const pDialog = params('dialog_params', 'dialogParams');
  if (pDialog) {
    const onConfirm = pDialog.on_confirm ?? pDialog.onConfirm;
    const onCancel = pDialog.on_cancel ?? pDialog.onCancel;
    return kinded('dialog', pDialog, {
      ...(onConfirm ? {on_confirm: normalizeCommandList(onConfirm)} : {}),
      ...(onCancel ? {on_cancel: normalizeCommandList(onCancel)} : {}),
    });
  }

  // `action` here is the `ClipboardParams.Action` / `CameraParams.Action` enum.
  const pClipboard = params('clipboard_params', 'clipboardParams');
  if (pClipboard) {
    const onSuccess = pClipboard.on_success ?? pClipboard.onSuccess;
    const onError = pClipboard.on_error ?? pClipboard.onError;
    return kinded('clipboard', pClipboard, {
      ...(onSuccess ? {on_success: normalizeCommandList(onSuccess)} : {}),
      ...(onError ? {on_error: normalizeCommandList(onError)} : {}),
    });
  }
  const pShare = params('share_params', 'shareParams');
  if (pShare) return kinded('share', pShare);
  const pHaptic = params('haptic_params', 'hapticParams');
  if (pHaptic) {
    const rawPattern = pHaptic.pattern;
    return kinded('haptic', pHaptic, {
      pattern:
        rawPattern !== undefined && rawPattern in HAPTIC_PATTERN_NAMES
          ? HAPTIC_PATTERN_NAMES[rawPattern]
          : (rawPattern ?? 'selection'),
    });
  }
  const pCamera = params('camera_params', 'cameraParams');
  if (pCamera) {
    const onSuccess = pCamera.on_success ?? pCamera.onSuccess;
    const onError = pCamera.on_error ?? pCamera.onError;
    return kinded('camera', pCamera, {
      ...(onSuccess ? {on_success: normalizeCommandList(onSuccess)} : {}),
      ...(onError ? {on_error: normalizeCommandList(onError)} : {}),
    });
  }
  const pInvalidate = params(
    'invalidate_resources_params',
    'invalidateResourcesParams',
  );
  if (pInvalidate) return kinded('invalidateResources', pInvalidate);
  const pFetchResource = params('fetch_resource_params', 'fetchResourceParams');
  if (pFetchResource) {
    const onSuccess = pFetchResource.on_success ?? pFetchResource.onSuccess;
    const onError = pFetchResource.on_error ?? pFetchResource.onError;
    return kinded('fetchResource', pFetchResource, {
      ...(onSuccess ? {on_success: normalizeCommandList(onSuccess)} : {}),
      ...(onError ? {on_error: normalizeCommandList(onError)} : {}),
    });
  }
  const pPatchEntities = params('patch_entities_params', 'patchEntitiesParams');
  if (pPatchEntities) {
    // `EntityPatch` messages, in the `EntityPatchSpec` shape
    // `Aether.entities.applyPatches` takes. A field value (`value_expr`) and an
    // `entity_id_expr` are expressions, which a server-sent command cannot
    // carry (STATE_SEMANTICS.md §8): such a patch drops the whole command.
    const rawPatches = Array.isArray(pPatchEntities.patches)
      ? pPatchEntities.patches
      : [];
    const patches: Array<Record<string, unknown>> = [];
    for (const p of rawPatches) {
      if (!p || typeof p !== 'object') return null;
      const idExpr = p.entity_id_expr ?? p.entityIdExpr;
      if (
        (Array.isArray(p.fields) && p.fields.length > 0) ||
        (idExpr !== undefined && idExpr !== null)
      ) {
        console.warn(
          '⚡ [Aether Actions]',
          '⚠️ Dropped a server-sent patchEntities that carries an expression.',
        );
        return null;
      }
      const kind =
        p.kind === 1 || p.kind === 'KIND_MERGE'
          ? 'merge'
          : p.kind === 2 || p.kind === 'KIND_DELETE'
            ? 'delete'
            : null;
      if (!kind) return null;
      const removeFields = p.remove_fields ?? p.removeFields;
      const rollbackId = p.rollback_id ?? p.rollbackId;
      patches.push({
        kind,
        entityType: String(p.entity_type ?? p.entityType ?? ''),
        id: String(p.entity_id ?? p.entityId ?? ''),
        ...(Array.isArray(removeFields) ? {removeFields} : {}),
        ...(rollbackId ? {rollbackId: String(rollbackId)} : {}),
      });
    }
    return kinded('patchEntities', {}, {patches});
  }
  const pSerializeForm = params('serialize_form_params', 'serializeFormParams');
  if (pSerializeForm) return kinded('serializeForm', pSerializeForm);

  const pDelayed = params('delayed_command_params', 'delayedCommandParams');
  if (pDelayed) {
    const nested = pDelayed.command;
    return kinded(
      'delayed',
      {},
      {
        delay_ms: pDelayed.delay_ms ?? pDelayed.delayMs ?? 0,
        command:
          nested && typeof nested === 'object'
            ? normalizeProtoCommand(nested)
            : undefined,
      },
    );
  }

  const pSetTimer = params('set_timer_params', 'setTimerParams');
  if (pSetTimer) {
    return kinded(
      'setTimer',
      {},
      {
        timer_id: pSetTimer.timer_id ?? pSetTimer.timerId ?? '',
        interval_ms: pSetTimer.interval_ms ?? pSetTimer.intervalMs ?? 0,
        repeat: Boolean(pSetTimer.repeat),
        commands: normalizeCommandList(pSetTimer),
      },
    );
  }
  const pCancelTimer = params('cancel_timer_params', 'cancelTimerParams');
  if (pCancelTimer) {
    return kinded(
      'cancelTimer',
      {},
      {timer_id: pCancelTimer.timer_id ?? pCancelTimer.timerId ?? ''},
    );
  }

  const pParallel = params('parallel_command_params', 'parallelCommandParams');
  if (pParallel) {
    const onSuccess = pParallel.on_success ?? pParallel.onSuccess;
    const onError = pParallel.on_error ?? pParallel.onError;
    return kinded('parallel', pParallel, {
      commands: normalizeCommandList(pParallel),
      ...(onSuccess ? {on_success: normalizeCommandList(onSuccess)} : {}),
      ...(onError ? {on_error: normalizeCommandList(onError)} : {}),
    });
  }
  const pBatch = params('batch_params', 'batchParams');
  if (pBatch) {
    return kinded('batch', {}, {commands: normalizeCommandList(pBatch)});
  }

  const pServer = params('server_action_params', 'serverActionParams');
  if (pServer) {
    const onSuccess = pServer.on_success ?? pServer.onSuccess;
    const onError = pServer.on_error ?? pServer.onError;
    const out = kinded('serverAction', pServer, {
      ...(onSuccess ? {on_success: normalizeCommandList(onSuccess)} : {}),
      ...(onError ? {on_error: normalizeCommandList(onError)} : {}),
    });
    // `map<string, LiteralValue> params`.
    if (pServer.params && typeof pServer.params === 'object') {
      const unwrapped: Record<string, unknown> = {};
      for (const [k, v] of Object.entries(pServer.params)) {
        if (!isForbiddenStateKey(k)) unwrapped[k] = literal(v);
      }
      out.params = unwrapped;
    }
    return out;
  }

  const pHost = params(
    'invoke_host_function_params',
    'invokeHostFunctionParams',
  );
  if (pHost) {
    // `args` is a map of expressions, so a server-sent call has none.
    return kinded('invokeHostFunction', pHost, {args: {}});
  }

  const pAuth = params('auth_params', 'authParams');
  if (pAuth) {
    const onSuccess = pAuth.on_success ?? pAuth.onSuccess;
    const onError = pAuth.on_error ?? pAuth.onError;
    return kinded('auth', pAuth, {
      ...(onSuccess ? {on_success: normalizeCommandList(onSuccess)} : {}),
      ...(onError ? {on_error: normalizeCommandList(onError)} : {}),
    });
  }

  const pNotif = params('notifications_params', 'notificationsParams');
  if (pNotif) {
    const onSuccess = pNotif.on_success ?? pNotif.onSuccess;
    const onError = pNotif.on_error ?? pNotif.onError;
    return kinded('notifications', pNotif, {
      ...(onSuccess ? {on_success: normalizeCommandList(onSuccess)} : {}),
      ...(onError ? {on_error: normalizeCommandList(onError)} : {}),
    });
  }

  // Param-less commands.
  if (raw.type === 'COMMAND_TYPE_BLUR_NODE' || raw.type === 9) {
    return kinded('blurNode', raw);
  }
  if (raw.type === 'COMMAND_TYPE_SERIALIZE_FORM' || raw.type === 20) {
    return kinded('serializeForm', raw);
  }

  // Already the flat `executeSingleCommand` shape.
  return raw;
}

export function normalizeCommandList(raw: unknown): Array<Record<string, any>> {
  if (!raw) return [];
  const list = Array.isArray(raw)
    ? raw
    : typeof raw === 'object' && Array.isArray((raw as any).commands)
      ? (raw as any).commands
      : [];
  const out: Array<Record<string, any>> = [];
  for (const item of list) {
    const norm = normalizeProtoCommand(item);
    if (norm) out.push(norm);
  }
  return out;
}

/**
 * Adds or replaces a command-table entry at runtime (`StatePatchOperation.command_key`).
 */
export function setCommandTableEntry(key: string, rawCommands: unknown): void {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (!win || !key) return;
  const overrides = getCommandTableOverrides(win);
  if (!overrides) return;
  overrides.set(key, normalizeCommandList(rawCommands));
}

/**
 * Removes a command-table entry at runtime (`PATCH_OP_REMOVE` with `command_key`),
 * shadowing any static SSR entry under the same key.
 */
export function removeCommandTableEntry(key: string): void {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (!win || !key) return;
  const overrides = getCommandTableOverrides(win);
  if (!overrides) return;
  // A tombstone is needed only to shadow a static SSR entry.
  if (Object.prototype.hasOwnProperty.call(readCommandTable(win), key)) {
    overrides.set(key, null);
  } else {
    overrides.delete(key);
  }
}

/** Clears all runtime command-table overrides for the current window. */
export function clearCommandTableOverrides(): void {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (!win || typeof win !== 'object') return;
  commandTableOverrides.delete(win);
}

/**
 * Command-table keys named by a `commands_ref` value, in order: a key or (nested) lists of keys.
 * As in the core (`collect_command_keys`), only non-empty strings are keys; anything else
 * contributes nothing.
 */
export function collectCommandKeys(
  value: unknown,
  out: string[] = [],
): string[] {
  if (Array.isArray(value)) {
    for (const v of value) collectCommandKeys(v, out);
  } else if (typeof value === 'string' && value) {
    out.push(value);
  }
  return out;
}

function readCommandTable(win: any): Record<string, string> {
  const manifest = win[AE.EXPANDO_EXPR_MANIFEST] || win.__ae_expr_manifest;
  const entry = manifest?.[COMMAND_TABLE_MANIFEST_ID];
  let table: unknown;
  try {
    if (typeof win.Aether?.evalExpr === 'function' && entry !== undefined) {
      table = win.Aether.evalExpr(COMMAND_TABLE_MANIFEST_ID, win.Aether?.state);
    } else if (typeof entry === 'function') {
      table = entry(win.Aether?.state, {}, win.Aether, undefined);
    }
  } catch (_) {}
  return table && typeof table === 'object'
    ? (table as Record<string, string>)
    : {};
}

/**
 * Runs the command-table entries a `commands_ref` evaluated to, in order. A
 * null or empty value runs nothing; an unknown key is logged and skipped.
 * Runtime delta overrides (`setCommandTableEntry` / `removeCommandTableEntry`)
 * take precedence over the static SSR `e_command_table` manifest entry.
 *
 * As in the core, every referenced command is one ordered list under one
 * untrusted batch cap: an SSR handler id counts as one step, and each step
 * finishes before the next starts. Steps up to the first async command run
 * synchronously, inside the triggering event.
 */
export function runCommandsRef(value: unknown, event?: any): void {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (!win) return;
  const keys = collectCommandKeys(value);
  if (!keys.length) return;
  const overrides = commandTableOverrides.get(win);
  const table = readCommandTable(win);
  const steps: Array<string | Record<string, any>> = [];
  for (const key of keys) {
    if (overrides && overrides.has(key)) {
      const dynamicCmds = overrides.get(key);
      if (dynamicCmds) {
        steps.push(...dynamicCmds);
        continue;
      }
    } else {
      const id = Object.prototype.hasOwnProperty.call(table, key)
        ? table[key]
        : undefined;
      if (typeof id === 'string' && id) {
        steps.push(id);
        continue;
      }
    }
    console.debug(
      '⚡ [Aether Actions]',
      `⚠️ commands_ref: unknown command key ${JSON.stringify(key)}`,
    );
  }
  if (!steps.length) return;
  const isTrusted =
    typeof win.Aether?.isCurrentRouteTrusted === 'function'
      ? win.Aether.isCurrentRouteTrusted()
      : (win[AE.ID_SYSTEM]?.is_trusted ?? false);
  let list = steps;
  if (!isTrusted && steps.length > AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED) {
    console.debug(
      '⚡ [Aether Actions]',
      `🛡️ [Security] commands_ref truncated to max ${AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED} commands on untrusted route (received ${steps.length}).`,
    );
    list = steps.slice(0, AE.SECURITY_MAX_ACTION_BATCH_UNTRUSTED);
  }
  (async () => {
    for (const step of list) {
      if (typeof step === 'string') {
        executeActionImmediate(step, undefined, 0, event);
      } else {
        await executeSingleCommand(step, 0, undefined, event);
      }
    }
  })().catch((err) => {
    console.debug(
      '⚡ [Aether Actions]',
      '❌ commands_ref execution failed:',
      err,
    );
  });
}

// ---------------------------------------------------------------------------
// Host functions (`COMMAND_TYPE_INVOKE_HOST_FUNCTION`)
// ---------------------------------------------------------------------------

/** What a host function receives. `payload` is base64 of the opaque typed payload. */
export interface HostFunctionCall {
  functionId: string;
  instanceId: string;
  args: Record<string, unknown>;
  payload: string;
  payloadType: string;
  /** With `pass_event`: the `$event` fields of the event that fired the action (STATE_SEMANTICS.md §10). */
  event?: unknown;
}

type HostFunction = (call: HostFunctionCall, event?: any) => unknown;

/** `$event` fields a host receives: the runtime's normalized payload when it is for this event. */
const HOST_EVENT_FIELDS = [
  'type',
  'value',
  'checked',
  'key',
  'x',
  'y',
  'id',
  'kind',
  'label',
  'callback',
  'tooltip',
  'scrollX',
  'scrollY',
  'itemIndex',
  'itemCount',
  'contentWidth',
  'contentHeight',
  'visibleRatio',
  'direction',
  'group',
  'index',
  'name',
  'src',
  'alt',
];

/**
 * The primitive `$event` fields of `event` (the normalized `Aether.$event`
 * when it was built from `event`, else `event` itself).
 */
export function hostEventFields(event: unknown): Record<string, unknown> {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const current = win?.Aether?.$event;
  const src: any = current && current.raw === event ? current : event;
  const out: Record<string, unknown> = {};
  if (!src || typeof src !== 'object') return out;
  for (const k of HOST_EVENT_FIELDS) {
    const v = src[k];
    if (
      typeof v === 'string' ||
      typeof v === 'number' ||
      typeof v === 'boolean'
    ) {
      out[k] = v;
    }
  }
  if (out.type === undefined && typeof (event as any)?.type === 'string') {
    out.type = (event as any).type;
  }
  return out;
}

const hostFunctions = new Map<
  string,
  {fn: HostFunction; allowUntrusted: boolean}
>();

const MAX_HOST_FUNCTION_ID_BYTES = 256;

function hostIdByteLength(id: string): number {
  if (typeof TextEncoder !== 'undefined') {
    return new TextEncoder().encode(id).length;
  }
  return id.length;
}

function makeHostError(message: string): Error {
  const err = new Error(message);
  if (message.startsWith('SecurityError:')) {
    err.name = 'SecurityError';
  }
  return err;
}

function isHostRouteTrusted(win: any): boolean {
  return typeof win?.Aether?.isCurrentRouteTrusted === 'function'
    ? Boolean(win.Aether.isCurrentRouteTrusted())
    : Boolean(win?.[AE.ID_SYSTEM]?.is_trusted ?? false);
}

// A handler may return the `StateDelta` to apply, directly or as a promise.
function applyHostResultIfDelta(res: unknown): void {
  if (
    res &&
    typeof res === 'object' &&
    !Array.isArray(res) &&
    ('operations' in (res as any) || 'stateDelta' in (res as any))
  ) {
    applyStateDeltaViaStatePlugin(res as Record<string, unknown>);
  }
}

/**
 * The page's host-function registry. An id with no handler is a logged no-op;
 * an untrusted route may only call functions registered with `allowUntrusted`.
 */
const hostRegistry = {
  register(
    functionId: string,
    fn: HostFunction,
    opts?: {allowUntrusted?: boolean},
  ): void {
    hostFunctions.set(functionId, {fn, allowUntrusted: !!opts?.allowUntrusted});
  },
  unregister(functionId: string): void {
    hostFunctions.delete(functionId);
  },
  isRegistered(functionId: string): boolean {
    return hostFunctions.has(functionId);
  },
  clear(): void {
    hostFunctions.clear();
  },
  invoke(call: HostFunctionCall, event?: any): unknown {
    const win = typeof window !== 'undefined' ? (window as any) : null;
    const functionId = String(call?.functionId ?? '');
    if (Boolean(win?.Aether?.mcpApp?.isActive) && functionId !== 'callTool') {
      console.debug(
        '⚡ [Aether Actions]',
        `🛡️ [Security] Host function ${JSON.stringify(functionId)} denied inside MCP App guest.`,
      );
      return undefined;
    }
    const isTrusted = isHostRouteTrusted(win);
    if (!isTrusted && functionId.startsWith('aether.')) {
      console.debug(
        '⚡ [Aether Actions]',
        `🛡️ [Security] Reserved host function ${JSON.stringify(functionId)} denied on an untrusted route.`,
      );
      return undefined;
    }
    const entry = hostFunctions.get(functionId);
    if (!entry) {
      console.debug(
        '⚡ [Aether Actions]',
        `⚠️ No host function registered for ${JSON.stringify(call?.functionId)}; skipped.`,
      );
      return undefined;
    }
    if (!isTrusted && !entry.allowUntrusted) {
      console.debug(
        '⚡ [Aether Actions]',
        `🛡️ [Security] Host function ${JSON.stringify(call.functionId)} denied on an untrusted route.`,
      );
      return undefined;
    }
    // `pass_event` hands the host the `$event` field map (STATE_SEMANTICS.md
    // §10), as Android and iOS do, not the DOM event; the raw event stays
    // the handler's second argument.
    if (call.event !== undefined) {
      call = {...call, event: hostEventFields(call.event)};
    }
    try {
      const res = entry.fn(call, event);
      if (res && typeof (res as any).then === 'function') {
        (res as Promise<unknown>).then(applyHostResultIfDelta, (err) => {
          console.debug(
            '⚡ [Aether Actions]',
            `❌ Host function ${JSON.stringify(call.functionId)} rejected:`,
            err,
          );
        });
      } else {
        applyHostResultIfDelta(res);
      }
      return res;
    } catch (err) {
      console.debug(
        '⚡ [Aether Actions]',
        `❌ Host function ${JSON.stringify(call.functionId)} threw:`,
        err,
      );
      return undefined;
    }
  },
};

/** `Aether.host(id, args?)`: what the TSX `Aether.host(...)` call does on the web. */
export type HostApi = ((
  functionId: string,
  args?: Record<string, unknown>,
) => Promise<unknown>) &
  typeof hostRegistry;

/**
 * `Aether.host`. Returns a Promise resolving to the handler's return value (or
 * `undefined` when unregistered or `null`), applying any returned `StateDelta`
 * before resolution. Rejects on validation failure, trust denial, MCP App guest
 * isolation, or handler error.
 */
export const host: HostApi = Object.assign(
  (
    functionId: string,
    args?: Record<string, unknown>,
  ): Promise<unknown> => {
    let id: string;
    try {
      id = String(functionId == null ? '' : functionId);
    } catch (err) {
      return Promise.reject(err);
    }
    if (!id) {
      return Promise.reject(
        makeHostError('Aether.host: functionId must not be empty'),
      );
    }
    if (
      id.length > MAX_HOST_FUNCTION_ID_BYTES ||
      hostIdByteLength(id) > MAX_HOST_FUNCTION_ID_BYTES
    ) {
      return Promise.reject(
        makeHostError(
          `Aether.host: functionId exceeds maximum length of ${MAX_HOST_FUNCTION_ID_BYTES} bytes`,
        ),
      );
    }
    const win = typeof window !== 'undefined' ? (window as any) : null;
    if (Boolean(win?.Aether?.mcpApp?.isActive) && id !== 'callTool') {
      return Promise.reject(
        makeHostError(
          'SecurityError: Aether.host is blocked inside MCP App guests',
        ),
      );
    }
    const isTrusted = isHostRouteTrusted(win);
    if (!isTrusted && id.startsWith('aether.')) {
      return Promise.reject(
        makeHostError(
          `SecurityError: reserved host function '${id}' is blocked on untrusted routes`,
        ),
      );
    }
    const entry = hostFunctions.get(id);
    if (!entry) {
      console.debug(
        '⚡ [Aether Actions]',
        `⚠️ No host function registered for ${JSON.stringify(id)}; skipped.`,
      );
      return Promise.resolve(undefined);
    }
    if (!isTrusted && !entry.allowUntrusted) {
      console.debug(
        '⚡ [Aether Actions]',
        `🛡️ [Security] Host function ${JSON.stringify(id)} denied on an untrusted route.`,
      );
      return Promise.reject(
        makeHostError(
          `SecurityError: Host function '${id}' is not callable from an untrusted route`,
        ),
      );
    }
    const cleanArgs =
      args && typeof args === 'object' && !Array.isArray(args) ? args : {};
    try {
      const res = entry.fn({
        functionId: id,
        instanceId: '',
        args: cleanArgs,
        payload: '',
        payloadType: '',
      });
      return Promise.resolve(res).then((val) => {
        applyHostResultIfDelta(val);
        return val === null ? undefined : val;
      });
    } catch (err) {
      return Promise.reject(err);
    }
  },
  hostRegistry,
);

// ---------------------------------------------------------------------------
// Timers (`SET_TIMER` / `CANCEL_TIMER`, STATE_SEMANTICS.md §11.2)
// ---------------------------------------------------------------------------

// Each timer is tied to the screen content it started under: a run that finds
// that content gone (an SPA navigation replaced it) cancels the timer instead,
// so leaving a screen ends its timers. A non-empty id replaces the active timer
// with that id; an empty one is anonymous. Published as `Aether.setTimer` /
// `cancelTimer` / `cancelAllTimers`, which the SSR's inline handlers call.
interface ActiveTimer {
  handle: ReturnType<typeof setTimeout>;
  repeat: boolean;
}
const activeTimers = new Map<string, ActiveTimer>();
let anonymousTimers = 0;

function clearActiveTimer(id: string): void {
  const timer = activeTimers.get(id);
  if (!timer) return;
  activeTimers.delete(id);
  if (timer.repeat) clearInterval(timer.handle);
  else clearTimeout(timer.handle);
}

export function setTimer(
  id: unknown,
  intervalMs: unknown,
  repeat: boolean,
  run: () => void,
): void {
  const win = window as any;
  const key =
    id == null || id === '' ? `\u0000anon:${++anonymousTimers}` : String(id);
  clearActiveTimer(key);
  const trusted =
    typeof win.Aether?.isCurrentRouteTrusted === 'function'
      ? win.Aether.isCurrentRouteTrusted()
      : (win[AE.ID_SYSTEM]?.is_trusted ?? false);
  const raw = Math.max(0, Number(intervalMs) || 0);
  const floored =
    !trusted && raw < AE.SECURITY_MIN_DELAY_MS_UNTRUSTED
      ? AE.SECURITY_MIN_DELAY_MS_UNTRUSTED
      : raw;
  // A repeating timer waits at least 4 ms, as browsers clamp it anyway.
  const ms = repeat ? Math.max(4, floored) : floored;
  const root = document.getElementById(AE.ID_ROOT);
  const anchor = root?.firstElementChild ?? root;
  const fire = () => {
    if (anchor && !anchor.isConnected) {
      clearActiveTimer(key);
      return;
    }
    if (!repeat) activeTimers.delete(key);
    try {
      run();
    } catch (err) {
      console.error('❌ [Aether Actions] Timer run failed:', key, err);
    }
  };
  const handle = repeat ? setInterval(fire, ms) : setTimeout(fire, ms);
  activeTimers.set(key, {handle, repeat});
}

export function cancelTimer(id: unknown): void {
  if (id == null || id === '') return;
  clearActiveTimer(String(id));
}

export function cancelAllTimers(): void {
  for (const id of Array.from(activeTimers.keys())) clearActiveTimer(id);
}

// ---------------------------------------------------------------------------
// Notifications fallback (`COMMAND_TYPE_NOTIFICATIONS`, STATE_SEMANTICS.md §25)
// ---------------------------------------------------------------------------

/** Parameters passed to `Aether.notifications._dispatch` by `COMMAND_TYPE_NOTIFICATIONS`. */
export interface NotificationsCommandDispatch {
  op: 'request_permission' | 'register' | 'unregister';
  trusted?: boolean;
  userActivated?: boolean;
  onSuccess?: () => unknown;
  onError?: (errCode: string) => unknown;
}

/**
 * Fallback `COMMAND_TYPE_NOTIFICATIONS` dispatcher when the lazy
 * `notifications` plugin chunk has not loaded yet: enforces the untrusted-route
 * silent drop and `request_permission` user-activation check, delegates to
 * `Aether.notifications._execute` when present, and otherwise invokes
 * `onError('unavailable')`.
 */
export async function defaultDispatchNotificationsCommand(
  params: NotificationsCommandDispatch,
): Promise<void> {
  const win =
    typeof window !== 'undefined'
      ? (window as unknown as Record<string, unknown>)
      : null;
  const aetherObj = win?.Aether as
    | {
        isCurrentRouteTrusted?: () => boolean;
        notifications?: {
          _execute?: (p: NotificationsCommandDispatch) => unknown;
        };
      }
    | undefined;
  const sysObj = win?.[AE.ID_SYSTEM] as {is_trusted?: boolean} | undefined;
  const trusted =
    params.trusted ??
    (typeof aetherObj?.isCurrentRouteTrusted === 'function'
      ? Boolean(aetherObj.isCurrentRouteTrusted())
      : sysObj?.is_trusted === true);
  if (!trusted) {
    return;
  }

  const op = params.op ?? 'request_permission';
  const activated = params.userActivated ?? hasTransientUserActivation();
  if (op === 'request_permission' && !activated) {
    await params.onError?.('user_activation_required');
    return;
  }

  let execute = aetherObj?.notifications?._execute;
  if (
    typeof execute !== 'function' &&
    typeof document !== 'undefined' &&
    document.getElementById(AE.ID_NOTIFICATIONS)
  ) {
    try {
      const spec = 'aether/plugins/notifications';
      await import(spec);
      execute = (win?.Aether as typeof aetherObj)?.notifications?._execute;
    } catch {
      // Import map unavailable or lazy chunk fetch failed; fall through to 'unavailable'.
    }
  }
  if (typeof execute === 'function') {
    await execute({...params, trusted, userActivated: activated});
    return;
  }
  await params.onError?.('unavailable');
}

function invokeScriptNotificationsOp(
  op: NotificationsCommandDispatch['op'],
  arg0?: unknown,
): Promise<void> {
  const opts =
    arg0 && typeof arg0 === 'object'
      ? (arg0 as {
          onSuccess?: () => void | Promise<void>;
          onError?: (err: {
            error: string;
            message: string;
          }) => void | Promise<void>;
        })
      : undefined;
  const win =
    typeof window !== 'undefined'
      ? (window as unknown as {
          Aether?: {
            notifications?: {
              _dispatch?: (p: NotificationsCommandDispatch) => Promise<void>;
            };
          };
        })
      : null;
  const dispatch: (p: NotificationsCommandDispatch) => Promise<void> =
    win?.Aether?.notifications?._dispatch ??
    defaultDispatchNotificationsCommand;
  return new Promise<void>((resolve, reject) => {
    void dispatch({
      op,
      onSuccess: async () => {
        await opts?.onSuccess?.();
        resolve();
      },
      onError: async (code: string) => {
        if (opts?.onError) {
          await opts.onError({error: code, message: code});
          resolve();
        } else {
          reject(Object.assign(new Error(code), {error: code}));
        }
      },
    });
  });
}

// ---------------------------------------------------------------------------
// SVG Hit Regions (`SvgElement.hit_regions`, STATE_SEMANTICS.md §16.1)
// ---------------------------------------------------------------------------

interface SvgViewBoxTransform {
  readonly scaleX: number;
  readonly scaleY: number;
  readonly translateX: number;
  readonly translateY: number;
}

function computeSvgViewBoxTransform(
  svgEl: Element,
  viewW: number,
  viewH: number,
): SvgViewBoxTransform {
  const rawVb = svgEl.getAttribute('viewBox')?.trim() ?? '';
  if (rawVb && viewW > 0 && viewH > 0) {
    const parts = rawVb
      .split(/[\s,]+/)
      .filter(Boolean)
      .map(Number);
    if (
      parts.length >= 4 &&
      parts.slice(0, 4).every(Number.isFinite) &&
      parts[2] > 0 &&
      parts[3] > 0
    ) {
      const [vbX, vbY, vbW, vbH] = parts;
      const sx = viewW / vbW;
      const sy = viewH / vbH;
      const par = (svgEl.getAttribute('preserveAspectRatio') ?? '')
        .trim()
        .toLowerCase();
      const words = par.split(/\s+/).filter((w) => w && w !== 'defer');
      const align = words[0] ?? 'xmidymid';
      const isSlice = words[1] === 'slice';
      if (align === 'none') {
        return {
          scaleX: sx,
          scaleY: sy,
          translateX: -vbX * sx,
          translateY: -vbY * sy,
        };
      }
      const ax = align.includes('xmin') ? 0 : align.includes('xmax') ? 1 : 0.5;
      const ay = align.includes('ymin') ? 0 : align.includes('ymax') ? 1 : 0.5;
      const scale = isSlice ? Math.max(sx, sy) : Math.min(sx, sy);
      return {
        scaleX: scale,
        scaleY: scale,
        translateX: (viewW - vbW * scale) * ax - vbX * scale,
        translateY: (viewH - vbH * scale) * ay - vbY * scale,
      };
    }
  }
  return {scaleX: 1, scaleY: 1, translateX: 0, translateY: 0};
}

/**
 * The area of hit target `el` when `(sx, sy)` (inside its bounds) hits its
 * outline, or -1 (STATE_SEMANTICS.md §16.1). A `<polygon>` / `<polyline>`
 * target's `points` refine its bounds; a `<polyline>` hits within its
 * `data-ae-hit-slop`.
 */
function svgHitOutlineArea(
  el: Element,
  rw: number,
  rh: number,
  sx: number,
  sy: number,
): number {
  const raw = el.getAttribute('points');
  const v = raw
    ? raw
        .trim()
        .split(/[\s,]+/)
        .map(Number)
    : [];
  const n = v.length;
  const slop = Number(el.getAttribute(AE.ATTR_HIT_SLOP) ?? 0);
  let a = 0;
  if (slop > 0 && n >= 4 && n % 2 === 0) {
    let near = false;
    for (let i = 0; i + 3 < n; i += 2) {
      const dx = v[i + 2] - v[i];
      const dy = v[i + 3] - v[i + 1];
      const len2 = dx * dx + dy * dy;
      a += Math.sqrt(len2) * 2 * slop;
      const t =
        len2 > 0
          ? Math.min(
              1,
              Math.max(0, ((sx - v[i]) * dx + (sy - v[i + 1]) * dy) / len2),
            )
          : 0;
      const qx = v[i] + t * dx - sx;
      const qy = v[i + 1] + t * dy - sy;
      if (qx * qx + qy * qy <= slop * slop) near = true;
    }
    if (!near) return -1;
  } else if (!(slop > 0) && n >= 6 && n % 2 === 0) {
    let inside = false;
    let twice = 0;
    for (let i = 0, j = n - 2; i < n; j = i, i += 2) {
      const [xi, yi, xj, yj] = [v[i], v[i + 1], v[j], v[j + 1]];
      if (
        yi > sy !== yj > sy &&
        sx < ((xj - xi) * (sy - yi)) / (yj - yi) + xi
      ) {
        inside = !inside;
      }
      twice += xj * yi - xi * yj;
    }
    if (!inside) return -1;
    a = Math.abs(twice / 2);
  }
  return a > 0 ? a : rw * rh;
}

function hitTestSvgRegionsAtPoint(
  svgEl: Element,
  viewW: number,
  viewH: number,
  vx: number,
  vy: number,
): Element | null {
  const xf = computeSvgViewBoxTransform(svgEl, viewW, viewH);
  if (!(xf.scaleX > 0 && xf.scaleY > 0)) return null;
  const sx = (vx - xf.translateX) / xf.scaleX;
  const sy = (vy - xf.translateY) / xf.scaleY;
  const candidates = svgEl.querySelectorAll(`[${AE.ATTR_HIT_ID}]`);
  let bestEl: Element | null = null;
  let bestRank = 3;
  let bestArea = Number.POSITIVE_INFINITY;
  for (let i = 0; i < candidates.length; i++) {
    const el = candidates[i];
    const rx = Number(el.getAttribute('x') ?? 0);
    const ry = Number(el.getAttribute('y') ?? 0);
    const rw = Number(el.getAttribute('width') ?? 0);
    const rh = Number(el.getAttribute('height') ?? 0);
    if (
      !(
        rw > 0 &&
        rh > 0 &&
        sx >= rx &&
        sx <= rx + rw &&
        sy >= ry &&
        sy <= ry + rh
      )
    ) {
      continue;
    }
    const area = svgHitOutlineArea(el, rw, rh, sx, sy);
    if (area < 0) continue;
    // Nodes beat edges beat subgraphs (STATE_SEMANTICS.md §16.1).
    const kind = (el.getAttribute(AE.ATTR_HIT_KIND) ?? '').trim().toLowerCase();
    const rank = kind === 'edge' ? 1 : kind === 'subgraph' ? 2 : 0;
    const wins =
      bestEl === null ||
      rank < bestRank ||
      (rank === bestRank && area <= bestArea);
    if (wins) {
      bestEl = el;
      bestRank = rank;
      bestArea = area;
    }
  }
  return bestEl;
}

interface SvgHitWindow {
  __ae_svg_hits_bound?: boolean;
  addEventListener?: Window['addEventListener'];
  Aether?: {
    navigate?: (
      url: string,
      opts?: {transition?: string; replace?: boolean},
    ) => void;
    executeAction?: typeof executeAction;
    _resolveClick?: (target: Element, root: Element) => Element | null;
  };
}

function dispatchSvgHitRegion(
  win: SvgHitWindow,
  navEl: HTMLElement,
  hitEl: Element,
  relX: number,
  relY: number,
  domEvent: Event,
): void {
  domEvent.preventDefault();
  if (navEl.hasAttribute(AE.ATTR_STOP)) {
    domEvent.stopPropagation();
  }
  const navAttr = navEl.getAttribute(AE.ATTR_TO) || navEl.getAttribute('href');
  // Untrusted routes: every target goes through navigateSafe (external URLs
  // open in a new tab, blocked routes are refused). Dropped from fully
  // trusted builds.
  if (
    navAttr &&
    !(typeof ALL_ROUTES_TRUSTED !== 'undefined' && ALL_ROUTES_TRUSTED) &&
    !isRuntimeRouteTrusted(win)
  ) {
    const go = () =>
      navigateSafe(
        navAttr,
        {
          transition: navEl.getAttribute(AE.ATTR_TRANSITION) || undefined,
          replace: navEl.getAttribute(AE.ATTR_REPLACE) === 'true',
        },
        (r, opts) => win.Aether?.navigate?.(String(r), opts),
        false,
      );
    if (!runRateLimited(navEl, navAttr, 'click', go)) go();
    return;
  }
  if (navAttr && !/^https?:\/\//.test(navAttr)) {
    const go = () =>
      win.Aether?.navigate?.(navAttr, {
        transition: navEl.getAttribute(AE.ATTR_TRANSITION) || undefined,
        replace: navEl.getAttribute(AE.ATTR_REPLACE) === 'true',
      });
    if (!runRateLimited(navEl, navAttr, 'click', go)) go();
    return;
  }
  const expr = navEl.getAttribute(AE.ATTR_CLICK);
  if (!expr) return;
  const payload = {
    id: hitEl.getAttribute(AE.ATTR_HIT_ID) ?? '',
    kind: hitEl.getAttribute(AE.ATTR_HIT_KIND) ?? '',
    label: hitEl.getAttribute(AE.ATTR_HIT_LABEL) ?? '',
    callback: hitEl.getAttribute(AE.ATTR_HIT_CALLBACK) ?? '',
    tooltip: hitEl.getAttribute(AE.ATTR_HIT_TOOLTIP) ?? '',
    from: hitEl.getAttribute(AE.ATTR_HIT_FROM) ?? '',
    to: hitEl.getAttribute(AE.ATTR_HIT_TO) ?? '',
    x: relX,
    y: relY,
  };
  const dispatch = win.Aether?.executeAction ?? executeAction;
  dispatch(expr, navEl, payload);
}

function installSvgHitRegionListeners(win: SvgHitWindow): void {
  if (!win?.addEventListener || win.__ae_svg_hits_bound) return;
  win.__ae_svg_hits_bound = true;

  win.addEventListener(
    'click',
    (e: MouseEvent) => {
      if (e.defaultPrevented) return;
      const target = e.target as Element | null;
      const svgEl = target?.closest?.(
        `[${AE.ATTR_SVG_HITS}="true"]`,
      ) as HTMLElement | null;
      if (!svgEl) return;
      const navEl = (win.Aether?._resolveClick?.(svgEl, svgEl) ??
        svgEl) as HTMLElement;
      const hasAction =
        navEl.hasAttribute(AE.ATTR_CLICK) ||
        navEl.hasAttribute(AE.ATTR_TO) ||
        navEl.hasAttribute('href');
      if (!hasAction) return;

      const targetHit = target?.closest?.(`[${AE.ATTR_HIT_ID}]`) ?? null;
      const ownedTargetHit =
        targetHit && svgEl.contains(targetHit) ? targetHit : null;
      const rect =
        typeof svgEl.getBoundingClientRect === 'function'
          ? svgEl.getBoundingClientRect()
          : null;

      let hitEl: Element | null = null;
      let relX = 0;
      let relY = 0;
      if (rect && rect.width > 0 && rect.height > 0) {
        if (
          e.detail === 0 &&
          e.clientX === 0 &&
          e.clientY === 0 &&
          ownedTargetHit
        ) {
          hitEl = ownedTargetHit;
          const xf = computeSvgViewBoxTransform(svgEl, rect.width, rect.height);
          const cx =
            Number(hitEl.getAttribute('x') ?? 0) +
            Number(hitEl.getAttribute('width') ?? 0) / 2;
          const cy =
            Number(hitEl.getAttribute('y') ?? 0) +
            Number(hitEl.getAttribute('height') ?? 0) / 2;
          relX = xf.translateX + cx * xf.scaleX;
          relY = xf.translateY + cy * xf.scaleY;
        } else {
          relX = e.clientX - rect.left;
          relY = e.clientY - rect.top;
          hitEl = hitTestSvgRegionsAtPoint(
            svgEl,
            rect.width,
            rect.height,
            relX,
            relY,
          );
        }
      } else {
        hitEl = ownedTargetHit;
        if (hitEl) {
          relX =
            Number(hitEl.getAttribute('x') ?? 0) +
            Number(hitEl.getAttribute('width') ?? 0) / 2;
          relY =
            Number(hitEl.getAttribute('y') ?? 0) +
            Number(hitEl.getAttribute('height') ?? 0) / 2;
        }
      }

      if (!hitEl) {
        // Suppress whole-SVG onTap when clicking outside all hit regions (§16.1).
        e.preventDefault();
        return;
      }
      dispatchSvgHitRegion(win, navEl, hitEl, relX, relY, e);
    },
    true,
  );

  win.addEventListener(
    'keydown',
    (e: KeyboardEvent) => {
      if (e.defaultPrevented || (e.key !== 'Enter' && e.key !== ' ')) return;
      const target = e.target as Element | null;
      const hitEl = target?.closest?.(`[${AE.ATTR_HIT_ID}]`) ?? null;
      if (!hitEl) return;
      const svgEl = hitEl.closest?.(
        `[${AE.ATTR_SVG_HITS}="true"]`,
      ) as HTMLElement | null;
      if (!svgEl) return;
      const navEl = (win.Aether?._resolveClick?.(svgEl, svgEl) ??
        svgEl) as HTMLElement;
      const rect =
        typeof svgEl.getBoundingClientRect === 'function'
          ? svgEl.getBoundingClientRect()
          : null;
      const cx =
        Number(hitEl.getAttribute('x') ?? 0) +
        Number(hitEl.getAttribute('width') ?? 0) / 2;
      const cy =
        Number(hitEl.getAttribute('y') ?? 0) +
        Number(hitEl.getAttribute('height') ?? 0) / 2;
      let relX = cx;
      let relY = cy;
      if (rect && rect.width > 0 && rect.height > 0) {
        const xf = computeSvgViewBoxTransform(svgEl, rect.width, rect.height);
        relX = xf.translateX + cx * xf.scaleX;
        relY = xf.translateY + cy * xf.scaleY;
      }
      e.stopPropagation();
      dispatchSvgHitRegion(win, navEl, hitEl, relX, relY, e);
    },
    true,
  );
}

// ---------------------------------------------------------------------------
// Plugin Registration & Global Bindings
// ---------------------------------------------------------------------------

export function initActions(ctx?: any): void {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (!win) return;
  installSvgHitRegionListeners(win);
  win.Aether = win.Aether || {};
  win.Aether.executeAction = executeAction;
  win.Aether.delayed = delayed;
  win.Aether.parallel = parallel;
  win.Aether.sequence = sequence;
  win.Aether.Commands = Commands;
  win.Aether.runCommandsRef = runCommandsRef;
  win.Aether.setCommandTableEntry = setCommandTableEntry;
  win.Aether.removeCommandTableEntry = removeCommandTableEntry;
  win.Aether.clearCommandTableOverrides = clearCommandTableOverrides;
  win.Aether.host = host;
  win.Aether.claimOnce = claimOnce;
  win.Aether.setTimer = setTimer;
  win.Aether.cancelTimer = cancelTimer;
  win.Aether.cancelAllTimers = cancelAllTimers;
  win.Aether.notifications = win.Aether.notifications || {};
  win.Aether.notifications._dispatch =
    win.Aether.notifications._dispatch || defaultDispatchNotificationsCommand;
  win.Aether.notifications.requestPermission =
    win.Aether.notifications.requestPermission ||
    ((opts?: unknown) =>
      invokeScriptNotificationsOp('request_permission', opts));
  win.Aether.notifications.register =
    win.Aether.notifications.register ||
    ((opts?: unknown) => invokeScriptNotificationsOp('register', opts));
  win.Aether.notifications.unregister =
    win.Aether.notifications.unregister ||
    ((opts?: unknown) => invokeScriptNotificationsOp('unregister', opts));
}

const actionsPlugin = {
  name: 'actions',
  init: initActions,
  executeAction,
  executeActionImmediate,
  runRateLimited,
  delayed,
  parallel,
  sequence,
  Commands,
  runCommandsRef,
  setCommandTableEntry,
  removeCommandTableEntry,
  clearCommandTableOverrides,
  host,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.actions = actionsPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('actions', actionsPlugin);
  }
  initActions();
}
