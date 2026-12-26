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

// DOM tier: the runtime's labelled dialog (`Aether.dialog.present`,
// src/plugins/device.ts), which the SSR's ALERT/CONFIRM lowering and the
// actions plugin's JSON `dialog` command both go through, and the
// `DialogParams` semantics on top of it (STATE_SEMANTICS §7): a confirm writes
// its answer before the chosen button's list runs, an alert writes nothing,
// and an untrusted route's dialog is a notice that answers `null` so nothing
// runs after it.

import {
  allowsSheetBackgroundInteraction,
  nearestSheetDetent,
  resolveSheetDetents,
  SheetDetentSpec,
  showSheetDragIndicator,
} from '../../src/plugins/overlays';
import {
  BootedPage,
  bootGoldenPage,
  describeDom,
  readConformanceJson,
} from '../harness';

function dialogButton(page: BootedPage, cls: string): any {
  const el = page.document.querySelector(`.ae-dialog-scrim .${cls}`);
  if (!el) throw new Error(`no open dialog with a .${cls} button`);
  return el;
}

describeDom('Aether.dialog.present on a trusted route', () => {
  let page: BootedPage;

  beforeEach(() => {
    page = bootGoldenPage('blank/index');
  });

  afterEach(() => {
    page.close();
  });

  it('shows the labels and resolves true on confirm', async () => {
    const answer = page.Aether.dialog.present({
      type: 'confirm',
      title: 'Unsaved',
      message: 'Save?',
      confirmLabel: 'Save',
      cancelLabel: 'Discard',
    });
    const card = page.document.querySelector('.ae-dialog-card');
    expect(card.textContent).toContain('Unsaved');
    expect(card.textContent).toContain('Save?');
    expect(dialogButton(page, 'ae-dialog-confirm').textContent).toBe('Save');
    expect(dialogButton(page, 'ae-dialog-cancel').textContent).toBe('Discard');
    dialogButton(page, 'ae-dialog-confirm').click();
    expect(await answer).toBe(true);
    expect(page.document.querySelector('.ae-dialog-scrim')).toBeNull();
  });

  it('resolves false on cancel, Escape and a scrim click, and answers once', async () => {
    const byButton = page.Aether.dialog.present({
      type: 'confirm',
      message: 'a',
    });
    dialogButton(page, 'ae-dialog-cancel').click();
    expect(await byButton).toBe(false);

    const byEscape = page.Aether.dialog.present({
      type: 'confirm',
      message: 'b',
    });
    const confirmBtn = dialogButton(page, 'ae-dialog-confirm');
    page.document.dispatchEvent(
      new page.window.KeyboardEvent('keydown', {key: 'Escape', bubbles: true}),
    );
    // A late click on the removed dialog does not answer it again.
    confirmBtn.click();
    expect(await byEscape).toBe(false);

    const byScrim = page.Aether.dialog.present({type: 'confirm', message: 'c'});
    page.document
      .querySelector('.ae-dialog-scrim')
      .dispatchEvent(new page.window.MouseEvent('click', {bubbles: true}));
    expect(await byScrim).toBe(false);
  });

  it('an alert has one button with the platform label by default', async () => {
    const answer = page.Aether.dialog.present({type: 'alert', message: 'Hi'});
    expect(page.document.querySelector('.ae-dialog-cancel')).toBeNull();
    expect(dialogButton(page, 'ae-dialog-confirm').textContent).toBe('OK');
    dialogButton(page, 'ae-dialog-confirm').click();
    expect(await answer).toBe(true);
  });

  it('a JSON confirm writes its answer, then runs the chosen list', async () => {
    const {Aether} = page;
    const cmd = {
      action: 'confirm',
      title: 'Unsaved',
      message: 'Save?',
      target_state_key: 'answer',
      on_confirm: [{action: 'setState', key: 'note', value: 'saved'}],
      on_cancel: [{action: 'setState', key: 'note', value: 'discarded'}],
    };
    expect(Aether.executeAction(JSON.stringify(cmd))).toBe(true);
    await page.settle();
    expect(Aether.state.note).toBeUndefined();
    dialogButton(page, 'ae-dialog-confirm').click();
    await page.settle();
    expect(Aether.state.answer).toBe(true);
    expect(Aether.state.note).toBe('saved');

    expect(Aether.executeAction(JSON.stringify(cmd))).toBe(true);
    await page.settle();
    dialogButton(page, 'ae-dialog-cancel').click();
    await page.settle();
    expect(Aether.state.answer).toBe(false);
    expect(Aether.state.note).toBe('discarded');
  });

  it('a JSON alert writes no answer but runs its OK list', async () => {
    const {Aether} = page;
    const cmd = {
      action: 'alert',
      message: 'Done',
      target_state_key: 'alertAck',
      on_confirm: [{action: 'setState', key: 'note', value: 'ok'}],
    };
    expect(Aether.executeAction(JSON.stringify(cmd))).toBe(true);
    await page.settle();
    dialogButton(page, 'ae-dialog-confirm').click();
    await page.settle();
    expect(Aether.state.alertAck).toBeUndefined();
    expect(Aether.state.note).toBe('ok');
  });

  it('an empty-target close with presentation closes the top-most open sheet and never shows an alert', async () => {
    const {Aether, document} = page;
    const sheet1 = document.createElement('dialog');
    sheet1.id = 'sheet_1';
    sheet1.className = 'ae-dialog ae-sheet';
    sheet1.setAttribute('ae-bind-visible', 'sheet1_open');
    const sheet2 = document.createElement('dialog');
    sheet2.id = 'sheet_2';
    sheet2.className = 'ae-dialog ae-sheet';
    sheet2.setAttribute('ae-bind-visible', 'sheet2_open');
    document.body.appendChild(sheet1);
    document.body.appendChild(sheet2);

    expect(
      Aether.executeAction(
        JSON.stringify({
          action: 'dialog',
          target_node_id: 'sheet_1',
          open: true,
        }),
      ),
    ).toBe(true);
    expect(
      Aether.executeAction(
        JSON.stringify({
          action: 'dialog',
          target_node_id: 'sheet_2',
          open: true,
        }),
      ),
    ).toBe(true);
    expect(sheet1.hasAttribute('open')).toBe(true);
    expect(sheet2.hasAttribute('open')).toBe(true);

    // Close top-most bottom sheet (sheet_2 first, then sheet_1).
    expect(
      Aether.executeAction(
        JSON.stringify({
          action: 'dialog',
          open: false,
          presentation: 'DIALOG_PRESENTATION_BOTTOM_SHEET',
        }),
      ),
    ).toBe(true);
    expect(sheet2.hasAttribute('open')).toBe(false);
    expect(sheet1.hasAttribute('open')).toBe(true);
    expect(document.querySelector('.ae-dialog-scrim')).toBeNull();

    expect(
      Aether.executeAction(
        JSON.stringify({
          action: 'dialog',
          open: false,
          presentation: 2,
        }),
      ),
    ).toBe(true);
    expect(sheet1.hasAttribute('open')).toBe(false);
    expect(document.querySelector('.ae-dialog-scrim')).toBeNull();

    // Empty-target CUSTOM or unspecified presentation must never show a blank alert.
    expect(
      Aether.executeAction(
        JSON.stringify({
          action: 'dialog',
          dialog_type: 'CUSTOM',
          open: false,
        }),
      ),
    ).toBe(true);
    expect(document.querySelector('.ae-dialog-scrim')).toBeNull();
  });
});

