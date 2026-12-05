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

// Prelude for differential conformance cases (conformance/cases.mjs), prepended to every case in
// both real D3 (on a headless DOM) and the d3-live engine. Cases report values with
// `emit(label, value)` and DOM subtrees with `snap(label, selectionOrNode)`.

/** A DOM subtree as plain JSON: [tag, {attr: value}, children | text]. */
function __ser(node) {
  const tag = String(node.tagName || node.nodeName || '').toLowerCase();
  const attrs = {};
  for (const a of Array.from(node.attributes || [])) {
    let v = String(a.value);
    if (a.name === 'style') {
      v = v.split(';').map((s) => s.trim()).filter(Boolean)
        .map((s) => { const i = s.indexOf(':'); return s.slice(0, i).trim() + ':' + s.slice(i + 1).trim(); })
        .sort().join(';');
    } else if (a.name === 'class') {
      v = v.split(/\s+/).filter(Boolean).sort().join(' ');
    }
    if (a.name === 'style' && v === '') continue;
    if (a.name === 'class' && v === '') continue;
    attrs[a.name] = v;
  }
  const kids = Array.from(node.childNodes || []).filter((n) => n.nodeType === 1);
  if (kids.length) return [tag, attrs, kids.map(__ser)];
  const text = node.textContent == null ? '' : String(node.textContent);
  return text ? [tag, attrs, text] : [tag, attrs];
}

/** Emits `target` (a selection, a node, or the root svg when omitted) as JSON under `label`. */
function snap(label, target) {
  const node = target == null ? svg.node() : (typeof target.node === 'function' ? target.node() : target);
  if (node === svg.node()) {
    emit(label, Array.from(node.childNodes).filter((n) => n.nodeType === 1).map(__ser));
  } else {
    emit(label, node ? __ser(node) : null);
  }
}
