import {AE, isForbiddenStateKey} from '../constants';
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

export function createFormValidationProxies(
  applyStateUpdate?: (delta: Record<string, unknown>) => void,
): {errors: Record<string, string>; touched: Record<string, boolean>} {
  const errorsStore: Record<string, string> = {};
  const touchedStore: Record<string, boolean> = {};

  const notify = (delta: Record<string, unknown>) => {
    if (typeof applyStateUpdate === 'function') {
      applyStateUpdate(delta);
    } else {
      const aether =
        typeof window !== 'undefined'
          ? (
              window as unknown as {
                Aether?: {
                  applyStateUpdateImmediate?: (
                    d: Record<string, unknown>,
                  ) => void;
                  applyStateUpdate?: (d: Record<string, unknown>) => void;
                };
              }
            ).Aether
          : null;
      (aether?.applyStateUpdateImmediate ?? aether?.applyStateUpdate)?.(delta);
    }
  };

  const errorsProxy = new Proxy(errorsStore, {
    get(target, prop: string | symbol) {
      if (typeof prop === 'symbol') return undefined;
      return target[String(prop)];
    },
    set(target, prop: string | symbol, value: any) {
      if (typeof prop === 'symbol') return false;
      const key = String(prop);
      if (!value) {
        delete target[key];
      } else {
        target[key] = String(value);
      }
      notify({
        [`_errors.${key}`]: target[key],
        [`_touched.${key}`]: touchedStore[key] ?? false,
        _errors: {...target},
        _touched: {...touchedStore},
      });
      return true;
    },
    deleteProperty(target, prop: string | symbol) {
      if (typeof prop === 'symbol') return false;
      const key = String(prop);
      delete target[key];
      notify({
        [`_errors.${key}`]: undefined,
        [`_touched.${key}`]: touchedStore[key] ?? false,
        _errors: {...target},
        _touched: {...touchedStore},
      });
      return true;
    },
    ownKeys(target) {
      return Object.keys(target);
    },
    getOwnPropertyDescriptor(_, prop) {
      return {enumerable: true, configurable: true};
    },
  });

  const touchedProxy = new Proxy(touchedStore, {
    get(target, prop: string | symbol) {
      if (typeof prop === 'symbol') return undefined;
      return target[String(prop)] ?? false;
    },
    set(target, prop: string | symbol, value: any) {
      if (typeof prop === 'symbol') return false;
      const key = String(prop);
      target[key] = Boolean(value);
      notify({
        [`_touched.${key}`]: target[key],
        [`_errors.${key}`]: errorsStore[key],
        _touched: {...target},
        _errors: {...errorsStore},
      });
      return true;
    },
    deleteProperty(target, prop: string | symbol) {
      if (typeof prop === 'symbol') return false;
      const key = String(prop);
      delete target[key];
      notify({
        [`_touched.${key}`]: undefined,
        [`_errors.${key}`]: errorsStore[key],
        _touched: {...target},
        _errors: {...errorsStore},
      });
      return true;
    },
    ownKeys(target) {
      return Object.keys(target);
    },
    getOwnPropertyDescriptor(_, prop) {
      return {enumerable: true, configurable: true};
    },
  });

  return {errors: errorsProxy, touched: touchedProxy};
}

export function getValidationProxies(): {
  errors: Record<string, any>;
  touched: Record<string, any>;
} {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const rawErrors =
    win?.Aether?._validationErrors ??
    (win ? (win.Aether._validationErrors = {}) : {});
  const rawTouched =
    win?.Aether?._validationTouched ??
    (win ? (win.Aether._validationTouched = {}) : {});
  const errorsProxy = new Proxy(rawErrors, {
    get: (target, prop) =>
      typeof prop === 'string' ? target[prop] || '' : undefined,
  });
  const touchedProxy = new Proxy(rawTouched, {
    get: (target, prop) =>
      typeof prop === 'string' ? Boolean(target[prop]) : false,
  });
  return {errors: errorsProxy, touched: touchedProxy};
}

