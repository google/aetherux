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

"""Unit tests for client/flutter/tools/gen_dart_accessors.py."""

import importlib.util
import os
import tempfile
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_REPO_ROOT = os.path.abspath(os.path.join(_THIS_DIR, '..', '..', '..'))
_GEN_DART_PATH = os.path.join(_THIS_DIR, 'gen_dart_accessors.py')
_SHARED_GEN_PATH = os.path.join(_REPO_ROOT, 'tools', 'gen_node_accessors.py')
_LAYOUT_PROTO_PATH = os.path.join(_REPO_ROOT, 'protocol', 'layout.proto')


def _load_module(name: str, path: str):
  spec = importlib.util.spec_from_file_location(name, path)
  if spec is None or spec.loader is None:
    raise RuntimeError(f'Unable to load {path}')
  mod = importlib.util.module_from_spec(spec)
  spec.loader.exec_module(mod)
  return mod


class GenDartAccessorsTest(unittest.TestCase):

  @classmethod
  def setUpClass(cls):
    super().setUpClass()
    cls.gen_dart = _load_module('gen_dart_accessors', _GEN_DART_PATH)

  def test_generates_bridge_and_node_from_layout_proto_with_full_parity(self):
    with tempfile.TemporaryDirectory() as tmp:
      bridge_out = os.path.join(tmp, 'upb_node_bridge.g.dart')
      node_out = os.path.join(tmp, 'upb_node.g.dart')
      rc = self.gen_dart.main([
          '--proto',
          _LAYOUT_PROTO_PATH,
          '--shared_codegen',
          _SHARED_GEN_PATH,
          '--dart_bridge_out',
          bridge_out,
          '--dart_node_out',
          node_out,
      ])
      self.assertEqual(rc, 0)
      with open(bridge_out, encoding='utf-8') as f:
        bridge_text = f.read()
      with open(node_out, encoding='utf-8') as f:
        node_text = f.read()

      self.assertIn(
          "@ffi.DefaultAsset('package:aether_flutter/aether_client_core_flutter')",
          bridge_text,
      )
      self.assertIn("symbol: 'c_node_id', isLeaf: true", bridge_text)
      self.assertIn("symbol: 'c_node_type', isLeaf: true", bridge_text)
      self.assertIn('extension type const UpbNode(int handle)', node_text)
      self.assertIn('String id(int vp)', node_text)
      self.assertIn('enum NodeType {', node_text)
      self.assertIn('enum AetherBorderStyle {', node_text)
      self.assertIn('final int wireValue;', node_text)
      self.assertNotIn('  value(', node_text)
      self.assertNotIn('  index(', node_text)
      self.assertNotIn('  name(', node_text)
      self.assertIn('abstract final class CssKeywords {', node_text)
      self.assertIn('& 0xFFFFFFFF;', node_text)

  def test_verify_dart_symbol_parity_catches_drift(self):
    rust = 'pub unsafe extern "C" fn c_node_id() {}\n'
    dart_ok = "@ffi.Native<ffi.Int32 Function()>(symbol: 'c_node_id')\n"
    self.assertEqual(
        self.gen_dart.verify_dart_symbol_parity(rust, dart_ok),
        1,
    )

    with self.assertRaisesRegex(ValueError, 'Declared in Dart, not defined'):
      self.gen_dart.verify_dart_symbol_parity(
          rust,
          dart_ok + "@ffi.Native<ffi.Int32 Function()>(symbol: 'c_extra')\n",
      )

    with self.assertRaisesRegex(ValueError, 'Defined in Rust, not declared'):
      self.gen_dart.verify_dart_symbol_parity(
          rust + 'pub unsafe extern "C" fn c_missing() {}\n',
          dart_ok,
      )

  def test_verify_handwritten_symbol_parity_checks_every_dart_symbol(self):
    rust = [
        'pub unsafe extern "C" fn c_aether_viewport_new() -> i64 { 0 }',
        'pub unsafe extern "C" fn c_upb_tree_root(vp: i64) -> i64 { -1 }',
    ]
    dart = [
        "@ffi.Native<ffi.Int64 Function()>(symbol: 'c_aether_viewport_new')",
    ]
    self.assertEqual(
        self.gen_dart.verify_handwritten_dart_symbol_parity(rust, dart),
        1,
    )

    with self.assertRaisesRegex(ValueError, 'c_nonexistent'):
      self.gen_dart.verify_handwritten_dart_symbol_parity(
          rust,
          ["@ffi.Native<ffi.Void Function()>(symbol: 'c_nonexistent')"],
      )

    with self.assertRaisesRegex(ValueError, 'refusing to pass vacuously'):
      self.gen_dart.verify_handwritten_dart_symbol_parity(rust, ['// empty'])


if __name__ == '__main__':
  unittest.main()
