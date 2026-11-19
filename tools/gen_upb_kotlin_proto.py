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

"""Generates pure-Kotlin protocol message builders and wire codecs from .proto files.

Replaces `java_lite_proto_library` (`com.google.protobuf.GeneratedMessageLite`)
for the Kotlin compiler (`compilers/compose`) and Android host/device test
suites
with a zero-dependency, deterministic wire-format implementation generated
directly from `protocol/layout.proto` and
`protocol/google/api/expr/v1alpha1/syntax.proto`.
"""

import argparse
import dataclasses
import re
from typing import Dict, List, Optional, Set, Tuple


_SCALAR_TYPES: Dict[str, Tuple[str, str, int]] = {
    'int32': ('Int', '0', 0),
    'uint32': ('Int', '0', 0),
    'sint32': ('Int', '0', 0),
    'int64': ('Long', '0L', 0),
    'uint64': ('Long', '0L', 0),
    'sint64': ('Long', '0L', 0),
    'bool': ('Boolean', 'false', 0),
    'float': ('Float', '0f', 5),
    'double': ('Double', '0.0', 1),
    'string': ('String', '""', 2),
    'bytes': (
        'com.google.aetherux.protocol.UpbByteString',
        'com.google.aetherux.protocol.UpbByteString.EMPTY',
        2,
    ),
}

_SKIP_DEPRECATED_TYPES = frozenset({
    'google.protobuf.Duration',
    'google.protobuf.Timestamp',
})


@dataclasses.dataclass
class EnumDef:
  name: str
  values: List[Tuple[str, int]] = dataclasses.field(default_factory=list)


@dataclasses.dataclass
class FieldDef:
  label: str  # '', 'optional', 'repeated', 'oneof', 'map'
  ftype: str  # proto type (or value type for map)
  name: str
  number: int
  key_type: str = ''  # only for map<K, V>
  oneof_name: str = ''  # only for fields inside a oneof


@dataclasses.dataclass
class OneofDef:
  name: str
  fields: List[FieldDef] = dataclasses.field(default_factory=list)


@dataclasses.dataclass
class MessageDef:
  name: str
  fields: List[FieldDef] = dataclasses.field(default_factory=list)
  oneofs: List[OneofDef] = dataclasses.field(default_factory=list)
  nested_enums: List[EnumDef] = dataclasses.field(default_factory=list)
  nested_messages: List['MessageDef'] = dataclasses.field(default_factory=list)


@dataclasses.dataclass
class ProtoFile:
  package: str
  java_package: str
  enums: List[EnumDef] = dataclasses.field(default_factory=list)
  messages: List[MessageDef] = dataclasses.field(default_factory=list)


def proto_camel(name: str, cap_first: bool = False) -> str:
  """Converts a snake_case proto identifier to protoc-compatible CamelCase."""
  out: List[str] = []
  cap_next = cap_first
  for ch in name:
    if ch == '_':
      cap_next = True
    elif '0' <= ch <= '9':
      out.append(ch)
      cap_next = True
    elif 'a' <= ch <= 'z':
      out.append(ch.upper() if cap_next else ch)
      cap_next = False
    elif 'A' <= ch <= 'Z':
      out.append(ch)
      cap_next = False
    else:
      out.append(ch)
      cap_next = True
  return ''.join(out)


def parse_proto_file(text: str) -> ProtoFile:
  """Parses a proto3 file into messages, enums, and oneofs."""
  text = re.sub(r'//[^\n]*', '', text)
  text = re.sub(r'/\*.*?\*/', '', text, flags=re.S)

  pkg_m = re.search(r'^\s*package\s+([\w.]+)\s*;', text, flags=re.M)
  java_pkg_m = re.search(
      r'^\s*option\s+java_package\s*=\s*"([^"]+)"\s*;', text, flags=re.M
  )
  proto_file = ProtoFile(
      package=pkg_m.group(1) if pkg_m else '',
      java_package=java_pkg_m.group(1) if java_pkg_m else '',
  )

  empty_msg_re = re.compile(r'^message\s+(\w+)\s*\{\s*\}\s*;?$')
  open_re = re.compile(r'^(message|enum|oneof)\s+(\w+)\s*\{$')
  enum_val_re = re.compile(r'^(\w+)\s*=\s*(-?\d+)\s*(?:\[[^\]]*\])?;$')
  map_re = re.compile(
      r'^map\s*<\s*([\w.]+)\s*,\s*([\w.]+)\s*>\s+(\w+)\s*=\s*(\d+)\s*(?:\[[^\]]*\])?;$'
  )
  field_re = re.compile(
      r'^(?:(optional|repeated)\s+)?([\w.]+)\s+(\w+)\s*=\s*(\d+)\s*(?:\[[^\]]*\])?;$'
  )
  skip_re = re.compile(r'^(syntax|package|import|option|reserved)\b')

  msg_stack: List[MessageDef] = []
  enum_stack: List[EnumDef] = []
  oneof_stack: List[OneofDef] = []
  kind_stack: List[str] = []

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

    em = empty_msg_re.match(line)
    if em:
      new_msg = MessageDef(name=em.group(1))
      if msg_stack:
        msg_stack[-1].nested_messages.append(new_msg)
      else:
        proto_file.messages.append(new_msg)
      continue

    m = open_re.match(line)
    if m:
      kind, name = m.group(1), m.group(2)
      kind_stack.append(kind)
      if kind == 'message':
        new_msg = MessageDef(name=name)
        if msg_stack:
          msg_stack[-1].nested_messages.append(new_msg)
        else:
          proto_file.messages.append(new_msg)
        msg_stack.append(new_msg)
      elif kind == 'enum':
        new_enum = EnumDef(name=name)
        if msg_stack:
          msg_stack[-1].nested_enums.append(new_enum)
        else:
          proto_file.enums.append(new_enum)
        enum_stack.append(new_enum)
      elif kind == 'oneof':
        new_oneof = OneofDef(name=name)
        msg_stack[-1].oneofs.append(new_oneof)
        oneof_stack.append(new_oneof)
      continue

    if line in ('}', '};'):
      kind = kind_stack.pop()
      if kind == 'message':
        msg_stack.pop()
      elif kind == 'enum':
        enum_stack.pop()
      elif kind == 'oneof':
        oneof_stack.pop()
      continue

    if not kind_stack:
      continue

    if kind_stack[-1] == 'enum':
      if skip_re.match(line):
        continue
      vm = enum_val_re.match(line)
      if vm:
        enum_stack[-1].values.append((vm.group(1), int(vm.group(2))))
      continue

    if skip_re.match(line):
      continue

    current_msg = msg_stack[-1]
    mm = map_re.match(line)
    if mm:
      current_msg.fields.append(
          FieldDef(
              label='map',
              key_type=mm.group(1),
              ftype=mm.group(2),
              name=mm.group(3),
              number=int(mm.group(4)),
          )
      )
      continue

    fm = field_re.match(line)
    if fm:
      ftype = fm.group(2)
      if ftype in _SKIP_DEPRECATED_TYPES:
        continue
      in_oneof = kind_stack[-1] == 'oneof'
      label = fm.group(1) or ('oneof' if in_oneof else '')
      oneof_name = oneof_stack[-1].name if in_oneof else ''
      fdef = FieldDef(
          label=label,
          ftype=ftype,
          name=fm.group(3),
          number=int(fm.group(4)),
          oneof_name=oneof_name,
      )
      current_msg.fields.append(fdef)
      if in_oneof:
        oneof_stack[-1].fields.append(fdef)
      continue

    raise ValueError(f'Unrecognized line in {current_msg.name}: {line!r}')

  return proto_file


class TypeResolver:
  """Resolves proto field types to Kotlin types and categories."""

  def __init__(self, proto_file: ProtoFile):
    self.proto_file = proto_file
    self.top_enums: Dict[str, EnumDef] = {e.name: e for e in proto_file.enums}
    self.top_messages: Dict[str, MessageDef] = {
        m.name: m for m in proto_file.messages
    }
    self.scoped_enums: Dict[Tuple[str, ...], Dict[str, EnumDef]] = {}
    self.scoped_messages: Dict[Tuple[str, ...], Dict[str, MessageDef]] = {}
    for m in proto_file.messages:
      self._index_message((m.name,), m)

  def _index_message(self, scope: Tuple[str, ...], msg: MessageDef) -> None:
    self.scoped_enums[scope] = {e.name: e for e in msg.nested_enums}
    self.scoped_messages[scope] = {m.name: m for m in msg.nested_messages}
    for nm in msg.nested_messages:
      self._index_message(scope + (nm.name,), nm)

  def resolve(
      self, ftype: str, scope: Tuple[str, ...]
  ) -> Tuple[str, str, Optional[EnumDef]]:
    """Returns (kind, kotlin_type, enum_def) where kind is 'scalar'|'enum'|'message'."""
    if ftype in _SCALAR_TYPES:
      return ('scalar', _SCALAR_TYPES[ftype][0], None)
    if ftype == 'protobuf.NullValue' or ftype == 'google.protobuf.NullValue':
      null_enum = EnumDef(name='NullValue', values=[('NULL_VALUE', 0)])
      return ('enum', 'com.google.api.expr.v1alpha1.NullValue', null_enum)
    if ftype == 'google.api.expr.v1alpha1.Expr':
      return ('message', 'com.google.api.expr.v1alpha1.Expr', None)

    for i in range(len(scope), 0, -1):
      prefix = scope[:i]
      if ftype in self.scoped_enums.get(prefix, {}):
        edef = self.scoped_enums[prefix][ftype]
        return ('enum', '.'.join(prefix) + '.' + edef.name, edef)
      if ftype in self.scoped_messages.get(prefix, {}):
        mdef = self.scoped_messages[prefix][ftype]
        return ('message', '.'.join(prefix) + '.' + mdef.name, None)

    if ftype in self.top_enums:
      edef = self.top_enums[ftype]
      return ('enum', edef.name, edef)
    if ftype in self.top_messages:
      return ('message', ftype, None)

    raise ValueError(f'Cannot resolve type {ftype!r} in scope {scope}')


