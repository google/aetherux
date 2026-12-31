#!/usr/bin/env python3
# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

"""Generates the zero-copy UINode accessor surface from layout.proto.

The rendered UI tree lives in a UPB arena. Clients read fields straight out of
that arena rather than copying nodes into mirrored structs, which means every
readable proto field needs a corresponding JNI / C ABI entry point. There are
well over a hundred such fields and they change as the schema evolves, so they
are generated rather than hand-written.

Emits seven artifacts from a single parse of layout.proto:

  * Rust JNI - `extern "C"` / `extern "system"` accessors plus one
    `RegisterNatives` table per Kotlin bridge class.
  * Rust C   - `extern "C"` accessors callable directly from Swift via C ABI.
  * Rust     - `copy_node_shallow`, a field-by-field `UINode` copy that skips
    `children`, used by the copy-on-write patch path of the node tree.
  * Kotlin   - `external fun` declarations, annotated `@CriticalNative` for
    primitives and `@FastNative` for anything returning a String, split over
    small `UpbNodeBridgeN` objects (see `_JNI_CLASS_MAX_NATIVES`).
  * Kotlin   - typed accessors on the `UpbNode` value class.
  * Swift    - `@_silgen_name` C ABI declarations in `UpbNodeBridge.swift`.
  * Swift    - typed accessors on the `UpbNode` value struct in `UpbNode.swift`.

`@CriticalNative` cannot return objects, so string and buffer fields are
necessarily `@FastNative`; the split is derived from the field type, not chosen
per field. For Swift, all accessors are `@_silgen_name` direct C
calls.

`@CriticalNative` is an ART-only calling convention: ART drops the leading
`JNIEnv*` and `jclass`, while every other JVM -- including the host HotSpot
that Robolectric runs on -- ignores the annotation and calls with the standard
convention. Primitive accessors are therefore emitted through the
`critical_accessor!` macro, which selects the signature on `target_os` so the
same Kotlin declaration is correct on device and under host tests.

This script is plain open-source Python: it shells out to nothing, depends on
no build system, and must never reference internal paths. It is invoked from a
genrule in the Bazel overlay and from the Makefile in open-source builds.
"""

from __future__ import annotations

import argparse
import importlib.util
import os
import re
import sys

# Proto scalar -> (rust accessor suffix, jni type char, rust return type,
#                  kotlin type, zero value)
_SCALARS = {
    'int32': ('', 'I', 'i32', 'Int', '0'),
    'uint32': ('', 'I', 'u32', 'Int', '0'),
    'int64': ('', 'J', 'i64', 'Long', '0'),
    'uint64': ('', 'J', 'i64', 'Long', '0'),
    'float': ('', 'F', 'f32', 'Float', '0.0'),
    'double': ('', 'D', 'f64', 'Double', '0.0'),
    'bool': ('', 'Z', 'u8', 'Boolean', '0'),
}

# Rust keywords that collide with proto field names and need r# escaping.
_RUST_KEYWORDS = frozenset({
    'type',
    'move',
    'ref',
    'box',
    'fn',
    'impl',
    'match',
    'loop',
    'where',
    'crate',
    'self',
    'super',
    'mod',
    'use',
    'as',
    'in',
    'let',
    'const',
})

# Swift keywords that collide with generated method names and need `...` escaping.
_SWIFT_KEYWORDS = frozenset({
    'associatedtype',
    'class',
    'deinit',
    'enum',
    'extension',
    'fileprivate',
    'func',
    'import',
    'init',
    'inout',
    'internal',
    'let',
    'open',
    'operator',
    'private',
    'precedencegroup',
    'protocol',
    'public',
    'rethrows',
    'static',
    'struct',
    'subscript',
    'typealias',
    'var',
    'break',
    'case',
    'catch',
    'continue',
    'default',
    'defer',
    'do',
    'else',
    'fallthrough',
    'for',
    'guard',
    'if',
    'in',
    'repeat',
    'return',
    'switch',
    'throw',
    'try',
    'where',
    'while',
    'as',
    'Any',
    'false',
    'is',
    'nil',
    'self',
    'Self',
    'super',
    'throws',
    'true',
    'type',
    'Type',
})

# Fields the node tree owns directly; generating accessors would duplicate the
# tree's own traversal API and hand out pointers it has not indexed.
_SKIP_FIELDS = frozenset({'children'})

# (message, field) pairs only linked StyleTable facets carry: the core resolves a
# `token_id` against the table's dictionary (or rewrites it to a `token_key`)
# before any renderer reads the style, so no accessor may expose it.
_LINKER_ONLY_FIELDS = frozenset({
    ('ColorValue', 'token_id'),
    ('DimensionValue', 'token_id'),
    ('SurfaceMaterialValue', 'token_id'),
})

# (message, field) pairs clients read only through the cursor codec, never
# through a field accessor. `invoke_host_function_params` carries opaque payload
# bytes and a `map<string, Expr>`, neither of which has an accessor renderer;
# clients decode it with the rest of the command (`write_command`).
_CURSOR_ONLY_FIELDS = frozenset({
    ('Command', 'invoke_host_function_params'),
})

# How deep to flatten singular submessages into `a__b__c` accessor paths.
_MAX_DEPTH = 5

# How many repeated segments an accessor path may cross. Each one becomes an
# index parameter, so this is the maximum arity of a generated accessor. The
# deepest real case in the proto is `actions[i].commands[j]`, hence 2.
_MAX_REPEAT_DEPTH = 2

# Statement lines inside a message that carry no field. The word boundary
# matters: without it, `option` also matches `optional`.
_SKIP_LINE_RE = re.compile(r'(?:reserved|option|extensions)\b')

# Field numbers that are genuinely absent from a message and are not declared
# `reserved`. Without this the coverage check below could only be switched off
# wholesale, which would defeat its purpose. Prefer declaring `reserved` in the
# proto; UINode's old 64-74 hole now is, so this is empty and should stay that
# way.
_KNOWN_FIELD_GAPS = {}


class Field:
  """One parsed proto field."""

  def __init__(self, label, ftype, name, number):
    self.label = label  # '', 'optional', 'repeated', or 'map'
    self.ftype = ftype
    self.name = name
    self.number = number


def parse_proto(text):
  """Parses messages and enums out of a .proto file.

  Deliberately strict: any line inside a message body that is not a recognised
  field, reserved range, nested block, comment, or brace raises. A silently
  skipped field would produce a missing accessor that only surfaces as a
  mysteriously empty value at runtime.

  Args:
    text: Full contents of the .proto file.

  Returns:
    A tuple of (messages, enums, reserved) where messages maps message name to
    a list of Field, enums maps an enum's simple name to the set of message
    scopes that declare it ('' for a top-level enum), and reserved maps message
    name to a set of reserved field numbers.

    Enums are scoped rather than flat because the proto declares a nested
    `enum Action` inside two different messages *and* a top-level
    `message Action`. With a flat name set the enum shadowed the message, and
    `repeated Action actions` on UINode silently resolved to the enum.
  """
  # Strip comments but keep line structure so error messages stay useful.
  text = re.sub(r'//[^\n]*', '', text)
  text = re.sub(r'/\*.*?\*/', '', text, flags=re.S)

  enums = {}

  messages = {}
  reserved = {}
  # Walk brace depth so nested messages are captured as their own entries.
  stack = []
  field_re = re.compile(
      r'^(?:(optional|repeated)\s+)?([\w.]+)\s+(\w+)\s*=\s*(\d+)\s*(?:\[[^\]]*\])?;$'
  )
  map_re = re.compile(
      r'^map\s*<\s*([\w.]+)\s*,\s*([\w.]+)\s*>\s+(\w+)\s*=\s*(\d+)\s*;$')
  open_re = re.compile(r'^(message|enum|oneof)\s+(\w+)\s*\{$')

  pending = ''
  for raw in text.splitlines():
    line = raw.strip()
    if not line:
      continue
    if pending:
      line = pending + ' ' + line
      pending = ''
    # Join statements that protofmt wrapped across multiple lines.
    if not line.endswith((';', '{', '}')):
      pending = line
      continue

    m = open_re.match(line)
    if m:
      kind, name = m.group(1), m.group(2)
      if kind == 'enum':
        # Attribute the enum to the message that declares it, before the new
        # scope is pushed. '' means top level, which is visible everywhere.
        owners = [s for s in stack if s[0] == 'message']
        enums.setdefault(name, set()).add(owners[-1][1] if owners else '')
      stack.append((kind, name))
      if kind == 'message':
        messages.setdefault(name, [])
      continue

    if line == '}' or line == '};':
      if stack:
        stack.pop()
      continue

    if not stack:
      continue

    # Enum bodies hold values, not fields.
    if stack[-1][0] == 'enum':
      continue

    # A oneof is not a scope of its own as far as generated accessors are
    # concerned: its members are ordinary fields of the enclosing message, and
    # proto3 gives each of them a has_ accessor. Attribute them to the nearest
    # enclosing message rather than dropping them.
    enclosing = [s for s in stack if s[0] == 'message']
    if not enclosing:
      continue

    # Word-boundary match is load-bearing: `startswith('option')` also matches
    # `optional`, which silently swallowed every proto3 optional field and
    # defeated the strictness below, since a skipped line never reaches the
    # raise.
    if _SKIP_LINE_RE.match(line):
      if line.startswith('reserved'):
        for lo, hi in re.findall(r'(\d+)(?:\s+to\s+(\d+))?', line):
          hi = int(hi) if hi else int(lo)
          reserved.setdefault(enclosing[-1][1], set()).update(
              range(int(lo), hi + 1))
      continue

    current = enclosing[-1][1]

    m = map_re.match(line)
    if m:
      messages[current].append(Field('map', m.group(2), m.group(3), m.group(4)))
      continue

    m = field_re.match(line)
    if m:
      # A oneof member has no proto label of its own, but it does have a has_
      # accessor, and that accessor is the only way a reader can tell which
      # arm is set. Record the membership so presence gets generated.
      label = m.group(1) or ('oneof' if stack[-1][0] == 'oneof' else '')
      messages[current].append(
          Field(label, m.group(2), m.group(3), int(m.group(4))))
      continue

    raise ValueError(
        'Unrecognised line in message %s: %r. The generator is strict on '
        'purpose - a skipped field becomes a silently missing accessor.' %
        (current, line))

  return messages, enums, reserved


def check_coverage(messages, reserved, msg_name):
  """Fails if any field number in a message went unparsed."""
  nums = {int(f.number) for f in messages[msg_name]}
  if not nums:
    return
  skip = reserved.get(msg_name, set()) | _KNOWN_FIELD_GAPS.get(msg_name, set())
  gaps = sorted(n for n in range(1, max(nums) + 1)
                if n not in nums and n not in skip)
  if gaps:
    raise ValueError(
        'Field numbers %s of %s were neither parsed nor reserved. A field '
        'line was almost certainly skipped by the parser.' % (gaps, msg_name))


def is_enum(enums, ftype, scope):
  """True if `ftype` names an enum visible from inside message `scope`.

  Mirrors proto name resolution closely enough for this file: a nested enum is
  visible only inside its declaring message, while a top-level enum is visible
  everywhere. Without the scope check a nested enum shadows a same-named
  top-level message.
  """
  owners = enums.get(ftype)
  if not owners:
    return False
  return '' in owners or scope in owners


def rust_name(name):
  """Escapes proto field names that collide with Rust keywords."""
  return 'r#' + name if name in _RUST_KEYWORDS else name


def camel(parts):
  """Joins path segments into lowerCamelCase for JNI/Kotlin/Swift names."""
  words = []
  for part in parts:
    words.extend(part.split('_'))
  return words[0] + ''.join(w.capitalize() for w in words[1:])