export function initForms(ctx?: any): void {
  if (typeof document === 'undefined') return;

  const win = window as any;
  win.Aether = win.Aether ?? {};
  win.Aether.getValidationProxies = getValidationProxies;

  if (win.__ae_forms_initialized) {
    return;
  }
  win.__ae_forms_initialized = true;

  // Forms owns `Aether.errors` / `Aether.touched`; the kernel only defaults
  // them to plain objects. Each write resolves the apply function then, so
  // it reaches the state plugin whether or not that has initialised yet.
  const {errors, touched} = createFormValidationProxies();
  win.Aether = win.Aether || {};
  win.Aether.errors = errors;
  win.Aether.touched = touched;
  (win.Aether.attributeHandlers ??= {})[AE.ATTR_VALUE_DEP] ??= (
    el: Element,
    value: unknown,
  ) => writeControlValue(el, value);

  // 1. Segmented Control Click Handler
  const handleSegmentClick = (e: MouseEvent) => {
    const target = e.target as HTMLElement | null;
    if (!target) return;
    const btn = target.closest(
      `.${AE.CLASS_SEGMENT_BTN}`,
    ) as HTMLButtonElement | null;
    if (!btn) return;
    const control = btn.closest(`.${AE.CLASS_SEGMENT}`) as HTMLElement | null;
    if (!control) return;

    const optVal =
      btn.getAttribute('data-value') || btn.textContent?.trim() || '';

    // Update active visual state across all sibling buttons
    const buttons = control.querySelectorAll(`.${AE.CLASS_SEGMENT_BTN}`);
    buttons.forEach((b) => {
      const isMatch = b === btn;
      b.setAttribute('aria-checked', isMatch ? 'true' : 'false');
      if (isMatch) {
        b.setAttribute('data-selected', 'true');
      } else {
        b.removeAttribute('data-selected');
      }
    });

    // Update container value and dispatch standard change event
    control.setAttribute('data-value', optVal);
    (control as any).value = optVal;
    control.dispatchEvent(new Event('change', {bubbles: true}));
  };

  document.addEventListener('click', handleSegmentClick, {capture: true});

  // 2. Toggle Switch Click Handler
  const handleSwitchClick = (e: MouseEvent) => {
    const target = e.target as HTMLElement | null;
    if (!target) return;
    const sw = target.closest(
      `.${AE.CLASS_SWITCH}[role="switch"]`,
    ) as HTMLButtonElement | null;
    if (!sw || sw.disabled) return;

    const nextChecked = sw.getAttribute('aria-checked') !== 'true';
    sw.setAttribute('aria-checked', nextChecked ? 'true' : 'false');
    (sw as any).checked = nextChecked;
    sw.dispatchEvent(new Event('change', {bubbles: true}));
  };

  document.addEventListener('click', handleSwitchClick, {capture: true});

  const debounceTimers = new Map<HTMLElement, number>();

  // A control's `onInput` handler (`AE.ATTR_INPUT`) runs on every DOM `input`
  // event. `onChange` (`AE.ATTR_CHANGE`) runs on the DOM `change` event only --
  // commit: blur, Enter, or a toggle / pick -- the timing Android and iOS give
  // `onChange` (STATE_SEMANTICS.md §10).

  // The value a keystroke that cleared a validation error committed (it runs
  // `onChange` early), so the `change` that follows does not run it again.
  const committedValues = new WeakMap<HTMLElement, unknown>();

  /** Runs the handler named by `el`'s `attr`, if any, with the event. */
  const runControlAction = (
    el: HTMLElement,
    attr: string,
    e: Event,
    value: unknown,
  ) => {
    const action = el.getAttribute(attr);
    if (!action) return;
    const executeFn = ctx?.executeAction || win.Aether?.executeAction;
    if (executeFn) {
      executeFn(action, el, e);
    } else if (win.Aether?.dispatchAction) {
      win.Aether.dispatchAction(action, {eventType: e.type, value});
    }
  };

  // A validation condition is an `e_` expression id from the page's manifest
  // (the compiler lowers each CEL condition to a closure there); it is
  // evaluated by the core, against the state with the field's value
  // overlaid. It used to be CEL-lowered source compiled here with
  // `new Function`, under parameter names the lowered source did not use.
  function evalCelCondition(
    id: string,
    val: any,
    el: HTMLElement,
    cleanKey?: string,
  ): boolean {
    const baseState = win.Aether?.state || {};
    const stateObj = Object.create(baseState);
    stateObj.value = val;
    if (cleanKey) {
      stateObj[cleanKey] = val;
    }
    const props: Record<string, any> = {value: val};
    if (cleanKey) {
      props[cleanKey] = val;
    }
    if (typeof win.Aether?.evalExpr !== 'function') return false;
    return Boolean(win.Aether.evalExpr(id, stateObj, el, props));
  }

  function defaultValidationMessage(
    ruleType: string,
    el: HTMLElement,
    ruleValue?: string | number | null,
  ): string {
    const title = el.getAttribute('title') || '';
    const normType = ruleType.trim().toLowerCase();
    if (
      title &&
      (normType === 'required' ||
        normType === 'pattern' ||
        normType === 'regex' ||
        !normType)
    ) {
      return title;
    }

    const i18n = win.Aether?.i18n;
    const fmt = win.Aether?.formatMessage;
    if (typeof i18n?.exists === 'function' && typeof fmt === 'function') {
      const candidateKeys =
        normType === 'regex'
          ? ['aether.validation.regex', 'aether.validation.pattern']
          : normType === 'custom'
            ? ['aether.validation.custom', 'aether.validation.cel']
            : normType
              ? [`aether.validation.${normType}`]
              : ['aether.validation.invalid'];
      for (const key of candidateKeys) {
        if (i18n.exists(key)) {
          const minBound =
            normType === 'minlength'
              ? (ruleValue ?? el.getAttribute('minlength') ?? 0)
              : (ruleValue ?? el.getAttribute('min') ?? 0);
          const maxBound =
            normType === 'maxlength'
              ? (ruleValue ?? el.getAttribute('maxlength') ?? 0)
              : (ruleValue ?? el.getAttribute('max') ?? 0);
          const countVal =
            normType === 'maxlength' || normType === 'max'
              ? maxBound
              : minBound;
          return fmt(key, {
            min: minBound,
            max: maxBound,
            count: countVal,
            isolateBidi: false,
          });
        }
      }
    }

    switch (normType) {
      case 'required':
        return title || 'This field is required';
      case 'pattern':
      case 'regex':
        return title || 'Invalid format';
      case 'minlength': {
        const minLen = ruleValue ?? el.getAttribute('minlength') ?? 0;
        return `Must be at least ${minLen} characters`;
      }
      case 'maxlength': {
        const maxLen = ruleValue ?? el.getAttribute('maxlength') ?? 0;
        return `Must be at most ${maxLen} characters`;
      }
      case 'min': {
        const minVal = ruleValue ?? el.getAttribute('min') ?? 0;
        return `Value must be at least ${minVal}`;
      }
      case 'max': {
        const maxVal = ruleValue ?? el.getAttribute('max') ?? 0;
        return `Value must not exceed ${maxVal}`;
      }
      case 'cel':
      case 'custom':
        return 'Validation condition failed';
      default:
        return title || 'Invalid value';
    }
  }

  // Validation helper
  function validateInput(
    el: HTMLElement,
    cleanKey?: string,
    fireInvalid = false,
  ): boolean {
    const inputEl = el as
      | HTMLInputElement
      | HTMLTextAreaElement
      | HTMLSelectElement;
    let isValid = true;
    let errorMsg = '';

    // Standard HTML5 validity: read validity.valid rather than calling
    // checkValidity() so that checking validity during 'input' events does not
    // synchronously dispatch a DOM 'invalid' event.
    if (inputEl.validity) {
      isValid = inputEl.validity.valid;
    } else if (typeof inputEl.checkValidity === 'function') {
      isValid = inputEl.checkValidity();
    }
    if (!isValid) {
      errorMsg = inputEl.validationMessage || defaultValidationMessage('', el);
    }

    const val =
      (inputEl as HTMLInputElement).type === 'checkbox'
        ? (inputEl as HTMLInputElement).checked
        : inputEl.value;

    // Custom declarative rules (data-rules JSON string if present)
    const rulesAttr = el.getAttribute(AE.ATTR_RULES);
    if (rulesAttr) {
      try {
        const rules = JSON.parse(rulesAttr);
        if (Array.isArray(rules)) {
          for (const rule of rules) {
            if (rule.ruleType === 'required' && (!val || val === '')) {
              isValid = false;
              errorMsg =
                rule.errorMessage || defaultValidationMessage('required', el);
              break;
            } else if (
              (rule.ruleType === 'pattern' || rule.ruleType === 'regex') &&
              rule.pattern &&
              typeof val === 'string' &&
              val !== ''
            ) {
              const regex = new RegExp(rule.pattern);
              if (!regex.test(val)) {
                isValid = false;
                errorMsg =
                  rule.errorMessage ||
                  defaultValidationMessage(rule.ruleType, el);
                break;
              }
            } else if (
              rule.ruleType === 'minlength' &&
              typeof val === 'string' &&
              val !== ''
            ) {
              const rawMinLen = rule.value ?? el.getAttribute('minlength');
              const minLen =
                rawMinLen !== null &&
                rawMinLen !== undefined &&
                rawMinLen !== ''
                  ? Number(rawMinLen)
                  : NaN;
              if (Number.isFinite(minLen) && val.length < minLen) {
                isValid = false;
                errorMsg =
                  rule.errorMessage ||
                  defaultValidationMessage('minlength', el, minLen);
                break;
              }
            } else if (
              rule.ruleType === 'maxlength' &&
              typeof val === 'string' &&
              val !== ''
            ) {
              const rawMaxLen = rule.value ?? el.getAttribute('maxlength');
              const maxLen =
                rawMaxLen !== null &&
                rawMaxLen !== undefined &&
                rawMaxLen !== ''
                  ? Number(rawMaxLen)
                  : NaN;
              if (Number.isFinite(maxLen) && val.length > maxLen) {
                isValid = false;
                errorMsg =
                  rule.errorMessage ||
                  defaultValidationMessage('maxlength', el, maxLen);
                break;
              }
            } else if (rule.ruleType === 'min' && val !== '' && val !== false) {
              const rawMin = rule.value ?? el.getAttribute('min');
              const minVal =
                rawMin !== null && rawMin !== undefined && rawMin !== ''
                  ? Number(rawMin)
                  : NaN;
              const numVal = Number(val);
              if (
                Number.isFinite(minVal) &&
                Number.isFinite(numVal) &&
                numVal < minVal
              ) {
                isValid = false;
                errorMsg =
                  rule.errorMessage ||
                  defaultValidationMessage('min', el, minVal);
                break;
              }
            } else if (rule.ruleType === 'max' && val !== '' && val !== false) {
              const rawMax = rule.value ?? el.getAttribute('max');
              const maxVal =
                rawMax !== null && rawMax !== undefined && rawMax !== ''
                  ? Number(rawMax)
                  : NaN;
              const numVal = Number(val);
              if (
                Number.isFinite(maxVal) &&
                Number.isFinite(numVal) &&
                numVal > maxVal
              ) {
                isValid = false;
                errorMsg =
                  rule.errorMessage ||
                  defaultValidationMessage('max', el, maxVal);
                break;
              }
            }
            if (rule.celCondition) {
              if (!evalCelCondition(rule.celCondition, val, el, cleanKey)) {
                isValid = false;
                errorMsg =
                  rule.errorMessage ||
                  defaultValidationMessage(rule.ruleType || 'cel', el);
                break;
              }
            }
          }
        }
      } catch (e) {}
    }

    // Standalone data-validate-cel: space-separated `e_` ids, all of which
    // must hold.
    const celAttr = el.getAttribute('data-validate-cel');
    if (isValid && celAttr) {
      const ids = celAttr.split(/\s+/).filter(Boolean);
      if (!ids.every((id) => evalCelCondition(id, val, el, cleanKey))) {
        isValid = false;
        if (!errorMsg) {
          errorMsg = defaultValidationMessage('cel', el);
        }
      }
    }

    if (!isValid) {
      el.classList.add(AE.CLASS_INPUT_ERROR);
      el.classList.remove(AE.CLASS_INPUT_VALID);
      if (cleanKey && win.Aether?.errors) {
        win.Aether.errors[cleanKey] = errorMsg;
      }
      if (fireInvalid) {
        const invalidAction = el.getAttribute(AE.ATTR_INVALID);
        if (invalidAction) {
          const executeFn = ctx?.executeAction || win.Aether?.executeAction;
          if (executeFn) {
            executeFn(invalidAction, el, {
              type: 'invalid',
              target: el,
              title: el.getAttribute('title') || errorMsg,
              validationMessage: errorMsg,
              value: val,
            });
          } else if (win.Aether?.dispatchAction) {
            win.Aether.dispatchAction(invalidAction, {
              eventType: 'invalid',
              title: el.getAttribute('title') || errorMsg,
              validationMessage: errorMsg,
              value: val,
            });
          }
        }
      }
    } else {
      el.classList.remove(AE.CLASS_INPUT_ERROR);
      el.classList.add(AE.CLASS_INPUT_VALID);
      if (cleanKey && win.Aether?.errors) {
        win.Aether.errors[cleanKey] = '';
      }
    }

    return isValid;
  }

  // 3. Form Input & Change Synchronization
  const handleFormEvent = (e: Event) => {
    const target = e.target as HTMLElement | null;
    if (!target) return;

    const bindEl = target.closest(
      `input[${AE.ATTR_BIND}], textarea[${AE.ATTR_BIND}], select[${AE.ATTR_BIND}], .${AE.CLASS_SEGMENT}[${AE.ATTR_BIND}], .${AE.CLASS_SWITCH}[${AE.ATTR_BIND}]`,
    ) as HTMLElement | null;
    if (bindEl && (e.type === 'input' || e.type === 'change')) {
      let key = bindEl.getAttribute(AE.ATTR_BIND);
      if (key && key.includes(':')) {
        key = key.split(':')[1];
      }
      if (key && !isForbiddenStateKey(key)) {
        const isSession = key.startsWith('session.');
        const isStorage = key.startsWith('storage.');
        const storageKey = isSession
          ? key.slice(8)
          : isStorage
            ? key.slice(8)
            : key.startsWith('state.')
              ? key.slice(6)
              : key;
        const validationKey = key.startsWith('state.') ? key.slice(6) : key;

        if (
          (bindEl as HTMLInputElement).type === 'radio' &&
          !(bindEl as HTMLInputElement).checked
        ) {
          return;
        }
        const val = bindEl.classList.contains(AE.CLASS_SEGMENT)
          ? bindEl.getAttribute('data-value') || ''
          : bindEl.classList.contains(AE.CLASS_SWITCH)
            ? bindEl.getAttribute('aria-checked') === 'true'
            : (bindEl as HTMLInputElement).type === 'checkbox'
              ? (bindEl as HTMLInputElement).checked
              : (bindEl as HTMLInputElement).value;

        const boundKey: string = key;
        const syncState = () => {
          if (isSession && win.Aether?.session) {
            win.Aether.session[storageKey] = val;
          } else if (isStorage && win.Aether?.storage) {
            win.Aether.storage[storageKey] = val;
          } else if (win.Aether?.state) {
            const itemRow =
              win.Aether._itemRow?.(bindEl) ??
              bindEl.closest?.(`[${AE.ATTR_ITEM}]`);
            if (itemRow && storageKey.includes('.')) {
              const rowVar =
                (itemRow as unknown as Record<string, string | undefined>)[
                  AE.EXPANDO_ITEM_AS
                ] ||
                itemRow.getAttribute(AE.ATTR_AS) ||
                itemRow.parentElement
                  ?.querySelector('template')
                  ?.getAttribute(AE.ATTR_AS);
              if (rowVar && storageKey.startsWith(`${rowVar}.`)) {
                return;
              }
            }
            win.Aether.state[storageKey] = val;
            if (boundKey !== storageKey) {
              win.Aether.state[boundKey] = val;
            }
          }
        };

        const debounceAttr = bindEl.getAttribute(AE.ATTR_DEBOUNCE);
        const debounceMs = debounceAttr ? parseInt(debounceAttr, 10) : 0;
        const syncTriggerAttr = (
          bindEl.getAttribute(AE.ATTR_SYNC_TRIGGER) || ''
        ).toLowerCase();
        const isCommitOnly =
          syncTriggerAttr === 'commit' ||
          syncTriggerAttr === 'change' ||
          syncTriggerAttr === 'blur';
        const syncOnInput = !isCommitOnly;
        const isAlwaysSync = syncTriggerAttr === 'always';

        const hasError = () =>
          bindEl.classList.contains(AE.CLASS_INPUT_ERROR) ||
          (validationKey
            ? Boolean(win.Aether?.errors?.[validationKey])
            : false);

        // `onInput` runs on every edit, after the bound key is synced, whatever
        // the sync trigger -- as on Android and iOS.
        const dispatchInputAction = () => {
          if (e.type === 'input') {
            runControlAction(bindEl, AE.ATTR_INPUT, e, val);
          }
        };

        // On 'input' events, only validate when the field is already in an
        // error state ("Reward Early" — clear the error as soon as valid) or
        // when the developer explicitly opted into per-keystroke validation via
        // ae-sync-trigger="always". The edit that clears an error also commits:
        // the bound key is written and `onChange` runs, so an error the app
        // keeps in its own state (set by `onInvalid`) clears with it, as
        // Android's field does.
        const validateOnInput = () => {
          const hadError = hasError();
          if (!hadError && !isAlwaysSync) return;
          validateInput(bindEl, validationKey, isAlwaysSync);
          if (hadError && !hasError()) {
            syncState();
            committedValues.set(bindEl, val);
            runControlAction(bindEl, AE.ATTR_CHANGE, e, val);
          }
        };

        if (e.type === 'input' && committedValues.get(bindEl) !== val) {
          committedValues.delete(bindEl);
        }

        if (e.type === 'input' && !syncOnInput) {
          // ON_COMMIT: do not flush state on every keystroke.
          validateOnInput();
          dispatchInputAction();
          return;
        }

        if (e.type === 'input' && debounceMs > 0) {
          const existingTimer = debounceTimers.get(bindEl);
          if (existingTimer) {
            clearTimeout(existingTimer);
          }
          const timerId = window.setTimeout(() => {
            debounceTimers.delete(bindEl);
            syncState();
            validateOnInput();
          }, debounceMs);
          debounceTimers.set(bindEl, timerId);
          dispatchInputAction();
        } else {
          const existingTimer = debounceTimers.get(bindEl);
          if (existingTimer) {
            clearTimeout(existingTimer);
            debounceTimers.delete(bindEl);
          }
          syncState();
          if (e.type === 'change') {
            validateInput(bindEl, validationKey, true);
            if (win.Aether?.touched) {
              win.Aether.touched[validationKey] = true;
            }
            // `onChange` is the commit: the DOM `change` event (blur, Enter, or
            // a toggle / pick), never a plain keystroke. A value the edit that
            // cleared an error already committed is not committed again.
            const committed = committedValues.get(bindEl);
            committedValues.delete(bindEl);
            if (committed !== val) {
              runControlAction(bindEl, AE.ATTR_CHANGE, e, val);
            }
          } else {
            validateOnInput();
            dispatchInputAction();
          }
        }
      }
    } else if (e.type === 'input' || e.type === 'change') {
      const ruleEl = target.closest(
        `input, textarea, select, .${AE.CLASS_SEGMENT}, .${AE.CLASS_SWITCH}`,
      ) as HTMLElement | null;
      if (ruleEl) {
        let val: string | boolean;
        if (ruleEl.classList.contains(AE.CLASS_SEGMENT)) {
          val = ruleEl.getAttribute('data-value') || '';
        } else if (ruleEl.classList.contains(AE.CLASS_SWITCH)) {
          val = ruleEl.getAttribute('aria-checked') === 'true';
        } else {
          const inputEl = ruleEl as HTMLInputElement;
          val = inputEl.type === 'checkbox' ? inputEl.checked : inputEl.value;
        }
        const cleanKey = ruleEl.getAttribute('name') || ruleEl.id || undefined;
        if (e.type === 'change' && cleanKey && win.Aether?.touched) {
          win.Aether.touched[cleanKey] = true;
        }
        const ruleSyncTrigger = (
          ruleEl.getAttribute(AE.ATTR_SYNC_TRIGGER) || ''
        ).toLowerCase();
        const isRuleAlways = ruleSyncTrigger === 'always';
        const hasRuleError =
          ruleEl.classList.contains(AE.CLASS_INPUT_ERROR) ||
          (cleanKey ? Boolean(win.Aether?.errors?.[cleanKey]) : false);
        if (e.type === 'change' || hasRuleError || isRuleAlways) {
          validateInput(ruleEl, cleanKey, e.type === 'change' || isRuleAlways);
        }
        if (e.type === 'input') {
          runControlAction(ruleEl, AE.ATTR_INPUT, e, val);
        } else if (ruleEl.hasAttribute(AE.ATTR_CHANGE)) {
          writeControlValue(ruleEl, val);
          runControlAction(ruleEl, AE.ATTR_CHANGE, e, val);
        }
      }
    }
  };

  document.addEventListener(
    'input',
    (e: Event) => {
      const t = e.target as HTMLInputElement | null;
      if (t && t.tagName === 'INPUT' && t.type === 'range') {
        enforceRangeSliderPair(t);
      }
      handleFormEvent(e);
    },
    {capture: true},
  );
  document.addEventListener('change', handleFormEvent, {capture: true});

  // 4. Form Blur & Focus Event Handling
  const handleBlurEvent = (e: FocusEvent) => {
    const target = e.target as HTMLElement | null;
    if (!target) return;
    // Firefox also delivers window and document focus events to capturing
    // document listeners.
    if (!(target instanceof Element)) return;

    const bindEl = target.closest(
      `input, textarea, select, .${AE.CLASS_SEGMENT}[${AE.ATTR_BIND}]`,
    ) as HTMLElement | null;
    if (bindEl) {
      let key = bindEl.getAttribute(AE.ATTR_BIND) || '';
      if (key.includes(':')) key = key.split(':')[1];
      if (isForbiddenStateKey(key)) return;
      const validationKey = key
        ? key.startsWith('state.')
          ? key.slice(6)
          : key
        : bindEl.getAttribute('name') || bindEl.id || undefined;

      if (validationKey && win.Aether?.touched) {
        win.Aether.touched[validationKey] = true;
      }
      validateInput(bindEl, validationKey, true);

      const blurAction = bindEl.getAttribute(AE.ATTR_BLUR);
      if (blurAction) {
        const executeFn = ctx?.executeAction || win.Aether?.executeAction;
        if (executeFn) {
          executeFn(blurAction, bindEl, e);
        } else if (win.Aether?.dispatchAction) {
          win.Aether.dispatchAction(blurAction, {eventType: 'blur'});
        }
      }
    }
  };
  document.addEventListener('blur', handleBlurEvent as EventListener, {
    capture: true,
  });

  const handleFocusEvent = (e: FocusEvent) => {
    const target = e.target as HTMLElement | null;
    if (!target) return;
    // Firefox also delivers window and document focus events to capturing
    // document listeners.
    if (!(target instanceof Element)) return;

    const bindEl = target.closest(
      `input, textarea, select, .${AE.CLASS_SEGMENT}[${AE.ATTR_BIND}]`,
    ) as HTMLElement | null;
    if (bindEl) {
      const focusAction = bindEl.getAttribute(AE.ATTR_FOCUS);
      if (focusAction) {
        const executeFn = ctx?.executeAction || win.Aether?.executeAction;
        if (executeFn) {
          executeFn(focusAction, bindEl, e);
        } else if (win.Aether?.dispatchAction) {
          win.Aether.dispatchAction(focusAction, {eventType: 'focus'});
        }
      }
    }
  };
  document.addEventListener('focus', handleFocusEvent as EventListener, {
    capture: true,
  });

  // 5. Form Submit Interception & Validation
  const handleFormSubmit = (e: Event) => {
    const formEl = (e.target as HTMLElement)?.closest(
      'form',
    ) as HTMLFormElement | null;
    if (!formEl) return;

    let allValid = true;
    const inputs = formEl.querySelectorAll('input, textarea, select');
    inputs.forEach((input) => {
      const el = input as HTMLElement;
      let key = el.getAttribute(AE.ATTR_BIND) || '';
      if (key.includes(':')) key = key.split(':')[1];
      const cleanKey = key.startsWith('state.')
        ? key.slice(6)
        : key.startsWith('session.')
          ? key.slice(8)
          : key.startsWith('storage.')
            ? key.slice(8)
            : key;
      if (cleanKey && win.Aether?.touched) {
        win.Aether.touched[cleanKey] = true;
      }
      const valid = validateInput(el, cleanKey, true);
      if (!valid) allValid = false;
    });

    const submitAction =
      formEl.getAttribute(AE.ATTR_SUBMIT) ||
      formEl.getAttribute(AE.ATTR_ACTION);
    const hasNativeAction =
      formEl.hasAttribute('action') &&
      Boolean(formEl.getAttribute('action')?.trim());
    if (submitAction || !hasNativeAction || !allValid) {
      e.preventDefault();
    }
    if (submitAction && allValid) {
      const executeFn = ctx?.executeAction || win.Aether?.executeAction;
      if (executeFn) {
        executeFn(submitAction, formEl, e);
      } else if (win.Aether?.dispatchAction) {
        win.Aether.dispatchAction(submitAction, {eventType: 'submit'});
      }
    }
  };
  document.addEventListener('submit', handleFormSubmit, {capture: true});

  // 5. Form Invalid Event Interception & Action Trigger
  const handleInvalidEvent = (e: Event) => {
    const el = e.target as HTMLElement;
    if (!el) return;
    let key = el.getAttribute(AE.ATTR_BIND) || '';
    if (key.includes(':')) {
      key = key.split(':')[1];
    }
    const cleanKey = key
      ? key.startsWith('state.')
        ? key.slice(6)
        : key
      : el.getAttribute('name') || el.id || undefined;
    if (cleanKey && win.Aether?.touched) {
      win.Aether.touched[cleanKey] = true;
    }
    el.classList.add(AE.CLASS_INPUT_ERROR);
    el.classList.remove(AE.CLASS_INPUT_VALID);
    const inputEl = el as
      | HTMLInputElement
      | HTMLTextAreaElement
      | HTMLSelectElement;
    if (cleanKey && win.Aether?.errors) {
      win.Aether.errors[cleanKey] =
        inputEl.validationMessage || defaultValidationMessage('', el);
    }
    const invalidAction = el.getAttribute(AE.ATTR_INVALID);
    if (invalidAction) {
      e.preventDefault();
      const executeFn = ctx?.executeAction || win.Aether?.executeAction;
      if (executeFn) {
        executeFn(invalidAction, el, e);
      } else if (win.Aether?.dispatchAction) {
        win.Aether.dispatchAction(invalidAction, {eventType: 'invalid'});
      }
    }
  };
  document.addEventListener('invalid', handleInvalidEvent, {capture: true});

  // 5. Enter Key Action Trigger & Commit Validation
  const handleKeyDownEvent = (e: KeyboardEvent) => {
    if (e.key === 'Enter') {
      const target = e.target as HTMLElement | null;
      if (!target || target.tagName === 'TEXTAREA') return;
      const inputEl = target.closest('input, select') as HTMLElement | null;
      if (inputEl) {
        let key = inputEl.getAttribute(AE.ATTR_BIND) || '';
        if (key.includes(':')) key = key.split(':')[1];
        if (!isForbiddenStateKey(key)) {
          const validationKey = key
            ? key.startsWith('state.')
              ? key.slice(6)
              : key
            : inputEl.getAttribute('name') || inputEl.id || undefined;
          if (validationKey && win.Aether?.touched) {
            win.Aether.touched[validationKey] = true;
          }
          if (!validateInput(inputEl, validationKey, true)) {
            e.preventDefault();
            return;
          }
        }
      }
      const actionEl = target.closest(
        `[${AE.ATTR_ENTER}], [${AE.ATTR_ACTION}]`,
      ) as HTMLElement | null;
      if (actionEl) {
        const actionExpr =
          actionEl.getAttribute(AE.ATTR_ENTER) ||
          actionEl.getAttribute(AE.ATTR_ACTION);
        if (actionExpr) {
          e.preventDefault();
          const executeFn = ctx?.executeAction || win.Aether?.executeAction;
          if (executeFn) {
            executeFn(actionExpr, actionEl, e);
          } else if (win.Aether?.dispatchAction) {
            win.Aether.dispatchAction(actionExpr, {eventType: 'keydown'});
          }
        }
      }
    }
  };

  document.addEventListener('keydown', handleKeyDownEvent as EventListener, {
    capture: true,
  });

  // 6. Programmatic Focus & Ref Resolution
  if (win.Aether) {
    win.Aether.focus = focus;
    win.Aether.getRef = getRef;
  }
}

