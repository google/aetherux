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

import glob
import os
import sys

current_dir = os.path.dirname(os.path.abspath(__file__))
project_root = os.path.abspath(os.path.join(current_dir, ".."))
BASE_DIR = os.path.join(project_root, "apps/aetherux/dist")

try:
  from protocol import layout_pb2
except ImportError:
  pass

def load_pb(path):
    with open(path, "rb") as f:
        data = f.read()
    if len(data) >= 36 and data[-4:] == b'\xae\x0b\x1d\x1d':
        data = data[:-36]
    screen = layout_pb2.UIScreen()
    screen.ParseFromString(data)
    return screen

def count_nodes(node):
    count = 1
    for c in node.children:
        count += count_nodes(c)
    return count

def run_audit():
    jsx_files = sorted(glob.glob(os.path.join(BASE_DIR, "jsx/*.pb")))
    compose_files = sorted(glob.glob(os.path.join(BASE_DIR, "compose/*.pb")))
    
    print(f"JSX files count: {len(jsx_files)}")
    print(f"Compose files count: {len(compose_files)}")
    
    total_jsx_bytes = sum(os.path.getsize(f) for f in jsx_files)
    total_kt_bytes = sum(os.path.getsize(f) for f in compose_files)
    
    print(f"Total JSX bytes: {total_jsx_bytes:,} B")
    print(f"Total Compose bytes: {total_kt_bytes:,} B")
    print(f"Delta: {total_kt_bytes - total_jsx_bytes:+,} B")
    print("-" * 115)
    print(f"{'SCREEN':<28} | {'JSX SIZE':<10} | {'KT SIZE':<10} | {'DELTA':<8} | {'NODES (J/K)':<12} | {'OFFLINE (J/K)':<14} | {'SCRIPT MODULE (J/K)'}")
    print("-" * 115)
    
    for jf in jsx_files:
        name = os.path.basename(jf)
        kf = os.path.join(BASE_DIR, "compose", name)
        if not os.path.exists(kf):
            print(f"MISSING IN COMPOSE: {name}")
            continue
        
        j_size = os.path.getsize(jf)
        k_size = os.path.getsize(kf)
        j_screen = load_pb(jf)
        k_screen = load_pb(kf)
        
        j_nodes = count_nodes(j_screen.root)
        k_nodes = count_nodes(k_screen.root)
        j_script_len = len(j_screen.script_module)
        k_script_len = len(k_screen.script_module)
        
        print(f"{name:<28} | {j_size:>6} B   | {k_size:>6} B   | {k_size - j_size:>+6} B | {j_nodes:>3} / {k_nodes:<3}    | {j_screen.offline_mode:>3} / {k_screen.offline_mode:<3}        | {j_script_len:>4}B / {k_script_len:<4}B")

if __name__ == "__main__":
    run_audit()