class Accessor:
  """One generated accessor over a flattened field path."""

  def __init__(self, path, fields, kind, ftype):
    self.path = path          # e.g. ['layout_style', 'width', 'dp']
    self.fields = fields      # parallel list of Field
    self.kind = kind  # 'scalar'|'string'|'enum'|'len'|'map'|'map_key'|'has'
    self.ftype = ftype

    # Every repeated segment on the path becomes an index parameter. A `len`
    # accessor is the exception: its own final segment is the one being
    # counted, so it is not indexed. A `map_key` accessor indexes the leaf map
    # entry by ordinal position.
    reps = sum(1 for f in fields[:-1] if f.label == 'repeated')
    if kind == 'map_key' or (kind != 'len' and fields[-1].label == 'repeated'):
      reps += 1
    self.repeats = reps

    # True when the leaf field itself is repeated, i.e. the element is the
    # value being read (`repeated string tags` -> `tags(i0)`). Distinct from a
    # repeated *intermediate*, which `hops()` descends through.
    self.leaf_repeated = kind != 'len' and fields[-1].label == 'repeated'

  @property
  def jni_name(self):
    stem = camel(self.path)[0].upper() + camel(self.path)[1:]
    if self.kind == 'has':
      return 'nativeNodeHas' + stem
    if self.kind == 'map_key':
      return 'nativeNode' + stem + 'Key'
    suffix = 'Count' if self.kind == 'len' else ''
    return 'nativeNode' + stem + suffix

  @property
  def fn_name(self):
    if self.kind == 'has':
      return 'node_has__' + '__'.join(self.path)
    if self.kind == 'map_key':
      return 'node_' + '__'.join(self.path) + '_key'
    return 'node_' + '__'.join(self.path) + (
        '_count' if self.kind == 'len' else '')

  @property
  def c_fn_name(self):
    return 'c_' + self.fn_name


# Most natives one generated JNI bridge class may declare.
#
# ART's `RegisterNatives` resolves each method with a linear scan of the
# class's declared methods, so binding n natives on one class costs O(n^2):
# about 32 us per method on a 1,700-method class on a low-end device, against
# 1-2 us on a class of a few dozen. Splitting the accessors over classes of
# this size keeps that scan short, at the price of one extra `FindClass` per
# class.
_JNI_CLASS_MAX_NATIVES = 64

# Base name of the generated JNI bridge classes: `UpbNodeBridge0`, ...
_JNI_BRIDGE_CLASS = 'UpbNodeBridge'