function resolveElement(idOrRef: string): HTMLElement | null {
  if (typeof document === 'undefined') return null;
  return (
    document.getElementById(idOrRef) ||
    document.querySelector(`[ref="${idOrRef}"]`) ||
    document.querySelector(`[${AE.ATTR_REF}="${idOrRef}"]`)
  );
}

export function focus(idOrRef: string): void {
  const el = resolveElement(idOrRef);
  if (el && typeof (el as any).focus === 'function') {
    (el as any).focus();
  }
}

export function getRef(refName: string): HTMLElement | null {
  return resolveElement(refName);
}

export function serializeForm(
  formIdOrEl?: string | HTMLElement | null,
): Record<string, any> {
  if (typeof document === 'undefined') return {};
  let el: HTMLElement | null = null;
  if (typeof formIdOrEl === 'string') {
    el = resolveElement(formIdOrEl);
  } else if (
    formIdOrEl &&
    typeof formIdOrEl === 'object' &&
    'nodeType' in formIdOrEl
  ) {
    el = formIdOrEl as HTMLElement;
  }
  if (!el) {
    el = document.querySelector('form') || document.body;
  }
  if (!el) return {};

  const formData: Record<string, any> = {};
  if (typeof HTMLFormElement !== 'undefined' && el instanceof HTMLFormElement) {
    const fd = new FormData(el);
    fd.forEach((val, key) => {
      formData[key] = val;
    });
  } else {
    const inputs = el.querySelectorAll('input, select, textarea');
    inputs.forEach((input: any) => {
      const name = input.name || input.id || input.getAttribute('name');
      if (name) {
        if (input.type === 'checkbox') {
          formData[name] = input.checked;
        } else if (input.type === 'radio') {
          if (input.checked) formData[name] = input.value;
        } else {
          formData[name] = input.value;
        }
      }
    });
  }
  return formData;
}