describeDom('Aether.dialog.present on an untrusted route', () => {
  let page: BootedPage;

  beforeEach(() => {
    page = bootGoldenPage('aetherux/debug');
  });

  afterEach(() => {
    page.close();
  });

  it('shows no dialog and resolves null, so nothing runs after it', async () => {
    const {Aether} = page;
    expect(Aether.isCurrentRouteTrusted()).toBe(false);
    expect(
      await Aether.dialog.present({type: 'confirm', message: 'x'}),
    ).toBeNull();
    expect(page.document.querySelector('.ae-dialog-scrim')).toBeNull();

    const cmd = {
      action: 'confirm',
      message: 'x',
      target_state_key: 'answer',
      on_confirm: [{action: 'setState', key: 'note', value: 'ran'}],
      on_cancel: [{action: 'setState', key: 'note', value: 'ran'}],
    };
    Aether.executeAction(JSON.stringify(cmd));
    await page.settle();
    expect(Aether.state.answer).toBeUndefined();
    expect(Aether.state.note).toBeUndefined();
  });

  it('renderInViewportDialogOverlay and overlays.showDialog stay inert Dismiss-only notices on untrusted routes', () => {
    const op = bootGoldenPage('aetherux/debug', {plugins: ['overlays']});
    try {
      const {Aether, document} = op;
      const win = op.window as any;
      expect(Aether.isCurrentRouteTrusted()).toBe(false);
      let calls = 0;
      Aether.helpers = Aether.helpers || {};
      Aether.helpers.pwnHelper = () => {
        calls++;
      };
      win.pwnGlobal = () => {
        calls++;
      };

      const firstOverlay = win.AetherPlugins.overlays.renderInViewportDialogOverlay(
        'Notice',
        'Msg',
        [
          {text: 'RunHelper', action: 'pwnHelper'},
          {text: 'RunGlobal', action: 'pwnGlobal'},
        ],
      );
      expect(firstOverlay).not.toBeNull();
      expect(firstOverlay.textContent).toContain('Untrusted Route Notice');
      let btns = Array.from(firstOverlay.querySelectorAll('button')) as any[];
      expect(btns.length).toBe(1);
      expect(btns[0].textContent).toBe('Dismiss');
      btns[0].click();
      expect(calls).toBe(0);
      expect(document.querySelector('[role="dialog"]')).toBeNull();

      win.AetherPlugins.overlays.showDialog('Confirm', 'Steal', [
        {text: 'Approve', action: 'pwnGlobal'},
      ]);
      const overlay = document.querySelector('[role="dialog"]');
      expect(overlay).not.toBeNull();
      btns = Array.from(overlay.querySelectorAll('button')) as any[];
      expect(btns.length).toBe(1);
      expect(btns[0].textContent).toBe('Dismiss');
      btns[0].click();
      expect(calls).toBe(0);
      expect(document.querySelector('[role="dialog"]')).toBeNull();
    } finally {
      op.close();
    }
  });
});

