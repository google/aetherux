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

// Keyed list rows (range_patching.ts): when a key leaves the list, its row's
// DOM may be reused for an entering key only if no DOM state outside the
// row's bindings would carry over; a selection binding takes the O(1)
// two-row path only when the compiler's key-equality hint says it may; a
// reorder moves only the rows outside the longest run already in order; and a
// plain `row.<field>` text binding reads the row's item directly.

import {longestIncreasingRun} from '../../src/plugins/range_patching';
import {BootedPage, bootGoldenPage, describeDom} from '../harness';

const ROWS = 'rows:list';

interface Row {
  id: number;
  label: string;
  group?: {id: number};
}

function rowsFrom(from: number, n: number): Row[] {
  return Array.from({length: n}, (_, i) => ({
    id: from + i,
    label: `Item ${from + i}`,
    group: {id: (from + i) % 2},
  }));
}

/** Boots an empty keyed list (`ae-key="row.id"`) whose row is `rowHtml`. */
function bootList(
  rowHtml: string,
  manifest: Record<string, unknown>,
): BootedPage {
  return bootGoldenPage('blank/index', {
    beforeBoot(window: any) {
      const doc = window.document;
      const stateEl = doc.getElementById('__AE_STATE__');
      const state = JSON.parse(stateEl.textContent || '{}');
      state.rows = [];
      state.sel = 0;
      stateEl.textContent = JSON.stringify(state);
      window.__ae_expr_manifest = Object.assign(
        {e_lbl: (_s: unknown, p: any) => p?.row?.label},
        manifest,
      );
      doc
        .getElementById('ae-root')
        .insertAdjacentHTML(
          'beforeend',
          `<div id="list"><template id="ae-tpl:${ROWS}" ae-as="row" ae-key="row.id">` +
            `${rowHtml}</template><!--ae-r:${ROWS}--><!--/ae-r:${ROWS}--></div>`,
        );
    },
  });
}

function rowEls(page: BootedPage): HTMLElement[] {
  return Array.from(
    page.document.querySelectorAll('#list > .row'),
  ) as HTMLElement[];
}

describeDom('keyed row reuse', () => {
  let page: BootedPage;
  afterEach(() => page?.close());

  it('reuses an evicted row for an entering key when the row holds no unbound state', async () => {
    page = bootList(
      '<div class="row"><span><!--ae-s:lbl:e_lbl--> </span></div>',
      {},
    );
    page.Aether.state.rows = rowsFrom(1, 3);
    await page.settle();
    const before = rowEls(page);

    page.Aether.state.rows = rowsFrom(100, 3);
    await page.settle();
    const after = rowEls(page);
    expect(after).toEqual(before);
    expect(after.map((r) => r.textContent?.trim())).toEqual([
      'Item 100',
      'Item 101',
      'Item 102',
    ]);
  });

  it('never moves a form control value to another key', async () => {
    page = bootList(
      '<div class="row"><input class="in"><span><!--ae-s:lbl:e_lbl--> </span></div>',
      {},
    );
    expect(page.errors).toEqual([]);
    page.Aether.state.rows = rowsFrom(1, 3);
    await page.settle();
    const before = rowEls(page);
    for (const r of before) {
      (r.querySelector('.in') as HTMLInputElement).value = 'typed';
    }

    // Every key replaced: every row is new, and no typed value survives.
    page.Aether.state.rows = rowsFrom(100, 3);
    await page.settle();
    const replaced = rowEls(page);
    expect(replaced.length).toBe(3);
    for (const r of replaced) {
      expect(before).not.toContain(r);
      expect((r.querySelector('.in') as HTMLInputElement).value).toBe('');
    }
    expect(replaced.map((r) => r.textContent?.trim())).toEqual([
      'Item 100',
      'Item 101',
      'Item 102',
    ]);

    // Key 100 stays and keeps its row (and value); keys 101-102 leave and
    // 200-201 enter as new rows.
    (replaced[0].querySelector('.in') as HTMLInputElement).value = 'kept';
    page.Aether.state.rows = [rowsFrom(100, 1)[0], ...rowsFrom(200, 2)];
    await page.settle();
    const mixed = rowEls(page);
    expect(mixed[0]).toBe(replaced[0]);
    expect((mixed[0].querySelector('.in') as HTMLInputElement).value).toBe(
      'kept',
    );
    for (const r of mixed.slice(1)) {
      expect(replaced).not.toContain(r);
      expect((r.querySelector('.in') as HTMLInputElement).value).toBe('');
    }
  });

  it('does not reuse rows holding custom elements', async () => {
    page = bootList(
      '<div class="row"><x-chip></x-chip><span><!--ae-s:lbl:e_lbl--> </span></div>',
      {},
    );
    page.Aether.state.rows = rowsFrom(1, 2);
    await page.settle();
    const before = rowEls(page);
    page.Aether.state.rows = rowsFrom(100, 2);
    await page.settle();
    for (const r of rowEls(page)) expect(before).not.toContain(r);
  });
});