def jni_bridge_classes(accessors):
  """Partitions the accessors over the generated JNI bridge classes.

  The accessors are chunked evenly, in their existing (sorted) order, into
  the fewest classes that keep each one at or under `_JNI_CLASS_MAX_NATIVES`,
  so the same proto always produces the same classes.

  Args:
    accessors: Accessors in generation order.

  Returns:
    A list of `(class_name, accessors)` pairs in class order.
  """
  n = len(accessors)
  count = max(1, -(-n // _JNI_CLASS_MAX_NATIVES))
  return [('%s%d' % (_JNI_BRIDGE_CLASS, i),
           accessors[i * n // count:(i + 1) * n // count])
          for i in range(count)]


def idx_names(acc):
  """Index parameter names, in path order: ['i0', 'i1']."""
  return ['i%d' % n for n in range(acc.repeats)]


def rust_idx_inline(acc, ty='i32'):
  """Index parameters for a single-line Rust signature: ', i0: i32'."""
  return ''.join(', %s: %s' % (n, ty) for n in idx_names(acc))


def rust_idx_block(acc, ty='i32', indent='    '):
  """Index parameters for a multi-line Rust signature, one per line."""
  return ''.join('\n%s%s: %s,' % (indent, n, ty) for n in idx_names(acc))


def kotlin_idx_params(acc):
  """Index parameters for a Kotlin declaration: ', i0: Int, i1: Int'."""
  return ''.join(', %s: Int' % n for n in idx_names(acc))


def kotlin_idx_args(acc):
  """Index arguments for a Kotlin call site: ', i0, i1'."""
  return ''.join(', %s' % n for n in idx_names(acc))


def swift_idx_params(acc):
  """Index parameters for a Swift declaration: ', _ i0: Int32'."""
  return ''.join(', _ %s: Int32' % n for n in idx_names(acc))


def swift_idx_args(acc):
  """Index arguments for a Swift call site: ', i0, i1'."""
  return ''.join(', %s' % n for n in idx_names(acc))


def collect(messages, enums, msg_name, path, fields, depth, out, seen,
            repeat_depth=0):
  """Recursively flattens a message into leaf accessors."""
  for f in messages.get(msg_name, []):
    if f.name in _SKIP_FIELDS and depth == 0:
      continue
    if (msg_name, f.name) in _LINKER_ONLY_FIELDS:
      continue
    if (msg_name, f.name) in _CURSOR_ONLY_FIELDS:
      continue

    new_path = path + [f.name]
    new_fields = fields + [f]

    if f.label == 'map':
      out.append(Accessor(new_path, new_fields, 'map', f.ftype))
      if repeat_depth < _MAX_REPEAT_DEPTH:
        out.append(Accessor(new_path, new_fields, 'len', f.ftype))
        out.append(Accessor(new_path, new_fields, 'map_key', f.ftype))
      continue

    if f.label == 'repeated':
      # The count accessor is emitted unconditionally; it is the loop bound.
      out.append(Accessor(new_path, new_fields, 'len', f.ftype))

      # Descending past the cap would keep widening accessor arity for paths
      # that do not exist in practice.
      if repeat_depth >= _MAX_REPEAT_DEPTH:
        continue

      if f.ftype in _SCALARS:
        out.append(Accessor(new_path, new_fields, 'scalar', f.ftype))
      elif f.ftype == 'string':
        out.append(Accessor(new_path, new_fields, 'string', f.ftype))
      elif f.ftype == 'bytes':
        raise ValueError(
            'repeated bytes field %r has no accessor codegen path.'
            % '.'.join(new_path))
      elif is_enum(enums, f.ftype, msg_name):
        out.append(Accessor(new_path, new_fields, 'enum', f.ftype))
      elif f.ftype in messages:
        # `seen` still guards recursive types; a repeated self-reference would
        # otherwise descend until _MAX_DEPTH with no useful leaves.
        if depth + 1 >= _MAX_DEPTH or f.ftype in seen:
          continue
        collect(messages, enums, f.ftype, new_path, new_fields, depth + 1, out,
                seen | {f.ftype}, repeat_depth + 1)
      continue

    if f.ftype in _SCALARS:
      out.append(Accessor(new_path, new_fields, 'scalar', f.ftype))
    elif f.ftype == 'string':
      out.append(Accessor(new_path, new_fields, 'string', f.ftype))
    elif f.ftype == 'bytes':
      out.append(Accessor(new_path, new_fields, 'bytes', f.ftype))
    elif is_enum(enums, f.ftype, msg_name):
      out.append(Accessor(new_path, new_fields, 'enum', f.ftype))
    elif f.ftype in messages:
      # Recursive types (hover_style: UINode) would not terminate.
      if depth + 1 >= _MAX_DEPTH or f.ftype in seen:
        continue
      # A top-level `optional` submessage whose presence means something of its
      # own (`media_session`: the node may own the media session even when
      # every field is bound and still empty) also gets a presence accessor.
      if f.label == 'optional' and depth == 0:
        out.append(Accessor(new_path, new_fields, 'has', 'bool'))
      collect(messages, enums, f.ftype, new_path, new_fields, depth + 1, out,
              seen | {f.ftype}, repeat_depth)
      continue

    if f.label in ('optional', 'oneof'):
      out.append(Accessor(new_path, new_fields, 'has', 'bool'))
  return out


def reads_style(acc):
  """Whether `acc` reads the node's style rather than the node itself.

  A linked node carries only its `StyleSet` id; its resolved style comes from
  the tree's slot style (`UpbNodeTree::style`), so every `layout_style.*` path
  starts from that instead of `node.layout_style()`.
  """
  return acc.fields[0].name == 'layout_style'


def with_node_open(acc, prefix='    '):
  """The `with_node` / `with_style` call opening an accessor body."""
  if reads_style(acc):
    param = '_style' if len(acc.fields) == 1 else 'style'
    return '%swith_style(viewport_ptr, handle, |%s| {' % (prefix, param)
  return '%swith_node(viewport_ptr, handle, |node| {' % prefix


def has_line(acc, cursor, indent='        '):
  """The presence test for a `has` accessor's leaf."""
  if reads_style(acc) and len(acc.fields) == 1:
    return '%s1' % indent
  return '%sif %s.has_%s() { 1 } else { 0 }' % (indent, cursor,
                                                 acc.fields[-1].name)


def hops(acc, bail, indent='        '):
  """Emits the walk from `node` (or its style) down to the leaf's owner.

  Returns the emitted lines, the cursor expression naming the leaf's owner, and
  the next unused index slot (which the caller uses if the leaf is repeated).
  """
  lines = []
  if reads_style(acc):
    cursor = 'style'
    start = 1
  else:
    cursor = 'node'
    start = 0
  ridx = 0
  for i, f in enumerate(acc.fields[:-1]):
    if i < start:
      continue
    nxt = 'm%d' % i
    if f.label == 'repeated':
      # `usize::try_from` rejects a negative index, and `.get` rejects an
      # out-of-range one. Both bail the same way a missing submessage does, so
      # a bad index yields the field default rather than UB.
      lines.append('%slet Ok(%s) = usize::try_from(i%d) else { %s };' %
                   (indent, 'u%d' % ridx, ridx, bail))
      lines.append('%slet Some(%s) = %s.%s().get(u%d) else { %s };' %
                   (indent, nxt, cursor, rust_name(f.name), ridx, bail))
      ridx += 1
    else:
      lines.append('%sif !%s.has_%s() {' % (indent, cursor, f.name))
      lines.append('%s    %s' % (indent, bail))
      lines.append('%s}' % indent)
      lines.append('%slet %s = %s.%s();' % (indent, nxt, cursor,
                                            rust_name(f.name)))
    cursor = nxt
  return lines, cursor, ridx


def leaf_read(acc, cursor, ridx, bail, indent='        '):
  """Emits the leaf field read, indexing it when the leaf is repeated.

  Returns the prelude lines and the expression that evaluates to the leaf
  value. For a non-repeated leaf this is just `cursor.field()`.
  """
  leaf = acc.fields[-1]
  expr = '%s.%s()' % (cursor, rust_name(leaf.name))
  if not acc.leaf_repeated:
    return [], expr
  lines = [
      '%slet Ok(u%d) = usize::try_from(i%d) else { %s };' %
      (indent, ridx, ridx, bail),
      '%slet Some(v%d) = %s.get(u%d) else { %s };' %
      (indent, ridx, expr, ridx, bail),
  ]
  return lines, 'v%d' % ridx


def hidden_body(acc):
  """The body of the `hidden` getter, or None for any other accessor.

  CSS `display: none` hides a node exactly as the `hidden` attribute does, and it
  lives on the resolved style, so the one getter every client asks reads both.
  """
  if [f.name for f in acc.fields] != ['hidden'] or acc.kind != 'scalar':
    return None
  return """    let hidden = with_node(viewport_ptr, handle, |node| node.hidden()).unwrap_or(false)
        || with_style(viewport_ptr, handle, aether_render_flags::is_display_none).unwrap_or(false);
    if hidden { 1 } else { 0 }"""


def rust_body(acc):
  """Emits the arena walk for one JNI primitive accessor."""
  hidden = hidden_body(acc)
  if hidden:
    return hidden
  default = {
      'scalar': _SCALARS[acc.ftype][4] if acc.ftype in _SCALARS else '0',
      'enum': '0',
      'len': '0',
  }.get(acc.kind, '0')
  bail = 'return %s;' % default

  lines = [with_node_open(acc)]
  hop_lines, cursor, ridx = hops(acc, bail)
  lines.extend(hop_lines)
  leaf_lines, val = leaf_read(acc, cursor, ridx, bail)
  lines.extend(leaf_lines)

  if acc.kind == 'has':
    lines.append(has_line(acc, cursor))
  elif acc.kind == 'len':
    lines.append('        %s.len() as jint' % val)
  elif acc.kind == 'enum':
    lines.append('        i32::from(%s) as jint' % val)
  else:
    rty = _SCALARS[acc.ftype][2]
    if acc.ftype == 'bool':
      lines.append('        if %s { 1 } else { 0 }' % val)
    elif rty in ('i32', 'u32'):
      lines.append('        %s as jint' % val)
    elif rty == 'i64':
      lines.append('        %s as jlong' % val)
    elif rty == 'f32':
      lines.append('        %s as jfloat' % val)
    else:
      lines.append('        %s as jdouble' % val)
  lines.append('    })')
  lines.append('    .unwrap_or(%s)' % default)
  return '\n'.join(lines)


def c_rust_body(acc):
  """Emits the arena walk for one C ABI primitive accessor."""
  hidden = hidden_body(acc)
  if hidden:
    return hidden
  default = {
      'scalar': _SCALARS[acc.ftype][4] if acc.ftype in _SCALARS else '0',
      'enum': '0',
      'len': '0',
  }.get(acc.kind, '0')
  bail = 'return %s;' % default

  lines = [with_node_open(acc)]
  hop_lines, cursor, ridx = hops(acc, bail)
  lines.extend(hop_lines)
  leaf_lines, val = leaf_read(acc, cursor, ridx, bail)
  lines.extend(leaf_lines)

  if acc.kind == 'has':
    lines.append(has_line(acc, cursor))
  elif acc.kind == 'len':
    lines.append('        %s.len() as i32' % val)
  elif acc.kind == 'enum':
    lines.append('        i32::from(%s)' % val)
  else:
    rty = _SCALARS[acc.ftype][2]
    if acc.ftype == 'bool':
      lines.append('        if %s { 1 } else { 0 }' % val)
    elif rty in ('i32', 'u32'):
      lines.append('        %s as i32' % val)
    elif rty == 'i64':
      lines.append('        %s as i64' % val)
    elif rty == 'f32':
      lines.append('        %s as f32' % val)
    else:
      lines.append('        %s as f64' % val)
  lines.append('    })')
  lines.append('    .unwrap_or(%s)' % default)
  return '\n'.join(lines)


def rust_ret(acc):
  if acc.kind == 'has':
    return 'jboolean'
  if acc.kind in ('len', 'enum'):
    return 'jint'
  rty = _SCALARS[acc.ftype][2]
  return {
      'i32': 'jint', 'u32': 'jint', 'i64': 'jlong',
      'f32': 'jfloat', 'f64': 'jdouble', 'u8': 'jboolean',
  }[rty]


def c_rust_ret(acc):
  if acc.kind == 'has':
    return 'u8'
  if acc.kind in ('len', 'enum'):
    return 'i32'
  rty = _SCALARS[acc.ftype][2]
  return {
      'i32': 'i32', 'u32': 'i32', 'i64': 'i64',
      'f32': 'f32', 'f64': 'f64', 'u8': 'u8',
  }[rty]


def swift_bridge_ret(acc):
  if acc.kind == 'has':
    return 'UInt8'
  if acc.kind in ('len', 'enum'):
    return 'Int32'
  return {
      'int32': 'Int32', 'uint32': 'Int32', 'int64': 'Int64', 'uint64': 'Int64',
      'float': 'Float', 'double': 'Double', 'bool': 'UInt8',
  }[acc.ftype]


def swift_ret(acc):
  """Returns the Swift wrapper return type for the accessor."""
  if acc.kind in ('string', 'map', 'map_key'):
    return 'String'
  if acc.kind == 'bytes':
    return 'Data?'
  if acc.kind in ('len', 'enum'):
    return 'Int32'
  if acc.kind == 'has':
    return 'Bool'
  return {
      'int32': 'Int32', 'uint32': 'Int32', 'int64': 'Int64', 'uint64': 'Int64',
      'float': 'Float', 'double': 'Double', 'bool': 'Bool',
  }[acc.ftype]


def jni_sig(acc):
  """Returns the JNI type descriptor signature for the accessor."""
  # Index parameters sit directly after the handle, before any key argument.
  args = 'JJ' + 'I' * acc.repeats
  if acc.kind == 'map':
    return '(%sLjava/lang/String;)Ljava/lang/String;' % args
  if acc.kind in ('string', 'map_key'):
    return '(%s)Ljava/lang/String;' % args
  if acc.kind == 'bytes':
    return '(%s)[B' % args
  if acc.kind in ('len', 'enum'):
    return '(%s)I' % args
  if acc.kind == 'has':
    return '(%s)Z' % args
  return '(%s)%s' % (args, _SCALARS[acc.ftype][1])


def kotlin_ret(acc):
  """Returns the Kotlin external declaration return type for the accessor."""
  if acc.kind in ('string', 'map', 'map_key'):
    return 'String'
  if acc.kind == 'bytes':
    return 'ByteArray?'
  if acc.kind in ('len', 'enum'):
    return 'Int'
  if acc.kind == 'has':
    return 'Boolean'
  return _SCALARS[acc.ftype][3]


def map_body(acc):
  """Emits a keyed JNI map lookup, returning null when absent or empty."""
  if acc.ftype not in ('string', 'LiteralValue'):
    raise ValueError(
        'Map value type %r is not supported by the generator. Add an explicit '
        'coercion rather than letting it generate something lossy.' % acc.ftype)

  leaf = acc.fields[-1]
  helper = (
      'string_map_get_to_jstring'
      if acc.ftype == 'string'
      else 'literal_map_get_to_jstring'
  )
  lines = [with_node_open(acc)]
  hop_lines, cursor, _ = hops(acc, 'return std::ptr::null_mut();')
  lines.extend(hop_lines)
  lines.append(
      '        %s(env, %s.%s(), key)' % (helper, cursor, rust_name(leaf.name))
  )
  lines.append('    })')
  lines.append('    .unwrap_or(std::ptr::null_mut())')
  return '\n'.join(lines)


def c_map_body(acc):
  """Emits a keyed C ABI map lookup that copies the value out to the caller."""
  if acc.ftype not in ('string', 'LiteralValue'):
    raise ValueError('Map value type %r not supported' % acc.ftype)

  leaf = acc.fields[-1]
  helper = 'c_string_map_get' if acc.ftype == 'string' else 'c_literal_map_get'
  lines = [with_node_open(acc)]
  hop_lines, cursor, _ = hops(acc, 'return 0;')
  lines.extend(hop_lines)
  lines.append(
      '        %s(%s.%s(), key_ptr, key_len, out_buf, buf_cap)'
      % (helper, cursor, rust_name(leaf.name))
  )
  lines.append('    })')
  lines.append('    .unwrap_or(0)')
  return '\n'.join(lines)


def map_key_body(acc):
  """Emits a JNI map-key accessor by ordinal entry index."""
  leaf = acc.fields[-1]
  helper = (
      'string_map_key_to_jstring'
      if acc.ftype == 'string'
      else 'literal_map_key_to_jstring'
  )
  lines = [with_node_open(acc)]
  hop_lines, cursor, ridx = hops(acc, 'return std::ptr::null_mut();')
  lines.extend(hop_lines)
  lines.append(
      '        %s(env, %s.%s(), i%d)'
      % (helper, cursor, rust_name(leaf.name), ridx)
  )
  lines.append('    })')
  lines.append('    .unwrap_or(std::ptr::null_mut())')
  return '\n'.join(lines)


def c_map_key_body(acc):
  """Emits a C ABI map-key accessor by ordinal entry index."""
  leaf = acc.fields[-1]
  helper = 'c_string_map_key' if acc.ftype == 'string' else 'c_literal_map_key'
  lines = [with_node_open(acc)]
  hop_lines, cursor, ridx = hops(acc, 'return 0;')
  lines.extend(hop_lines)
  lines.append(
      '        %s(%s.%s(), i%d, out_buf, buf_cap)'
      % (helper, cursor, rust_name(leaf.name), ridx)
  )
  lines.append('    })')
  lines.append('    .unwrap_or(0)')
  return '\n'.join(lines)


def string_body(acc):
  """Emits a JNI string accessor, returning null when absent or empty."""
  lines = [with_node_open(acc)]
  hop_lines, cursor, ridx = hops(acc, 'return std::ptr::null_mut();')
  lines.extend(hop_lines)
  leaf_lines, val = leaf_read(acc, cursor, ridx, 'return std::ptr::null_mut();')
  lines.extend(leaf_lines)
  lines.append('        proto_str_to_jstring(env, %s)' % val)
  lines.append('    })')
  lines.append('    .unwrap_or(std::ptr::null_mut())')
  return '\n'.join(lines)


def c_string_body(acc):
  """Emits a C ABI string accessor that copies the field into the caller's buffer."""
  lines = [with_node_open(acc)]
  hop_lines, cursor, ridx = hops(acc, 'return 0;')
  lines.extend(hop_lines)
  leaf_lines, val = leaf_read(acc, cursor, ridx, 'return 0;')
  lines.extend(leaf_lines)
  lines.append('        copy_out(%s.as_bytes(), out_buf, buf_cap)' % val)
  lines.append('    })')
  lines.append('    .unwrap_or(0)')
  return '\n'.join(lines)


def bytes_body(acc):
  """Emits a JNI byte[] accessor, returning null when absent or empty."""
  lines = [with_node_open(acc)]
  hop_lines, cursor, ridx = hops(acc, 'return std::ptr::null_mut();')
  lines.extend(hop_lines)
  leaf_lines, val = leaf_read(acc, cursor, ridx, 'return std::ptr::null_mut();')
  lines.extend(leaf_lines)
  lines.append('        proto_bytes_to_jbytearray(&env, %s)' % val)
  lines.append('    })')
  lines.append('    .unwrap_or(std::ptr::null_mut())')
  return '\n'.join(lines)


def c_bytes_body(acc):
  """Emits a C ABI bytes accessor that copies the field into the caller's buffer."""
  lines = [with_node_open(acc)]
  hop_lines, cursor, ridx = hops(acc, 'return 0;')
  lines.extend(hop_lines)
  leaf_lines, val = leaf_read(acc, cursor, ridx, 'return 0;')
  lines.extend(leaf_lines)
  lines.append('        copy_out(%s, out_buf, buf_cap)' % val)
  lines.append('    })')
  lines.append('    .unwrap_or(0)')
  return '\n'.join(lines)


_RUST_HEADER = """// @generated by tools/gen_node_accessors.py from protocol/layout.proto
// Do not edit by hand; edit the proto or the generator and rebuild.
//
// Zero-copy accessors over the arena-backed render tree. Each entry resolves a
// node handle against the viewport's current tree and reads the requested field
// directly out of UPB arena memory. Nothing is copied and nothing is cached.

use crate::upb_node_tree::NodeHandle;
use aether_web_ssr::layout_rust_proto::{LayoutStyleView, LiteralValue, UINodeView};
use jni::sys::{jboolean, jbyteArray, jdouble, jfloat, jint, jlong, jstring};
use jni::JNIEnv;

struct PinnedTreeGuard(
    std::mem::ManuallyDrop<
        arc_swap::Guard<Option<std::sync::Arc<crate::upb_node_tree::UpbNodeTree>>>,
    >,
);

impl Drop for PinnedTreeGuard {
    #[inline(never)]
    fn drop(&mut self) {
        // SAFETY: Dropped exactly once when PinnedTreeGuard goes out of scope.
        unsafe { std::mem::ManuallyDrop::drop(&mut self.0) };
    }
}

struct PinnedNode {
    raw: UINodeView<'static>,
    _guard: PinnedTreeGuard,
}

impl PinnedNode {
    #[inline(always)]
    fn view(&self) -> UINodeView<'_> {
        self.raw
    }
}

struct PinnedStyle {
    raw: LayoutStyleView<'static>,
    _guard: PinnedTreeGuard,
}

impl PinnedStyle {
    #[inline(always)]
    fn view(&self) -> LayoutStyleView<'_> {
        self.raw
    }
}

#[inline(never)]
fn pin_node(viewport_ptr: jlong, handle: NodeHandle) -> Option<PinnedNode> {
    let tree_guard =
        crate::jni_bridge::with_viewport(viewport_ptr, |viewport| viewport.render_tree.load())?;
    let tree = tree_guard.as_ref()?;
    let node = tree.node(handle)?;
    // SAFETY: `node` points into arena memory owned by `tree_guard`, and
    // `PinnedNode::view` ties the handed-out lifetime to `&self` so it cannot
    // outlive `_guard`.
    let raw = unsafe { std::mem::transmute::<UINodeView<'_>, UINodeView<'static>>(node) };
    Some(PinnedNode {
        raw,
        _guard: PinnedTreeGuard(std::mem::ManuallyDrop::new(tree_guard)),
    })
}

#[inline(never)]
fn pin_style(viewport_ptr: jlong, handle: NodeHandle) -> Option<PinnedStyle> {
    let tree_guard =
        crate::jni_bridge::with_viewport(viewport_ptr, |viewport| viewport.render_tree.load())?;
    let tree = tree_guard.as_ref()?;
    let style = tree.style(handle)?;
    // SAFETY: `style` points into arena memory kept alive by `tree_guard`, and
    // `PinnedStyle::view` ties the handed-out lifetime to `&self` so it cannot
    // outlive `_guard`.
    let raw =
        unsafe { std::mem::transmute::<LayoutStyleView<'_>, LayoutStyleView<'static>>(style) };
    Some(PinnedStyle {
        raw,
        _guard: PinnedTreeGuard(std::mem::ManuallyDrop::new(tree_guard)),
    })
}

/// Resolves a handle and reads its `UINodeView` while the tree is pinned alive.
#[inline(always)]
fn with_node<R>(
    viewport_ptr: jlong,
    handle: NodeHandle,
    f: impl FnOnce(UINodeView<'_>) -> R,
) -> Option<R> {
    let pinned = pin_node(viewport_ptr, handle)?;
    Some(f(pinned.view()))
}

/// Resolves a handle and reads its `LayoutStyleView` while the tree is pinned alive.
#[inline(always)]
fn with_style<R>(
    viewport_ptr: jlong,
    handle: NodeHandle,
    f: impl FnOnce(LayoutStyleView<'_>) -> R,
) -> Option<R> {
    let pinned = pin_style(viewport_ptr, handle)?;
    Some(f(pinned.view()))
}

#[inline(never)]
fn proto_str_to_jstring(env: JNIEnv<'_>, s: &protobuf::ProtoStr) -> jstring {
    let value = s.to_str().unwrap_or_default();
    if value.is_empty() {
        return std::ptr::null_mut();
    }
    match env.new_string(value) {
        Ok(js) => js.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[inline(never)]
fn proto_bytes_to_jbytearray(env: &JNIEnv<'_>, bytes: &[u8]) -> jbyteArray {
    if bytes.is_empty() {
        return std::ptr::null_mut();
    }
    match env.byte_array_from_slice(bytes) {
        Ok(arr) => arr.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[inline(never)]
fn string_map_key_to_jstring(
    env: JNIEnv<'_>,
    map: protobuf::MapView<'_, protobuf::ProtoString, protobuf::ProtoString>,
    idx: jint,
) -> jstring {
    let Ok(u) = usize::try_from(idx) else {
        return std::ptr::null_mut();
    };
    let Some((k, _)) = map.into_iter().nth(u) else {
        return std::ptr::null_mut();
    };
    proto_str_to_jstring(env, k)
}

#[inline(never)]
fn literal_map_key_to_jstring(
    env: JNIEnv<'_>,
    map: protobuf::MapView<'_, protobuf::ProtoString, LiteralValue>,
    idx: jint,
) -> jstring {
    let Ok(u) = usize::try_from(idx) else {
        return std::ptr::null_mut();
    };
    let Some((k, _)) = map.into_iter().nth(u) else {
        return std::ptr::null_mut();
    };
    proto_str_to_jstring(env, k)
}

#[inline(never)]
fn string_map_get_to_jstring(
    mut env: JNIEnv<'_>,
    map: protobuf::MapView<'_, protobuf::ProtoString, protobuf::ProtoString>,
    key: jni::objects::JString<'_>,
) -> jstring {
    if map.is_empty() {
        return std::ptr::null_mut();
    }
    let Ok(key_str) = env.get_string(&key) else {
        return std::ptr::null_mut();
    };
    let key_bytes = key_str.to_bytes();
    for (k, v) in map {
        if k.as_bytes() == key_bytes {
            return proto_str_to_jstring(env, v);
        }
    }
    std::ptr::null_mut()
}

#[inline(never)]
fn literal_map_get_to_jstring(
    mut env: JNIEnv<'_>,
    map: protobuf::MapView<'_, protobuf::ProtoString, LiteralValue>,
    key: jni::objects::JString<'_>,
) -> jstring {
    if map.is_empty() {
        return std::ptr::null_mut();
    }
    let Ok(key_str) = env.get_string(&key) else {
        return std::ptr::null_mut();
    };
    let key_bytes = key_str.to_bytes();
    for (k, v) in map {
        if k.as_bytes() != key_bytes {
            continue;
        }
        let out = if v.has_string_value() {
            return proto_str_to_jstring(env, v.string_value());
        } else if v.has_int_value() {
            v.int_value().to_string()
        } else if v.has_double_value() {
            v.double_value().to_string()
        } else if v.has_bool_value() {
            return match env.new_string(if v.bool_value() { "true" } else { "false" }) {
                Ok(js) => js.into_raw(),
                Err(_) => std::ptr::null_mut(),
            };
        } else if v.has_list_value() || v.has_struct_value() {
            crate::entity_arena::literal_value_to_json(&v).to_string()
        } else {
            return std::ptr::null_mut();
        };
        return match env.new_string(out) {
            Ok(js) => js.into_raw(),
            Err(_) => std::ptr::null_mut(),
        };
    }
    std::ptr::null_mut()
}

/// Emits a primitive accessor under both JNI calling conventions.
///
/// `@CriticalNative` is an ART-only optimisation: ART drops the leading
/// `JNIEnv*` and `jclass` and passes the remaining primitives in registers.
/// Every other JVM -- including the host HotSpot that Robolectric runs on --
/// ignores the annotation and calls with the standard convention, which would
/// land `JNIEnv*` in the `viewport_ptr` slot and shift every argument by two.
///
/// Selecting the signature on `target_os` keeps the fast path on device while
/// staying callable from host tests. Mirrors `critical_fn!` in `jni_bridge.rs`;
/// the duplication is deliberate, so this generated file stays self-contained.
///
/// String accessors are unaffected: they must be `@FastNative` because a
/// critical native cannot return an object, so they already take `JNIEnv`
/// explicitly.
///
/// On Android the result goes through `jni_bridge::CriticalReturn`, which
/// zero-extends a `jint` to the full 64-bit register. ART's compiled code
/// assumes that of every `int` and the native ABI does not promise it; enum
/// reads come straight out of a upb getter whose upper half is garbage, and
/// the JIT indexed `NodeType.forNumber`'s jump table with exactly that.
macro_rules! critical_accessor {
    (fn $name:ident ( $($arg:ident : $ty:ty),* ) -> $ret:ty $body:block) => {
        #[no_mangle]
        #[cfg(target_os = "android")]
        pub unsafe extern "system" fn $name(
            $($arg : $ty),*
        ) -> <$ret as crate::jni_bridge::CriticalReturn>::Abi {
            #[inline(always)]
            #[allow(unused_unsafe)]
            unsafe fn body( $($arg : $ty),* ) -> $ret $body
            crate::jni_bridge::CriticalReturn::into_abi(body( $($arg),* ))
        }

        #[no_mangle]
        #[cfg(not(target_os = "android"))]
        pub unsafe extern "system" fn $name(
            _env: jni::JNIEnv,
            _class: jni::objects::JClass,
            $($arg : $ty),*
        ) -> $ret $body
    };
}
"""

_C_RUST_HEADER = """// @generated by tools/gen_node_accessors.py from protocol/layout.proto
// Do not edit by hand; edit the proto or the generator and rebuild.
//
// C ABI accessors over the arena-backed render tree. Each entry resolves a
// node handle against the viewport's current tree and reads the requested
// field directly out of UPB arena memory. Callable directly from Swift via
// `@_silgen_name` with zero boxing or marshalling overhead.
//
// # Pointer lifetimes
//
// No pointer into arena memory ever leaves these functions. Scalar fields are
// returned by value; string and map values are *copied out* into a buffer the
// caller owns (`out_buf`, `buf_cap`) while the tree is pinned alive, and the
// function returns the value's full byte length. A return value larger than
// `buf_cap` means nothing was copied and the caller should retry with a
// buffer of at least that size. The copy happens under the same `Arc` pin as
// the read, so a concurrent layout swap can neither free the arena mid-read
// nor invalidate what the caller received.

use crate::upb_node_tree::NodeHandle;
use crate::AetherHostState;
use aether_web_ssr::layout_rust_proto::{LayoutStyleView, LiteralValue, UINodeView};

struct PinnedTreeGuard(
    std::mem::ManuallyDrop<
        arc_swap::Guard<Option<std::sync::Arc<crate::upb_node_tree::UpbNodeTree>>>,
    >,
);

impl Drop for PinnedTreeGuard {
    #[inline(never)]
    fn drop(&mut self) {
        // SAFETY: Dropped exactly once when PinnedTreeGuard goes out of scope.
        unsafe { std::mem::ManuallyDrop::drop(&mut self.0) };
    }
}

struct PinnedNode {
    raw: UINodeView<'static>,
    _guard: PinnedTreeGuard,
}

impl PinnedNode {
    #[inline(always)]
    fn view(&self) -> UINodeView<'_> {
        self.raw
    }
}

struct PinnedStyle {
    raw: LayoutStyleView<'static>,
    _guard: PinnedTreeGuard,
}

impl PinnedStyle {
    #[inline(always)]
    fn view(&self) -> LayoutStyleView<'_> {
        self.raw
    }
}

#[inline(never)]
unsafe fn pin_node(viewport_ptr: i64, handle: NodeHandle) -> Option<PinnedNode> {
    if viewport_ptr == 0 {
        return None;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    let tree_guard = viewport.render_tree.load();
    let tree = tree_guard.as_ref()?;
    let node = tree.node(handle)?;
    let raw = std::mem::transmute::<UINodeView<'_>, UINodeView<'static>>(node);
    Some(PinnedNode {
        raw,
        _guard: PinnedTreeGuard(std::mem::ManuallyDrop::new(tree_guard)),
    })
}

#[inline(never)]
unsafe fn pin_style(viewport_ptr: i64, handle: NodeHandle) -> Option<PinnedStyle> {
    if viewport_ptr == 0 {
        return None;
    }
    let viewport = &*(viewport_ptr as *const AetherHostState);
    let tree_guard = viewport.render_tree.load();
    let tree = tree_guard.as_ref()?;
    let style = tree.style(handle)?;
    let raw = std::mem::transmute::<LayoutStyleView<'_>, LayoutStyleView<'static>>(style);
    Some(PinnedStyle {
        raw,
        _guard: PinnedTreeGuard(std::mem::ManuallyDrop::new(tree_guard)),
    })
}

/// Resolves a handle and reads its `UINodeView` while the tree is pinned alive.
#[inline(always)]
unsafe fn with_node<R>(
    viewport_ptr: i64,
    handle: NodeHandle,
    f: impl FnOnce(UINodeView<'_>) -> R,
) -> Option<R> {
    let pinned = pin_node(viewport_ptr, handle)?;
    Some(f(pinned.view()))
}

/// Resolves a handle and reads its `LayoutStyleView` while the tree is pinned alive.
#[inline(always)]
unsafe fn with_style<R>(
    viewport_ptr: i64,
    handle: NodeHandle,
    f: impl FnOnce(LayoutStyleView<'_>) -> R,
) -> Option<R> {
    let pinned = pin_style(viewport_ptr, handle)?;
    Some(f(pinned.view()))
}

/// Copies `bytes` into `out_buf` when they fit and returns their full length
/// either way. Nothing is written when `out_buf` is null or too small.
#[inline(never)]
unsafe fn copy_out(bytes: &[u8], out_buf: *mut u8, buf_cap: usize) -> usize {
    let len = bytes.len();
    if len > 0 && !out_buf.is_null() && buf_cap >= len {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, len);
    }
    len
}

#[inline(never)]
unsafe fn c_string_map_key(
    map: protobuf::MapView<'_, protobuf::ProtoString, protobuf::ProtoString>,
    idx: i32,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    let Ok(u) = usize::try_from(idx) else {
        return 0;
    };
    let Some((k, _)) = map.into_iter().nth(u) else {
        return 0;
    };
    copy_out(k.as_bytes(), out_buf, buf_cap)
}

#[inline(never)]
unsafe fn c_literal_map_key(
    map: protobuf::MapView<'_, protobuf::ProtoString, LiteralValue>,
    idx: i32,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    let Ok(u) = usize::try_from(idx) else {
        return 0;
    };
    let Some((k, _)) = map.into_iter().nth(u) else {
        return 0;
    };
    copy_out(k.as_bytes(), out_buf, buf_cap)
}

#[inline(never)]
unsafe fn c_string_map_get(
    map: protobuf::MapView<'_, protobuf::ProtoString, protobuf::ProtoString>,
    key_ptr: *const u8,
    key_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    if key_ptr.is_null() || key_len == 0 {
        return 0;
    }
    let key_bytes = std::slice::from_raw_parts(key_ptr, key_len);
    for (k, v) in map {
        if k.as_bytes() == key_bytes {
            return copy_out(v.as_bytes(), out_buf, buf_cap);
        }
    }
    0
}

#[inline(never)]
unsafe fn c_literal_map_get(
    map: protobuf::MapView<'_, protobuf::ProtoString, LiteralValue>,
    key_ptr: *const u8,
    key_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    if key_ptr.is_null() || key_len == 0 {
        return 0;
    }
    let key_bytes = std::slice::from_raw_parts(key_ptr, key_len);
    for (k, v) in map {
        if k.as_bytes() != key_bytes {
            continue;
        }
        if v.has_string_value() {
            return copy_out(v.string_value().as_bytes(), out_buf, buf_cap);
        } else if v.has_bool_value() {
            let s: &[u8] = if v.bool_value() { b"true" } else { b"false" };
            return copy_out(s, out_buf, buf_cap);
        } else if v.has_int_value() {
            let mut buf = String::with_capacity(32);
            use std::fmt::Write as _;
            let _ = write!(&mut buf, "{}", v.int_value());
            return copy_out(buf.as_bytes(), out_buf, buf_cap);
        } else if v.has_double_value() {
            let mut buf = String::with_capacity(32);
            use std::fmt::Write as _;
            let _ = write!(&mut buf, "{}", v.double_value());
            return copy_out(buf.as_bytes(), out_buf, buf_cap);
        } else if v.has_list_value() || v.has_struct_value() {
            let s = crate::entity_arena::literal_value_to_json(&v).to_string();
            return copy_out(s.as_bytes(), out_buf, buf_cap);
        } else {
            return 0;
        }
    }
    0
}
"""

_KOTLIN_BRIDGE_HEADER = """// @generated by tools/gen_node_accessors.py from protocol/layout.proto
// Do not edit by hand; edit the proto or the generator and rebuild.
package com.google.aetherux.render

import dalvik.annotation.optimization.CriticalNative
import dalvik.annotation.optimization.FastNative

/**
 * Native reads against the arena-backed render tree.
 *
 * Primitive reads are [CriticalNative]: no JNIEnv, no jclass, arguments passed
 * in registers, no thread-state transition. String reads must be [FastNative]
 * because a critical native cannot return an object reference.
 *
 * The natives are split over several small objects (`UpbNodeBridge0`, ...)
 * because binding them with `RegisterNatives` costs O(n^2) in the number of
 * methods on the class. [UpbNode] routes each read to the object declaring it.
 */
"""

_KOTLIN_NODE_HEADER = """// @generated by tools/gen_node_accessors.py from protocol/layout.proto
// Do not edit by hand; edit the proto or the generator and rebuild.
package com.google.aetherux.render

/**
 * A node in the arena-backed render tree.
 *
 * This is a handle, not a copy: every property below reads straight out of UPB
 * arena memory on access. Nothing is materialised, so holding a [UpbNode] costs
 * one Long and reading an unused field costs nothing.
 *
 * Handles are generation-tagged. A handle retained across a layout reload (for
 * example in a Compose `remember {}`) stops resolving and reads return
 * defaults, rather than touching freed memory.
 */
@JvmInline
value class UpbNode(val handle: Long) {
  val isValid: Boolean get() = handle != -1L
"""

_SWIFT_BRIDGE_HEADER = """// @generated by tools/gen_node_accessors.py from protocol/layout.proto
// Do not edit by hand; edit the proto or the generator and rebuild.

import Foundation

// Direct C ABI symbols implemented in `core/src/c_node_accessors.rs`.
// Declared with `@_silgen_name` for direct register-passed calls.
//
// String and map accessors copy the value into a caller-owned buffer and
// return its full length; see `upbReadString`.

/// Reads a string field through a copy-out accessor.
///
/// A 256-byte stack buffer serves the common case with no heap traffic. A
/// longer value is read again into an exact-size heap buffer. The tree may be
/// swapped between the two reads, so the second result is only trusted when it
/// fits the buffer it was copied into.
@inline(__always)
internal func upbReadString(_ read: (UnsafeMutablePointer<UInt8>?, Int) -> Int) -> String {
  return withUnsafeTemporaryAllocation(of: UInt8.self, capacity: 256) { stack -> String in
    let cap = stack.count
    let needed = read(stack.baseAddress, cap)
    if needed == 0 { return "" }
    if needed <= cap {
      return String(
        decoding: UnsafeBufferPointer(start: stack.baseAddress, count: needed), as: UTF8.self)
    }
    var heap = [UInt8](repeating: 0, count: needed)
    let written = heap.withUnsafeMutableBufferPointer { buf in read(buf.baseAddress, buf.count) }
    guard written > 0, written <= needed else { return "" }
    return String(decoding: heap[0..<written], as: UTF8.self)
  }
}

/// Reads a `bytes` field through a copy-out accessor, returning `nil` when empty.
@inline(__always)
internal func upbReadData(_ read: (UnsafeMutablePointer<UInt8>?, Int) -> Int) -> Data? {
  return withUnsafeTemporaryAllocation(of: UInt8.self, capacity: 256) { stack -> Data? in
    let cap = stack.count
    let needed = read(stack.baseAddress, cap)
    if needed == 0 { return nil }
    if needed <= cap, let base = stack.baseAddress {
      return Data(bytes: base, count: needed)
    }
    var data = Data(count: needed)
    let written = data.withUnsafeMutableBytes { buf -> Int in
      read(buf.bindMemory(to: UInt8.self).baseAddress, buf.count)
    }
    guard written > 0, written <= needed else { return nil }
    if written < needed { data.removeSubrange(written..<needed) }
    return data
  }
}
"""

_SWIFT_NODE_HEADER = '''// @generated by tools/gen_node_accessors.py from protocol/layout.proto
// Do not edit by hand; edit the proto or the generator and rebuild.

import Foundation

/// A node in the arena-backed render tree.
///
/// This is a generation-tagged 64-bit handle, not a heap object: every method
/// below reads directly out of UPB arena memory via a C ABI call.
/// Holding a `UpbNode` costs one `Int64` and reading an unused field costs nothing.
///
/// Handles are generation-tagged. A handle retained across a layout reload stops
/// resolving and reads return safe defaults rather than touching freed memory.
public struct UpbNode: Equatable, Hashable {
  public let handle: Int64

  public init(handle: Int64) {
    self.handle = handle
  }

  public var isValid: Bool {
    return handle != -1
  }
'''


def render_rust(accessors):
  """Emits the Rust JNI accessors and the RegisterNatives table."""
  out = [_RUST_HEADER]
  for a in accessors:
    if a.kind == 'map':
      out.append("""
#[no_mangle]
pub unsafe extern "system" fn %s(
    env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_ptr: jlong,
    handle: jlong,%s
    key: jni::objects::JString<'_>,
) -> jstring {
%s
}""" % (a.fn_name, rust_idx_block(a, 'jint'), map_body(a)))
    elif a.kind in ('string', 'map_key'):
      body = string_body(a) if a.kind == 'string' else map_key_body(a)
      out.append("""
#[no_mangle]
pub unsafe extern "system" fn %s(
    env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_ptr: jlong,
    handle: jlong,%s
) -> jstring {
%s
}""" % (a.fn_name, rust_idx_block(a, 'jint'), body))
    elif a.kind == 'bytes':
      out.append("""
#[no_mangle]
pub unsafe extern "system" fn %s(
    env: JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
    viewport_ptr: jlong,
    handle: jlong,%s
) -> jbyteArray {
%s
}""" % (a.fn_name, rust_idx_block(a, 'jint'), bytes_body(a)))
    else:
      out.append('''
critical_accessor!(fn %s(viewport_ptr: jlong, handle: jlong%s) -> %s {
%s
});''' % (a.fn_name, rust_idx_inline(a, 'jint'), rust_ret(a), rust_body(a)))

  classes = jni_bridge_classes(accessors)
  out.append(
      """

/// One generated JNI bridge class and the natives bound on it.
pub struct NodeAccessorClass {
    /// JNI binary name of the class, e.g. `com/google/aetherux/render/%(base)s0`.
    pub class_name: &'static str,
    /// Builds the class's `RegisterNatives` table. Names and signatures are
    /// static C strings, so the only allocation is the table itself.
    pub methods: fn() -> Vec<jni::sys::JNINativeMethod>,
}

/// Every generated bridge class, in registration order. The accessors are
/// split over several classes because `RegisterNatives` costs O(n^2) in the
/// size of the class it binds on.
pub const NODE_ACCESSOR_CLASSES: &[NodeAccessorClass] = &["""
      % {'base': _JNI_BRIDGE_CLASS}
  )
  for i, (cls, _) in enumerate(classes):
    out.append(
        '    NodeAccessorClass {\n'
        '        class_name: "com/google/aetherux/render/%s",\n'
        '        methods: node_accessor_methods_%d,\n'
        '    },' % (cls, i)
    )
  out.append('''];

#[inline(always)]
fn native_method(
    name: &'static std::ffi::CStr,
    sig: &'static std::ffi::CStr,
    fn_ptr: *mut std::ffi::c_void,
) -> jni::sys::JNINativeMethod {
    // `RegisterNatives` takes `char*` but never writes through it.
    jni::sys::JNINativeMethod {
        name: name.as_ptr().cast_mut(),
        signature: sig.as_ptr().cast_mut(),
        fnPtr: fn_ptr,
    }
}''')
  for i, (cls, members) in enumerate(classes):
    out.append('''
/// `RegisterNatives` table for `%s`.
fn node_accessor_methods_%d() -> Vec<jni::sys::JNINativeMethod> {
    vec![''' % (cls, i))
    for a in members:
      out.append(
          '        native_method(c"%s", c"%s", %s as *mut std::ffi::c_void),' %
          (a.jni_name, jni_sig(a), a.fn_name))
    out.append('    ]\n}')
  out.append('')
  return '\n'.join(out)


def render_c_rust(accessors):
  """Emits the Rust C ABI accessors for Swift/iOS and non-JNI clients."""
  out = [_C_RUST_HEADER]
  for a in accessors:
    if a.kind == 'map':
      out.append('''
#[no_mangle]
pub unsafe extern "C" fn %s(
    viewport_ptr: i64,
    handle: i64,%s
    key_ptr: *const u8,
    key_len: usize,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
%s
}''' % (a.c_fn_name, rust_idx_block(a), c_map_body(a)))
    elif a.kind in ('string', 'map_key', 'bytes'):
      if a.kind == 'string':
        body = c_string_body(a)
      elif a.kind == 'bytes':
        body = c_bytes_body(a)
      else:
        body = c_map_key_body(a)
      out.append("""
#[no_mangle]
pub unsafe extern "C" fn %s(
    viewport_ptr: i64,
    handle: i64,%s
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
%s
}""" % (a.c_fn_name, rust_idx_block(a), body))
    else:
      out.append('''
#[no_mangle]
pub unsafe extern "C" fn %s(viewport_ptr: i64, handle: i64%s) -> %s {
%s
}''' % (a.c_fn_name, rust_idx_inline(a), c_rust_ret(a), c_rust_body(a)))
  out.append('')
  return '\n'.join(out)


_RUST_SHALLOW_COPY_HEADER = '''// @generated by tools/gen_node_accessors.py from protocol/layout.proto
// Do not edit by hand; edit the proto or the generator and rebuild.
//
// Included by `core/src/upb_node_tree.rs` inside a module that brings
// `layout_proto` into scope.
'''

# Scalar kinds the shallow copier can move with a plain `set_x(src.x())`.
# Wider than `_SCALARS` because the accessor generator only ever meets the
# kinds `UINode` uses, while `UIScreen` also carries a `sint32`.
_COPY_SCALARS = frozenset(_SCALARS) | frozenset({
    'sint32', 'sint64', 'fixed32', 'fixed64', 'sfixed32', 'sfixed64',
})

# (Rust function name, message, field left out of the copy, why).
_SHALLOW_COPIES = (
    ('copy_node_shallow', 'UINode', 'children',
     'The render tree navigates through its own slot table, never through\n'
     '/// `children`, so a copy-on-write patch of one node must not pay for\n'
     '/// (or retain) its subtree.'),
    ('copy_screen_shallow', 'UIScreen', 'root',
     'Compaction rebuilds `root` from the live slot table; copying the stale\n'
     '/// one would double the arena for exactly the trees being compacted to\n'
     '/// reclaim memory.'),
)


def _render_shallow_copy_fn(fn_name, msg_name, skip, why, messages, enums):
  """Emits one `fn(View) -> Owned` that copies every field but `skip`."""
  out = [
      '',
      '/// Copies every field of `src` except `%s` into a fresh `%s` that' %
      (skip, msg_name),
      '/// owns its own arena.',
      '///',
      '/// %s' % why,
      '#[allow(deprecated)]',
      'pub fn %s(' % fn_name,
      '    src: layout_proto::%sView<\'_>,' % msg_name,
      ') -> layout_proto::%s {' % msg_name,
      '    let mut dst = layout_proto::%s::new();' % msg_name,
  ]
  for f in messages[msg_name]:
    if f.name == skip:
      continue
    getter = rust_name(f.name)
    if f.label in ('map', 'repeated'):
      # `copy_from` deep-copies the elements of a repeated or map field, which
      # is what a node needs for its actions, bindings and props: they are
      # per-node, not shared with any descendant. An empty source is skipped:
      # `_mut()` would allocate the (empty) container in the copy's arena.
      out.append('    if !src.%s().is_empty() {' % getter)
      out.append('        dst.%s_mut().copy_from(src.%s());' % (f.name, getter))
      out.append('    }')
    elif (
        f.ftype in _COPY_SCALARS
        or f.ftype in ('string', 'bytes')
        or is_enum(enums, f.ftype, msg_name)
    ):
      if f.label in ('optional', 'oneof'):
        # Explicit presence: copying the default would flip `has_` on.
        out.append('    if src.has_%s() {' % f.name)
        out.append('        dst.set_%s(src.%s());' % (f.name, getter))
        out.append('    }')
      elif f.ftype in ('string', 'bytes'):
        # Implicit presence, so an empty string/bytes *is* the unset field.
        # Every string/bytes set builds the value in an arena of its own and
        # fuses it into the copy's, which is the bulk of a copy when most of a
        # node's string/bytes fields are empty.
        out.append('    if !src.%s().is_empty() {' % getter)
        out.append('        dst.set_%s(src.%s());' % (f.name, getter))
        out.append('    }')
      else:
        out.append('    dst.set_%s(src.%s());' % (f.name, getter))
    elif f.ftype in messages or '.' in f.ftype:
      # Deep-copied straight into the copy's arena. `set_x(view)` would first
      # convert the view into an owned message with an arena of its own and
      # then fuse that arena in. Dotted names are imported messages
      # (google.api.expr...), which the Rust API exposes the same way.
      out.append('    if src.has_%s() {' % f.name)
      out.append(
          '        ::protobuf::CopyFrom::copy_from('
          '&mut dst.%s_mut(), src.%s());' % (f.name, getter)
      )
      out.append('    }')
    else:
      raise ValueError(
          'Field %s.%s has unrecognised type %r; extend the shallow-copy '
          'renderer.' % (msg_name, f.name, f.ftype))
  out.append('    dst')
  out.append('}')
  return out


def render_rust_shallow_copy(messages, enums):
  """Emits the field-by-field copiers listed in `_SHALLOW_COPIES`.

  `to_owned()` on a view deep-copies everything below it. The node tree's
  copy-on-write path needs a node without its subtree, and compaction needs a
  screen without its root, so both are copied field by field instead.

  Generated rather than hand-written so a field added to the proto cannot be
  silently dropped: the strict parser above sees every field, and the
  round-trip tests in `upb_node_tree.rs` prove that copy plus the skipped
  field serializes byte-identically to the source.
  """
  out = [_RUST_SHALLOW_COPY_HEADER]
  for fn_name, msg_name, skip, why in _SHALLOW_COPIES:
    out.extend(
        _render_shallow_copy_fn(fn_name, msg_name, skip, why, messages, enums))
  out.append('')
  return '\n'.join(out)


def render_kotlin_bridge(accessors):
  """Emits the Kotlin external declarations with their native-call annotations.

  The declarations are split over the `jni_bridge_classes` objects, which
  `JNI_OnLoad` binds one `RegisterNatives` call per class.
  """
  kb = [_KOTLIN_BRIDGE_HEADER.rstrip('\n')]
  for i, (cls, members) in enumerate(jni_bridge_classes(accessors)):
    if i > 0:
      kb.append('')
    kb.append('internal object %s {' % cls)
    for a in members:
      if a.kind == 'map':
        kb.append(
            '  @FastNative @JvmStatic external fun %s('
            'viewportPtr: Long, handle: Long%s, key: String): String?'
            % (a.jni_name, kotlin_idx_params(a))
        )
        continue
      ann = (
          '@FastNative'
          if a.kind in ('string', 'map_key', 'bytes')
          else '@CriticalNative'
      )
      ret = 'String?' if a.kind in ('string', 'map_key') else kotlin_ret(a)
      kb.append(
          '  %s @JvmStatic external fun %s(viewportPtr: Long, handle: Long%s): %s'
          % (ann, a.jni_name, kotlin_idx_params(a), ret)
      )
    kb.append('}')
  kb.append('')
  return '\n'.join(kb)


def parse_proto_enums(text):
  """Parses all top-level and message-scoped enums in declaration order.

  Args:
    text: Full contents of the .proto file.

  Returns:
    A list of (owner_message, enum_name, [(variant_name, number), ...]) tuples,
    where owner_message is '' for top-level enums.
  """
  text = re.sub(r'//[^\n]*', '', text)
  text = re.sub(r'/\*.*?\*/', '', text, flags=re.S)

  open_re = re.compile(r'^(message|enum|oneof)\s+(\w+)\s*\{$')
  val_re = re.compile(r'^(\w+)\s*=\s*(-?\d+)\s*(?:\[[^\]]*\])?;$')

  stack = []
  result = []
  current_values = None
  pending = ''

  for raw in text.splitlines():
    line = raw.strip()
    if not line:
      continue
    if pending:
      line = pending + ' ' + line
      pending = ''
    if not line.endswith((';', '{', '}')):
      pending = line
      continue

    m = open_re.match(line)
    if m:
      kind, name = m.group(1), m.group(2)
      if kind == 'enum':
        owners = [s[1] for s in stack if s[0] == 'message']
        owner = owners[-1] if owners else ''
        current_values = []
        result.append((owner, name, current_values))
      stack.append((kind, name))
      continue

    if line == '}' or line == '};':
      if stack:
        popped = stack.pop()
        if popped[0] == 'enum':
          current_values = None
      continue

    if stack and stack[-1][0] == 'enum' and current_values is not None:
      if _SKIP_LINE_RE.match(line):
        continue
      vm = val_re.match(line)
      if vm:
        current_values.append((vm.group(1), int(vm.group(2))))

  return result


def _render_kotlin_enum_block(enum_name, values, indent=''):
  """Renders a single Kotlin enum class with forNumber and *_VALUE constants."""
  lines = ['%senum class %s(val number: Int) {' % (indent, enum_name)]
  for vname, vnum in values:
    lines.append('%s  %s(%d),' % (indent, vname, vnum))
  lines.append('%s  UNRECOGNIZED(-1);' % indent)
  lines.append('')
  lines.append('%s  companion object {' % indent)
  for vname, vnum in values:
    lines.append('%s    const val %s_VALUE: Int = %d' % (indent, vname, vnum))
  lines.append('')
  lines.append('%s    @JvmStatic' % indent)
  lines.append('%s    fun forNumber(value: Int): %s? =' % (indent, enum_name))
  lines.append('%s      when (value) {' % indent)
  seen_nums = set()
  for vname, vnum in values:
    if vnum in seen_nums:
      continue
    seen_nums.add(vnum)
    lines.append('%s        %d -> %s' % (indent, vnum, vname))
  lines.append('%s        else -> null' % indent)
  lines.append('%s      }' % indent)
  lines.append('%s  }' % indent)
  lines.append('%s}' % indent)
  return '\n'.join(lines)


def css_keyword_enums(proto_enums):
  """Returns the keyword-valued style enums and their CSS spellings.

  The typed style enums (`StackDirection` and every top-level `Css*` enum) all
  follow one naming rule, so the canonical CSS keyword is derived from the
  value name rather than hand-maintained per platform: strip the
  `UPPER_SNAKE(enum)_` prefix, lowercase, `_` -> `-`; value 0 is unset (`""`).
  `aether_style_kv::CssKeyword` applies the same rule on the Rust side and its
  test cross-checks against the proto, so all three agree by construction.

  Args:
    proto_enums: Output of `parse_proto_enums`.

  Returns:
    A list of (enum_name, [keyword indexed by enum number]) tuples.

  Raises:
    ValueError: If a keyword enum is not densely numbered from 0, since the
      renderers index the table by number.
  """
  out = []
  for owner, name, values in proto_enums:
    if owner or not (name.startswith('Css') or name == 'StackDirection'):
      continue
    prefix = _screaming(name) + '_'
    table = []
    for i, (vname, vnum) in enumerate(values):
      if vnum != i:
        raise ValueError('CSS keyword enum %s must be numbered densely from 0; '
                         '%s = %d' % (name, vname, vnum))
      if not vname.startswith(prefix):
        raise ValueError('CSS keyword enum value %s lacks prefix %s' %
                         (vname, prefix))
      table.append('' if i == 0 else
                   vname[len(prefix):].lower().replace('_', '-'))
    out.append((name, table))
  return out


def _render_kotlin_css_keywords(tables):
  """Kotlin `CssKeywords` object: one keyword array per keyword enum."""
  lines = [
      '/**',
      ' * Canonical CSS keyword for each typed style enum value, indexed by the',
      ' * enum number (0 = unset = `""`). Lets renderers keep their string-keyed',
      ' * switch arms while the wire carries a varint.',
      ' */',
      'object CssKeywords {',
  ]
  for name, table in tables:
    lines.append('  @JvmField val %s: Array<String> = arrayOf(%s)' % (
        _screaming(name), ', '.join('"%s"' % k for k in table)))
  lines.append('')
  lines.append('  /** `table[value]`, or `""` for an out-of-range (newer) value. */')
  lines.append('  @JvmStatic')
  lines.append('  fun of(table: Array<String>, value: Int): String =')
  lines.append('    if (value in table.indices) table[value] else ""')
  lines.append('}')
  return '\n'.join(lines)


def _render_swift_css_keywords(tables):
  """Swift `CssKeywords` namespace mirroring the Kotlin `CssKeywords`."""
  lines = [
      (
          '/// Canonical CSS keyword for each typed style enum value, indexed'
          ' by the'
      ),
      (
          '/// enum number (0 = unset = `""`). Lets renderers keep their'
          ' string-keyed'
      ),
      '/// switch arms while the wire carries a varint.',
      'public enum CssKeywords {',
  ]
  for name, table in tables:
    lines.append('  public static let %s: [String] = [%s]' % (
        _lower_camel(_screaming(name)), ', '.join('"%s"' % k for k in table)))
  lines.append('')
  lines.append('  /// `table[value]`, or `""` for an out-of-range (newer) value.')
  lines.append('  @inline(__always)')
  lines.append('  public static func of(_ table: [String], _ value: Int32) -> String {')
  lines.append('    let i = Int(value)')
  lines.append('    return i >= 0 && i < table.count ? table[i] : ""')
  lines.append('  }')
  lines.append('}')
  return '\n'.join(lines)


def render_kotlin_node(accessors, proto_enums=None):
  """Emits the typed accessors and protocol enums in UpbNode.kt."""
  kn = [_KOTLIN_NODE_HEADER]
  owner = {
      a.jni_name: cls
      for cls, members in jni_bridge_classes(accessors)
      for a in members
  }
  for a in accessors:
    bridge = owner[a.jni_name]
    if a.kind == 'has':
      stem = camel(a.path)
      prop = 'has' + stem[0].upper() + stem[1:]
    elif a.kind == 'map_key':
      prop = camel(a.path) + 'Key'
    else:
      prop = camel(a.path) + ('Count' if a.kind == 'len' else '')
    if a.kind == 'map':
      kn.append(
          '  fun %s(vp: Long%s, key: String): String = '
          '%s.%s(vp, handle%s, key) ?: ""'
          % (prop, kotlin_idx_params(a), bridge, a.jni_name,
             kotlin_idx_args(a))
      )
      continue
    if a.kind in ('string', 'map_key'):
      kn.append(
          '  fun %s(vp: Long%s): String = %s.%s(vp, handle%s) ?: ""'
          % (prop, kotlin_idx_params(a), bridge, a.jni_name,
             kotlin_idx_args(a))
      )
      continue
    kn.append('  fun %s(vp: Long%s): %s = %s.%s(vp, handle%s)' %
              (prop, kotlin_idx_params(a), kotlin_ret(a), bridge, a.jni_name,
               kotlin_idx_args(a)))

  # Iteration helpers. `inline` means the lambda is not boxed and no list is
  # materialised: the body just receives the index to feed back in.
  for a in accessors:
    if a.kind != 'len':
      continue
    stem = camel(a.path)
    helper = 'forEach' + stem[0].upper() + stem[1:]
    outer = kotlin_idx_params(a)
    outer_args = kotlin_idx_args(a)
    kn.append(
        '  inline fun %s(vp: Long%s, body: (Int) -> Unit) {\n'
        '    val n = %sCount(vp%s)\n'
        '    for (i in 0 until n) body(i)\n'
        '  }' % (helper, outer, camel(a.path), outer_args))
  kn.append('}\n')

  if proto_enums:
    by_owner = {}
    for owner, enum_name, values in proto_enums:
      by_owner.setdefault(owner, []).append((enum_name, values))
    for enum_name, values in by_owner.get('', []):
      kn.append(_render_kotlin_enum_block(enum_name, values))
      kn.append('')
    for owner, nested_list in by_owner.items():
      if not owner:
        continue
      kn.append('object %s {' % owner)
      for idx, (enum_name, values) in enumerate(nested_list):
        if idx > 0:
          kn.append('')
        kn.append(_render_kotlin_enum_block(enum_name, values, indent='  '))
      kn.append('}\n')
    kn.append(_render_kotlin_css_keywords(css_keyword_enums(proto_enums)))
    kn.append('')

  return '\n'.join(kn)


def render_swift_bridge(accessors):
  """Emits the Swift @_silgen_name declarations for C ABI accessors."""
  sb = [_SWIFT_BRIDGE_HEADER]
  for a in accessors:
    idx = ''.join('\n  _ %s: Int32,' % n for n in idx_names(a))
    if a.kind == 'map':
      sb.append('''@_silgen_name("%s")
internal func %s(
  _ viewportPtr: Int64,
  _ handle: Int64,%s
  _ keyPtr: UnsafePointer<UInt8>?,
  _ keyLen: Int,
  _ outBuf: UnsafeMutablePointer<UInt8>?,
  _ bufCap: Int
) -> Int
''' % (a.c_fn_name, a.c_fn_name, idx))
    elif a.kind in ('string', 'map_key', 'bytes'):
      sb.append('''@_silgen_name("%s")
internal func %s(
  _ viewportPtr: Int64,
  _ handle: Int64,%s
  _ outBuf: UnsafeMutablePointer<UInt8>?,
  _ bufCap: Int
) -> Int
''' % (a.c_fn_name, a.c_fn_name, idx))
    else:
      sb.append('''@_silgen_name("%s")
internal func %s(_ viewportPtr: Int64, _ handle: Int64%s) -> %s
''' % (a.c_fn_name, a.c_fn_name, swift_idx_params(a), swift_bridge_ret(a)))
  return '\n'.join(sb)


def render_swift_node(accessors, proto_enums=None):
  """Emits the typed accessors on the Swift UpbNode struct."""
  sn = [_SWIFT_NODE_HEADER]
  for a in accessors:
    if a.kind == 'has':
      stem = camel(a.path)
      prop = 'has' + stem[0].upper() + stem[1:]
    elif a.kind == 'map_key':
      prop = camel(a.path) + 'Key'
    else:
      prop = camel(a.path) + ('Count' if a.kind == 'len' else '')
    sprop = '`' + prop + '`' if prop in _SWIFT_KEYWORDS else prop
    params = swift_idx_params(a)
    args = swift_idx_args(a)

    if a.kind == 'map':
      sn.append('''  @inline(__always)
  public func %s(vp: Int64%s, key: String) -> String {
    var key = key
    return key.withUTF8 { keyBuf in
      upbReadString { outBuf, bufCap in
        %s(vp, handle%s, keyBuf.baseAddress, keyBuf.count, outBuf, bufCap)
      }
    }
  }
''' % (sprop, params, a.c_fn_name, args))
    elif a.kind in ('string', 'map_key'):
      sn.append("""  @inline(__always)
  public func %s(vp: Int64%s) -> String {
    return upbReadString { outBuf, bufCap in %s(vp, handle%s, outBuf, bufCap) }
  }
""" % (sprop, params, a.c_fn_name, args))
    elif a.kind == 'bytes':
      sn.append("""  @inline(__always)
  public func %s(vp: Int64%s) -> Data? {
    return upbReadData { outBuf, bufCap in %s(vp, handle%s, outBuf, bufCap) }
  }
""" % (sprop, params, a.c_fn_name, args))
    elif a.kind == 'has' or (a.kind == 'scalar' and a.ftype == 'bool'):
      sn.append('''  @inline(__always)
  public func %s(vp: Int64%s) -> Bool {
    return %s(vp, handle%s) != 0
  }
''' % (sprop, params, a.c_fn_name, args))
    else:
      sn.append('''  @inline(__always)
  public func %s(vp: Int64%s) -> %s {
    return %s(vp, handle%s)
  }
''' % (sprop, params, swift_ret(a), a.c_fn_name, args))

  # Iteration helpers, mirroring the Kotlin ones: no array is built, the body
  # just receives an index to pass back into the element accessors.
  for a in accessors:
    if a.kind != 'len':
      continue
    stem = camel(a.path)
    helper = 'forEach' + stem[0].upper() + stem[1:]
    count_prop = camel(a.path) + 'Count'
    if count_prop in _SWIFT_KEYWORDS:
      count_prop = '`' + count_prop + '`'
    sn.append('''  @inline(__always)
  public func %s(vp: Int64%s, _ body: (Int32) -> Void) {
    let n = %s(vp: vp%s)
    if n <= 0 { return }
    for i in 0..<n { body(i) }
  }
''' % (helper, swift_idx_params(a), count_prop, swift_idx_args(a)))
  sn.append('}\n')
  if proto_enums:
    sn.append(_render_swift_css_keywords(css_keyword_enums(proto_enums)))
    sn.append('')
  return '\n'.join(sn)


def verify_symbol_parity(c_rust_text, swift_bridge_text):
  """Fails if the Rust C ABI and Swift declarations describe different symbols.

  A `@_silgen_name` declaration is an unresolved external reference: Swift
  emits the call and defers resolution to final link. `swift_library` only
  compiles, so a name that exists on one side and not the other is invisible
  to every build in the tree and only surfaces as an undefined symbol when an
  actual app or test binary is linked.

  Both sides are emitted here from one `Accessor` list, so comparing the
  rendered text closes that gap at codegen time: combined with the genrule
  diffing the checked-in files against this output, it proves the shipped
  files are link-consistent without needing a linking target in CI.

  Args:
    c_rust_text: Rendered contents of c_node_accessors.rs.
    swift_bridge_text: Rendered contents of UpbNodeBridge.swift.

  Raises:
    ValueError: If either side declares a symbol the other does not.
  """
  rust_syms = set(re.findall(r'extern "C" fn (\w+)', c_rust_text))
  swift_syms = set(re.findall(r'@_silgen_name\("([^"]+)"\)', swift_bridge_text))

  missing_in_rust = sorted(swift_syms - rust_syms)
  missing_in_swift = sorted(rust_syms - swift_syms)
  if missing_in_rust or missing_in_swift:
    raise ValueError(
        'C ABI and Swift symbol sets diverged, which would be an undefined '
        'symbol at link time.\n'
        '  Declared in Swift, not defined in Rust: %s\n'
        '  Defined in Rust, not declared in Swift: %s' %
        (missing_in_rust or 'none', missing_in_swift or 'none'))
  return len(rust_syms)


def verify_handwritten_symbol_parity(rust_texts, swift_text):
  """Fails if the *hand-written* C ABI and its Swift declarations diverge.

  `verify_symbol_parity` only covers what this generator emits. The tree
  navigation ABI in `c_node_tree.rs` and the entity arena entry points in
  `entity_arena.rs` are written by hand, with matching `@_silgen_name`
  declarations in `UpbTree.swift`, and nothing checked that those two sets
  agreed.

  That gap has the same failure mode as the generated one, and it is worse
  because it is silent in both directions: a Rust symbol with no Swift
  declaration is simply never callable, and a Swift declaration with no Rust
  definition is an undefined symbol that only appears when a test or app binary
  is finally linked.

  Args:
    rust_texts: Contents of every Rust file defining hand-written C ABI symbols.
    swift_text: Contents of UpbTree.swift.

  Returns:
    The number of hand-written symbols verified.

  Raises:
    ValueError: If either side declares a symbol the other does not.
  """
  rust_syms = set()
  for text in rust_texts:
    rust_syms |= set(re.findall(r'extern "C" fn (\w+)', text))
  swift_syms = set(re.findall(r'@_silgen_name\("([^"]+)"\)', swift_text))

  missing_in_rust = sorted(swift_syms - rust_syms)
  missing_in_swift = sorted(rust_syms - swift_syms)
  if missing_in_rust or missing_in_swift:
    raise ValueError(
        'Hand-written C ABI and Swift symbol sets diverged.\n'
        '  Declared in UpbTree.swift, not defined in Rust '
        '(undefined symbol at link time): %s\n'
        '  Defined in Rust, not declared in UpbTree.swift '
        '(unreachable from Swift): %s' %
        (missing_in_rust or 'none', missing_in_swift or 'none'))
  return len(rust_syms)


def _screaming(camel):
  """`InputType` -> `INPUT_TYPE`, the prefix protoc strips from value names."""
  return re.sub(r'(?<!^)(?=[A-Z])', '_', camel).upper()


def _lower_camel(screaming):
  """`DATE_TIME` -> `dateTime`, matching how the Swift mirrors name their cases."""
  head, *rest = screaming.lower().split('_')
  return head + ''.join(part.capitalize() for part in rest)


def verify_proto_enum_mirrors(proto_text, swift_text):
  """Fails if a hand-mirrored Swift enum drifts from the proto enum it mirrors.

  `UpbTreeControls.swift` mirrors a handful of `layout.proto` enums by hand
  rather than decoding through generated SwiftProtobuf types, which is how
  Android stays drift-proof (`InputType.forNumber(n)`). A hand mirror can go
  stale in two ways, and both are silent: a case added to the proto is simply
  never recognised by iOS, and a renumbered case makes the client read a
  *different* value than the one the compiler authored.

  Any `public enum <Name>: Int32` in the Swift file is treated as a claim
  to mirror `enum <Name>` in the proto, and is checked exhaustively in both
  directions.

  Args:
    proto_text: Full contents of layout.proto.
    swift_text: Contents of UpbTreeControls.swift.

  Returns:
    The number of mirrored enums verified.

  Raises:
    ValueError: If a mirror is missing cases, has extra cases, disagrees on a
      wire number, or names a proto enum that does not exist.
  """
  proto_text = re.sub(r'//[^\n]*', '', proto_text)
  proto_enums = {}
  for name, body in re.findall(r'\benum\s+(\w+)\s*\{(.*?)\}', proto_text, re.S):
    prefix = _screaming(name) + '_'
    values = {}
    for value_name, number in re.findall(r'(\w+)\s*=\s*(\d+)\s*;', body):
      if not value_name.startswith(prefix):
        continue
      values[_lower_camel(value_name[len(prefix):])] = int(number)
    proto_enums[name] = values

  mirrors = re.findall(
      r'public enum (\w+):\s*Int32\s*\{(.*?)\n\}', swift_text, re.S
  )
  if not mirrors:
    raise ValueError(
        'No `public enum <Name>: Int32` mirrors found in the Swift '
        'source. Either the file moved or the mirrors were renamed; this '
        'check would otherwise pass vacuously.'
    )

  for name, body in mirrors:
    if name not in proto_enums:
      raise ValueError(
          'Swift enum `%s` claims to mirror proto `enum %s`, which does '
          'not exist in layout.proto.' % (name, name)
      )
    expected = proto_enums[name]
    actual = {
        case_name: int(number)
        for case_name, number in re.findall(r'case `?(\w+)`? = (\d+)', body)
    }
    if actual != expected:
      missing = sorted(set(expected) - set(actual))
      extra = sorted(set(actual) - set(expected))
      renumbered = sorted(
          '%s (proto %d, Swift %d)' % (k, expected[k], actual[k])
          for k in set(expected) & set(actual) if expected[k] != actual[k])
      raise ValueError(
          'Swift enum `%s` has drifted from proto `enum %s`.\n'
          '  In proto, missing from Swift: %s\n'
          '  In Swift, not in proto: %s\n'
          '  Wire number mismatch: %s'
          % (
              name,
              name,
              missing or 'none',
              extra or 'none',
              renumbered or 'none',
          )
      )
  return len(mirrors)


def main():
  parser = argparse.ArgumentParser(description=__doc__)
  parser.add_argument('--proto', required=True)
  parser.add_argument('--rust_out')
  parser.add_argument('--rust_c_out')
  parser.add_argument(
      '--rust_shallow_copy_out',
      help='Rust `copy_node_shallow` helper (every UINode field but children).')
  parser.add_argument('--kotlin_bridge_out')
  parser.add_argument('--kotlin_node_out')
  parser.add_argument('--swift_bridge_out')
  parser.add_argument('--swift_node_out')
  parser.add_argument('--dart_bridge_out')
  parser.add_argument('--dart_node_out')
  parser.add_argument(
      '--handwritten_rust',
      action='append',
      help='Rust source defining hand-written `extern "C"` symbols. Repeatable.')
  parser.add_argument(
      '--handwritten_swift',
      help='Swift source declaring the matching `@_silgen_name` symbols.')
  parser.add_argument(
      '--handwritten_dart',
      action='append',
      help='Dart source declaring hand-written `@Native` symbols. Repeatable.',
  )
  parser.add_argument(
      '--swift_enum_mirrors',
      help='Swift source hand-mirroring proto enums (UpbTreeControls.swift).',
  )
  args = parser.parse_args()

  if not any([
      args.rust_out,
      args.rust_c_out,
      args.rust_shallow_copy_out,
      args.kotlin_bridge_out,
      args.kotlin_node_out,
      args.swift_bridge_out,
      args.swift_node_out,
      args.dart_bridge_out,
      args.dart_node_out,
  ]):
    print('error: nothing to do; pass at least one --*_out', file=sys.stderr)
    return 1

  with open(args.proto, encoding='utf-8') as f:
    proto_text = f.read()
  messages, enums, reserved = parse_proto(proto_text)

  if 'UINode' not in messages:
    print('error: UINode not found in %s' % args.proto, file=sys.stderr)
    return 1

  # Prove the parser saw every field before generating anything from it.
  check_coverage(messages, reserved, 'UINode')

  accessors = collect(messages, enums, 'UINode', [], [], 0, [], {'UINode'})

  # Deduplicate by JNI name; distinct paths can collapse to the same camelCase.
  by_name = {}
  for a in accessors:
    by_name.setdefault(a.jni_name, a)
  accessors = sorted(by_name.values(), key=lambda a: a.jni_name)

  # Rendered unconditionally, even when not being written out: these two are
  # the pair whose symbol names have to agree, and verifying them only when
  # both happen to be requested would let a divergence through.
  c_rust_text = render_c_rust(accessors)
  swift_bridge_text = render_swift_bridge(accessors)
  linked_syms = verify_symbol_parity(c_rust_text, swift_bridge_text)

  if args.rust_out:
    with open(args.rust_out, 'w', encoding='utf-8') as f:
      f.write(render_rust(accessors))

  if args.rust_c_out:
    with open(args.rust_c_out, 'w', encoding='utf-8') as f:
      f.write(c_rust_text)

  if args.rust_shallow_copy_out:
    with open(args.rust_shallow_copy_out, 'w', encoding='utf-8') as f:
      f.write(render_rust_shallow_copy(messages, enums))

  if args.kotlin_bridge_out:
    with open(args.kotlin_bridge_out, 'w', encoding='utf-8') as f:
      f.write(render_kotlin_bridge(accessors))

  if args.kotlin_node_out:
    with open(args.kotlin_node_out, 'w', encoding='utf-8') as f:
      f.write(render_kotlin_node(accessors, parse_proto_enums(proto_text)))

  if args.swift_bridge_out:
    with open(args.swift_bridge_out, 'w', encoding='utf-8') as f:
      f.write(swift_bridge_text)

  if args.swift_node_out:
    with open(args.swift_node_out, 'w', encoding='utf-8') as f:
      f.write(render_swift_node(accessors, parse_proto_enums(proto_text)))

  if args.dart_bridge_out or args.dart_node_out or args.handwritten_dart:
    _dart_gen_path = os.path.join(
        os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
        'client',
        'flutter',
        'tools',
        'gen_dart_accessors.py',
    )
    _spec = importlib.util.spec_from_file_location(
        'gen_dart_accessors', _dart_gen_path
    )
    if _spec is None or _spec.loader is None:
      raise RuntimeError('Unable to load %s' % _dart_gen_path)
    _dart_gen = importlib.util.module_from_spec(_spec)
    _spec.loader.exec_module(_dart_gen)
    _dart_gen.generate_dart_outputs(
        accessors=accessors,
        c_rust_text=c_rust_text,
        proto_text=proto_text,
        parse_proto_enums_fn=parse_proto_enums,
        css_keyword_enums_fn=css_keyword_enums,
        dart_bridge_out=args.dart_bridge_out,
        dart_node_out=args.dart_node_out,
        handwritten_rust_paths=args.handwritten_rust,
        handwritten_dart_paths=args.handwritten_dart,
    )

  print(
      'Generated %d accessors '
      '(%d string / %d keyed / %d presence / %d primitive)'
      % (
          len(accessors),
          sum(1 for a in accessors if a.kind in ('string', 'map_key')),
          sum(1 for a in accessors if a.kind == 'map'),
          sum(1 for a in accessors if a.kind == 'has'),
          sum(
              1
              for a in accessors
              if a.kind not in ('string', 'map', 'map_key', 'has')
          ),
      )
  )
  print('Verified %d C ABI symbols match their Swift declarations' %
        linked_syms)

  # The hand-written ABI is a separate set with the same failure mode, so it is
  # checked separately and only when the caller supplies the files.
  if args.handwritten_swift and args.handwritten_rust:
    rust_texts = []
    for path in args.handwritten_rust:
      with open(path, encoding='utf-8') as f:
        rust_texts.append(f.read())
    with open(args.handwritten_swift, encoding='utf-8') as f:
      swift_text = f.read()
    handwritten_syms = verify_handwritten_symbol_parity(rust_texts, swift_text)
    print('Verified %d hand-written C ABI symbols match their Swift '
          'declarations' % handwritten_syms)

  # The Swift enum mirrors are a third, independent way for the client to fall
  # out of step with the schema, so they get their own check rather than being
  # folded into either of the two above.
  if args.swift_enum_mirrors:
    with open(args.swift_enum_mirrors, encoding='utf-8') as f:
      mirror_text = f.read()
    mirrored = verify_proto_enum_mirrors(proto_text, mirror_text)
    print('Verified %d Swift enum mirrors match their proto definitions' %
          mirrored)
  return 0


if __name__ == '__main__':
  sys.exit(main())