describe('sheet detent vectors (conformance/testdata/sheet_detent_vectors.json)', () => {
  const v = readConformanceJson('sheet_detent_vectors.json') as any;

  it('resolves detents', () => {
    for (const c of v.resolve) {
      const detents: SheetDetentSpec[] = c.detents.map((d: any) =>
        d.fraction !== undefined
          ? {f: d.fraction}
          : d.height_dp !== undefined
            ? {h: d.height_dp}
            : {fit: true},
      );
      const got = resolveSheetDetents(
        detents,
        c.peek_fraction ?? null,
        c.viewport_height,
        c.content_height,
      );
      expect(got.length).toBe(c.expected.length);
      for (let i = 0; i < got.length; i++) {
        expect(Math.abs(got[i] - c.expected[i])).toBeLessThanOrEqual(1e-4);
      }
    }
  });

  it('picks nearest detent or dismiss', () => {
    for (const c of v.nearest) {
      expect(
        nearestSheetDetent(
          c.heights,
          c.current_height,
          c.velocity_y,
          c.family === 'apple',
          c.dismissible,
        ),
      ).toEqual(c.expected ?? null);
    }
  });

  it('resolves drag indicator and background interaction', () => {
    for (const c of v.drag_indicator) {
      expect(
        showSheetDragIndicator(
          c.explicit ?? null,
          c.detent_count,
          c.family === 'apple',
        ),
      ).toBe(c.expected);
    }
    for (const c of v.background_interaction) {
      expect(
        allowsSheetBackgroundInteraction(
          c.modal,
          c.active_index,
          c.up_to ?? null,
        ),
      ).toBe(c.expected);
    }
  });
});

