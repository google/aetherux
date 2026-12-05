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

"""UniFFI bindings for Rust libraries.

The open-source implementation of the project's build rules (the monorepo
has its own, with the same symbols). `uniffi-bindgen` is built from the
`uniffi` crate (//build_defs:uniffi_bindgen).
"""

_BINDGEN = "//build_defs:uniffi_bindgen"

def uniffi_swift_bindings(name, library, lib_name, module_name, **kwargs):
    """Generates the Swift file, C header, and modulemap for `library`.

    The outputs go in a subdirectory named after the target.

    Args:
      name: The target name.
      library: The Rust library to generate bindings for.
      lib_name: The generated Swift file's name, without `.swift`.
      module_name: The generated C header's name, without `.h`.
      **kwargs: Passed to the genrule.
    """
    native.genrule(
        name = name,
        srcs = [library],
        outs = [
            "%s/%s.swift" % (name, lib_name),
            "%s/%s.h" % (name, module_name),
            "%s/%s.modulemap" % (name, module_name),
        ],
        cmd = ("$(execpath %s) generate " +
               "--metadata-no-deps --out-dir $(RULEDIR)/%s " +
               "--library $(execpath %s) --language swift --no-format") % (_BINDGEN, name, library),
        tools = [_BINDGEN],
        **kwargs
    )