def render_enum(edef: EnumDef, indent: str = '') -> List[str]:
  """Renders a Kotlin enum class with protoc-compatible companion helpers."""
  lines = [
      f'{indent}enum class {edef.name}(',
      f'{indent}  @get:JvmName("_prop_number") val number: Int,',
      f'{indent}) {{',
  ]
  for vname, vnum in edef.values:
    lines.append(f'{indent}  {vname}({vnum}),')
  lines.append(f'{indent}  UNRECOGNIZED(-1);')
  lines.append('')
  lines.append(f'{indent}  fun getNumber(): Int = number')
  lines.append('')
  lines.append(f'{indent}  companion object {{')
  for vname, vnum in edef.values:
    lines.append(f'{indent}    const val {vname}_VALUE: Int = {vnum}')
  lines.append('')
  lines.append(f'{indent}    @JvmStatic')
  lines.append(f'{indent}    fun forNumber(value: Int): {edef.name}? =')
  lines.append(f'{indent}      when (value) {{')
  seen: Set[int] = set()
  for vname, vnum in edef.values:
    if vnum in seen:
      continue
    seen.add(vnum)
    lines.append(f'{indent}        {vnum} -> {vname}')
  lines.append(f'{indent}        else -> null')
  lines.append(f'{indent}      }}')
  lines.append('')
  lines.append(f'{indent}    @JvmStatic')
  lines.append(
      f'{indent}    fun valueOf(value: Int): {edef.name}? = forNumber(value)'
  )
  lines.append(f'{indent}  }}')
  lines.append(f'{indent}}}')
  return lines


def _scalar_write_expr(ftype: str, val_expr: str) -> str:
  """Returns the Kotlin expression to write a scalar value to `w`."""
  if ftype == 'int32':
    return f'w.writeInt32({val_expr})'
  if ftype == 'uint32':
    return f'w.writeUInt32({val_expr})'
  if ftype == 'sint32':
    return f'w.writeSInt32({val_expr})'
  if ftype == 'int64':
    return f'w.writeInt64({val_expr})'
  if ftype == 'uint64':
    return f'w.writeUInt64({val_expr})'
  if ftype == 'sint64':
    return f'w.writeSInt64({val_expr})'
  if ftype == 'bool':
    return f'w.writeBool({val_expr})'
  if ftype == 'float':
    return f'w.writeFloat({val_expr})'
  if ftype == 'double':
    return f'w.writeDouble({val_expr})'
  if ftype == 'string':
    return f'w.writeString({val_expr})'
  if ftype == 'bytes':
    return f'w.writeBytes({val_expr}.rawBytes())'
  raise ValueError(f'Unsupported scalar type: {ftype}')


def _scalar_read_expr(ftype: str, reader_var: str = 'r') -> str:
  """Returns the Kotlin expression to read a scalar value from `reader_var`."""
  if ftype == 'int32':
    return f'{reader_var}.readInt32()'
  if ftype == 'uint32':
    return f'{reader_var}.readUInt32()'
  if ftype == 'sint32':
    return f'{reader_var}.readSInt32()'
  if ftype == 'int64':
    return f'{reader_var}.readInt64()'
  if ftype == 'uint64':
    return f'{reader_var}.readUInt64()'
  if ftype == 'sint64':
    return f'{reader_var}.readSInt64()'
  if ftype == 'bool':
    return f'{reader_var}.readBool()'
  if ftype == 'float':
    return f'{reader_var}.readFloat()'
  if ftype == 'double':
    return f'{reader_var}.readDouble()'
  if ftype == 'string':
    return f'{reader_var}.readString()'
  if ftype == 'bytes':
    return f'com.google.aetherux.protocol.UpbByteString.wrap({reader_var}.readBytes())'
  raise ValueError(f'Unsupported scalar type: {ftype}')