/**
 * Claims `<!--ae-vd:<node id>:<expr id>:<state key>-->` during the kernel's
 * walk: registers the control (one slot per control, shared by its keys) in
 * the kernel's slot registry under `key`, so a change to any key the computed
 * value reads re-renders it from the expression, through the
 * `ATTR_VALUE_DEP` attribute handler (`writeControlValue`). The comment
 * precedes the control, which the parsed page already holds.
 */
const valueDepSlots = new WeakMap<Element, Record<string, unknown>>();

function claimValueDep(_comment: Comment, parts: string[]): void {
  const [, id, exprId] = parts;
  const key = parts.slice(3).join(':');
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const registry: Map<string, any[]> | undefined = win?.Aether?._slotRegistry;
  const el = id ? document.getElementById(id) : null;
  if (!registry || !el || !exprId || !key) return;
  let slot = valueDepSlots.get(el);
  if (!slot || slot['expr'] !== exprId) {
    slot = {id, node: el, prop: 'attr', spec: AE.ATTR_VALUE_DEP, expr: exprId};
    valueDepSlots.set(el, slot);
  }
  let list = registry.get(key);
  if (!list) registry.set(key, (list = []));
  if (!list.includes(slot)) list.push(slot);
}

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  const formsPlugin = {
    name: 'forms',
    claims: {[AE.ATTR_VALUE_DEP]: claimValueDep},
    init: initForms,
    focus,
    getRef,
    serializeForm,
    createFormValidationProxies,
    getValidationProxies,
    syncBoundFormControls,
    writeControlValue,
  };
  win.AetherPlugins.forms = formsPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('forms', formsPlugin);
  }
  if (win.Aether) {
    win.Aether.serializeForm = serializeForm;
    win.Aether.getValidationProxies = getValidationProxies;
  }
}

