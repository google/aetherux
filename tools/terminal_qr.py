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

from __future__ import annotations

"""Zero-dependency pure-Python QR Code generator for ANSI terminal display."""

import socket
import sys

def get_lan_ip():
    try:
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.connect(('8.8.8.8', 80))
        ip = s.getsockname()[0]
        s.close()
        return ip
    except Exception:
        return '127.0.0.1'

# Minimal QR Code generator (Version 1-10, Byte mode, Error Correction Level M)
# Implements ISO/IEC 18004 specification in pure Python with zero dependencies.

class QRCode:
    def __init__(self, data: str, ec_level: str = 'M'):
        self.data = data.encode('utf-8')
        self.ec_level = ec_level
        self.version = self._select_version()
        self.size = 17 + 4 * self.version
        self.modules = [[None for _ in range(self.size)] for _ in range(self.size)]
        self._build_qr()

    def _select_version(self):
        # Capacity for EC Level M (bytes)
        capacities = [0, 14, 26, 42, 62, 84, 106, 122, 152, 180, 213, 251, 287, 331]
        data_len = len(self.data)
        for v in range(1, len(capacities)):
            if data_len <= capacities[v]:
                return v
        return 10

    def _build_qr(self):
        self._add_finder_patterns()
        self._add_alignment_patterns()
        self._add_timing_patterns()
        self._add_dark_module()
        self._reserve_format_bits()
        self._add_data()
        self._apply_best_mask()

    def _add_finder_patterns(self):
        for r, c in [(0, 0), (0, self.size - 7), (self.size - 7, 0)]:
            for dr in range(7):
                for dc in range(7):
                    if dr in (0, 6) or dc in (0, 6) or (2 <= dr <= 4 and 2 <= dc <= 4):
                        self.modules[r + dr][c + dc] = True
                    else:
                        self.modules[r + dr][c + dc] = False
            # Separator
            for dr in range(-1, 8):
                for dc in range(-1, 8):
                    nr, nc = r + dr, c + dc
                    if 0 <= nr < self.size and 0 <= nc < self.size:
                        if self.modules[nr][nc] is None:
                            self.modules[nr][nc] = False

    def _add_alignment_patterns(self):
        if self.version < 2:
            return
        align_coords = {
            2: [6, 18],
            3: [6, 22],
            4: [6, 26],
            5: [6, 30],
            6: [6, 34],
            7: [6, 22, 38],
            8: [6, 24, 42],
            9: [6, 26, 46],
            10: [6, 28, 50],
        }
        coords = align_coords.get(self.version, [6, self.size - 7])
        for r in coords:
            for c in coords:
                if (r < 9 and c < 9) or (r < 9 and c >= self.size - 9) or (r >= self.size - 9 and c < 9):
                    continue
                if self.modules[r][c] is not None:
                    continue
                for dr in range(-2, 3):
                    for dc in range(-2, 3):
                        if abs(dr) == 2 or abs(dc) == 2 or (dr == 0 and dc == 0):
                            self.modules[r + dr][c + dc] = True
                        else:
                            self.modules[r + dr][c + dc] = False

    def _add_timing_patterns(self):
        for i in range(8, self.size - 8):
            if self.modules[6][i] is None:
                self.modules[6][i] = (i % 2 == 0)
            if self.modules[i][6] is None:
                self.modules[i][6] = (i % 2 == 0)

    def _add_dark_module(self):
        self.modules[4 * self.version + 9][8] = True

    def _reserve_format_bits(self):
        for i in range(9):
            if self.modules[8][i] is None:
                self.modules[8][i] = False
            if self.modules[i][8] is None:
                self.modules[i][8] = False
        for i in range(8):
            if self.modules[8][self.size - 1 - i] is None:
                self.modules[8][self.size - 1 - i] = False
            if self.modules[self.size - 1 - i][8] is None:
                self.modules[self.size - 1 - i][8] = False

    def _add_data(self):
        # 1. Encode data bits
        bits = []
        # Mode indicator: Byte mode (0100)
        bits.extend([0, 1, 0, 0])
        # Character count indicator (8 bits for v1-9, 16 bits for v10+)
        count_bits = 16 if self.version >= 10 else 8
        for b in format(len(self.data), f'0{count_bits}b'):
            bits.append(int(b))
        # Data
        for byte in self.data:
            for b in format(byte, '08b'):
                bits.append(int(b))

        # Total data capacity in bits for EC Level M
        total_codewords_map = {1: 26, 2: 44, 3: 70, 4: 100, 5: 134, 6: 172, 7: 196, 8: 242, 9: 292, 10: 346}
        ec_codewords_map = {1: 10, 2: 16, 3: 26, 4: 36, 5: 48, 6: 64, 7: 72, 8: 88, 9: 110, 10: 130}
        total_cw = total_codewords_map.get(self.version, 100)
        ec_cw = ec_codewords_map.get(self.version, 36)
        data_cw_count = total_cw - ec_cw
        total_data_bits = data_cw_count * 8

        # Terminator
        for _ in range(min(4, total_data_bits - len(bits))):
            bits.append(0)
        # Pad to byte boundary
        while len(bits) % 8 != 0:
            bits.append(0)
        # Pad bytes
        pad_bytes = [0b11101100, 0b00010001]
        p_idx = 0
        while len(bits) < total_data_bits:
            for b in format(pad_bytes[p_idx], '08b'):
                bits.append(int(b))
            p_idx = (p_idx + 1) % 2

        # Convert bits to data bytes
        data_bytes = []
        for i in range(0, len(bits), 8):
            byte_val = int(''.join(map(str, bits[i:i+8])), 2)
            data_bytes.append(byte_val)

        # Compute Reed-Solomon Error Correction
        ec_bytes = self._rs_encode(data_bytes, ec_cw)
        all_bytes = data_bytes + ec_bytes

        # Place data bits in matrix (zig-zag pattern)
        bit_idx = 0
        all_bits = []
        for byte in all_bytes:
            for b in format(byte, '08b'):
                all_bits.append(int(b))

        r, c = self.size - 1, self.size - 1
        dir_up = True
        while c > 0:
            if c == 6:
                c -= 1
            for i in range(self.size):
                curr_r = r if dir_up else (self.size - 1 - r)
                for dc in (0, -1):
                    curr_c = c + dc
                    if self.modules[curr_r][curr_c] is None:
                        val = (all_bits[bit_idx] == 1) if bit_idx < len(all_bits) else False
                        self.modules[curr_r][curr_c] = val
                        bit_idx += 1
                r -= 1 if dir_up else -1
            dir_up = not dir_up
            r = self.size - 1 if dir_up else 0
            c -= 2

    def _rs_encode(self, data, num_ec):
        # Galois Field GF(256) arithmetic for QR codes
        exp_table = [0] * 512
        log_table = [0] * 256
        x = 1
        for i in range(255):
            exp_table[i] = x
            exp_table[i + 255] = x
            log_table[x] = i
            x = (x << 1) ^ (0x11d if (x & 0x80) else 0)

        def gf_mul(a, b):
            if a == 0 or b == 0:
                return 0
            return exp_table[log_table[a] + log_table[b]]

        # Generator polynomial
        gen = [1]
        for i in range(num_ec):
            next_gen = [0] * (len(gen) + 1)
            for j, g in enumerate(gen):
                next_gen[j] ^= gf_mul(g, exp_table[i])
                next_gen[j + 1] ^= g
            gen = next_gen

        # Remainder
        res = [0] * num_ec
        msg = list(data) + [0] * num_ec
        for i in range(len(data)):
            lead = msg[i]
            if lead != 0:
                for j in range(len(gen)):
                    msg[i + j] ^= gf_mul(gen[j], lead)
        return msg[len(data):]

    def _apply_best_mask(self):
        # Apply Mask Pattern 0: (row + col) % 2 == 0
        for r in range(self.size):
            for c in range(self.size):
                # Only invert data modules (skip finder, alignment, timing, format)
                if self._is_data_module(r, c):
                    if (r + c) % 2 == 0:
                        self.modules[r][c] = not self.modules[r][c]

        # Format info for EC Level M (00) and Mask 0 (000): Format bits = 101010000010010
        fmt_bits = [1, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0]
        # Top-left format bits
        for i in range(6):
            self.modules[8][i] = (fmt_bits[i] == 1)
        self.modules[8][7] = (fmt_bits[6] == 1)
        self.modules[8][8] = (fmt_bits[7] == 1)
        self.modules[7][8] = (fmt_bits[8] == 1)
        for i in range(9, 15):
            self.modules[14 - i][8] = (fmt_bits[i] == 1)

        # Split format bits
        for i in range(7):
            self.modules[self.size - 1 - i][8] = (fmt_bits[i] == 1)
        for i in range(8):
            self.modules[8][self.size - 8 + i] = (fmt_bits[7 + i] == 1)

    def _is_data_module(self, r, c):
        if r < 9 and c < 9:
            return False
        if r < 9 and c >= self.size - 8:
            return False
        if r >= self.size - 8 and c < 9:
            return False
        if r == 6 or c == 6:
            return False
        if self.version >= 2:
            align_coords = {2: [18], 3: [22], 4: [26], 5: [30], 6: [34], 7: [22, 38], 8: [24, 42], 9: [26, 46], 10: [28, 50]}
            for ar in align_coords.get(self.version, []):
                for ac in align_coords.get(self.version, []):
                    if abs(r - ar) <= 2 and abs(c - ac) <= 2:
                        return False
        return True

    def render_terminal(self, border=2):
        """Renders the QR code using compact UTF-8 half-block characters (▀, ▄, █, ' ')."""
        grid = []
        pad = border
        full_size = self.size + 2 * pad
        # Create full white-bordered grid (inverted: True = black, False = white)
        # In terminal on dark background: ' ' is background, '█' is white
        # For standard phone scanner on dark terminal:
        # Invert colors so quiet zone and white modules are solid white
        canvas = [[False for _ in range(full_size)] for _ in range(full_size)]
        for r in range(self.size):
            for c in range(self.size):
                canvas[r + pad][c + pad] = bool(self.modules[r][c])

        lines = []
        # Process 2 rows per character line
        for r in range(0, full_size, 2):
            line_chars = []
            for c in range(full_size):
                top = canvas[r][c]
                bot = canvas[r + 1][c] if (r + 1 < full_size) else False
                if top and bot:
                    line_chars.append('█')
                elif top and not bot:
                    line_chars.append('▀')
                elif not top and bot:
                    line_chars.append('▄')
                else:
                    line_chars.append(' ')
            lines.append('  ' + ''.join(line_chars))
        return '\n'.join(lines)


def main():
    target_url = sys.argv[1] if len(sys.argv) > 1 else f"http://{get_lan_ip()}:8080/"
    qr = QRCode(target_url, ec_level='M')
    print(qr.render_terminal())

if __name__ == '__main__':
    main()