def render_message(
    msg: MessageDef,
    scope: Tuple[str, ...],
    resolver: TypeResolver,
    indent: str = '',
) -> List[str]:
  """Renders a message class, nested types, Builder, and wire serializer/parser."""
  lines: List[str] = []
  ctor_params: List[str] = []

  for f in msg.fields:
    camel = proto_camel(f.name, cap_first=False)
    if f.label == 'map':
      _, k_kt, _ = resolver.resolve(f.key_type, scope)
      _, v_kt, _ = resolver.resolve(f.ftype, scope)
      ctor_params.append(
          f'{indent}  internal val _{camel}: Map<{k_kt}, {v_kt}> = emptyMap(),'
      )
    elif f.label == 'repeated':
      kind, kt_type, _ = resolver.resolve(f.ftype, scope)
      if kind == 'enum':
        ctor_params.append(
            f'{indent}  internal val _{camel}: List<Int> = emptyList(),'
        )
      else:
        ctor_params.append(
            f'{indent}  internal val _{camel}: List<{kt_type}> = emptyList(),'
        )
    else:
      kind, kt_type, _ = resolver.resolve(f.ftype, scope)
      explicit_presence = f.label in ('optional', 'oneof') or kind == 'message'
      if kind == 'enum':
        if explicit_presence:
          ctor_params.append(
              f'{indent}  internal val _{camel}: Int? = null,'
          )
        else:
          ctor_params.append(f'{indent}  internal val _{camel}: Int = 0,')
      elif explicit_presence:
        ctor_params.append(
            f'{indent}  internal val _{camel}: {kt_type}? = null,'
        )
      else:
        default_expr = _SCALAR_TYPES[f.ftype][1]
        ctor_params.append(
            f'{indent}  internal val _{camel}: {kt_type} = {default_expr},'
        )

  for o in msg.oneofs:
    ocamel = proto_camel(o.name, cap_first=False)
    opascal = proto_camel(o.name, cap_first=True)
    not_set = o.name.replace('_', '').upper() + '_NOT_SET'
    ctor_params.append(
        f'{indent}  @get:JvmName("_prop_{ocamel}Case") val {ocamel}Case:'
        f' {opascal}Case = {opascal}Case.{not_set},'
    )

  if ctor_params:
    lines.append(f'{indent}class {msg.name} internal constructor(')
    lines.extend(ctor_params)
    lines.append(f'{indent}) {{')
  else:
    lines.append(f'{indent}class {msg.name} internal constructor() {{')
  lines.append(f'{indent}  @Transient private var _cachedHashCode: Int = 0')
  lines.append('')

  # Nested enums
  for ne in msg.nested_enums:
    lines.extend(render_enum(ne, indent + '  '))
    lines.append('')

  # Oneof Case enums
  for o in msg.oneofs:
    ocamel = proto_camel(o.name, cap_first=False)
    opascal = proto_camel(o.name, cap_first=True)
    not_set = o.name.replace('_', '').upper() + '_NOT_SET'
    lines.append(f'{indent}  enum class {opascal}Case(val number: Int) {{')
    for ofield in o.fields:
      lines.append(f'{indent}    {ofield.name.upper()}({ofield.number}),')
    lines.append(f'{indent}    {not_set}(0);')
    lines.append('')
    lines.append(f'{indent}    companion object {{')
    lines.append(f'{indent}      @JvmStatic')
    lines.append(
        f'{indent}      fun forNumber(value: Int): {opascal}Case ='
    )
    lines.append(f'{indent}        when (value) {{')
    for ofield in o.fields:
      lines.append(
          f'{indent}          {ofield.number} -> {ofield.name.upper()}'
      )
    lines.append(f'{indent}          else -> {not_set}')
    lines.append(f'{indent}        }}')
    lines.append(f'{indent}    }}')
    lines.append(f'{indent}  }}')
    lines.append('')
    lines.append(
        f'{indent}  fun get{opascal}Case(): {opascal}Case = {ocamel}Case'
    )
    lines.append('')

  # Nested messages
  for nm in msg.nested_messages:
    lines.extend(
        render_message(nm, scope + (nm.name,), resolver, indent + '  ')
    )
    lines.append('')

  # Message properties & getters
  for f in msg.fields:
    camel = proto_camel(f.name, cap_first=False)
    pascal = proto_camel(f.name, cap_first=True)
    if f.label == 'map':
      _, k_kt, _ = resolver.resolve(f.key_type, scope)
      _, v_kt, _ = resolver.resolve(f.ftype, scope)
      lines.append(
          f'{indent}  @get:JvmName("_prop_{camel}Map") val {camel}Map:'
          f' Map<{k_kt}, {v_kt}> get() = _{camel}'
      )
      lines.append(
          f'{indent}  fun get{pascal}Map(): Map<{k_kt}, {v_kt}> = _{camel}'
      )
      lines.append(
          f'{indent}  @get:JvmName("_prop_{camel}Count") val {camel}Count: Int'
          f' get() = _{camel}.size'
      )
      lines.append(f'{indent}  fun get{pascal}Count(): Int = _{camel}.size')
      lines.append(
          f'{indent}  fun contains{pascal}(key: {k_kt}): Boolean ='
          f' _{camel}.containsKey(key)'
      )
      lines.append(
          f'{indent}  fun get{pascal}OrDefault(key: {k_kt}, defaultValue:'
          f' {v_kt}): {v_kt} = _{camel}[key] ?: defaultValue'
      )
      lines.append(
          f'{indent}  fun get{pascal}OrThrow(key: {k_kt}): {v_kt} ='
          f' _{camel}[key] ?: throw IllegalArgumentException("Missing key:'
          ' $key")'
      )
    elif f.label == 'repeated':
      kind, kt_type, edef = resolver.resolve(f.ftype, scope)
      if kind == 'enum':
        assert edef is not None
        lines.append(
            f'{indent}  @get:JvmName("_prop_{camel}List") val {camel}List:'
            f' List<{kt_type}> get() = _{camel}.map {{'
            f' {kt_type}.forNumber(it) ?: {kt_type}.UNRECOGNIZED }}'
        )
        lines.append(
            f'{indent}  fun get{pascal}List(): List<{kt_type}> = {camel}List'
        )
        lines.append(
            f'{indent}  @get:JvmName("_prop_{camel}ValueList") val'
            f' {camel}ValueList: List<Int> get() = _{camel}'
        )
        lines.append(
            f'{indent}  fun get{pascal}ValueList(): List<Int> = _{camel}'
        )
        lines.append(
            f'{indent}  @get:JvmName("_prop_{camel}Count") val {camel}Count:'
            f' Int get() = _{camel}.size'
        )
        lines.append(f'{indent}  fun get{pascal}Count(): Int = _{camel}.size')
        lines.append(
            f'{indent}  fun get{pascal}(index: Int): {kt_type} ='
            f' {kt_type}.forNumber(_{camel}[index]) ?: {kt_type}.UNRECOGNIZED'
        )
        lines.append(
            f'{indent}  fun get{pascal}Value(index: Int): Int ='
            f' _{camel}[index]'
        )
      else:
        lines.append(
            f'{indent}  @get:JvmName("_prop_{camel}List") val {camel}List:'
            f' List<{kt_type}> get() = _{camel}'
        )
        lines.append(
            f'{indent}  fun get{pascal}List(): List<{kt_type}> = _{camel}'
        )
        lines.append(
            f'{indent}  @get:JvmName("_prop_{camel}Count") val {camel}Count:'
            f' Int get() = _{camel}.size'
        )
        lines.append(f'{indent}  fun get{pascal}Count(): Int = _{camel}.size')
        lines.append(
            f'{indent}  fun get{pascal}(index: Int): {kt_type} ='
            f' _{camel}[index]'
        )
    else:
      kind, kt_type, edef = resolver.resolve(f.ftype, scope)
      explicit_presence = f.label in ('optional', 'oneof') or kind == 'message'
      if kind == 'enum':
        assert edef is not None
        val_access = f'(_{camel} ?: 0)' if explicit_presence else f'_{camel}'
        lines.append(
            f'{indent}  @get:JvmName("_prop_{camel}") val {camel}: {kt_type}'
            f' get() = {kt_type}.forNumber({val_access}) ?:'
            f' {kt_type}.UNRECOGNIZED'
        )
        lines.append(f'{indent}  fun get{pascal}(): {kt_type} = {camel}')
        lines.append(
            f'{indent}  @get:JvmName("_prop_{camel}Value") val {camel}Value:'
            f' Int get() = {val_access}'
        )
        lines.append(
            f'{indent}  fun get{pascal}Value(): Int = {val_access}'
        )
        if f.oneof_name:
          ocamel = proto_camel(f.oneof_name, cap_first=False)
          opascal = proto_camel(f.oneof_name, cap_first=True)
          lines.append(
              f'{indent}  fun has{pascal}(): Boolean = {ocamel}Case =='
              f' {opascal}Case.{f.name.upper()}'
          )
        elif explicit_presence:
          lines.append(
              f'{indent}  fun has{pascal}(): Boolean = _{camel} != null'
          )
        else:
          lines.append(
              f'{indent}  fun has{pascal}(): Boolean = _{camel} != 0'
          )
      elif kind == 'message':
        lines.append(
            f'{indent}  @get:JvmName("_prop_{camel}") val {camel}: {kt_type}'
            f' get() = _{camel} ?: {kt_type}.DEFAULT'
        )
        lines.append(f'{indent}  fun get{pascal}(): {kt_type} = {camel}')
        if f.oneof_name:
          ocamel = proto_camel(f.oneof_name, cap_first=False)
          opascal = proto_camel(f.oneof_name, cap_first=True)
          lines.append(
              f'{indent}  fun has{pascal}(): Boolean = {ocamel}Case =='
              f' {opascal}Case.{f.name.upper()} && _{camel} != null'
          )
        else:
          lines.append(
              f'{indent}  fun has{pascal}(): Boolean = _{camel} != null'
          )
      else:
        default_expr = _SCALAR_TYPES[f.ftype][1]
        val_access = (
            f'(_{camel} ?: {default_expr})'
            if explicit_presence
            else f'_{camel}'
        )
        lines.append(
            f'{indent}  @get:JvmName("_prop_{camel}") val {camel}: {kt_type}'
            f' get() = {val_access}'
        )
        lines.append(f'{indent}  fun get{pascal}(): {kt_type} = {val_access}')
        if f.oneof_name:
          ocamel = proto_camel(f.oneof_name, cap_first=False)
          opascal = proto_camel(f.oneof_name, cap_first=True)
          lines.append(
              f'{indent}  fun has{pascal}(): Boolean = {ocamel}Case =='
              f' {opascal}Case.{f.name.upper()}'
          )
        elif explicit_presence:
          lines.append(
              f'{indent}  fun has{pascal}(): Boolean = _{camel} != null'
          )
        else:
          lines.append(
              f'{indent}  fun has{pascal}(): Boolean = _{camel} !='
              f' {default_expr}'
          )

  # Serialization
  lines.append('')
  lines.append(
      f'{indent}  internal fun writeTo(w:'
      ' com.google.aetherux.protocol.UpbProtoWireWriter) {'
  )
  for f in sorted(msg.fields, key=lambda x: x.number):
    camel = proto_camel(f.name, cap_first=False)
    pascal = proto_camel(f.name, cap_first=True)
    if f.label == 'map':
      _, k_kt, _ = resolver.resolve(f.key_type, scope)
      v_kind, v_kt, _ = resolver.resolve(f.ftype, scope)
      k_default = _SCALAR_TYPES[f.key_type][1]
      k_wt = _SCALAR_TYPES[f.key_type][2]
      k_write = _scalar_write_expr(f.key_type, 'k').replace('w.', 'ew.')
      lines.append(f'{indent}    if (_{camel}.isNotEmpty()) {{')
      lines.append(
          f'{indent}      for ((k, v) in _{camel}.entries.sortedBy {{ it.key'
          ' }) {'
      )
      lines.append(
          f'{indent}        val ew ='
          ' com.google.aetherux.protocol.UpbProtoWireWriter(32)'
      )
      lines.append(
          f'{indent}        if (k != {k_default}) {{ ew.writeTag(1, {k_wt});'
          f' {k_write} }}'
      )
      if v_kind == 'message':
        lines.append(
            f'{indent}        ew.writeTag(2, 2); ew.writeBytes(v.toByteArray())'
        )
      elif v_kind == 'enum':
        lines.append(
            f'{indent}        if (v.number != 0) {{ ew.writeTag(2, 0);'
            ' ew.writeInt32(v.number) }'
        )
      else:
        v_default = _SCALAR_TYPES[f.ftype][1]
        v_wt = _SCALAR_TYPES[f.ftype][2]
        v_write = _scalar_write_expr(f.ftype, 'v').replace('w.', 'ew.')
        lines.append(
            f'{indent}        if (v != {v_default}) {{ ew.writeTag(2, {v_wt});'
            f' {v_write} }}'
        )
      lines.append(f'{indent}        w.writeTag({f.number}, 2)')
      lines.append(f'{indent}        w.writeBytes(ew.toByteArray())')
      lines.append(f'{indent}      }}')
      lines.append(f'{indent}    }}')
    elif f.label == 'repeated':
      kind, kt_type, _ = resolver.resolve(f.ftype, scope)
      if kind == 'message':
        lines.append(f'{indent}    for (elem in _{camel}) {{')
        lines.append(f'{indent}      w.writeTag({f.number}, 2)')
        lines.append(f'{indent}      w.writeBytes(elem.toByteArray())')
        lines.append(f'{indent}    }}')
      elif kind == 'enum':
        lines.append(f'{indent}    if (_{camel}.isNotEmpty()) {{')
        lines.append(
            f'{indent}      val pw ='
            f' com.google.aetherux.protocol.UpbProtoWireWriter(_{camel}.size'
            ' * 2)'
        )
        lines.append(
            f'{indent}      for (elem in _{camel}) pw.writeInt32(elem)'
        )
        lines.append(f'{indent}      w.writeTag({f.number}, 2)')
        lines.append(f'{indent}      w.writeBytes(pw.toByteArray())')
        lines.append(f'{indent}    }}')
      elif f.ftype in ('string', 'bytes'):
        w_expr = _scalar_write_expr(f.ftype, 'elem')
        lines.append(f'{indent}    for (elem in _{camel}) {{')
        lines.append(f'{indent}      w.writeTag({f.number}, 2)')
        lines.append(f'{indent}      {w_expr}')
        lines.append(f'{indent}    }}')
      else:
        w_expr = _scalar_write_expr(f.ftype, 'elem').replace('w.', 'pw.')
        lines.append(f'{indent}    if (_{camel}.isNotEmpty()) {{')
        lines.append(
            f'{indent}      val pw ='
            f' com.google.aetherux.protocol.UpbProtoWireWriter(_{camel}.size'
            ' * 4)'
        )
        lines.append(f'{indent}      for (elem in _{camel}) {w_expr}')
        lines.append(f'{indent}      w.writeTag({f.number}, 2)')
        lines.append(f'{indent}      w.writeBytes(pw.toByteArray())')
        lines.append(f'{indent}    }}')
    else:
      kind, kt_type, _ = resolver.resolve(f.ftype, scope)
      explicit_presence = f.label in ('optional', 'oneof') or kind == 'message'
      if kind == 'message':
        cond = f'has{pascal}()'
        lines.append(f'{indent}    if ({cond}) {{')
        lines.append(f'{indent}      w.writeTag({f.number}, 2)')
        lines.append(
            f'{indent}      w.writeBytes((_{camel} ?:'
            f' {kt_type}.DEFAULT).toByteArray())'
        )
        lines.append(f'{indent}    }}')
      elif kind == 'enum':
        cond = f'has{pascal}()' if explicit_presence else f'_{camel} != 0'
        val_expr = f'(_{camel} ?: 0)' if explicit_presence else f'_{camel}'
        lines.append(f'{indent}    if ({cond}) {{')
        lines.append(f'{indent}      w.writeTag({f.number}, 0)')
        lines.append(f'{indent}      w.writeInt32({val_expr})')
        lines.append(f'{indent}    }}')
      else:
        default_expr = _SCALAR_TYPES[f.ftype][1]
        wt = _SCALAR_TYPES[f.ftype][2]
        cond = (
            f'has{pascal}()'
            if explicit_presence
            else f'_{camel} != {default_expr}'
        )
        val_expr = (
            f'(_{camel} ?: {default_expr})'
            if explicit_presence
            else f'_{camel}'
        )
        w_expr = _scalar_write_expr(f.ftype, val_expr)
        lines.append(f'{indent}    if ({cond}) {{')
        lines.append(f'{indent}      w.writeTag({f.number}, {wt})')
        lines.append(f'{indent}      {w_expr}')
        lines.append(f'{indent}    }}')
  lines.append(f'{indent}  }}')
  lines.append('')
  lines.append(f'{indent}  fun toByteArray(): ByteArray {{')
  lines.append(
      f'{indent}    val w = com.google.aetherux.protocol.UpbProtoWireWriter(64)'
  )
  lines.append(f'{indent}    writeTo(w)')
  lines.append(f'{indent}    return w.toByteArray()')
  lines.append(f'{indent}  }}')
  lines.append('')
  lines.append(
      f'{indent}  fun toByteString():'
      ' com.google.aetherux.protocol.UpbByteString ='
      ' com.google.aetherux.protocol.UpbByteString.wrap(toByteArray())'
  )
  lines.append('')
  lines.append(
      f'{indent}  fun toBuilder(): Builder ='
      ' Builder().mergeFromProtoInternal(this)'
  )
  lines.append('')
  lines.append(f'{indent}  override fun equals(other: Any?): Boolean {{')
  lines.append(f'{indent}    if (this === other) return true')
  lines.append(f'{indent}    if (other !is {msg.name}) return false')
  lines.append(
      f'{indent}    if (_cachedHashCode != 0 && other._cachedHashCode != 0 &&'
      ' _cachedHashCode != other._cachedHashCode) return false'
  )
  for o in msg.oneofs:
    ocamel = proto_camel(o.name, cap_first=False)
    lines.append(
        f'{indent}    if ({ocamel}Case != other.{ocamel}Case) return false'
    )
  for f in msg.fields:
    camel = proto_camel(f.name, cap_first=False)
    if f.label not in ('map', 'repeated') and f.ftype in ('float', 'double'):
      explicit_presence = f.label in ('optional', 'oneof')
      if explicit_presence:
        lines.append(
            f'{indent}    if (_{camel}?.toRawBits() !='
            f' other._{camel}?.toRawBits()) return false'
        )
      else:
        lines.append(
            f'{indent}    if (_{camel}.toRawBits() !='
            f' other._{camel}.toRawBits()) return false'
        )
    else:
      lines.append(f'{indent}    if (_{camel} != other._{camel}) return false')
  lines.append(f'{indent}    return true')
  lines.append(f'{indent}  }}')
  lines.append('')
  lines.append(f'{indent}  override fun hashCode(): Int {{')
  lines.append(f'{indent}    var h = _cachedHashCode')
  lines.append(f'{indent}    if (h != 0) return h')
  lines.append(f'{indent}    h = 1')
  for o in msg.oneofs:
    ocamel = proto_camel(o.name, cap_first=False)
    lines.append(f'{indent}    h = 31 * h + {ocamel}Case.hashCode()')
  for f in msg.fields:
    camel = proto_camel(f.name, cap_first=False)
    if f.label in ('map', 'repeated'):
      lines.append(f'{indent}    h = 31 * h + _{camel}.hashCode()')
    else:
      kind, _, _ = resolver.resolve(f.ftype, scope)
      explicit_presence = f.label in ('optional', 'oneof') or kind == 'message'
      if f.ftype in ('float', 'double'):
        if explicit_presence:
          lines.append(
              f'{indent}    h = 31 * h + (_{camel}?.toRawBits()?.hashCode() ?:'
              ' 0)'
          )
        else:
          lines.append(
              f'{indent}    h = 31 * h + _{camel}.toRawBits().hashCode()'
          )
      elif explicit_presence:
        lines.append(f'{indent}    h = 31 * h + (_{camel}?.hashCode() ?: 0)')
      else:
        lines.append(f'{indent}    h = 31 * h + _{camel}.hashCode()')
  lines.append(f'{indent}    if (h == 0) h = 1')
  lines.append(f'{indent}    _cachedHashCode = h')
  lines.append(f'{indent}    return h')
  lines.append(f'{indent}  }}')
  lines.append('')
  lines.append(f'{indent}  override fun toString(): String {{')
  lines.append(f'{indent}    val sb = StringBuilder("{msg.name}(")')
  lines.append(f'{indent}    var first = true')
  for f in msg.fields:
    camel = proto_camel(f.name, cap_first=False)
    pascal = proto_camel(f.name, cap_first=True)
    if f.label in ('map', 'repeated'):
      lines.append(f'{indent}    if (_{camel}.isNotEmpty()) {{')
      lines.append(
          f'{indent}      if (!first) sb.append(", ") else first = false'
      )
      lines.append(f'{indent}      sb.append("{f.name}=").append(_{camel})')
      lines.append(f'{indent}    }}')
    elif f.ftype == 'string':
      lines.append(f'{indent}    if (has{pascal}()) {{')
      lines.append(
          f'{indent}      if (!first) sb.append(", ") else first = false'
      )
      lines.append(
          f'{indent}      sb.append("{f.name}=\\"").append({camel})'
          '.append("\\"")'
      )
      lines.append(f'{indent}    }}')
    else:
      lines.append(f'{indent}    if (has{pascal}()) {{')
      lines.append(
          f'{indent}      if (!first) sb.append(", ") else first = false'
      )
      lines.append(f'{indent}      sb.append("{f.name}=").append({camel})')
      lines.append(f'{indent}    }}')
  lines.append(f'{indent}    return sb.append(")").toString()')
  lines.append(f'{indent}  }}')

  # Builder class
  lines.append('')
  lines.append(f'{indent}  class Builder internal constructor() {{')
  for f in msg.fields:
    camel = proto_camel(f.name, cap_first=False)
    if f.label == 'map':
      _, k_kt, _ = resolver.resolve(f.key_type, scope)
      _, v_kt, _ = resolver.resolve(f.ftype, scope)
      lines.append(
          f'{indent}    private val _{camel}: MutableMap<{k_kt}, {v_kt}> ='
          ' LinkedHashMap()'
      )
    elif f.label == 'repeated':
      kind, kt_type, _ = resolver.resolve(f.ftype, scope)
      if kind == 'enum':
        lines.append(
            f'{indent}    private val _{camel}: MutableList<Int> = ArrayList()'
        )
      else:
        lines.append(
            f'{indent}    private val _{camel}: MutableList<{kt_type}> ='
            ' ArrayList()'
        )
    else:
      kind, kt_type, _ = resolver.resolve(f.ftype, scope)
      explicit_presence = f.label in ('optional', 'oneof') or kind == 'message'
      if kind == 'enum':
        if explicit_presence:
          lines.append(f'{indent}    private var _{camel}: Int? = null')
        else:
          lines.append(f'{indent}    private var _{camel}: Int = 0')
      elif explicit_presence:
        lines.append(f'{indent}    private var _{camel}: {kt_type}? = null')
      else:
        default_expr = _SCALAR_TYPES[f.ftype][1]
        lines.append(
            f'{indent}    private var _{camel}: {kt_type} = {default_expr}'
        )

  for o in msg.oneofs:
    ocamel = proto_camel(o.name, cap_first=False)
    opascal = proto_camel(o.name, cap_first=True)
    not_set = o.name.replace('_', '').upper() + '_NOT_SET'
    lines.append(
        f'{indent}    private var _{ocamel}Case: {opascal}Case ='
        f' {opascal}Case.{not_set}'
    )
    lines.append(
        f'{indent}    @get:JvmName("_prop_{ocamel}Case") val {ocamel}Case:'
        f' {opascal}Case get() = _{ocamel}Case'
    )
    lines.append(
        f'{indent}    fun get{opascal}Case(): {opascal}Case = _{ocamel}Case'
    )
    lines.append(f'{indent}    fun clear{opascal}(): Builder {{')
    for ofield in o.fields:
      ofcamel = proto_camel(ofield.name, cap_first=False)
      lines.append(f'{indent}      _{ofcamel} = null')
    lines.append(
        f'{indent}      _{ocamel}Case = {opascal}Case.{not_set}'
    )
    lines.append(f'{indent}      return this')
    lines.append(f'{indent}    }}')

  for f in msg.fields:
    camel = proto_camel(f.name, cap_first=False)
    pascal = proto_camel(f.name, cap_first=True)
    oneof_clear_stmts: List[str] = []
    if f.oneof_name:
      o = next(x for x in msg.oneofs if x.name == f.oneof_name)
      ocamel = proto_camel(o.name, cap_first=False)
      opascal = proto_camel(o.name, cap_first=True)
      for sibling in o.fields:
        if sibling.name != f.name:
          scamel = proto_camel(sibling.name, cap_first=False)
          oneof_clear_stmts.append(f'_{scamel} = null')
      oneof_clear_stmts.append(
          f'_{ocamel}Case = {opascal}Case.{f.name.upper()}'
      )

    if f.label == 'map':
      _, k_kt, _ = resolver.resolve(f.key_type, scope)
      v_kind, v_kt, _ = resolver.resolve(f.ftype, scope)
      lines.append(
          f'{indent}    @get:JvmName("_prop_{camel}Map") val {camel}Map:'
          f' Map<{k_kt}, {v_kt}> get() = _{camel}'
      )
      lines.append(
          f'{indent}    fun get{pascal}Map(): Map<{k_kt}, {v_kt}> = _{camel}'
      )
      lines.append(
          f'{indent}    @get:JvmName("_prop_{camel}Count") val {camel}Count:'
          f' Int get() = _{camel}.size'
      )
      lines.append(f'{indent}    fun get{pascal}Count(): Int = _{camel}.size')
      lines.append(
          f'{indent}    fun contains{pascal}(key: {k_kt}): Boolean ='
          f' _{camel}.containsKey(key)'
      )
      lines.append(
          f'{indent}    fun get{pascal}OrDefault(key: {k_kt}, defaultValue:'
          f' {v_kt}): {v_kt} = _{camel}[key] ?: defaultValue'
      )
      lines.append(
          f'{indent}    fun get{pascal}OrThrow(key: {k_kt}): {v_kt} ='
          f' _{camel}[key] ?: throw IllegalArgumentException("Missing key:'
          ' $key")'
      )
      lines.append(
          f'{indent}    fun put{pascal}(key: {k_kt}, value: {v_kt}): Builder {{'
          f' _{camel}[key] = value; return this }}'
      )
      if v_kind == 'message':
        lines.append(
            f'{indent}    fun put{pascal}(key: {k_kt}, builder:'
            f' {v_kt}.Builder): Builder {{ _{camel}[key] = builder.build();'
            ' return this }'
        )
      lines.append(
          f'{indent}    fun putAll{pascal}(values: Map<{k_kt}, {v_kt}>):'
          f' Builder {{ _{camel}.putAll(values); return this }}'
      )
      lines.append(
          f'{indent}    fun remove{pascal}(key: {k_kt}): Builder {{'
          f' _{camel}.remove(key); return this }}'
      )
      lines.append(
          f'{indent}    fun clear{pascal}(): Builder {{ _{camel}.clear();'
          ' return this }'
      )
    elif f.label == 'repeated':
      kind, kt_type, _ = resolver.resolve(f.ftype, scope)
      if kind == 'enum':
        lines.append(
            f'{indent}    @get:JvmName("_prop_{camel}List") val {camel}List:'
            f' List<{kt_type}> get() = _{camel}.map {{'
            f' {kt_type}.forNumber(it) ?: {kt_type}.UNRECOGNIZED }}'
        )
        lines.append(
            f'{indent}    fun get{pascal}List(): List<{kt_type}> = {camel}List'
        )
        lines.append(
            f'{indent}    @get:JvmName("_prop_{camel}ValueList") val'
            f' {camel}ValueList: List<Int> get() = _{camel}'
        )
        lines.append(
            f'{indent}    fun get{pascal}ValueList(): List<Int> = _{camel}'
        )
        lines.append(
            f'{indent}    @get:JvmName("_prop_{camel}Count") val {camel}Count:'
            f' Int get() = _{camel}.size'
        )
        lines.append(f'{indent}    fun get{pascal}Count(): Int = _{camel}.size')
        lines.append(
            f'{indent}    fun get{pascal}(index: Int): {kt_type} ='
            f' {kt_type}.forNumber(_{camel}[index]) ?: {kt_type}.UNRECOGNIZED'
        )
        lines.append(
            f'{indent}    fun get{pascal}Value(index: Int): Int ='
            f' _{camel}[index]'
        )
        lines.append(
            f'{indent}    fun add{pascal}(value: {kt_type}): Builder {{'
            f' _{camel}.add(value.number); return this }}'
        )
        lines.append(
            f'{indent}    fun add{pascal}Value(value: Int): Builder {{'
            f' _{camel}.add(value); return this }}'
        )
        lines.append(
            f'{indent}    fun addAll{pascal}(values: Iterable<{kt_type}>):'
            f' Builder {{ for (v in values) _{camel}.add(v.number); return'
            ' this }'
        )
        lines.append(
            f'{indent}    fun addAll{pascal}Value(values: Iterable<Int>):'
            f' Builder {{ _{camel}.addAll(values); return this }}'
        )
        lines.append(
            f'{indent}    fun set{pascal}(index: Int, value: {kt_type}):'
            f' Builder {{ _{camel}[index] = value.number; return this }}'
        )
        lines.append(
            f'{indent}    fun clear{pascal}(): Builder {{ _{camel}.clear();'
            ' return this }'
        )
      else:
        lines.append(
            f'{indent}    @get:JvmName("_prop_{camel}List") val {camel}List:'
            f' List<{kt_type}> get() = _{camel}'
        )
        lines.append(
            f'{indent}    fun get{pascal}List(): List<{kt_type}> = _{camel}'
        )
        lines.append(
            f'{indent}    @get:JvmName("_prop_{camel}Count") val {camel}Count:'
            f' Int get() = _{camel}.size'
        )
        lines.append(f'{indent}    fun get{pascal}Count(): Int = _{camel}.size')
        lines.append(
            f'{indent}    fun get{pascal}(index: Int): {kt_type} ='
            f' _{camel}[index]'
        )
        lines.append(
            f'{indent}    fun add{pascal}(value: {kt_type}): Builder {{'
            f' _{camel}.add(value); return this }}'
        )
        lines.append(
            f'{indent}    fun add{pascal}(index: Int, value: {kt_type}):'
            f' Builder {{ _{camel}.add(index, value); return this }}'
        )
        lines.append(
            f'{indent}    fun set{pascal}(index: Int, value: {kt_type}):'
            f' Builder {{ _{camel}[index] = value; return this }}'
        )
        if kind == 'message':
          lines.append(
              f'{indent}    fun add{pascal}(builder: {kt_type}.Builder):'
              f' Builder {{ _{camel}.add(builder.build()); return this }}'
          )
          lines.append(
              f'{indent}    fun add{pascal}(index: Int, builder:'
              f' {kt_type}.Builder): Builder {{ _{camel}.add(index,'
              ' builder.build()); return this }'
          )
          lines.append(
              f'{indent}    fun set{pascal}(index: Int, builder:'
              f' {kt_type}.Builder): Builder {{ _{camel}[index] ='
              ' builder.build(); return this }'
          )
        lines.append(
            f'{indent}    fun addAll{pascal}(values: Iterable<{kt_type}>):'
            f' Builder {{ _{camel}.addAll(values); return this }}'
        )
        lines.append(
            f'{indent}    fun remove{pascal}(index: Int): Builder {{'
            f' _{camel}.removeAt(index); return this }}'
        )
        lines.append(
            f'{indent}    fun clear{pascal}(): Builder {{ _{camel}.clear();'
            ' return this }'
        )
    else:
      kind, kt_type, _ = resolver.resolve(f.ftype, scope)
      explicit_presence = f.label in ('optional', 'oneof') or kind == 'message'
      clear_oneof_prefix = (
          '; '.join(oneof_clear_stmts) + '; ' if oneof_clear_stmts else ''
      )
      if kind == 'enum':
        val_access = f'(_{camel} ?: 0)' if explicit_presence else f'_{camel}'
        lines.append(
            f'{indent}    @get:JvmName("_prop_{camel}") val {camel}: {kt_type}'
            f' get() = {kt_type}.forNumber({val_access}) ?:'
            f' {kt_type}.UNRECOGNIZED'
        )
        lines.append(f'{indent}    fun get{pascal}(): {kt_type} = {camel}')
        lines.append(
            f'{indent}    @get:JvmName("_prop_{camel}Value") val {camel}Value:'
            f' Int get() = {val_access}'
        )
        lines.append(f'{indent}    fun get{pascal}Value(): Int = {val_access}')
        lines.append(
            f'{indent}    fun set{pascal}(value: {kt_type}): Builder {{'
            f' {clear_oneof_prefix}_{camel} = value.number; return this }}'
        )
        lines.append(
            f'{indent}    fun set{pascal}Value(value: Int): Builder {{'
            f' {clear_oneof_prefix}_{camel} = value; return this }}'
        )
        if f.oneof_name:
          ocamel = proto_camel(f.oneof_name, cap_first=False)
          opascal = proto_camel(f.oneof_name, cap_first=True)
          not_set = f.oneof_name.replace('_', '').upper() + '_NOT_SET'
          lines.append(
              f'{indent}    fun has{pascal}(): Boolean = _{ocamel}Case =='
              f' {opascal}Case.{f.name.upper()}'
          )
          lines.append(
              f'{indent}    fun clear{pascal}(): Builder {{ if (_{ocamel}Case'
              f' == {opascal}Case.{f.name.upper()}) {{ _{camel} = null;'
              f' _{ocamel}Case = {opascal}Case.{not_set} }}; return this }}'
          )
        elif explicit_presence:
          lines.append(
              f'{indent}    fun has{pascal}(): Boolean = _{camel} != null'
          )
          lines.append(
              f'{indent}    fun clear{pascal}(): Builder {{ _{camel} = null;'
              ' return this }'
          )
        else:
          lines.append(
              f'{indent}    fun has{pascal}(): Boolean = _{camel} != 0'
          )
          lines.append(
              f'{indent}    fun clear{pascal}(): Builder {{ _{camel} = 0;'
              ' return this }'
          )
      elif kind == 'message':
        lines.append(
            f'{indent}    @get:JvmName("_prop_{camel}") val {camel}: {kt_type}'
            f' get() = _{camel} ?: {kt_type}.DEFAULT'
        )
        lines.append(f'{indent}    fun get{pascal}(): {kt_type} = {camel}')
        lines.append(
            f'{indent}    fun set{pascal}(value: {kt_type}): Builder {{'
            f' {clear_oneof_prefix}_{camel} = value; return this }}'
        )
        lines.append(
            f'{indent}    fun set{pascal}(builder: {kt_type}.Builder): Builder'
            f' {{ {clear_oneof_prefix}_{camel} = builder.build(); return'
            ' this }'
        )
        lines.append(
            f'{indent}    fun merge{pascal}(value: {kt_type}): Builder {{'
            f' val cur = _{camel}; {clear_oneof_prefix}_{camel} = if (cur !='
            ' null) cur.toBuilder().mergeFrom(value).build() else value;'
            ' return this }'
        )
        if f.oneof_name:
          ocamel = proto_camel(f.oneof_name, cap_first=False)
          opascal = proto_camel(f.oneof_name, cap_first=True)
          not_set = f.oneof_name.replace('_', '').upper() + '_NOT_SET'
          lines.append(
              f'{indent}    fun has{pascal}(): Boolean = _{ocamel}Case =='
              f' {opascal}Case.{f.name.upper()} && _{camel} != null'
          )
          lines.append(
              f'{indent}    fun clear{pascal}(): Builder {{ if (_{ocamel}Case'
              f' == {opascal}Case.{f.name.upper()}) {{ _{camel} = null;'
              f' _{ocamel}Case = {opascal}Case.{not_set} }}; return this }}'
          )
        else:
          lines.append(
              f'{indent}    fun has{pascal}(): Boolean = _{camel} != null'
          )
          lines.append(
              f'{indent}    fun clear{pascal}(): Builder {{ _{camel} = null;'
              ' return this }'
          )
      else:
        default_expr = _SCALAR_TYPES[f.ftype][1]
        val_access = (
            f'(_{camel} ?: {default_expr})'
            if explicit_presence
            else f'_{camel}'
        )
        lines.append(
            f'{indent}    @get:JvmName("_prop_{camel}") val {camel}: {kt_type}'
            f' get() = {val_access}'
        )
        lines.append(f'{indent}    fun get{pascal}(): {kt_type} = {val_access}')
        lines.append(
            f'{indent}    fun set{pascal}(value: {kt_type}): Builder {{'
            f' {clear_oneof_prefix}_{camel} = value; return this }}'
        )
        if f.ftype == 'bytes':
          lines.append(
              f'{indent}    fun set{pascal}(value: ByteArray): Builder ='
              f' set{pascal}(com.google.aetherux.protocol.UpbByteString.copyFrom(value))'
          )
        if f.oneof_name:
          ocamel = proto_camel(f.oneof_name, cap_first=False)
          opascal = proto_camel(f.oneof_name, cap_first=True)
          not_set = f.oneof_name.replace('_', '').upper() + '_NOT_SET'
          lines.append(
              f'{indent}    fun has{pascal}(): Boolean = _{ocamel}Case =='
              f' {opascal}Case.{f.name.upper()}'
          )
          lines.append(
              f'{indent}    fun clear{pascal}(): Builder {{ if (_{ocamel}Case'
              f' == {opascal}Case.{f.name.upper()}) {{ _{camel} = null;'
              f' _{ocamel}Case = {opascal}Case.{not_set} }}; return this }}'
          )
        elif explicit_presence:
          lines.append(
              f'{indent}    fun has{pascal}(): Boolean = _{camel} != null'
          )
          lines.append(
              f'{indent}    fun clear{pascal}(): Builder {{ _{camel} = null;'
              ' return this }'
          )
        else:
          lines.append(
              f'{indent}    fun has{pascal}(): Boolean = _{camel} !='
              f' {default_expr}'
          )
          lines.append(
              f'{indent}    fun clear{pascal}(): Builder {{ _{camel} ='
              f' {default_expr}; return this }}'
          )

  # mergeFromProtoInternal (toBuilder) & mergeFrom (proto merge semantics)
  lines.append('')
  lines.append(
      f'{indent}    internal fun mergeFromProtoInternal(other: {msg.name}):'
      ' Builder {'
  )
  for f in msg.fields:
    camel = proto_camel(f.name, cap_first=False)
    if f.label == 'map':
      lines.append(f'{indent}      _{camel}.putAll(other._{camel})')
    elif f.label == 'repeated':
      lines.append(f'{indent}      _{camel}.addAll(other._{camel})')
    else:
      lines.append(f'{indent}      _{camel} = other._{camel}')
  for o in msg.oneofs:
    ocamel = proto_camel(o.name, cap_first=False)
    lines.append(f'{indent}      _{ocamel}Case = other.{ocamel}Case')
  lines.append(f'{indent}      return this')
  lines.append(f'{indent}    }}')

  lines.append('')
  lines.append(f'{indent}    fun mergeFrom(other: {msg.name}): Builder {{')
  for f in msg.fields:
    camel = proto_camel(f.name, cap_first=False)
    pascal = proto_camel(f.name, cap_first=True)
    if f.label == 'map':
      lines.append(
          f'{indent}      if (other._{camel}.isNotEmpty())'
          f' _{camel}.putAll(other._{camel})'
      )
    elif f.label == 'repeated':
      lines.append(
          f'{indent}      if (other._{camel}.isNotEmpty())'
          f' _{camel}.addAll(other._{camel})'
      )
    else:
      kind, _, _ = resolver.resolve(f.ftype, scope)
      if kind == 'message':
        lines.append(
            f'{indent}      if (other.has{pascal}())'
            f' merge{pascal}(other.{camel})'
        )
      elif kind == 'enum':
        lines.append(
            f'{indent}      if (other.has{pascal}())'
            f' set{pascal}Value(other.{camel}Value)'
        )
      else:
        lines.append(
            f'{indent}      if (other.has{pascal}()) set{pascal}(other.{camel})'
        )
  lines.append(f'{indent}      return this')
  lines.append(f'{indent}    }}')

  # build()
  lines.append('')
  build_args: List[str] = []
  for f in msg.fields:
    camel = proto_camel(f.name, cap_first=False)
    if f.label == 'map':
      build_args.append(f'_{camel} = LinkedHashMap(_{camel})')
    elif f.label == 'repeated':
      build_args.append(f'_{camel} = ArrayList(_{camel})')
    else:
      build_args.append(f'_{camel} = _{camel}')
  for o in msg.oneofs:
    ocamel = proto_camel(o.name, cap_first=False)
    build_args.append(f'{ocamel}Case = _{ocamel}Case')
  joined_args = ', '.join(build_args)
  lines.append(
      f'{indent}    fun build(): {msg.name} = {msg.name}({joined_args})'
  )
  lines.append(f'{indent}  }}')

  # Companion object with DEFAULT, newBuilder, parseFrom
  lines.append('')
  lines.append(f'{indent}  companion object {{')
  lines.append(f'{indent}    @JvmField val DEFAULT: {msg.name} = {msg.name}()')
  lines.append(
      f'{indent}    @JvmStatic fun getDefaultInstance(): {msg.name} = DEFAULT'
  )
  lines.append(f'{indent}    @JvmStatic fun newBuilder(): Builder = Builder()')
  lines.append(
      f'{indent}    @JvmStatic fun newBuilder(prototype: {msg.name}): Builder'
      ' = prototype.toBuilder()'
  )
  lines.append('')
  lines.append(
      f'{indent}    @JvmStatic fun parseFrom(bytes: ByteArray): {msg.name} {{'
  )
  lines.append(f'{indent}      if (bytes.isEmpty()) return DEFAULT')
  lines.append(
      f'{indent}      val r ='
      ' com.google.aetherux.protocol.UpbProtoWireReader(bytes)'
  )
  lines.append(f'{indent}      val b = Builder()')
  lines.append(f'{indent}      while (r.hasRemaining()) {{')
  lines.append(f'{indent}        val tag = r.readTag()')
  lines.append(f'{indent}        if (tag == 0) break')
  lines.append(f'{indent}        val fieldNum = tag ushr 3')
  lines.append(f'{indent}        val wireType = tag and 7')
  lines.append(f'{indent}        when (fieldNum) {{')
  for f in msg.fields:
    camel = proto_camel(f.name, cap_first=False)
    pascal = proto_camel(f.name, cap_first=True)
    if f.label == 'map':
      _, k_kt, _ = resolver.resolve(f.key_type, scope)
      v_kind, v_kt, _ = resolver.resolve(f.ftype, scope)
      k_default = _SCALAR_TYPES[f.key_type][1]
      k_read = _scalar_read_expr(f.key_type, 'er')
      lines.append(f'{indent}          {f.number} -> {{')
      lines.append(
          f'{indent}            val er ='
          ' com.google.aetherux.protocol.UpbProtoWireReader(r.readBytes())'
      )
      lines.append(f'{indent}            var k: {k_kt} = {k_default}')
      if v_kind == 'message':
        lines.append(f'{indent}            var v: {v_kt} = {v_kt}.DEFAULT')
      elif v_kind == 'enum':
        lines.append(
            f'{indent}            var v: {v_kt} = {v_kt}.forNumber(0) ?:'
            f' {v_kt}.UNRECOGNIZED'
        )
      else:
        v_default = _SCALAR_TYPES[f.ftype][1]
        lines.append(f'{indent}            var v: {v_kt} = {v_default}')
      lines.append(f'{indent}            while (er.hasRemaining()) {{')
      lines.append(f'{indent}              val etag = er.readTag()')
      lines.append(f'{indent}              if (etag == 0) break')
      lines.append(f'{indent}              when (etag ushr 3) {{')
      lines.append(f'{indent}                1 -> k = {k_read}')
      if v_kind == 'message':
        lines.append(
            f'{indent}                2 -> v ='
            f' {v_kt}.parseFrom(er.readBytes())'
        )
      elif v_kind == 'enum':
        lines.append(
            f'{indent}                2 -> v ='
            f' {v_kt}.forNumber(er.readInt32()) ?: {v_kt}.UNRECOGNIZED'
        )
      else:
        v_read = _scalar_read_expr(f.ftype, 'er')
        lines.append(f'{indent}                2 -> v = {v_read}')
      lines.append(
          f'{indent}                else -> er.skipField(etag and 7)'
      )
      lines.append(f'{indent}              }}')
      lines.append(f'{indent}            }}')
      lines.append(f'{indent}            b.put{pascal}(k, v)')
      lines.append(f'{indent}          }}')
    elif f.label == 'repeated':
      kind, kt_type, _ = resolver.resolve(f.ftype, scope)
      if kind == 'message':
        lines.append(
            f'{indent}          {f.number} ->'
            f' b.add{pascal}({kt_type}.parseFrom(r.readBytes()))'
        )
      elif kind == 'enum':
        lines.append(f'{indent}          {f.number} -> {{')
        lines.append(f'{indent}            if (wireType == 2) {{')
        lines.append(
            f'{indent}              val pr ='
            ' com.google.aetherux.protocol.UpbProtoWireReader(r.readBytes())'
        )
        lines.append(
            f'{indent}              while (pr.hasRemaining())'
            f' b.add{pascal}Value(pr.readInt32())'
        )
        lines.append(f'{indent}            }} else {{')
        lines.append(
            f'{indent}              b.add{pascal}Value(r.readInt32())'
        )
        lines.append(f'{indent}            }}')
        lines.append(f'{indent}          }}')
      elif f.ftype in ('string', 'bytes'):
        r_expr = _scalar_read_expr(f.ftype, 'r')
        lines.append(
            f'{indent}          {f.number} -> b.add{pascal}({r_expr})'
        )
      else:
        r_unpacked = _scalar_read_expr(f.ftype, 'r')
        r_packed = _scalar_read_expr(f.ftype, 'pr')
        lines.append(f'{indent}          {f.number} -> {{')
        lines.append(f'{indent}            if (wireType == 2) {{')
        lines.append(
            f'{indent}              val pr ='
            ' com.google.aetherux.protocol.UpbProtoWireReader(r.readBytes())'
        )
        lines.append(
            f'{indent}              while (pr.hasRemaining())'
            f' b.add{pascal}({r_packed})'
        )
        lines.append(f'{indent}            }} else {{')
        lines.append(f'{indent}              b.add{pascal}({r_unpacked})')
        lines.append(f'{indent}            }}')
        lines.append(f'{indent}          }}')
    else:
      kind, kt_type, _ = resolver.resolve(f.ftype, scope)
      if kind == 'message':
        lines.append(
            f'{indent}          {f.number} ->'
            f' b.merge{pascal}({kt_type}.parseFrom(r.readBytes()))'
        )
      elif kind == 'enum':
        lines.append(
            f'{indent}          {f.number} ->'
            f' b.set{pascal}Value(r.readInt32())'
        )
      else:
        r_expr = _scalar_read_expr(f.ftype, 'r')
        lines.append(
            f'{indent}          {f.number} -> b.set{pascal}({r_expr})'
        )
  lines.append(f'{indent}          else -> r.skipField(wireType)')
  lines.append(f'{indent}        }}')
  lines.append(f'{indent}      }}')
  lines.append(f'{indent}      return b.build()')
  lines.append(f'{indent}    }}')
  lines.append('')
  lines.append(
      f'{indent}    @JvmStatic fun parseFrom(bytes:'
      f' com.google.aetherux.protocol.UpbByteString): {msg.name} ='
      ' parseFrom(bytes.rawBytes())'
  )
  lines.append(f'{indent}  }}')
  lines.append(f'{indent}}}')
  return lines