export function syncBoundFormControls(lookupKey: string, value: unknown): void {
  if (typeof document === 'undefined' || Array.isArray(value)) return;
  if (!document.querySelector(`[${AE.ATTR_BIND}]`)) return;
  const escapedKey =
    typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
      ? CSS.escape(lookupKey)
      : lookupKey;
  const selector = [
    `input[${AE.ATTR_BIND}="${escapedKey}"]`,
    `input[${AE.ATTR_BIND}$=":${escapedKey}"]`,
    `select[${AE.ATTR_BIND}="${escapedKey}"]`,
    `select[${AE.ATTR_BIND}$=":${escapedKey}"]`,
    `textarea[${AE.ATTR_BIND}="${escapedKey}"]`,
    `textarea[${AE.ATTR_BIND}$=":${escapedKey}"]`,
    `.${AE.CLASS_SEGMENT}[${AE.ATTR_BIND}="${escapedKey}"]`,
    `.${AE.CLASS_SEGMENT}[${AE.ATTR_BIND}$=":${escapedKey}"]`,
    `.${AE.CLASS_SWITCH}[${AE.ATTR_BIND}="${escapedKey}"]`,
    `.${AE.CLASS_SWITCH}[${AE.ATTR_BIND}$=":${escapedKey}"]`,
    `progress[${AE.ATTR_BIND}="${escapedKey}"]`,
    `progress[${AE.ATTR_BIND}$=":${escapedKey}"]`,
  ].join(', ');
  document
    .querySelectorAll(selector)
    .forEach((el) => writeControlValue(el, value));
}

