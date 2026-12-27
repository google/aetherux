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

// Node tier: the contract between the SSR output and the runtime's action
// dispatcher, checked over every SSR golden page
// (client/web/ssr/testdata/golden/**/*.page.html).
//
// The SSR never writes handler code into an attribute: every handler is
// registered in the expression manifest (in the page's route script,
// `<script type="module" ae-route-script="...">`) and the attribute carries only the manifest id, which names the handler's kind:
// `a_` for lowered typed commands, `s_` for route script (`html.rs`,
// `manifest_action`). The runtime resolves every server-emitted handler
// through Tier 1 of `executeAction`; JSON envelopes are never fed by a
// rendered page, and there is no script-text tier at all.
//
// Trust decides the form of an `s_` entry. On a trusted route it is a closure
// the page calls with the real event; on an untrusted route it is a
// `{sandbox: id}` marker -- the handler's code is in the route's sandbox
// script, which only the sandbox frame loads. No page carries program text:
// no manifest entry is a string, and the retired `__AE_EXPR__` /
// `__AE_MODULE__` tags are gone.

import * as fs from 'fs';
import * as path from 'path';

import {specEnv} from '../harness';

/** Attributes whose value the runtime hands to `executeAction`. */
const HANDLER_ATTRIBUTES = [
  'ae-click',
  'ae-change',
  'ae-input',
  'ae-enter',
  'ae-submit',
  'ae-invalid',
  'ae-blur',
  'ae-focus',
  'ae-appear',
  'ae-action',
  'ae-double-tap',
  'ae-press',
  'ae-drag-start',
  'ae-drag-end',
  'ae-drag-enter',
  'ae-drag-over',
  'ae-drag-leave',
  'ae-drop',
  'ae-swipe',
  'ae-end-reached',
  'ae-on-refresh',
  'ae-mesh-click',
  'ae-camera-change',
  'ae-message',
  'ae-on-message',
  'ae-image-long-press',
];

const HANDLER_ID = /^[as]_[0-9a-zA-Z]{6}$/;

function listGoldenPages(dir: string): string[] {
  const out: string[] = [];
  for (const entry of fs.readdirSync(dir, {withFileTypes: true})) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      out.push(...listGoldenPages(full));
    } else if (entry.name.endsWith('.page.html')) {
      out.push(full);
    }
  }
  return out.sort();
}

interface HandlerRef {
  attribute: string;
  value: string;
}

/** Every handler attribute in the page's start tags, in document order. */
function handlerRefs(html: string): HandlerRef[] {
  const refs: HandlerRef[] = [];
  const startTag = /<[a-zA-Z][^>]*>/g;
  const attr = /\s(ae-[a-z0-9-]+)="([^"]*)"/g;
  let tag: RegExpExecArray | null;
  while ((tag = startTag.exec(html)) !== null) {
    let a: RegExpExecArray | null;
    attr.lastIndex = 0;
    while ((a = attr.exec(tag[0])) !== null) {
      if (HANDLER_ATTRIBUTES.includes(a[1])) {
        refs.push({attribute: a[1], value: a[2]});
      }
    }
  }
  return refs;
}

/** Ids the page's inline expression manifest(s) define as closures: a
 * `function` (development, and a production `s_` handler) or a parameter
 * list and arrow (production's compact entries). */
function closureIds(html: string): Set<string> {
  const ids = new Set<string>();
  const entry =
    /"([eas]_[0-9a-zA-Z]{6})":\s*(?:async\s*)?(?:function\b|\([\w$,\s]*\)\s*=>)/g;
  let m: RegExpExecArray | null;
  while ((m = entry.exec(html)) !== null) {
    ids.add(m[1]);
  }
  return ids;
}

/** Ids the page's inline expression manifest(s) define as sandbox markers. */
function markerIds(html: string): Set<string> {
  const ids = new Set<string>();
  const entry =
    /"([eas]_[0-9a-zA-Z]{6})":\s*\{\s*sandbox:\s*"([eas]_[0-9a-zA-Z]{6})"\s*\}/g;
  let m: RegExpExecArray | null;
  while ((m = entry.exec(html)) !== null) {
    if (m[1] === m[2]) ids.add(m[1]);
  }
  return ids;
}