_WIRE_RUNTIME_PREAMBLE = """// Copyright 2026 Google LLC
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

// GENERATED FILE - DO NOT EDIT.
// Generated by tools/gen_upb_kotlin_proto.py from protocol/layout.proto.

@file:Suppress("PackageName", "unused", "RedundantVisibilityModifier", "MemberVisibilityCanBePrivate")

package com.google.aetherux.protocol

import java.io.IOException

/** Exception thrown when binary wire input is malformed or truncated. */
class InvalidProtocolBufferException(message: String) : IOException(message)

/** Immutable byte sequence replacing `com.google.protobuf.ByteString`. */
class UpbByteString private constructor(private val data: ByteArray) {
  fun toByteArray(): ByteArray = data.copyOf()

  internal fun rawBytes(): ByteArray = data

  fun toStringUtf8(): String = String(data, Charsets.UTF_8)

  fun size(): Int = data.size

  fun isEmpty(): Boolean = data.isEmpty()

  override fun equals(other: Any?): Boolean =
    other is UpbByteString && data.contentEquals(other.data)

  override fun hashCode(): Int = data.contentHashCode()

  override fun toString(): String = "UpbByteString(size=${data.size})"

  companion object {
    @JvmField val EMPTY: UpbByteString = UpbByteString(ByteArray(0))

    @JvmStatic
    internal fun wrap(bytes: ByteArray): UpbByteString =
      if (bytes.isEmpty()) EMPTY else UpbByteString(bytes)

    @JvmStatic
    fun copyFrom(bytes: ByteArray): UpbByteString =
      if (bytes.isEmpty()) EMPTY else UpbByteString(bytes.copyOf())

    @JvmStatic
    fun copyFromUtf8(text: String): UpbByteString =
      if (text.isEmpty()) EMPTY else UpbByteString(text.toByteArray(Charsets.UTF_8))
  }
}

/** Deterministic Protobuf binary wire writer matching `kUpb_EncodeOption_Deterministic`. */
class UpbProtoWireWriter(initialCapacity: Int = 64) {
  private var buf: ByteArray = ByteArray(initialCapacity)
  private var pos: Int = 0

  private fun ensure(extra: Int) {
    if (pos + extra <= buf.size) return
    var nextCap = if (buf.isEmpty()) 64 else buf.size * 2
    while (nextCap < pos + extra) nextCap *= 2
    buf = buf.copyOf(nextCap)
  }

  fun writeByte(v: Int) {
    ensure(1)
    buf[pos++] = v.toByte()
  }

  fun writeRawBytes(bytes: ByteArray) {
    if (bytes.isEmpty()) return
    ensure(bytes.size)
    System.arraycopy(bytes, 0, buf, pos, bytes.size)
    pos += bytes.size
  }

  fun writeVarint64(value: Long) {
    ensure(10)
    var v = value
    while ((v and -0x80L) != 0L) {
      buf[pos++] = ((v.toInt() and 0x7F) or 0x80).toByte()
      v = v ushr 7
    }
    buf[pos++] = (v.toInt() and 0x7F).toByte()
  }

  fun writeTag(fieldNumber: Int, wireType: Int) {
    writeVarint64(((fieldNumber shl 3) or wireType).toLong() and 0xFFFFFFFFL)
  }

  fun writeInt32(value: Int) {
    writeVarint64(value.toLong())
  }

  fun writeUInt32(value: Int) {
    writeVarint64(value.toLong() and 0xFFFFFFFFL)
  }

  fun writeSInt32(value: Int) {
    writeVarint64(((value shl 1) xor (value shr 31)).toLong() and 0xFFFFFFFFL)
  }

  fun writeInt64(value: Long) {
    writeVarint64(value)
  }

  fun writeUInt64(value: Long) {
    writeVarint64(value)
  }

  fun writeSInt64(value: Long) {
    writeVarint64((value shl 1) xor (value shr 63))
  }

  fun writeBool(value: Boolean) {
    writeByte(if (value) 1 else 0)
  }

  fun writeFixed32(value: Int) {
    ensure(4)
    buf[pos++] = (value and 0xFF).toByte()
    buf[pos++] = ((value ushr 8) and 0xFF).toByte()
    buf[pos++] = ((value ushr 16) and 0xFF).toByte()
    buf[pos++] = ((value ushr 24) and 0xFF).toByte()
  }

  fun writeFixed64(value: Long) {
    ensure(8)
    for (shift in 0 until 64 step 8) {
      buf[pos++] = ((value ushr shift) and 0xFFL).toByte()
    }
  }

  fun writeFloat(value: Float) {
    writeFixed32(value.toRawBits())
  }

  fun writeDouble(value: Double) {
    writeFixed64(value.toRawBits())
  }

  fun writeBytes(bytes: ByteArray) {
    writeVarint64(bytes.size.toLong())
    writeRawBytes(bytes)
  }

  fun writeString(value: String) {
    writeBytes(value.toByteArray(Charsets.UTF_8))
  }

  fun toByteArray(): ByteArray = buf.copyOf(pos)
}

/** Protobuf binary wire reader. */
class UpbProtoWireReader(private val buf: ByteArray) {
  private var pos: Int = 0

  fun hasRemaining(): Boolean = pos < buf.size

  fun readTag(): Int = if (!hasRemaining()) 0 else readVarint64().toInt()

  fun readVarint64(): Long {
    var result = 0L
    var shift = 0
    while (shift < 64) {
      if (pos >= buf.size) {
        throw InvalidProtocolBufferException("Truncated varint")
      }
      val b = buf[pos++].toInt()
      result = result or ((b and 0x7F).toLong() shl shift)
      if ((b and 0x80) == 0) return result
      shift += 7
    }
    throw InvalidProtocolBufferException("Malformed varint")
  }

  fun readInt32(): Int = readVarint64().toInt()

  fun readUInt32(): Int = readVarint64().toInt()

  fun readSInt32(): Int {
    val n = readVarint64().toInt()
    return (n ushr 1) xor -(n and 1)
  }

  fun readInt64(): Long = readVarint64()

  fun readUInt64(): Long = readVarint64()

  fun readSInt64(): Long {
    val n = readVarint64()
    return (n ushr 1) xor -(n and 1L)
  }

  fun readBool(): Boolean = readVarint64() != 0L

  fun readFixed32(): Int {
    if (pos + 4 > buf.size) {
      throw InvalidProtocolBufferException("Truncated fixed32")
    }
    val b0 = buf[pos++].toInt() and 0xFF
    val b1 = buf[pos++].toInt() and 0xFF
    val b2 = buf[pos++].toInt() and 0xFF
    val b3 = buf[pos++].toInt() and 0xFF
    return b0 or (b1 shl 8) or (b2 shl 16) or (b3 shl 24)
  }

  fun readFixed64(): Long {
    if (pos + 8 > buf.size) {
      throw InvalidProtocolBufferException("Truncated fixed64")
    }
    var res = 0L
    for (shift in 0 until 64 step 8) {
      res = res or ((buf[pos++].toLong() and 0xFFL) shl shift)
    }
    return res
  }

  fun readFloat(): Float = Float.fromBits(readFixed32())

  fun readDouble(): Double = Double.fromBits(readFixed64())

  fun readBytes(): ByteArray {
    val len = readVarint64().toInt()
    if (len < 0 || pos + len > buf.size) {
      throw InvalidProtocolBufferException("Invalid length-delimited field length: $len")
    }
    if (len == 0) return ByteArray(0)
    val out = buf.copyOfRange(pos, pos + len)
    pos += len
    return out
  }

  fun readString(): String = String(readBytes(), Charsets.UTF_8)

  fun skipField(wireType: Int) {
    when (wireType) {
      0 -> {
        readVarint64()
      }
      1 -> {
        readFixed64()
      }
      2 -> {
        val len = readVarint64().toInt()
        if (len < 0 || pos + len > buf.size) {
          throw InvalidProtocolBufferException("Invalid skip length: $len")
        }
        pos += len
      }
      5 -> {
        readFixed32()
      }
      else -> throw InvalidProtocolBufferException("Unsupported wire type: $wireType")
    }
  }
}
"""