/**
 * Shows `value` in one bound control: the segment it selects, a switch's or
 * checkbox's checked state, a progress or input value. Used for two-way
 * bound controls (`syncBoundFormControls`) and, as the `ATTR_VALUE_DEP`
 * attribute handler, for a control whose value is computed (`draft || saved`)
 * and re-rendered from its expression when any key it reads changes.
 */
export function writeControlValue(el: Element, value: unknown): void {
  if (Array.isArray(value)) return;
  if (el.classList.contains(AE.CLASS_SEGMENT)) {
    const strVal = String(value ?? '');
    el.setAttribute('data-value', strVal);
    (el as any).value = strVal;
    el.querySelectorAll(`.${AE.CLASS_SEGMENT_BTN}`).forEach((btn) => {
      const isMatch =
        (btn.getAttribute('data-value') || btn.textContent?.trim()) === strVal;
      btn.setAttribute('aria-checked', isMatch ? 'true' : 'false');
      if (isMatch) {
        btn.setAttribute('data-selected', 'true');
      } else {
        btn.removeAttribute('data-selected');
      }
    });
  } else if (el.classList.contains(AE.CLASS_SWITCH)) {
    const isChecked = Boolean(value);
    el.setAttribute('aria-checked', isChecked ? 'true' : 'false');
    (el as any).checked = isChecked;
  } else if (el.tagName === 'PROGRESS') {
    const num = Number(value);
    if (Number.isFinite(num)) {
      (el as HTMLProgressElement).value = num;
      el.setAttribute('value', String(num));
    }
  } else {
    const input = el as HTMLInputElement;
    if (input.type === 'checkbox') {
      input.checked = Boolean(value);
    } else if (input.type === 'radio') {
      input.checked = input.value === String(value ?? '');
    } else if (input.value !== String(value ?? '')) {
      input.value = String(value ?? '');
    }
  }
}