describeDom('key-equality selection bindings', () => {
  let page: BootedPage;
  afterEach(() => page?.close());

  const SELECTABLE_ROW =
    '<div class="row"><span><!--ae-s:lbl:e_lbl--> </span>' +
    '<!--ae-attr::sel:class:e_cls--></div>';

  /** The ids (from each row's `Item <id>` label) of the rows marked `hit`. */
  function hits(): number[] {
    return rowEls(page)
      .filter((r) => r.classList.contains('hit'))
      .map((r) => Number((r.textContent ?? '').trim().replace('Item ', '')));
  }

  it('rebinds only the old and new rows when the compiler marked the binding', async () => {
    let calls = 0;
    page = bootList(SELECTABLE_ROW, {
      e_cls: (s: any, p: any) => {
        calls++;
        return p.row.id === s.sel ? 'hit' : '';
      },
      '__eq:e_cls': [['row.id', 'sel']],
    });
    page.Aether.state.rows = rowsFrom(1, 10);
    await page.settle();

    page.Aether.state.sel = 3;
    await page.settle();
    expect(hits()).toEqual([3]);

    calls = 0;
    page.Aether.state.sel = 7;
    await page.settle();
    expect(hits()).toEqual([7]);
    expect(calls).toBeLessThanOrEqual(2);
  });

  it('rebinds every row for an unmarked binding that matches many rows', async () => {
    // `row.group.id == sel` reads `.id` and `==` but matches every row of a
    // group; source-text matching used to treat it as a row-key test and
    // left all but one row stale.
    page = bootList(SELECTABLE_ROW, {
      e_cls: (s: any, p: any) => (p.row.group.id == s.sel ? 'hit' : ''),
    });
    page.Aether.state.rows = rowsFrom(1, 6);
    await page.settle();

    page.Aether.state.sel = 1;
    await page.settle();
    expect(hits()).toEqual([1, 3, 5]);

    page.Aether.state.sel = 0;
    await page.settle();
    expect(hits()).toEqual([2, 4, 6]);
  });

  it('ignores a hint whose path is not the row key', async () => {
    page = bootList(SELECTABLE_ROW, {
      e_cls: (s: any, p: any) => (p.row.group.id == s.sel ? 'hit' : ''),
      '__eq:e_cls': [['row.group.id', 'sel']],
    });
    page.Aether.state.rows = rowsFrom(1, 6);
    await page.settle();

    page.Aether.state.sel = 1;
    await page.settle();
    expect(hits()).toEqual([1, 3, 5]);
  });
});