_EXPR_HEADER = """// Copyright 2026 Google LLC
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

// GENERATED FILE - DO NOT EDIT.
// Generated by tools/gen_upb_kotlin_proto.py from protocol/google/api/expr/v1alpha1/syntax.proto.

@file:Suppress("PackageName", "unused", "RedundantVisibilityModifier", "MemberVisibilityCanBePrivate")

package com.google.api.expr.v1alpha1
"""


def render_proto_file(
    proto_file: ProtoFile,
    header: str,
    extra_enums: Optional[List[EnumDef]] = None,
) -> str:
  """Renders an entire .proto file into Kotlin source text."""
  resolver = TypeResolver(proto_file)
  out = [header]
  for e in (extra_enums or []) + proto_file.enums:
    out.extend(render_enum(e))
    out.append('')
  for m in proto_file.messages:
    out.extend(render_message(m, (m.name,), resolver))
    out.append('')
  return '\n'.join(out)


def main() -> None:
  """CLI entry point."""
  parser = argparse.ArgumentParser(
      description='Generates pure-Kotlin UPB wire protocol classes.'
  )
  parser.add_argument('--layout_proto', required=True)
  parser.add_argument('--expr_proto', required=True)
  parser.add_argument('--layout_kt_out', required=True)
  parser.add_argument('--expr_kt_out', required=True)
  args = parser.parse_args()

  with open(args.layout_proto, 'r', encoding='utf-8') as f:
    layout_parsed = parse_proto_file(f.read())
  with open(args.expr_proto, 'r', encoding='utf-8') as f:
    expr_parsed = parse_proto_file(f.read())

  layout_kt = render_proto_file(layout_parsed, _WIRE_RUNTIME_PREAMBLE)
  null_enum = EnumDef(name='NullValue', values=[('NULL_VALUE', 0)])
  expr_kt = render_proto_file(
      expr_parsed, _EXPR_HEADER, extra_enums=[null_enum]
  )

  with open(args.layout_kt_out, 'w', encoding='utf-8') as f:
    f.write(layout_kt)
  with open(args.expr_kt_out, 'w', encoding='utf-8') as f:
    f.write(expr_kt)


if __name__ == '__main__':
  main()