/** Ids the page's inline expression manifest(s) define as program text (none should). */
function stringIds(html: string): Set<string> {
  const ids = new Set<string>();
  const entry = /"([eas]_[0-9a-zA-Z]{6})":\s*"/g;
  let m: RegExpExecArray | null;
  while ((m = entry.exec(html)) !== null) {
    ids.add(m[1]);
  }
  return ids;
}

function isTrustedPage(html: string): boolean {
  return /<main id="ae-root"[^>]*\sae-trusted="true"/.test(html);
}

describe('SSR golden pages: handler attributes', () => {
  const pages = listGoldenPages(specEnv().goldens);

  it('exist for the sample apps', () => {
    expect(pages.length).toBeGreaterThan(20);
  });

  it('carry kind-prefixed manifest ids only -- never script text or JSON envelopes', () => {
    let total = 0;
    for (const page of pages) {
      const html = fs.readFileSync(page, 'utf8');
      for (const ref of handlerRefs(html)) {
        total++;
        expect(ref.value)
          .withContext(
            `${path.relative(specEnv().goldens, page)} ${ref.attribute}`,
          )
          .toMatch(HANDLER_ID);
      }
    }
    // The sample apps have well over a hundred handlers; a collapse here means
    // the scan stopped seeing them, not that the apps lost their handlers.
    expect(total).toBeGreaterThan(100);
  });

  it("resolve: every referenced id is defined by the page's own manifest", () => {
    for (const page of pages) {
      const html = fs.readFileSync(page, 'utf8');
      const ids = new Set([...closureIds(html), ...markerIds(html)]);
      for (const ref of handlerRefs(html)) {
        expect(ids.has(ref.value))
          .withContext(
            `${path.relative(specEnv().goldens, page)} ${ref.attribute}="${ref.value}"`,
          )
          .toBe(true);
      }
    }
  });

  it('carry no program text: no string manifest entries and no legacy __AE_EXPR__ / __AE_MODULE__ tags', () => {
    for (const page of pages) {
      const html = fs.readFileSync(page, 'utf8');
      const where = path.relative(specEnv().goldens, page);
      expect([...stringIds(html)])
        .withContext(where)
        .toEqual([]);
      expect(html)
        .withContext(where)
        .not.toMatch(/id="__AE_(EXPR|MODULE)__"/);
    }
  });

  it('untrusted pages route script handlers to the sandbox by id only', () => {
    let untrusted = 0;
    for (const page of pages) {
      const html = fs.readFileSync(page, 'utf8');
      const where = path.relative(specEnv().goldens, page);
      const closures = [...closureIds(html)];
      const markers = [...markerIds(html)];
      if (isTrustedPage(html)) {
        expect(markers).withContext(where).toEqual([]);
        continue;
      }
      untrusted++;
      expect(closures.filter((id) => id.startsWith('s_')))
        .withContext(where)
        .toEqual([]);
      expect(markers.every((id) => id.startsWith('s_')))
        .withContext(where)
        .toBe(true);
    }
    // aetherux/{debug,error} and blank/{debug,error}.
    expect(untrusted).toBeGreaterThanOrEqual(4);
  });

  it("declare ae-prevent / ae-stop only with ids of the element's own sandboxed handlers", () => {
    for (const page of pages) {
      const html = fs.readFileSync(page, 'utf8');
      const where = path.relative(specEnv().goldens, page);
      const markers = markerIds(html);
      const startTag = /<[a-zA-Z][^>]*>/g;
      let tag: RegExpExecArray | null;
      while ((tag = startTag.exec(html)) !== null) {
        for (const attr of ['ae-prevent', 'ae-stop']) {
          const m = new RegExp(`\\s${attr}="([^"]*)"`).exec(tag[0]);
          if (!m) continue;
          for (const id of m[1].split(/\s+/)) {
            expect(markers.has(id))
              .withContext(`${where} ${attr}="${id}"`)
              .toBe(true);
            expect(tag[0]).withContext(where).toContain(`="${id}"`);
          }
        }
      }
    }
  });
});