function quantizeRange(v: number, min: number, max: number, step: number): number {
  const clamped = Number.isFinite(v) ? Math.min(Math.max(v, min), max) : min;
  if (Number.isFinite(step) && step > 0) {
    const snapped = min + Math.round((clamped - min) / step) * step;
    return Math.min(Math.max(snapped, min), max);
  }
  return clamped;
}

/** Dual-thumb range slider clamp (STATE_SEMANTICS.md §33). */
export function clampRangeSlider(
  start: number,
  end: number,
  min: number,
  max: number,
  step: number,
  minDistance: number,
  movedStart: boolean,
): [number, number] {
  if (!Number.isFinite(min) || !Number.isFinite(max) || max <= min) {
    return [min, min];
  }
  const span = max - min;
  const dist =
    Number.isFinite(minDistance) && minDistance > 0
      ? Math.min(minDistance, span)
      : 0;
  let s = quantizeRange(start, min, max, step);
  let e = quantizeRange(end, min, max, step);
  if (e - s < dist) {
    if (movedStart) {
      s = quantizeRange(e - dist, min, max, step);
      if (e - s < dist) s = Math.max(e - dist, min);
    } else {
      e = quantizeRange(s + dist, min, max, step);
      if (e - s < dist) e = Math.min(s + dist, max);
    }
  }
  if (e < s) {
    if (movedStart) s = e;
    else e = s;
  }
  return [s, e];
}