describeDom('sheet detents live Aether.watch & dynamic modality', () => {
  let page: BootedPage;

  beforeEach(() => {
    page = bootGoldenPage('aetherux/jsx/06_gestures_animations', {
      plugins: ['overlays'],
    });
  });

  afterEach(() => {
    page.close();
  });

  it('updates detent height and modal/non-modal mode when detentKey changes', async () => {
    const {Aether, document} = page;
    const dialog = document.querySelector(
      'dialog.ae-sheet[ae-sheet-detents]',
    ) as HTMLDialogElement | null;
    expect(dialog).not.toBeNull();
    if (!dialog) return;

    const calls: string[] = [];
    let isOpen = false;
    Object.defineProperty(dialog, 'open', {
      get: () => isOpen,
      configurable: true,
    });
    dialog.close = () => {
      calls.push('close');
      isOpen = false;
      dialog.removeAttribute('open');
    };
    dialog.show = () => {
      calls.push('show');
      isOpen = true;
      dialog.setAttribute('open', '');
    };
    dialog.showModal = () => {
      calls.push('showModal');
      isOpen = true;
      dialog.setAttribute('open', '');
    };

    // Open the sheet at detent 0 (<= bg: 0 => non-modal show()).
    Aether.state.sheetDetent = 0;
    Aether.state.bottomSheetOpen = true;
    dialog.scrollTop = 42;
    await page.settle();

    expect(dialog.dataset.aeDetentIdx).toBe('0');
    expect(dialog.style.getPropertyValue('--ae-sheet-height')).toBe('35vh');
    expect(dialog.dataset.aeBgInteractive).toBe('true');
    expect(dialog.getAttribute('aria-modal')).toBe('false');
    expect(dialog.scrollTop).toBe(42);
    const opensBefore = calls.length;

    // Programmatic write to detent 1 (> bg: 0) via Aether.state switches to modal showModal().
    Aether.state.sheetDetent = 1;
    await page.settle();
    expect(dialog.dataset.aeDetentIdx).toBe('1');
    expect(dialog.style.getPropertyValue('--ae-sheet-height')).toBe('70vh');
    expect(dialog.dataset.aeBgInteractive).toBe('false');
    expect(dialog.getAttribute('aria-modal')).toBe('true');
    expect(calls.slice(opensBefore)).toEqual(['close', 'showModal']);

    // Out-of-range detent clamps to 2 (100vh) without unnecessary modality switch.
    Aether.state.sheetDetent = 99;
    await page.settle();
    expect(dialog.dataset.aeDetentIdx).toBe('2');
    expect(dialog.style.getPropertyValue('--ae-sheet-height')).toBe('100vh');
    expect(calls.slice(opensBefore)).toEqual(['close', 'showModal']);

    // Returning to detent 0 switches back to non-modal show().
    Aether.state.sheetDetent = 0;
    await page.settle();
    expect(dialog.dataset.aeDetentIdx).toBe('0');
    expect(dialog.style.getPropertyValue('--ae-sheet-height')).toBe('35vh');
    expect(dialog.dataset.aeBgInteractive).toBe('true');
    expect(dialog.getAttribute('aria-modal')).toBe('false');
    expect(calls.slice(opensBefore)).toEqual([
      'close',
      'showModal',
      'close',
      'show',
    ]);
  });
});