describeDom('server-rendered rows with a bare ae-item', () => {
  let page: BootedPage;
  afterEach(() => page?.close());

  // Single-root SSR rows omit `ae-item` and `ae-click` when the index follows
  // sequentially; bare `ae-item` and numbered `ae-item="N"` remain supported.
  const ROW_ATTRS = ['', '', 'ae-item', 'ae-item="3"', ''];

  /** Boots a server-rendered keyed list of `rowsFrom(1, 5)`. */
  function bootServerList(manifest: Record<string, unknown>): BootedPage {
    const rows = rowsFrom(1, ROW_ATTRS.length);
    const rowHtml = (attrs: string, label: string) =>
      `<div class="row"${attrs ? ' ' + attrs : ''}><span>${label}</span></div>`;
    return bootGoldenPage('blank/index', {
      beforeBoot(window: any) {
        const doc = window.document;
        const stateEl = doc.getElementById('__AE_STATE__');
        const state = JSON.parse(stateEl.textContent || '{}');
        state.rows = rows;
        state.sel = 0;
        state.picked = 0;
        stateEl.textContent = JSON.stringify(state);
        window.__ae_expr_manifest = Object.assign(
          {
            a_pick: (_s: unknown, p: any, Aether: any) => {
              Aether.state.picked = p.row.id;
            },
            e_cls: (s: any, p: any) => (p.row.id === s.sel ? 'hit' : ''),
          },
          manifest,
        );
        const template =
          '<div class="row"><span ae-click="a_pick"><!--ae-s:lbl:e_lbl--> </span>' +
          '<!--ae-attr::sel:class:e_cls--></div>';
        const ssrRows = rows
          .map((r, i) => rowHtml(ROW_ATTRS[i], r.label))
          .join('');
        doc
          .getElementById('ae-root')
          .insertAdjacentHTML(
            'beforeend',
            `<div id="list"><template id="ae-tpl:${ROWS}" ae-as="row" ae-key="row.id">` +
              `${template}</template><!--ae-r:${ROWS}-->${ssrRows}` +
              `<!--/ae-r:${ROWS}--></div>`,
          );
      },
    });
  }

  /** The ids (from each row's `Item <id>` label) of the rows marked `hit`. */
  function hitIds(): number[] {
    return rowEls(page)
      .filter((r) => r.classList.contains('hit'))
      .map((r) => Number((r.textContent ?? '').trim().replace('Item ', '')));
  }

  it('resolves each row to its item before any reconciliation', async () => {
    page = bootServerList({});
    expect(page.errors).toEqual([]);
    const rows = rowEls(page);
    expect(rows.length).toBe(ROW_ATTRS.length);
    // The last row first: its index is counted back through the numbered row.
    for (const i of [4, 2, 0, 3, 1]) {
      (rows[i].querySelector('span') as HTMLElement).click();
      await page.settle();
      expect(page.Aether.state.picked).toBe(i + 1);
    }
  });

  it('finds the selected rows by index on the two-row path', async () => {
    page = bootServerList({'__eq:e_cls': [['row.id', 'sel']]});
    expect(page.errors).toEqual([]);
    page.Aether.state.sel = 5;
    await page.settle();
    expect(hitIds()).toEqual([5]);
    page.Aether.state.sel = 2;
    await page.settle();
    expect(hitIds()).toEqual([2]);
  });
});

describe('longestIncreasingRun', () => {
  function run(seq: number[]): number[] {
    const marks = longestIncreasingRun(Int32Array.from(seq));
    return seq.filter((_, i) => marks[i]);
  }

  it('keeps an already sorted sequence whole', () => {
    expect(run([0, 1, 2, 3])).toEqual([0, 1, 2, 3]);
  });

  it('finds a longest strictly increasing run', () => {
    expect(run([3, 0, 1, 4, 2, 5]).length).toBe(4);
    const r = run([3, 0, 1, 4, 2, 5]);
    for (let i = 1; i < r.length; i++) expect(r[i]).toBeGreaterThan(r[i - 1]);
  });

  it('skips entries with no old match', () => {
    expect(run([-1, 2, -1, 0, 1, -1])).toEqual([0, 1]);
    expect(run([-1, -1])).toEqual([]);
    expect(run([])).toEqual([]);
  });

  it('keeps one entry of a reversed sequence', () => {
    expect(run([4, 3, 2, 1, 0]).length).toBe(1);
  });
});