/** Dual-thumb range slider accessible step adjustment (STATE_SEMANTICS.md §33). */
export function stepRangeSlider(
  start: number,
  end: number,
  min: number,
  max: number,
  step: number,
  minDistance: number,
  thumbStart: boolean,
  deltaSteps: number,
): [number, number] {
  if (!Number.isFinite(min) || !Number.isFinite(max) || max <= min) {
    return [min, min];
  }
  const inc = Number.isFinite(step) && step > 0 ? step : (max - min) / 10;
  const delta = inc * deltaSteps;
  return thumbStart
    ? clampRangeSlider(start + delta, end, min, max, step, minDistance, true)
    : clampRangeSlider(start, end + delta, min, max, step, minDistance, false);
}

/** Enforces min-distance between dual-thumb range inputs on live input events. */
export function enforceRangeSliderPair(target: HTMLInputElement): void {
  const wrap = target.parentElement;
  if (!wrap || !wrap.classList.contains('ae-range-slider')) return;
  const startEl = wrap.querySelector('.ae-range-start') as HTMLInputElement | null;
  const endEl = wrap.querySelector('.ae-range-end') as HTMLInputElement | null;
  if (!startEl || !endEl) return;
  const min = Number(startEl.min || 0);
  const max = Number(startEl.max || 100);
  const step = startEl.step === 'any' || !startEl.step ? 0 : Number(startEl.step);
  const minDist = Number(wrap.getAttribute('data-ae-min-distance') || 0);
  const [s, e] = clampRangeSlider(
    Number(startEl.value),
    Number(endEl.value),
    min,
    max,
    step,
    minDist,
    target === startEl,
  );
  if (Number(startEl.value) !== s) startEl.value = String(s);
  if (Number(endEl.value) !== e) endEl.value = String(e);
}