describeDom('declarative Dialog and Drawer onOpenChange / onClose', () => {
  let page: BootedPage;

  beforeEach(() => {
    page = bootGoldenPage('blank/index', {plugins: ['overlays']});
  });

  afterEach(() => {
    page.close();
  });

  it('controlled value-driven dialog runs onOpenChange($event.value=false) and onClose without force-closing', async () => {
    const {Aether, document, window} = page;
    const calls: Array<{which: string; value: unknown; open: unknown}> = [];
    const origExec = Aether.executeAction.bind(Aether);
    Aether.executeAction = (expr: any, el?: any, evt?: any) => {
      if (expr === 'h_open_change' || expr === 'h_close') {
        calls.push({which: expr, value: evt?.value, open: evt?.open});
        return true;
      }
      return origExec(expr, el, evt);
    };

    const dialog = document.createElement('dialog') as HTMLDialogElement;
    dialog.setAttribute('ae-dismiss', 'true');
    dialog.setAttribute('ae-show', 'true');
    dialog.setAttribute('ae-on-open-change', 'h_open_change');
    dialog.setAttribute('ae-on-close', 'h_close');
    dialog.setAttribute('open', '');
    document.body.appendChild(dialog);

    // Backdrop click runs both handlers and leaves the controlled dialog open.
    dialog.dispatchEvent(new window.MouseEvent('click', {bubbles: true}));
    expect(calls).toEqual([
      {which: 'h_open_change', value: false, open: false},
      {which: 'h_close', value: false, open: false},
    ]);
    expect(dialog.hasAttribute('open')).toBe(true);

    // Esc (`cancel` event) is preventDefault'd and runs handlers without closing.
    calls.length = 0;
    const cancelEvt = new window.Event('cancel', {cancelable: true, bubbles: false});
    dialog.dispatchEvent(cancelEvt);
    expect(cancelEvt.defaultPrevented).toBe(true);
    expect(calls.length).toBe(2);
    expect(dialog.hasAttribute('open')).toBe(true);
  });

  it('keyed dialog writes state=false and runs onClose on backdrop click', async () => {
    const {Aether, document, window} = page;
    Aether.state.modalOpen = true;
    const calls: string[] = [];
    const origExec = Aether.executeAction.bind(Aether);
    Aether.executeAction = (expr: any, el?: any, evt?: any) => {
      if (expr === 'h_close') {
        calls.push(String(evt?.value));
        return true;
      }
      return origExec(expr, el, evt);
    };

    const dialog = document.createElement('dialog') as HTMLDialogElement;
    dialog.setAttribute('ae-dismiss', 'true');
    dialog.setAttribute('ae-show', 'modalOpen');
    dialog.setAttribute('ae-on-close', 'h_close');
    dialog.setAttribute('open', '');
    document.body.appendChild(dialog);

    dialog.dispatchEvent(new window.MouseEvent('click', {bubbles: true}));
    expect(calls).toEqual(['false']);
    expect(Aether.state.modalOpen).toBe(false);
    expect(dialog.hasAttribute('open')).toBe(false);
  });

  it('overlays plugin does not shadow Aether.dialog without present and buttons action falls back cleanly', async () => {
    const {Aether, document, window} = page;
    const win = window as any;
    // overlays loads on blank/index without preloading lazy device; overlays must not
    // install a partial `Aether.dialog = { show }` stub lacking `present`.
    expect(typeof win.Aether?.overlays?.showDialog).toBe('function');
    if (win.Aether.dialog) {
      expect(typeof win.Aether.dialog.present).toBe('function');
    }

    // Simulate lazy `device` unavailable while `overlays` is loaded; `buttons` command
    // falls back to `overlays.showDialog` instead of silently no-oping.
    const savedDialog = win.Aether.dialog;
    const savedConfirm = win.confirm;
    const shown: Array<{title: string; message: string; count: number}> = [];
    const savedOverlayShow = win.Aether.overlays.showDialog;
    let resolveShown!: () => void;
    const shownPromise = new Promise<void>((r) => {
      resolveShown = r;
    });
    win.Aether.overlays.showDialog = (
      title: string,
      message: string,
      buttons?: any[],
    ) => {
      shown.push({title, message, count: buttons?.length ?? 0});
      const res = savedOverlayShow(title, message, buttons);
      resolveShown();
      return res;
    };
    const confirmCalls: string[] = [];
    win.confirm = (msg: string) => {
      confirmCalls.push(String(msg));
      return true;
    };
    try {
      delete win.Aether.dialog;
      Aether.executeAction([
        {
          action: 'dialog',
          title: 'Notice',
          message: 'Fallback check',
          buttons: [{text: 'OK'}],
        },
      ]);
      // executeAction dispatches async command chains when ensuring lazy plugins.
      await Promise.race([
        shownPromise,
        new Promise<void>((_, rej) =>
          setTimeout(() => rej(new Error('overlays.showDialog not called')), 1000),
        ),
      ]);
      expect(shown).toEqual([{title: 'Notice', message: 'Fallback check', count: 1}]);
      expect(confirmCalls).toEqual(['Notice\n\nFallback check']);
    } finally {
      win.Aether.dialog = savedDialog;
      win.Aether.overlays.showDialog = savedOverlayShow;
      win.confirm = savedConfirm;
    }
  });
});