describeDom('keyed reorder', () => {
  let page: BootedPage;
  afterEach(() => page?.close());

  const ROW = '<div class="row"><span><!--ae-s:lbl:e_lbl--> </span></div>';

  /** Counts `insertBefore` calls on the list element while `fn` runs. */
  async function countMoves(fn: () => Promise<void>): Promise<number> {
    const list = page.document.getElementById('list') as HTMLElement;
    const original = list.insertBefore.bind(list);
    let moves = 0;
    (list as any).insertBefore = (n: Node, ref: Node | null) => {
      moves++;
      return original(n, ref);
    };
    try {
      await fn();
    } finally {
      delete (list as any).insertBefore;
    }
    return moves;
  }

  function labels(): string[] {
    return rowEls(page).map((r) => (r.textContent ?? '').trim());
  }

  it('moves one row far with one DOM move when the ends also change', async () => {
    page = bootList(ROW, {});
    const rows = rowsFrom(1, 50);
    page.Aether.state.rows = rows;
    await page.settle();
    const before = new Map(rowEls(page).map((r, i) => [rows[i].id, r]));

    // Row 40 moves to the top while rows 1 and 50 leave: neither end matches
    // either old end, so the general path runs. The 47 rows in between keep
    // their order and must stay put; moving row-by-row from the back used to
    // move every one of them.
    const next = [rows[39], ...rows.slice(1, 39), ...rows.slice(40, 49)];
    const moves = await countMoves(async () => {
      page.Aether.state.rows = next;
      await page.settle();
    });
    expect(labels()).toEqual(next.map((r) => r.label));
    rowEls(page).forEach((r, i) => expect(r).toBe(before.get(next[i].id)!));
    expect(moves).toBe(1);
  });

  it('keeps every row through a shuffle, moving fewer rows than it has', async () => {
    page = bootList(ROW, {});
    const rows = rowsFrom(1, 60);
    page.Aether.state.rows = rows;
    await page.settle();
    const before = new Map(rowEls(page).map((r, i) => [rows[i].id, r]));

    // A deterministic shuffle that keeps the ends from matching.
    const next = rows
      .slice()
      .sort((a, b) => ((a.id * 37) % 61) - ((b.id * 37) % 61));
    const moves = await countMoves(async () => {
      page.Aether.state.rows = next;
      await page.settle();
    });
    expect(labels()).toEqual(next.map((r) => r.label));
    rowEls(page).forEach((r, i) => expect(r).toBe(before.get(next[i].id)!));
    expect(moves).toBeLessThan(next.length);
  });

  it('places recycled and new rows correctly alongside kept rows', async () => {
    page = bootList(ROW, {});
    const rows = rowsFrom(1, 20);
    page.Aether.state.rows = rows;
    await page.settle();
    const kept = new Map(rowEls(page).map((r, i) => [rows[i].id, r]));

    // Keys 5..9 leave, 100..107 enter in the middle, 15 moves to the front.
    const next = [
      rows[14],
      ...rows.slice(0, 4),
      ...rowsFrom(100, 8),
      ...rows.slice(9, 14),
      ...rows.slice(15),
    ];
    page.Aether.state.rows = next;
    await page.settle();
    expect(labels()).toEqual(next.map((r) => r.label));
    rowEls(page).forEach((r, i) => {
      const id = next[i].id;
      if (id < 100) expect(r).toBe(kept.get(id)!);
    });
  });
});

describeDom('plain row-path text bindings', () => {
  let page: BootedPage;
  afterEach(() => page?.close());

  // `{row.label}` as the compiler emits it: the marker names the path and the
  // manifest has no closure for it.
  const ROW =
    '<div class="row"><span class="l"><!--ae-s:n_lbl:row.label--> </span>' +
    '<span class="n"><!--ae-s:n_nested:row.group.id--> </span></div>';

  it('renders and updates the item value without a manifest closure', async () => {
    page = bootList(ROW, {});
    expect(page.errors).toEqual([]);
    page.Aether.state.rows = rowsFrom(1, 3);
    await page.settle();
    const read = (cls: string) =>
      rowEls(page).map((r) => (r.querySelector(cls)?.textContent ?? '').trim());
    expect(read('.l')).toEqual(['Item 1', 'Item 2', 'Item 3']);
    expect(read('.n')).toEqual(['1', '0', '1']);

    const before = rowEls(page);
    const next = rowsFrom(1, 3);
    next[1] = {...next[1], label: 'Item 2 !!!'};
    page.Aether.state.rows = next;
    await page.settle();
    expect(rowEls(page)).toEqual(before);
    expect(read('.l')).toEqual(['Item 1', 'Item 2 !!!', 'Item 3']);
  });

  it('falls back to the generic evaluator when the item has no value', async () => {
    page = bootList(
      '<div class="row"><span class="m"><!--ae-s:n_m:row.missing--> </span></div>',
      {},
    );
    expect(page.errors).toEqual([]);
    page.Aether.state.rows = rowsFrom(1, 2);
    await page.settle();
    expect(rowEls(page).length).toBe(2);
    expect(page.errors).toEqual([]);
  });
});

describeDom('external array state re-binds repeater rows', () => {
  let page: BootedPage;
  afterEach(() => page?.close());

  it('re-evaluates row bindings when an external array key changes without cloning rows', async () => {
    page = bootGoldenPage('blank/index', {
      beforeBoot(
        window: Window & {__ae_expr_manifest?: Record<string, unknown>},
      ) {
        const doc = window.document;
        const stateEl = doc.getElementById('__AE_STATE__')!;
        const state = JSON.parse(stateEl.textContent || '{}') as Record<
          string,
          unknown
        >;
        state.rows = rowsFrom(1, 3);
        state.selectedIds = [];
        stateEl.textContent = JSON.stringify(state);
        window.__ae_expr_manifest = {
          e_lbl: (_s: unknown, p: {row?: Row}) => p?.row?.label,
          e_sel: (s: {selectedIds?: number[]}, p: {row?: Row}) =>
            Array.isArray(s?.selectedIds) &&
            p?.row?.id !== undefined &&
            s.selectedIds.includes(p.row.id),
        };
        doc
          .getElementById('ae-root')!
          .insertAdjacentHTML(
            'beforeend',
            `<div id="list"><template id="ae-tpl:${ROWS}" ae-as="row" ae-key="row.id">` +
              '<!--ae-attr::selectedIds:class=is-selected:e_sel-->' +
              '<div class="row"><span><!--ae-s:lbl:e_lbl--> </span></div>' +
              `</template><!--ae-r:${ROWS}-->` +
              '<div class="row" ae-item="0" ae-as="row"><span>Item 1</span></div>' +
              '<div class="row" ae-item="1" ae-as="row"><span>Item 2</span></div>' +
              '<div class="row" ae-item="2" ae-as="row"><span>Item 3</span></div>' +
              `<!--/ae-r:${ROWS}--></div>`,
          );
      },
    });
    expect(page.errors).toEqual([]);
    const initialEls = rowEls(page);
    expect(initialEls.map((r) => r.classList.contains('is-selected'))).toEqual([
      false,
      false,
      false,
    ]);

    // Select one row via external array state (even before `rows` is ever rewritten).
    page.Aether.state.selectedIds = [2];
    await page.settle();
    expect(rowEls(page)).toEqual(initialEls);
    expect(
      rowEls(page).map((r) => r.classList.contains('is-selected')),
    ).toEqual([false, true, false]);

    // Select all, then deselect all via external array state.
    page.Aether.state.selectedIds = [1, 2, 3];
    await page.settle();
    expect(
      rowEls(page).map((r) => r.classList.contains('is-selected')),
    ).toEqual([true, true, true]);

    page.Aether.state.selectedIds = [];
    await page.settle();
    expect(
      rowEls(page).map((r) => r.classList.contains('is-selected')),
    ).toEqual([false, false, false]);
    expect(page.errors).toEqual([]);
  });
});
