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

import * as fs from 'node:fs';
import * as path from 'node:path';
import type {Dialect} from './types.ts';

/** Task IDs included in the offline deterministic CI smoke suite. */
export const SMOKE_TASK_IDS = new Set([
  'p2c_01',
  'p2c_03',
  'p2c_05',
  'p2c_06',
  'p2c_09',
  'd2c_01',
  'd2c_02',
  'd2c_03',
  'd2c_06',
  'd2c_07',
]);

const SMOKE_FIXTURES: Record<string, Record<Dialect, string>> = {
  p2c_01: {
    jsx: `export default function FlightBoardingPassCard() {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 380, height: 420, padding: 20, gap: 14, backgroundColor: '#0F172A' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 340, height: 32 }}>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: '#38BDF8' }}>AETHER AIRLINES</span>
        <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', paddingLeft: 10, paddingRight: 10, height: 24, backgroundColor: '#1E293B', borderRadius: 12 }}>
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#F8FAFC' }}>AE 742</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 340, height: 76 }}>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
          <span style={{ fontSize: 32, fontWeight: 'bold', color: '#FFFFFF' }}>SFO</span>
          <span style={{ fontSize: 12, color: '#94A3B8' }}>San Francisco</span>
        </div>
        <span style={{ fontSize: 20, fontWeight: 'bold', color: '#38BDF8' }}>SFO -&gt; NRT</span>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 4, alignItems: 'flex-end' }}>
          <span style={{ fontSize: 32, fontWeight: 'bold', color: '#FFFFFF' }}>NRT</span>
          <span style={{ fontSize: 12, color: '#94A3B8' }}>Tokyo Narita</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 340, height: 64, padding: 12, backgroundColor: '#1E293B', borderRadius: 12 }}>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
          <span style={{ fontSize: 11, color: '#94A3B8' }}>BOARDING</span>
          <span style={{ fontSize: 15, fontWeight: 'bold', color: '#F8FAFC' }}>10:45 AM</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
          <span style={{ fontSize: 11, color: '#94A3B8' }}>GATE</span>
          <span style={{ fontSize: 15, fontWeight: 'bold', color: '#F8FAFC' }}>G9</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
          <span style={{ fontSize: 11, color: '#94A3B8' }}>SEAT</span>
          <span style={{ fontSize: 15, fontWeight: 'bold', color: '#38BDF8' }}>14A</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
          <span style={{ fontSize: 11, color: '#94A3B8' }}>ZONE</span>
          <span style={{ fontSize: 15, fontWeight: 'bold', color: '#10B981' }}>Group 1</span>
        </div>
      </div>
      <div style={{ width: 340, height: 2, backgroundColor: '#334155' }} />
      <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', justifyContent: 'center', gap: 8, width: 340, height: 96, padding: 12, backgroundColor: '#1E293B', borderRadius: 12 }}>
        <div style={{ width: 280, height: 36, backgroundColor: '#F8FAFC', borderRadius: 4 }} />
        <span style={{ fontSize: 12, fontWeight: 'bold', color: '#94A3B8' }}>PNR-884K</span>
      </div>
    </div>
  );
}
`,
    kt: `package com.example.evals

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*

@Composable
fun FlightBoardingPassCard() {
  Column(
    modifier = Modifier.width(380.dp).height(420.dp).padding(20.dp).background(Color(0xFF0F172A)),
    verticalArrangement = Arrangement.spacedBy(14.dp)
  ) {
    Row(
      modifier = Modifier.width(340.dp).height(32.dp),
      horizontalArrangement = Arrangement.SpaceBetween,
      verticalAlignment = Alignment.CenterVertically
    ) {
      Text("AETHER AIRLINES", fontSize = 13.sp, fontWeight = FontWeight.Bold, color = Color(0xFF38BDF8))
      Box(
        modifier = Modifier.padding(horizontal = 10.dp).height(24.dp).background(Color(0xFF1E293B), RoundedCornerShape(12.dp)),
        contentAlignment = Alignment.Center
      ) {
        Text("AE 742", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF8FAFC))
      }
    }
    Row(
      modifier = Modifier.width(340.dp).height(76.dp),
      horizontalArrangement = Arrangement.SpaceBetween,
      verticalAlignment = Alignment.CenterVertically
    ) {
      Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text("SFO", fontSize = 32.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
        Text("San Francisco", fontSize = 12.sp, color = Color(0xFF94A3B8))
      }
      Text("SFO -> NRT", fontSize = 20.sp, fontWeight = FontWeight.Bold, color = Color(0xFF38BDF8))
      Column(verticalArrangement = Arrangement.spacedBy(4.dp), horizontalAlignment = Alignment.End) {
        Text("NRT", fontSize = 32.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
        Text("Tokyo Narita", fontSize = 12.sp, color = Color(0xFF94A3B8))
      }
    }
    Row(
      modifier = Modifier.width(340.dp).height(64.dp).padding(12.dp).background(Color(0xFF1E293B), RoundedCornerShape(12.dp)),
      horizontalArrangement = Arrangement.SpaceBetween
    ) {
      Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text("BOARDING", fontSize = 11.sp, color = Color(0xFF94A3B8))
        Text("10:45 AM", fontSize = 15.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF8FAFC))
      }
      Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text("GATE", fontSize = 11.sp, color = Color(0xFF94A3B8))
        Text("G9", fontSize = 15.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF8FAFC))
      }
      Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text("SEAT", fontSize = 11.sp, color = Color(0xFF94A3B8))
        Text("14A", fontSize = 15.sp, fontWeight = FontWeight.Bold, color = Color(0xFF38BDF8))
      }
      Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text("ZONE", fontSize = 11.sp, color = Color(0xFF94A3B8))
        Text("Group 1", fontSize = 15.sp, fontWeight = FontWeight.Bold, color = Color(0xFF10B981))
      }
    }
    Box(modifier = Modifier.width(340.dp).height(2.dp).background(Color(0xFF334155)))
    Column(
      modifier = Modifier.width(340.dp).height(96.dp).padding(12.dp).background(Color(0xFF1E293B), RoundedCornerShape(12.dp)),
      horizontalAlignment = Alignment.CenterHorizontally,
      verticalArrangement = Arrangement.spacedBy(8.dp)
    ) {
      Box(modifier = Modifier.width(280.dp).height(36.dp).background(Color(0xFFF8FAFC), RoundedCornerShape(4.dp)))
      Text("PNR-884K", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = Color(0xFF94A3B8))
    }
  }
}
`,
    dart: `import 'package:flutter/material.dart';

class FlightBoardingPassCard extends StatelessWidget {
  const FlightBoardingPassCard({super.key});

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 380,
      height: 420,
      padding: const EdgeInsets.all(20),
      color: const Color(0xFF0F172A),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 340,
            height: 32,
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                const Text('AETHER AIRLINES', style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold, color: Color(0xFF38BDF8))),
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 10),
                  height: 24,
                  decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(12)),
                  child: const Text('AE 742', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: Color(0xFFF8FAFC))),
                ),
              ],
            ),
          ),
          const SizedBox(height: 14),
          SizedBox(
            width: 340,
            height: 76,
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: const [
                    Text('SFO', style: TextStyle(fontSize: 32, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))),
                    SizedBox(height: 4),
                    Text('San Francisco', style: TextStyle(fontSize: 12, color: Color(0xFF94A3B8))),
                  ],
                ),
                const Text('SFO -> NRT', style: TextStyle(fontSize: 20, fontWeight: FontWeight.bold, color: Color(0xFF38BDF8))),
                Column(
                  crossAxisAlignment: CrossAxisAlignment.end,
                  children: const [
                    Text('NRT', style: TextStyle(fontSize: 32, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))),
                    SizedBox(height: 4),
                    Text('Tokyo Narita', style: TextStyle(fontSize: 12, color: Color(0xFF94A3B8))),
                  ],
                ),
              ],
            ),
          ),
          const SizedBox(height: 14),
          Container(
            width: 340,
            height: 64,
            padding: const EdgeInsets.all(12),
            decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(12)),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: const [
                    Text('BOARDING', style: TextStyle(fontSize: 11, color: Color(0xFF94A3B8))),
                    Text('10:45 AM', style: TextStyle(fontSize: 15, fontWeight: FontWeight.bold, color: Color(0xFFF8FAFC))),
                  ],
                ),
                Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: const [
                    Text('GATE', style: TextStyle(fontSize: 11, color: Color(0xFF94A3B8))),
                    Text('G9', style: TextStyle(fontSize: 15, fontWeight: FontWeight.bold, color: Color(0xFFF8FAFC))),
                  ],
                ),
                Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: const [
                    Text('SEAT', style: TextStyle(fontSize: 11, color: Color(0xFF94A3B8))),
                    Text('14A', style: TextStyle(fontSize: 15, fontWeight: FontWeight.bold, color: Color(0xFF38BDF8))),
                  ],
                ),
                Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: const [
                    Text('ZONE', style: TextStyle(fontSize: 11, color: Color(0xFF94A3B8))),
                    Text('Group 1', style: TextStyle(fontSize: 15, fontWeight: FontWeight.bold, color: Color(0xFF10B981))),
                  ],
                ),
              ],
            ),
          ),
          const SizedBox(height: 14),
          Container(width: 340, height: 2, color: const Color(0xFF334155)),
          const SizedBox(height: 14),
          Container(
            width: 340,
            height: 96,
            padding: const EdgeInsets.all(12),
            decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(12)),
            child: Column(
              children: [
                Container(
                  width: 280,
                  height: 36,
                  decoration: BoxDecoration(color: const Color(0xFFF8FAFC), borderRadius: BorderRadius.circular(4)),
                ),
                const SizedBox(height: 8),
                const Text('PNR-884K', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: Color(0xFF94A3B8))),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
`,
    swift: `import SwiftUI

struct FlightBoardingPassCard: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text("AETHER AIRLINES")
                    .font(.system(size: 13, weight: .bold))
                    .foregroundStyle(Color(red: 56 / 255, green: 189 / 255, blue: 248 / 255))
                Spacer()
                HStack {
                    Text("AE 742")
                        .font(.system(size: 12, weight: .bold))
                        .foregroundStyle(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
                }
                .padding(.horizontal, 10)
                .frame(height: 24)
                .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 12))
            }
            .frame(width: 340, height: 32)

            HStack {
                VStack(alignment: .leading, spacing: 4) {
                    Text("SFO")
                        .font(.system(size: 32, weight: .bold))
                        .foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255))
                    Text("San Francisco")
                        .font(.system(size: 12))
                        .foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                }
                Spacer()
                Text("SFO -> NRT")
                    .font(.system(size: 20, weight: .bold))
                    .foregroundStyle(Color(red: 56 / 255, green: 189 / 255, blue: 248 / 255))
                Spacer()
                VStack(alignment: .trailing, spacing: 4) {
                    Text("NRT")
                        .font(.system(size: 32, weight: .bold))
                        .foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255))
                    Text("Tokyo Narita")
                        .font(.system(size: 12))
                        .foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                }
            }
            .frame(width: 340, height: 76)

            HStack {
                VStack(alignment: .leading, spacing: 4) {
                    Text("BOARDING").font(.system(size: 11)).foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                    Text("10:45 AM").font(.system(size: 15, weight: .bold)).foregroundStyle(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
                }
                Spacer()
                VStack(alignment: .leading, spacing: 4) {
                    Text("GATE").font(.system(size: 11)).foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                    Text("G9").font(.system(size: 15, weight: .bold)).foregroundStyle(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
                }
                Spacer()
                VStack(alignment: .leading, spacing: 4) {
                    Text("SEAT").font(.system(size: 11)).foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                    Text("14A").font(.system(size: 15, weight: .bold)).foregroundStyle(Color(red: 56 / 255, green: 189 / 255, blue: 248 / 255))
                }
                Spacer()
                VStack(alignment: .leading, spacing: 4) {
                    Text("ZONE").font(.system(size: 11)).foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                    Text("Group 1").font(.system(size: 15, weight: .bold)).foregroundStyle(Color(red: 16 / 255, green: 185 / 255, blue: 129 / 255))
                }
            }
            .padding(12)
            .frame(width: 340, height: 64)
            .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
            .clipShape(RoundedRectangle(cornerRadius: 12))

            Rectangle()
                .fill(Color(red: 51 / 255, green: 65 / 255, blue: 85 / 255))
                .frame(width: 340, height: 2)

            VStack(spacing: 8) {
                RoundedRectangle(cornerRadius: 4)
                    .fill(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
                    .frame(width: 280, height: 36)
                Text("PNR-884K")
                    .font(.system(size: 12, weight: .bold))
                    .foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
            }
            .padding(12)
            .frame(width: 340, height: 96)
            .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
            .clipShape(RoundedRectangle(cornerRadius: 12))
        }
        .padding(20)
        .frame(width: 380, height: 420)
        .background(Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255))
    }
}
`,
  },
  d2c_01: {
    jsx: `export default function EvChargingCard() {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 380, height: 240, padding: 20, gap: 14, backgroundColor: '#0F172A' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 340, height: 32 }}>
        <span style={{ fontSize: 18, fontWeight: 'bold', color: '#F8FAFC' }}>BAY 04 • SUPERCHARGER</span>
        <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', paddingLeft: 10, paddingRight: 10, height: 26, backgroundColor: '#064E3B', borderRadius: 13 }}>
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#34D399' }}>248 kW PEAK</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'baseline', gap: 10, width: 340, height: 48 }}>
        <span style={{ fontSize: 40, fontWeight: 'bold', color: '#38BDF8' }}>82%</span>
        <span style={{ fontSize: 15, color: '#94A3B8' }}>264 mi range • 11 min to 90%</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', width: 340, height: 14, backgroundColor: '#1E293B', borderRadius: 7 }}>
        <div style={{ width: 278, height: 14, backgroundColor: '#10B981', borderRadius: 7 }} />
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 340, height: 64, gap: 10 }}>
        <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'center', width: 106, height: 64, padding: 10, backgroundColor: '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 11, color: '#94A3B8' }}>DELIVERED</span>
          <span style={{ fontSize: 16, fontWeight: 'bold', color: '#F8FAFC' }}>44.8 kWh</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'center', width: 106, height: 64, padding: 10, backgroundColor: '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 11, color: '#94A3B8' }}>BATTERY TEMP</span>
          <span style={{ fontSize: 16, fontWeight: 'bold', color: '#F8FAFC' }}>98°F OPT</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'center', width: 106, height: 64, padding: 10, backgroundColor: '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 11, color: '#94A3B8' }}>SESSION FEE</span>
          <span style={{ fontSize: 16, fontWeight: 'bold', color: '#34D399' }}>$14.30</span>
        </div>
      </div>
    </div>
  );
}
`,
    kt: `package com.example.evals

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*

@Composable
fun EvChargingCard() {
  Column(
    modifier = Modifier.width(380.dp).height(240.dp).padding(20.dp).background(Color(0xFF0F172A)),
    verticalArrangement = Arrangement.spacedBy(14.dp)
  ) {
    Row(
      modifier = Modifier.width(340.dp).height(32.dp),
      horizontalArrangement = Arrangement.SpaceBetween,
      verticalAlignment = Alignment.CenterVertically
    ) {
      Text("BAY 04 • SUPERCHARGER", fontSize = 18.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF8FAFC))
      Row(
        modifier = Modifier.padding(horizontal = 10.dp).height(26.dp).background(Color(0xFF064E3B), RoundedCornerShape(13.dp)),
        verticalAlignment = Alignment.CenterVertically
      ) {
        Text("248 kW PEAK", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = Color(0xFF34D399))
      }
    }
    Row(
      modifier = Modifier.width(340.dp).height(48.dp),
      horizontalArrangement = Arrangement.spacedBy(10.dp),
      verticalAlignment = Alignment.Bottom
    ) {
      Text("82%", fontSize = 40.sp, fontWeight = FontWeight.Bold, color = Color(0xFF38BDF8))
      Text("264 mi range • 11 min to 90%", fontSize = 15.sp, color = Color(0xFF94A3B8))
    }
    Row(
      modifier = Modifier.width(340.dp).height(14.dp).background(Color(0xFF1E293B), RoundedCornerShape(7.dp))
    ) {
      Box(modifier = Modifier.width(278.dp).height(14.dp).background(Color(0xFF10B981), RoundedCornerShape(7.dp)))
    }
    Row(
      modifier = Modifier.width(340.dp).height(64.dp),
      horizontalArrangement = Arrangement.SpaceBetween
    ) {
      Column(
        modifier = Modifier.width(106.dp).height(64.dp).padding(10.dp).background(Color(0xFF1E293B), RoundedCornerShape(10.dp)),
        verticalArrangement = Arrangement.Center
      ) {
        Text("DELIVERED", fontSize = 11.sp, color = Color(0xFF94A3B8))
        Text("44.8 kWh", fontSize = 16.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF8FAFC))
      }
      Column(
        modifier = Modifier.width(106.dp).height(64.dp).padding(10.dp).background(Color(0xFF1E293B), RoundedCornerShape(10.dp)),
        verticalArrangement = Arrangement.Center
      ) {
        Text("BATTERY TEMP", fontSize = 11.sp, color = Color(0xFF94A3B8))
        Text("98°F OPT", fontSize = 16.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF8FAFC))
      }
      Column(
        modifier = Modifier.width(106.dp).height(64.dp).padding(10.dp).background(Color(0xFF1E293B), RoundedCornerShape(10.dp)),
        verticalArrangement = Arrangement.Center
      ) {
        Text("SESSION FEE", fontSize = 11.sp, color = Color(0xFF94A3B8))
        Text("$14.30", fontSize = 16.sp, fontWeight = FontWeight.Bold, color = Color(0xFF34D399))
      }
    }
  }
}
`,
    dart: `import 'package:flutter/material.dart';

class EvChargingCard extends StatelessWidget {
  const EvChargingCard({super.key});

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 380,
      height: 240,
      padding: const EdgeInsets.all(20),
      color: const Color(0xFF0F172A),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 340,
            height: 32,
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              crossAxisAlignment: CrossAxisAlignment.center,
              children: [
                const Text('BAY 04 • SUPERCHARGER', style: TextStyle(fontSize: 18, fontWeight: FontWeight.bold, color: Color(0xFFF8FAFC))),
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 10),
                  height: 26,
                  decoration: BoxDecoration(color: const Color(0xFF064E3B), borderRadius: BorderRadius.circular(13)),
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.center,
                    children: const [
                      Text('248 kW PEAK', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: Color(0xFF34D399))),
                    ],
                  ),
                ),
              ],
            ),
          ),
          const SizedBox(height: 14),
          SizedBox(
            width: 340,
            height: 48,
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.baseline,
              textBaseline: TextBaseline.alphabetic,
              children: const [
                Text('82%', style: TextStyle(fontSize: 40, fontWeight: FontWeight.bold, color: Color(0xFF38BDF8))),
                SizedBox(width: 10),
                Text('264 mi range • 11 min to 90%', style: TextStyle(fontSize: 15, color: Color(0xFF94A3B8))),
              ],
            ),
          ),
          const SizedBox(height: 14),
          Container(
            width: 340,
            height: 14,
            decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(7)),
            child: Row(
              children: [
                Container(
                  width: 278,
                  height: 14,
                  decoration: BoxDecoration(color: const Color(0xFF10B981), borderRadius: BorderRadius.circular(7)),
                ),
              ],
            ),
          ),
          const SizedBox(height: 14),
          SizedBox(
            width: 340,
            height: 64,
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                Container(
                  width: 106,
                  height: 64,
                  padding: const EdgeInsets.all(10),
                  decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(10)),
                  child: Column(
                    mainAxisAlignment: MainAxisAlignment.center,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: const [
                      Text('DELIVERED', style: TextStyle(fontSize: 11, color: Color(0xFF94A3B8))),
                      Text('44.8 kWh', style: TextStyle(fontSize: 16, fontWeight: FontWeight.bold, color: Color(0xFFF8FAFC))),
                    ],
                  ),
                ),
                Container(
                  width: 106,
                  height: 64,
                  padding: const EdgeInsets.all(10),
                  decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(10)),
                  child: Column(
                    mainAxisAlignment: MainAxisAlignment.center,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: const [
                      Text('BATTERY TEMP', style: TextStyle(fontSize: 11, color: Color(0xFF94A3B8))),
                      Text('98°F OPT', style: TextStyle(fontSize: 16, fontWeight: FontWeight.bold, color: Color(0xFFF8FAFC))),
                    ],
                  ),
                ),
                Container(
                  width: 106,
                  height: 64,
                  padding: const EdgeInsets.all(10),
                  decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(10)),
                  child: Column(
                    mainAxisAlignment: MainAxisAlignment.center,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: const [
                      Text('SESSION FEE', style: TextStyle(fontSize: 11, color: Color(0xFF94A3B8))),
                      Text('\\$14.30', style: TextStyle(fontSize: 16, fontWeight: FontWeight.bold, color: Color(0xFF34D399))),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
`,
    swift: `import SwiftUI

struct EvChargingCard: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text("BAY 04 • SUPERCHARGER")
                    .font(.system(size: 18, weight: .bold))
                    .foregroundStyle(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
                Spacer()
                HStack {
                    Text("248 kW PEAK")
                        .font(.system(size: 12, weight: .bold))
                        .foregroundStyle(Color(red: 52 / 255, green: 211 / 255, blue: 153 / 255))
                }
                .padding(.horizontal, 10)
                .frame(height: 26)
                .background(Color(red: 6 / 255, green: 78 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 13))
            }
            .frame(width: 340, height: 32)

            HStack(alignment: .bottom, spacing: 10) {
                Text("82%")
                    .font(.system(size: 40, weight: .bold))
                    .foregroundStyle(Color(red: 56 / 255, green: 189 / 255, blue: 248 / 255))
                Text("264 mi range • 11 min to 90%")
                    .font(.system(size: 15))
                    .foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
            }
            .frame(width: 340, height: 48, alignment: .leading)

            HStack(spacing: 0) {
                RoundedRectangle(cornerRadius: 7)
                    .fill(Color(red: 16 / 255, green: 185 / 255, blue: 129 / 255))
                    .frame(width: 278, height: 14)
                Spacer(minLength: 0)
            }
            .frame(width: 340, height: 14)
            .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
            .clipShape(RoundedRectangle(cornerRadius: 7))

            HStack(spacing: 10) {
                VStack(alignment: .leading) {
                    Text("DELIVERED").font(.system(size: 11)).foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                    Text("44.8 kWh").font(.system(size: 16, weight: .bold)).foregroundStyle(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
                }
                .padding(10)
                .frame(width: 106, height: 64, alignment: .leading)
                .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 10))

                VStack(alignment: .leading) {
                    Text("BATTERY TEMP").font(.system(size: 11)).foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                    Text("98°F OPT").font(.system(size: 16, weight: .bold)).foregroundStyle(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
                }
                .padding(10)
                .frame(width: 106, height: 64, alignment: .leading)
                .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 10))

                VStack(alignment: .leading) {
                    Text("SESSION FEE").font(.system(size: 11)).foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                    Text("$14.30").font(.system(size: 16, weight: .bold)).foregroundStyle(Color(red: 52 / 255, green: 211 / 255, blue: 153 / 255))
                }
                .padding(10)
                .frame(width: 106, height: 64, alignment: .leading)
                .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 10))
            }
            .frame(width: 340, height: 64)
        }
        .padding(20)
        .frame(width: 380, height: 240)
        .background(Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255))
    }
}
`,
  },
  p2c_03: {
    jsx: `export default function GitPullRequestReviewCard() {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 400, height: 360, padding: 18, gap: 12, backgroundColor: '#0F172A' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 30 }}>
        <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', paddingLeft: 10, paddingRight: 10, height: 26, backgroundColor: '#8B5CF6', borderRadius: 13 }}>
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#FFFFFF' }}>Merged</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', gap: 8 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#10B981' }}>+184</span>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#EF4444' }}>-42</span>
        </div>
      </div>
      <span style={{ fontSize: 16, fontWeight: 'bold', color: '#F8FAFC' }}>feat(layout): subpixel flex solver #1408</span>
      <div style={{ display: 'flex', flexDirection: 'column', gap: 8, width: 364 }}>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 42, paddingLeft: 12, paddingRight: 12, backgroundColor: '#1E293B', borderRadius: 8 }}>
          <span style={{ fontSize: 13, color: '#E2E8F0' }}>core/src/flex_solver.rs</span>
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#10B981' }}>+112 / -18</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 42, paddingLeft: 12, paddingRight: 12, backgroundColor: '#1E293B', borderRadius: 8 }}>
          <span style={{ fontSize: 13, color: '#E2E8F0' }}>core/src/text_measure.rs</span>
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#10B981' }}>+48 / -14</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 42, paddingLeft: 12, paddingRight: 12, backgroundColor: '#1E293B', borderRadius: 8 }}>
          <span style={{ fontSize: 13, color: '#E2E8F0' }}>tools/src/render_audit.rs</span>
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#10B981' }}>+24 / -10</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', gap: 10, width: 364, height: 34, alignItems: 'center' }}>
        <span style={{ fontSize: 12, fontWeight: 'bold', color: '#34D399' }}>LGTM</span>
        <span style={{ fontSize: 12, fontWeight: 'bold', color: '#38BDF8' }}>Approved</span>
        <span style={{ fontSize: 12, fontWeight: 'bold', color: '#A78BFA' }}>CI Green</span>
      </div>
    </div>
  );
}
`,
    kt: `package com.example.evals

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*

@Composable
fun GitPullRequestReviewCard() {
  Column(
    modifier = Modifier.width(400.dp).height(360.dp).padding(18.dp).background(Color(0xFF0F172A)),
    verticalArrangement = Arrangement.spacedBy(12.dp)
  ) {
    Row(
      modifier = Modifier.width(364.dp).height(30.dp),
      horizontalArrangement = Arrangement.SpaceBetween,
      verticalAlignment = Alignment.CenterVertically
    ) {
      Box(
        modifier = Modifier.padding(horizontal = 10.dp).height(26.dp).background(Color(0xFF8B5CF6), RoundedCornerShape(13.dp)),
        contentAlignment = Alignment.Center
      ) {
        Text("Merged", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
      }
      Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("+184", fontSize = 13.sp, fontWeight = FontWeight.Bold, color = Color(0xFF10B981))
        Text("-42", fontSize = 13.sp, fontWeight = FontWeight.Bold, color = Color(0xFFEF4444))
      }
    }
    Text("feat(layout): subpixel flex solver #1408", fontSize = 16.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF8FAFC))
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
      Row(
        modifier = Modifier.width(364.dp).height(42.dp).padding(horizontal = 12.dp).background(Color(0xFF1E293B), RoundedCornerShape(8.dp)),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically
      ) {
        Text("core/src/flex_solver.rs", fontSize = 13.sp, color = Color(0xFFE2E8F0))
        Text("+112 / -18", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = Color(0xFF10B981))
      }
      Row(
        modifier = Modifier.width(364.dp).height(42.dp).padding(horizontal = 12.dp).background(Color(0xFF1E293B), RoundedCornerShape(8.dp)),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically
      ) {
        Text("core/src/text_measure.rs", fontSize = 13.sp, color = Color(0xFFE2E8F0))
        Text("+48 / -14", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = Color(0xFF10B981))
      }
      Row(
        modifier = Modifier.width(364.dp).height(42.dp).padding(horizontal = 12.dp).background(Color(0xFF1E293B), RoundedCornerShape(8.dp)),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically
      ) {
        Text("tools/src/render_audit.rs", fontSize = 13.sp, color = Color(0xFFE2E8F0))
        Text("+24 / -10", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = Color(0xFF10B981))
      }
    }
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
      Text("LGTM", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = Color(0xFF34D399))
      Text("Approved", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = Color(0xFF38BDF8))
      Text("CI Green", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = Color(0xFFA78BFA))
    }
  }
}
`,
    dart: `import 'package:flutter/material.dart';

class GitPullRequestReviewCard extends StatelessWidget {
  const GitPullRequestReviewCard({super.key});

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 400,
      height: 360,
      padding: const EdgeInsets.all(18),
      color: const Color(0xFF0F172A),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
                decoration: BoxDecoration(color: const Color(0xFF8B5CF6), borderRadius: BorderRadius.circular(13)),
                child: const Text('Merged', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))),
              ),
              Row(
                children: const [
                  Text('+184', style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold, color: Color(0xFF10B981))),
                  SizedBox(width: 8),
                  Text('-42', style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold, color: Color(0xFFEF4444))),
                ],
              ),
            ],
          ),
          const SizedBox(height: 12),
          const Text('feat(layout): subpixel flex solver #1408', style: TextStyle(fontSize: 16, fontWeight: FontWeight.bold, color: Color(0xFFF8FAFC))),
          const SizedBox(height: 12),
          Container(
            width: 364,
            height: 42,
            padding: const EdgeInsets.symmetric(horizontal: 12),
            decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(8)),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: const [
                Text('core/src/flex_solver.rs', style: TextStyle(fontSize: 13, color: Color(0xFFE2E8F0))),
                Text('+112 / -18', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: Color(0xFF10B981))),
              ],
            ),
          ),
          const SizedBox(height: 8),
          Container(
            width: 364,
            height: 42,
            padding: const EdgeInsets.symmetric(horizontal: 12),
            decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(8)),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: const [
                Text('core/src/text_measure.rs', style: TextStyle(fontSize: 13, color: Color(0xFFE2E8F0))),
                Text('+48 / -14', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: Color(0xFF10B981))),
              ],
            ),
          ),
          const SizedBox(height: 8),
          Container(
            width: 364,
            height: 42,
            padding: const EdgeInsets.symmetric(horizontal: 12),
            decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(8)),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: const [
                Text('tools/src/render_audit.rs', style: TextStyle(fontSize: 13, color: Color(0xFFE2E8F0))),
                Text('+24 / -10', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: Color(0xFF10B981))),
              ],
            ),
          ),
          const SizedBox(height: 12),
          Row(
            children: const [
              Text('LGTM', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: Color(0xFF34D399))),
              SizedBox(width: 10),
              Text('Approved', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: Color(0xFF38BDF8))),
              SizedBox(width: 10),
              Text('CI Green', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: Color(0xFFA78BFA))),
            ],
          ),
        ],
      ),
    );
  }
}
`,
    swift: `import SwiftUI

struct GitPullRequestReviewCard: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                HStack {
                    Text("Merged")
                        .font(.system(size: 12, weight: .bold))
                        .foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255))
                }
                .padding(.horizontal, 10)
                .frame(height: 26)
                .background(Color(red: 139 / 255, green: 92 / 255, blue: 246 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 13))

                Spacer()

                HStack(spacing: 8) {
                    Text("+184")
                        .font(.system(size: 13, weight: .bold))
                        .foregroundStyle(Color(red: 16 / 255, green: 185 / 255, blue: 129 / 255))
                    Text("-42")
                        .font(.system(size: 13, weight: .bold))
                        .foregroundStyle(Color(red: 239 / 255, green: 68 / 255, blue: 68 / 255))
                }
            }
            .frame(width: 364, height: 30)

            Text("feat(layout): subpixel flex solver #1408")
                .font(.system(size: 16, weight: .bold))
                .foregroundStyle(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))

            VStack(spacing: 8) {
                HStack {
                    Text("core/src/flex_solver.rs").font(.system(size: 13)).foregroundStyle(Color(red: 226 / 255, green: 232 / 255, blue: 240 / 255))
                    Spacer()
                    Text("+112 / -18").font(.system(size: 12, weight: .bold)).foregroundStyle(Color(red: 16 / 255, green: 185 / 255, blue: 129 / 255))
                }
                .padding(.horizontal, 12)
                .frame(width: 364, height: 42)
                .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 8))

                HStack {
                    Text("core/src/text_measure.rs").font(.system(size: 13)).foregroundStyle(Color(red: 226 / 255, green: 232 / 255, blue: 240 / 255))
                    Spacer()
                    Text("+48 / -14").font(.system(size: 12, weight: .bold)).foregroundStyle(Color(red: 16 / 255, green: 185 / 255, blue: 129 / 255))
                }
                .padding(.horizontal, 12)
                .frame(width: 364, height: 42)
                .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 8))

                HStack {
                    Text("tools/src/render_audit.rs").font(.system(size: 13)).foregroundStyle(Color(red: 226 / 255, green: 232 / 255, blue: 240 / 255))
                    Spacer()
                    Text("+24 / -10").font(.system(size: 12, weight: .bold)).foregroundStyle(Color(red: 16 / 255, green: 185 / 255, blue: 129 / 255))
                }
                .padding(.horizontal, 12)
                .frame(width: 364, height: 42)
                .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 8))
            }

            HStack(spacing: 10) {
                Text("LGTM").font(.system(size: 12, weight: .bold)).foregroundStyle(Color(red: 52 / 255, green: 211 / 255, blue: 153 / 255))
                Text("Approved").font(.system(size: 12, weight: .bold)).foregroundStyle(Color(red: 56 / 255, green: 189 / 255, blue: 248 / 255))
                Text("CI Green").font(.system(size: 12, weight: .bold)).foregroundStyle(Color(red: 167 / 255, green: 139 / 255, blue: 250 / 255))
            }
            .frame(width: 364, height: 34, alignment: .leading)
        }
        .padding(18)
        .frame(width: 400, height: 360)
        .background(Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255))
    }
}
`,
  },
  p2c_05: {
    jsx: `export default function CloudClusterTelemetryCard() {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 400, height: 400, padding: 18, gap: 12, backgroundColor: '#0F172A' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 30 }}>
        <span style={{ fontSize: 16, fontWeight: 'bold', color: '#F8FAFC' }}>us-west4-prod-01</span>
        <span style={{ fontSize: 12, fontWeight: 'bold', color: '#34D399' }}>HEALTHY</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', flexWrap: 'wrap', gap: 8, width: 364 }}>
        <div style={{ paddingLeft: 8, paddingRight: 8, paddingTop: 4, paddingBottom: 4, backgroundColor: '#1E293B', borderRadius: 6 }}>
          <span style={{ fontSize: 11, color: '#94A3B8' }}>arm64</span>
        </div>
        <div style={{ paddingLeft: 8, paddingRight: 8, paddingTop: 4, paddingBottom: 4, backgroundColor: '#1E293B', borderRadius: 6 }}>
          <span style={{ fontSize: 11, color: '#94A3B8' }}>nvme-tier</span>
        </div>
        <div style={{ paddingLeft: 8, paddingRight: 8, paddingTop: 4, paddingBottom: 4, backgroundColor: '#1E293B', borderRadius: 6 }}>
          <span style={{ fontSize: 11, color: '#94A3B8' }}>spot-pool</span>
        </div>
        <div style={{ paddingLeft: 8, paddingRight: 8, paddingTop: 4, paddingBottom: 4, backgroundColor: '#1E293B', borderRadius: 6 }}>
          <span style={{ fontSize: 11, color: '#94A3B8' }}>istio-mesh</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 364, gap: 10 }}>
        <div style={{ display: 'flex', flexDirection: 'column', width: 177, padding: 12, backgroundColor: '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 11, color: '#94A3B8' }}>CPU</span>
          <span style={{ fontSize: 20, fontWeight: 'bold', color: '#38BDF8' }}>64%</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', width: 177, padding: 12, backgroundColor: '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 11, color: '#94A3B8' }}>MEMORY</span>
          <span style={{ fontSize: 20, fontWeight: 'bold', color: '#A78BFA' }}>71%</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 364, gap: 10 }}>
        <div style={{ display: 'flex', flexDirection: 'column', width: 177, padding: 12, backgroundColor: '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 11, color: '#94A3B8' }}>P99 LATENCY</span>
          <span style={{ fontSize: 20, fontWeight: 'bold', color: '#34D399' }}>11.4ms</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', width: 177, padding: 12, backgroundColor: '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 11, color: '#94A3B8' }}>ERROR RATE</span>
          <span style={{ fontSize: 20, fontWeight: 'bold', color: '#F8FAFC' }}>0.02%</span>
        </div>
      </div>
      <svg width="364" height="68" viewBox="0 0 364 68">
        <polyline points="8,54 68,42 128,48 188,26 248,32 308,18 356,22" fill="none" stroke="#38BDF8" strokeWidth="3" />
      </svg>
    </div>
  );
}
`,
    kt: `package com.example.evals

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*

@Composable
fun CloudClusterTelemetryCard() {
  Column(
    modifier = Modifier.width(400.dp).height(400.dp).padding(18.dp).background(Color(0xFF0F172A)),
    verticalArrangement = Arrangement.spacedBy(12.dp)
  ) {
    Row(
      modifier = Modifier.width(364.dp).height(30.dp),
      horizontalArrangement = Arrangement.SpaceBetween,
      verticalAlignment = Alignment.CenterVertically
    ) {
      Text("us-west4-prod-01", fontSize = 16.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF8FAFC))
      Text("HEALTHY", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = Color(0xFF34D399))
    }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
      Text("arm64", fontSize = 11.sp, color = Color(0xFF94A3B8))
      Text("nvme-tier", fontSize = 11.sp, color = Color(0xFF94A3B8))
      Text("spot-pool", fontSize = 11.sp, color = Color(0xFF94A3B8))
      Text("istio-mesh", fontSize = 11.sp, color = Color(0xFF94A3B8))
    }
    Row(modifier = Modifier.width(364.dp), horizontalArrangement = Arrangement.SpaceBetween) {
      Column(modifier = Modifier.width(177.dp).padding(12.dp).background(Color(0xFF1E293B), RoundedCornerShape(10.dp))) {
        Text("CPU", fontSize = 11.sp, color = Color(0xFF94A3B8))
        Text("64%", fontSize = 20.sp, fontWeight = FontWeight.Bold, color = Color(0xFF38BDF8))
      }
      Column(modifier = Modifier.width(177.dp).padding(12.dp).background(Color(0xFF1E293B), RoundedCornerShape(10.dp))) {
        Text("MEMORY", fontSize = 11.sp, color = Color(0xFF94A3B8))
        Text("71%", fontSize = 20.sp, fontWeight = FontWeight.Bold, color = Color(0xFFA78BFA))
      }
    }
    Row(modifier = Modifier.width(364.dp), horizontalArrangement = Arrangement.SpaceBetween) {
      Column(modifier = Modifier.width(177.dp).padding(12.dp).background(Color(0xFF1E293B), RoundedCornerShape(10.dp))) {
        Text("P99 LATENCY", fontSize = 11.sp, color = Color(0xFF94A3B8))
        Text("11.4ms", fontSize = 20.sp, fontWeight = FontWeight.Bold, color = Color(0xFF34D399))
      }
      Column(modifier = Modifier.width(177.dp).padding(12.dp).background(Color(0xFF1E293B), RoundedCornerShape(10.dp))) {
        Text("ERROR RATE", fontSize = 11.sp, color = Color(0xFF94A3B8))
        Text("0.02%", fontSize = 20.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF8FAFC))
      }
    }
    Canvas(modifier = Modifier.width(364.dp).height(68.dp)) {
      val path = Path()
      path.moveTo(8f, 54f)
      path.lineTo(68f, 42f)
      path.lineTo(128f, 48f)
      path.lineTo(188f, 26f)
      path.lineTo(248f, 32f)
      path.lineTo(308f, 18f)
      path.lineTo(356f, 22f)
      drawPath(path, color = Color(0xFF38BDF8), style = Stroke(width = 3f))
    }
  }
}
`,
    dart: `import 'package:flutter/material.dart';

class CloudClusterTelemetryCard extends StatelessWidget {
  const CloudClusterTelemetryCard({super.key});

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 400,
      height: 400,
      padding: const EdgeInsets.all(18),
      color: const Color(0xFF0F172A),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: const [
              Text('us-west4-prod-01', style: TextStyle(fontSize: 16, fontWeight: FontWeight.bold, color: Color(0xFFF8FAFC))),
              Text('HEALTHY', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: Color(0xFF34D399))),
            ],
          ),
          const SizedBox(height: 12),
          Wrap(
            spacing: 8,
            children: const [
              Text('arm64', style: TextStyle(fontSize: 11, color: Color(0xFF94A3B8))),
              Text('nvme-tier', style: TextStyle(fontSize: 11, color: Color(0xFF94A3B8))),
              Text('spot-pool', style: TextStyle(fontSize: 11, color: Color(0xFF94A3B8))),
              Text('istio-mesh', style: TextStyle(fontSize: 11, color: Color(0xFF94A3B8))),
            ],
          ),
          const SizedBox(height: 12),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Container(
                width: 177,
                padding: const EdgeInsets.all(12),
                decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(10)),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: const [
                    Text('CPU', style: TextStyle(fontSize: 11, color: Color(0xFF94A3B8))),
                    Text('64%', style: TextStyle(fontSize: 20, fontWeight: FontWeight.bold, color: Color(0xFF38BDF8))),
                  ],
                ),
              ),
              Container(
                width: 177,
                padding: const EdgeInsets.all(12),
                decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(10)),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: const [
                    Text('MEMORY', style: TextStyle(fontSize: 11, color: Color(0xFF94A3B8))),
                    Text('71%', style: TextStyle(fontSize: 20, fontWeight: FontWeight.bold, color: Color(0xFFA78BFA))),
                  ],
                ),
              ),
            ],
          ),
          const SizedBox(height: 12),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Container(
                width: 177,
                padding: const EdgeInsets.all(12),
                decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(10)),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: const [
                    Text('P99 LATENCY', style: TextStyle(fontSize: 11, color: Color(0xFF94A3B8))),
                    Text('11.4ms', style: TextStyle(fontSize: 20, fontWeight: FontWeight.bold, color: Color(0xFF34D399))),
                  ],
                ),
              ),
              Container(
                width: 177,
                padding: const EdgeInsets.all(12),
                decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(10)),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: const [
                    Text('ERROR RATE', style: TextStyle(fontSize: 11, color: Color(0xFF94A3B8))),
                    Text('0.02%', style: TextStyle(fontSize: 20, fontWeight: FontWeight.bold, color: Color(0xFFF8FAFC))),
                  ],
                ),
              ),
            ],
          ),
          const SizedBox(height: 12),
          Container(
            width: 364,
            height: 54,
            decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(10)),
            alignment: Alignment.center,
            child: const Text('Throughput: 14.2k req/s', style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold, color: Color(0xFF38BDF8))),
          ),
        ],
      ),
    );
  }
}
`,
    swift: `import SwiftUI

struct CloudClusterTelemetryCard: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("us-west4-prod-01")
                    .font(.system(size: 16, weight: .bold))
                    .foregroundStyle(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
                Spacer()
                Text("HEALTHY")
                    .font(.system(size: 12, weight: .bold))
                    .foregroundStyle(Color(red: 52 / 255, green: 211 / 255, blue: 153 / 255))
            }
            .frame(width: 364, height: 30)

            HStack(spacing: 8) {
                Text("arm64").font(.system(size: 11)).foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                Text("nvme-tier").font(.system(size: 11)).foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                Text("spot-pool").font(.system(size: 11)).foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                Text("istio-mesh").font(.system(size: 11)).foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
            }
            .frame(width: 364, alignment: .leading)

            HStack(spacing: 10) {
                VStack(alignment: .leading) {
                    Text("CPU").font(.system(size: 11)).foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                    Text("64%").font(.system(size: 20, weight: .bold)).foregroundStyle(Color(red: 56 / 255, green: 189 / 255, blue: 248 / 255))
                }
                .padding(12)
                .frame(width: 177, alignment: .leading)
                .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 10))

                VStack(alignment: .leading) {
                    Text("MEMORY").font(.system(size: 11)).foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                    Text("71%").font(.system(size: 20, weight: .bold)).foregroundStyle(Color(red: 167 / 255, green: 139 / 255, blue: 250 / 255))
                }
                .padding(12)
                .frame(width: 177, alignment: .leading)
                .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 10))
            }
            .frame(width: 364)

            HStack(spacing: 10) {
                VStack(alignment: .leading) {
                    Text("P99 LATENCY").font(.system(size: 11)).foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                    Text("11.4ms").font(.system(size: 20, weight: .bold)).foregroundStyle(Color(red: 52 / 255, green: 211 / 255, blue: 153 / 255))
                }
                .padding(12)
                .frame(width: 177, alignment: .leading)
                .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 10))

                VStack(alignment: .leading) {
                    Text("ERROR RATE").font(.system(size: 11)).foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                    Text("0.02%").font(.system(size: 20, weight: .bold)).foregroundStyle(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
                }
                .padding(12)
                .frame(width: 177, alignment: .leading)
                .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 10))
            }
            .frame(width: 364)

            HStack {
                Text("Throughput: 14.2k req/s")
                    .font(.system(size: 13, weight: .bold))
                    .foregroundStyle(Color(red: 56 / 255, green: 189 / 255, blue: 248 / 255))
            }
            .frame(width: 364, height: 54)
            .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
            .clipShape(RoundedRectangle(cornerRadius: 10))
        }
        .padding(18)
        .frame(width: 400, height: 400)
        .background(Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255))
    }
}
`,
  },
  p2c_06: {
    jsx: `export default function SmartThermostatController() {
  const [temp, setTemp] = useState(70);
  const [mode, setMode] = useState('Cool');
  const accent = mode === 'Heat' ? '#F97316' : mode === 'Cool' ? '#38BDF8' : '#10B981';
  return (
    <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', width: 380, height: 440, padding: 20, backgroundColor: '#0F172A' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 340, height: 52, gap: 10 }}>
        <div onClick={() => setMode('Heat')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 106, height: 52, backgroundColor: mode === 'Heat' ? '#EA580C' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Heat</span>
        </div>
        <div onClick={() => setMode('Cool')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 106, height: 52, backgroundColor: mode === 'Cool' ? '#0284C7' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Cool</span>
        </div>
        <div onClick={() => setMode('Eco')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 106, height: 52, backgroundColor: mode === 'Eco' ? '#059669' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Eco</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', justifyContent: 'center', width: 340, height: 180, backgroundColor: '#1E293B', borderRadius: 16, gap: 8 }}>
        <span style={{ fontSize: 14, fontWeight: 'bold', color: accent }}>{mode} Mode • 46% Humidity</span>
        <span style={{ fontSize: 48, fontWeight: 'bold', color: '#FFFFFF' }}>{temp}°F</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-around', alignItems: 'center', width: 340, height: 64 }}>
        <div onClick={() => setTemp(temp - 1)} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 96, height: 56, backgroundColor: '#334155', borderRadius: 12 }}>
          <span style={{ fontSize: 24, fontWeight: 'bold', color: '#FFFFFF' }}>-</span>
        </div>
        <div onClick={() => setTemp(temp + 1)} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 96, height: 56, backgroundColor: '#2563EB', borderRadius: 12 }}>
          <span style={{ fontSize: 24, fontWeight: 'bold', color: '#FFFFFF' }}>+</span>
        </div>
      </div>
    </div>
  );
}
`,
    kt: `package com.example.evals

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*

@Composable
fun SmartThermostatController() {
  var temp by remember { mutableIntStateOf(70) }
  var mode by remember { mutableStateOf("Cool") }
  Column(
    modifier = Modifier.width(380.dp).height(440.dp).padding(20.dp).background(Color(0xFF0F172A)),
    verticalArrangement = Arrangement.SpaceBetween
  ) {
    Row(modifier = Modifier.width(340.dp).height(52.dp), horizontalArrangement = Arrangement.SpaceBetween) {
      Box(
        modifier = Modifier.width(106.dp).height(52.dp).background(if (mode == "Heat") Color(0xFFEA580C) else Color(0xFF1E293B), RoundedCornerShape(10.dp)).clickable { mode = "Heat" },
        contentAlignment = Alignment.Center
      ) { Text("Heat", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF)) }
      Box(
        modifier = Modifier.width(106.dp).height(52.dp).background(if (mode == "Cool") Color(0xFF0284C7) else Color(0xFF1E293B), RoundedCornerShape(10.dp)).clickable { mode = "Cool" },
        contentAlignment = Alignment.Center
      ) { Text("Cool", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF)) }
      Box(
        modifier = Modifier.width(106.dp).height(52.dp).background(if (mode == "Eco") Color(0xFF059669) else Color(0xFF1E293B), RoundedCornerShape(10.dp)).clickable { mode = "Eco" },
        contentAlignment = Alignment.Center
      ) { Text("Eco", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF)) }
    }
    Column(
      modifier = Modifier.width(340.dp).height(180.dp).background(Color(0xFF1E293B), RoundedCornerShape(16.dp)),
      horizontalAlignment = Alignment.CenterHorizontally,
      verticalArrangement = Arrangement.Center
    ) {
      Text("$mode Mode • 46% Humidity", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFF38BDF8))
      Text("$temp°F", fontSize = 48.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
    }
    Row(modifier = Modifier.width(340.dp).height(64.dp), horizontalArrangement = Arrangement.SpaceAround, verticalAlignment = Alignment.CenterVertically) {
      Box(
        modifier = Modifier.width(96.dp).height(56.dp).background(Color(0xFF334155), RoundedCornerShape(12.dp)).clickable { temp -= 1 },
        contentAlignment = Alignment.Center
      ) { Text("-", fontSize = 24.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF)) }
      Box(
        modifier = Modifier.width(96.dp).height(56.dp).background(Color(0xFF2563EB), RoundedCornerShape(12.dp)).clickable { temp += 1 },
        contentAlignment = Alignment.Center
      ) { Text("+", fontSize = 24.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF)) }
    }
  }
}
`,
    dart: `import 'package:flutter/material.dart';

class SmartThermostatController extends StatefulWidget {
  const SmartThermostatController({super.key});

  @override
  State<SmartThermostatController> createState() => _SmartThermostatControllerState();
}

class _SmartThermostatControllerState extends State<SmartThermostatController> {
  int temp = 70;
  String mode = 'Cool';

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 380,
      height: 440,
      padding: const EdgeInsets.all(20),
      color: const Color(0xFF0F172A),
      child: Column(
        mainAxisAlignment: MainAxisAlignment.spaceBetween,
        children: [
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              GestureDetector(
                onTap: () => setState(() { mode = 'Heat'; }),
                child: Container(
                  width: 106,
                  height: 52,
                  alignment: Alignment.center,
                  decoration: BoxDecoration(color: mode == 'Heat' ? const Color(0xFFEA580C) : const Color(0xFF1E293B), borderRadius: BorderRadius.circular(10)),
                  child: const Text('Heat', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))),
                ),
              ),
              GestureDetector(
                onTap: () => setState(() { mode = 'Cool'; }),
                child: Container(
                  width: 106,
                  height: 52,
                  alignment: Alignment.center,
                  decoration: BoxDecoration(color: mode == 'Cool' ? const Color(0xFF0284C7) : const Color(0xFF1E293B), borderRadius: BorderRadius.circular(10)),
                  child: const Text('Cool', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))),
                ),
              ),
              GestureDetector(
                onTap: () => setState(() { mode = 'Eco'; }),
                child: Container(
                  width: 106,
                  height: 52,
                  alignment: Alignment.center,
                  decoration: BoxDecoration(color: mode == 'Eco' ? const Color(0xFF059669) : const Color(0xFF1E293B), borderRadius: BorderRadius.circular(10)),
                  child: const Text('Eco', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))),
                ),
              ),
            ],
          ),
          Container(
            width: 340,
            height: 180,
            alignment: Alignment.center,
            decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(16)),
            child: Column(
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                Text('$mode Mode • 46% Humidity', style: const TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFF38BDF8))),
                const SizedBox(height: 8),
                Text('$temp°F', style: const TextStyle(fontSize: 48, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))),
              ],
            ),
          ),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceAround,
            children: [
              GestureDetector(
                onTap: () => setState(() { temp -= 1; }),
                child: Container(
                  width: 96,
                  height: 56,
                  alignment: Alignment.center,
                  decoration: BoxDecoration(color: const Color(0xFF334155), borderRadius: BorderRadius.circular(12)),
                  child: const Text('-', style: TextStyle(fontSize: 24, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))),
                ),
              ),
              GestureDetector(
                onTap: () => setState(() { temp += 1; }),
                child: Container(
                  width: 96,
                  height: 56,
                  alignment: Alignment.center,
                  decoration: BoxDecoration(color: const Color(0xFF2563EB), borderRadius: BorderRadius.circular(12)),
                  child: const Text('+', style: TextStyle(fontSize: 24, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }
}
`,
    swift: `import SwiftUI

struct SmartThermostatController: View {
    @State private var temp = 70
    @State private var mode = "Cool"

    var body: some View {
        VStack {
            HStack(spacing: 10) {
                HStack {
                    Text("Heat").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255))
                }
                .frame(width: 106, height: 52)
                .background(mode == "Heat" ? Color(red: 234 / 255, green: 88 / 255, blue: 12 / 255) : Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 10))
                .onTapGesture { mode = "Heat" }

                HStack {
                    Text("Cool").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255))
                }
                .frame(width: 106, height: 52)
                .background(mode == "Cool" ? Color(red: 2 / 255, green: 132 / 255, blue: 199 / 255) : Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 10))
                .onTapGesture { mode = "Cool" }

                HStack {
                    Text("Eco").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255))
                }
                .frame(width: 106, height: 52)
                .background(mode == "Eco" ? Color(red: 5 / 255, green: 150 / 255, blue: 105 / 255) : Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 10))
                .onTapGesture { mode = "Eco" }
            }
            .frame(width: 340, height: 52)

            Spacer()

            VStack(spacing: 8) {
                Text("\\(mode) Mode • 46% Humidity")
                    .font(.system(size: 14, weight: .bold))
                    .foregroundStyle(Color(red: 56 / 255, green: 189 / 255, blue: 248 / 255))
                Text("\\(temp)°F")
                    .font(.system(size: 48, weight: .bold))
                    .foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255))
            }
            .frame(width: 340, height: 180)
            .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
            .clipShape(RoundedRectangle(cornerRadius: 16))

            Spacer()

            HStack(spacing: 48) {
                HStack {
                    Text("-").font(.system(size: 24, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255))
                }
                .frame(width: 96, height: 56)
                .background(Color(red: 51 / 255, green: 65 / 255, blue: 85 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 12))
                .onTapGesture { temp -= 1 }

                HStack {
                    Text("+").font(.system(size: 24, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255))
                }
                .frame(width: 96, height: 56)
                .background(Color(red: 37 / 255, green: 99 / 255, blue: 235 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 12))
                .onTapGesture { temp += 1 }
            }
            .frame(width: 340, height: 64)
        }
        .padding(20)
        .frame(width: 380, height: 440)
        .background(Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255))
    }
}
`,
  },
  p2c_09: {
    jsx: `export default function IncidentTriageBoard() {
  const [filter, setFilter] = useState('All');
  const [acked, setAcked] = useState(false);
  return (
    <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', width: 400, height: 460, padding: 16, backgroundColor: '#0F172A' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 368, height: 34 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#F8FAFC' }}>ON-CALL INCIDENTS</span>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: acked ? '#10B981' : '#F87171' }}>{acked ? '0 OPEN' : '2 OPEN'} • {filter}</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 368, height: 48, gap: 8 }}>
        <div onClick={() => setFilter('All')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 86, height: 48, backgroundColor: filter === 'All' ? '#2563EB' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>All</span>
        </div>
        <div onClick={() => setFilter('P0')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 86, height: 48, backgroundColor: filter === 'P0' ? '#DC2626' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>P0</span>
        </div>
        <div onClick={() => setFilter('P1')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 86, height: 48, backgroundColor: filter === 'P1' ? '#D97706' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>P1</span>
        </div>
        <div onClick={() => setFilter('P2')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 86, height: 48, backgroundColor: filter === 'P2' ? '#4F46E5' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>P2</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', gap: 10, width: 368 }}>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 368, height: 64, paddingLeft: 14, paddingRight: 14, backgroundColor: '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#F8FAFC' }}>P0: Edge Gateway 502 Spike</span>
          <span style={{ fontSize: 12, fontWeight: 'bold', color: acked ? '#10B981' : '#EF4444' }}>{acked ? 'ACKED' : 'FIRING'}</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 368, height: 64, paddingLeft: 14, paddingRight: 14, backgroundColor: '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#F8FAFC' }}>P1: Replica Lag &gt; 400ms</span>
          <span style={{ fontSize: 12, fontWeight: 'bold', color: acked ? '#10B981' : '#F59E0B' }}>{acked ? 'ACKED' : 'FIRING'}</span>
        </div>
      </div>
      <div onClick={() => setAcked(true)} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 368, height: 52, backgroundColor: acked ? '#059669' : '#2563EB', borderRadius: 12 }}>
        <span style={{ fontSize: 15, fontWeight: 'bold', color: '#FFFFFF' }}>{acked ? 'All Incidents Acknowledged' : 'Acknowledge All'}</span>
      </div>
    </div>
  );
}
`,
    kt: `package com.example.evals

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*

@Composable
fun IncidentTriageBoard() {
  var filter by remember { mutableStateOf("All") }
  var acked by remember { mutableStateOf(false) }
  Column(
    modifier = Modifier.width(400.dp).height(460.dp).padding(16.dp).background(Color(0xFF0F172A)),
    verticalArrangement = Arrangement.SpaceBetween
  ) {
    Row(modifier = Modifier.width(368.dp).height(34.dp), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
      Text("ON-CALL INCIDENTS", fontSize = 17.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF8FAFC))
      Text(if (acked) "0 OPEN • $filter" else "2 OPEN • $filter", fontSize = 13.sp, fontWeight = FontWeight.Bold, color = if (acked) Color(0xFF10B981) else Color(0xFFF87171))
    }
    Row(modifier = Modifier.width(368.dp).height(48.dp), horizontalArrangement = Arrangement.SpaceBetween) {
      Box(modifier = Modifier.width(86.dp).height(48.dp).background(if (filter == "All") Color(0xFF2563EB) else Color(0xFF1E293B), RoundedCornerShape(10.dp)).clickable { filter = "All" }, contentAlignment = Alignment.Center) {
        Text("All", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
      }
      Box(modifier = Modifier.width(86.dp).height(48.dp).background(if (filter == "P0") Color(0xFFDC2626) else Color(0xFF1E293B), RoundedCornerShape(10.dp)).clickable { filter = "P0" }, contentAlignment = Alignment.Center) {
        Text("P0", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
      }
      Box(modifier = Modifier.width(86.dp).height(48.dp).background(if (filter == "P1") Color(0xFFD97706) else Color(0xFF1E293B), RoundedCornerShape(10.dp)).clickable { filter = "P1" }, contentAlignment = Alignment.Center) {
        Text("P1", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
      }
      Box(modifier = Modifier.width(86.dp).height(48.dp).background(if (filter == "P2") Color(0xFF4F46E5) else Color(0xFF1E293B), RoundedCornerShape(10.dp)).clickable { filter = "P2" }, contentAlignment = Alignment.Center) {
        Text("P2", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
      }
    }
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
      Row(modifier = Modifier.width(368.dp).height(64.dp).padding(horizontal = 14.dp).background(Color(0xFF1E293B), RoundedCornerShape(10.dp)), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        Text("P0: Edge Gateway 502 Spike", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF8FAFC))
        Text(if (acked) "ACKED" else "FIRING", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = if (acked) Color(0xFF10B981) else Color(0xFFEF4444))
      }
      Row(modifier = Modifier.width(368.dp).height(64.dp).padding(horizontal = 14.dp).background(Color(0xFF1E293B), RoundedCornerShape(10.dp)), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        Text("P1: Replica Lag > 400ms", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF8FAFC))
        Text(if (acked) "ACKED" else "FIRING", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = if (acked) Color(0xFF10B981) else Color(0xFFF59E0B))
      }
    }
    Box(
      modifier = Modifier.width(368.dp).height(52.dp).background(if (acked) Color(0xFF059669) else Color(0xFF2563EB), RoundedCornerShape(12.dp)).clickable { acked = true },
      contentAlignment = Alignment.Center
    ) {
      Text(if (acked) "All Incidents Acknowledged" else "Acknowledge All", fontSize = 15.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
    }
  }
}
`,
    dart: `import 'package:flutter/material.dart';

class IncidentTriageBoard extends StatefulWidget {
  const IncidentTriageBoard({super.key});

  @override
  State<IncidentTriageBoard> createState() => _IncidentTriageBoardState();
}

class _IncidentTriageBoardState extends State<IncidentTriageBoard> {
  String filter = 'All';
  bool acked = false;

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 400,
      height: 460,
      padding: const EdgeInsets.all(16),
      color: const Color(0xFF0F172A),
      child: Column(
        mainAxisAlignment: MainAxisAlignment.spaceBetween,
        children: [
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              const Text('ON-CALL INCIDENTS', style: TextStyle(fontSize: 17, fontWeight: FontWeight.bold, color: Color(0xFFF8FAFC))),
              Text(acked ? '0 OPEN • $filter' : '2 OPEN • $filter', style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold, color: acked ? const Color(0xFF10B981) : const Color(0xFFF87171))),
            ],
          ),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              GestureDetector(
                onTap: () => setState(() { filter = 'All'; }),
                child: Container(width: 86, height: 48, alignment: Alignment.center, decoration: BoxDecoration(color: filter == 'All' ? const Color(0xFF2563EB) : const Color(0xFF1E293B), borderRadius: BorderRadius.circular(10)), child: const Text('All', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF)))),
              ),
              GestureDetector(
                onTap: () => setState(() { filter = 'P0'; }),
                child: Container(width: 86, height: 48, alignment: Alignment.center, decoration: BoxDecoration(color: filter == 'P0' ? const Color(0xFFDC2626) : const Color(0xFF1E293B), borderRadius: BorderRadius.circular(10)), child: const Text('P0', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF)))),
              ),
              GestureDetector(
                onTap: () => setState(() { filter = 'P1'; }),
                child: Container(width: 86, height: 48, alignment: Alignment.center, decoration: BoxDecoration(color: filter == 'P1' ? const Color(0xFFD97706) : const Color(0xFF1E293B), borderRadius: BorderRadius.circular(10)), child: const Text('P1', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF)))),
              ),
              GestureDetector(
                onTap: () => setState(() { filter = 'P2'; }),
                child: Container(width: 86, height: 48, alignment: Alignment.center, decoration: BoxDecoration(color: filter == 'P2' ? const Color(0xFF4F46E5) : const Color(0xFF1E293B), borderRadius: BorderRadius.circular(10)), child: const Text('P2', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF)))),
              ),
            ],
          ),
          Column(
            children: [
              Container(
                width: 368,
                height: 64,
                padding: const EdgeInsets.symmetric(horizontal: 14),
                decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(10)),
                child: Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    const Text('P0: Edge Gateway 502 Spike', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFF8FAFC))),
                    Text(acked ? 'ACKED' : 'FIRING', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: acked ? const Color(0xFF10B981) : const Color(0xFFEF4444))),
                  ],
                ),
              ),
              const SizedBox(height: 10),
              Container(
                width: 368,
                height: 64,
                padding: const EdgeInsets.symmetric(horizontal: 14),
                decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(10)),
                child: Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    const Text('P1: Replica Lag > 400ms', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFF8FAFC))),
                    Text(acked ? 'ACKED' : 'FIRING', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: acked ? const Color(0xFF10B981) : const Color(0xFFF59E0B))),
                  ],
                ),
              ),
            ],
          ),
          GestureDetector(
            onTap: () => setState(() { acked = true; }),
            child: Container(
              width: 368,
              height: 52,
              alignment: Alignment.center,
              decoration: BoxDecoration(color: acked ? const Color(0xFF059669) : const Color(0xFF2563EB), borderRadius: BorderRadius.circular(12)),
              child: Text(acked ? 'All Incidents Acknowledged' : 'Acknowledge All', style: const TextStyle(fontSize: 15, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))),
            ),
          ),
        ],
      ),
    );
  }
}
`,
    swift: `import SwiftUI

struct IncidentTriageBoard: View {
    @State private var filter = "All"
    @State private var acked = false

    var body: some View {
        VStack {
            HStack {
                Text("ON-CALL INCIDENTS")
                    .font(.system(size: 17, weight: .bold))
                    .foregroundStyle(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
                Spacer()
                Text(acked ? "0 OPEN • \\(filter)" : "2 OPEN • \\(filter)")
                    .font(.system(size: 13, weight: .bold))
                    .foregroundStyle(acked ? Color(red: 16 / 255, green: 185 / 255, blue: 129 / 255) : Color(red: 248 / 255, green: 113 / 255, blue: 113 / 255))
            }
            .frame(width: 368, height: 34)

            Spacer()

            HStack(spacing: 8) {
                HStack { Text("All").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255)) }
                    .frame(width: 86, height: 48)
                    .background(filter == "All" ? Color(red: 37 / 255, green: 99 / 255, blue: 235 / 255) : Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                    .onTapGesture { filter = "All" }

                HStack { Text("P0").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255)) }
                    .frame(width: 86, height: 48)
                    .background(filter == "P0" ? Color(red: 220 / 255, green: 38 / 255, blue: 38 / 255) : Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                    .onTapGesture { filter = "P0" }

                HStack { Text("P1").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255)) }
                    .frame(width: 86, height: 48)
                    .background(filter == "P1" ? Color(red: 217 / 255, green: 119 / 255, blue: 6 / 255) : Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                    .onTapGesture { filter = "P1" }

                HStack { Text("P2").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255)) }
                    .frame(width: 86, height: 48)
                    .background(filter == "P2" ? Color(red: 79 / 255, green: 70 / 255, blue: 229 / 255) : Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                    .onTapGesture { filter = "P2" }
            }
            .frame(width: 368, height: 48)

            Spacer()

            VStack(spacing: 10) {
                HStack {
                    Text("P0: Edge Gateway 502 Spike").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
                    Spacer()
                    Text(acked ? "ACKED" : "FIRING").font(.system(size: 12, weight: .bold)).foregroundStyle(acked ? Color(red: 16 / 255, green: 185 / 255, blue: 129 / 255) : Color(red: 239 / 255, green: 68 / 255, blue: 68 / 255))
                }
                .padding(.horizontal, 14)
                .frame(width: 368, height: 64)
                .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 10))

                HStack {
                    Text("P1: Replica Lag > 400ms").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
                    Spacer()
                    Text(acked ? "ACKED" : "FIRING").font(.system(size: 12, weight: .bold)).foregroundStyle(acked ? Color(red: 16 / 255, green: 185 / 255, blue: 129 / 255) : Color(red: 245 / 255, green: 158 / 255, blue: 11 / 255))
                }
                .padding(.horizontal, 14)
                .frame(width: 368, height: 64)
                .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 10))
            }

            Spacer()

            HStack {
                Text(acked ? "All Incidents Acknowledged" : "Acknowledge All")
                    .font(.system(size: 15, weight: .bold))
                    .foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255))
            }
            .frame(width: 368, height: 52)
            .background(acked ? Color(red: 5 / 255, green: 150 / 255, blue: 105 / 255) : Color(red: 37 / 255, green: 99 / 255, blue: 235 / 255))
            .clipShape(RoundedRectangle(cornerRadius: 12))
            .onTapGesture { acked = true }
        }
        .padding(16)
        .frame(width: 400, height: 460)
        .background(Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255))
    }
}
`,
  },
  d2c_02: {
    jsx: `export default function PodcastEpisodeCard() {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 400, height: 200, padding: 18, gap: 14, backgroundColor: '#18181B' }}>
      <div style={{ display: 'flex', flexDirection: 'row', gap: 14, width: 364, height: 96, alignItems: 'center' }}>
        <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'center', alignItems: 'center', width: 88, height: 88, backgroundColor: '#6366F1', borderRadius: 14 }}>
          <span style={{ fontSize: 22, fontWeight: 'bold', color: '#FFFFFF' }}>EP 84</span>
          <span style={{ fontSize: 11, color: '#E0E7FF' }}>SYSTEMS</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 6, width: 262, height: 88, justifyContent: 'center' }}>
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#A5B4FC' }}>COMPILER WEEKLY • 42 MIN</span>
          <span style={{ fontSize: 18, fontWeight: 'bold', color: '#FAFAFA' }}>Zero-Copy UI Layout Engines</span>
          <span style={{ fontSize: 13, color: '#A1A1AA' }}>Sub-millisecond arena trees &amp; glyph shaping</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 50, paddingLeft: 14, paddingRight: 14, backgroundColor: '#27272A', borderRadius: 12 }}>
        <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 8 }}>
          <div style={{ width: 12, height: 12, backgroundColor: '#22C55E', borderRadius: 6 }} />
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#F4F4F5' }}>Playing • 18:24 / 42:10</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', justifyContent: 'center', width: 92, height: 32, backgroundColor: '#4F46E5', borderRadius: 8 }}>
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#FFFFFF' }}>1.5x SPEED</span>
        </div>
      </div>
    </div>
  );
}
`,
    kt: `package com.example.evals

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*

@Composable
fun PodcastEpisodeCard() {
  Column(
    modifier = Modifier.width(400.dp).height(200.dp).padding(18.dp).background(Color(0xFF18181B)),
    verticalArrangement = Arrangement.spacedBy(14.dp)
  ) {
    Row(modifier = Modifier.width(364.dp).height(96.dp), horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
      Column(
        modifier = Modifier.width(88.dp).height(88.dp).background(Color(0xFF6366F1), RoundedCornerShape(14.dp)),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center
      ) {
        Text("EP 84", fontSize = 22.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
        Text("SYSTEMS", fontSize = 11.sp, color = Color(0xFFE0E7FF))
      }
      Column(modifier = Modifier.width(262.dp).height(88.dp), verticalArrangement = Arrangement.Center) {
        Text("COMPILER WEEKLY • 42 MIN", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = Color(0xFFA5B4FC))
        Spacer(modifier = Modifier.height(6.dp))
        Text("Zero-Copy UI Layout Engines", fontSize = 18.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFAFAFA))
        Spacer(modifier = Modifier.height(6.dp))
        Text("Sub-millisecond arena trees & glyph shaping", fontSize = 13.sp, color = Color(0xFFA1A1AA))
      }
    }
    Row(
      modifier = Modifier.width(364.dp).height(50.dp).padding(horizontal = 14.dp).background(Color(0xFF27272A), RoundedCornerShape(12.dp)),
      horizontalArrangement = Arrangement.SpaceBetween,
      verticalAlignment = Alignment.CenterVertically
    ) {
      Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(modifier = Modifier.width(12.dp).height(12.dp).background(Color(0xFF22C55E), RoundedCornerShape(6.dp)))
        Text("Playing • 18:24 / 42:10", fontSize = 13.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF4F4F5))
      }
      Box(modifier = Modifier.width(92.dp).height(32.dp).background(Color(0xFF4F46E5), RoundedCornerShape(8.dp)), contentAlignment = Alignment.Center) {
        Text("1.5x SPEED", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
      }
    }
  }
}
`,
    dart: `import 'package:flutter/material.dart';

class PodcastEpisodeCard extends StatelessWidget {
  const PodcastEpisodeCard({super.key});

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 400,
      height: 200,
      padding: const EdgeInsets.all(18),
      color: const Color(0xFF18181B),
      child: Column(
        children: [
          SizedBox(
            width: 364,
            height: 96,
            child: Row(
              children: [
                Container(
                  width: 88,
                  height: 88,
                  decoration: BoxDecoration(color: const Color(0xFF6366F1), borderRadius: BorderRadius.circular(14)),
                  child: Column(
                    mainAxisAlignment: MainAxisAlignment.center,
                    children: const [
                      Text('EP 84', style: TextStyle(fontSize: 22, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))),
                      Text('SYSTEMS', style: TextStyle(fontSize: 11, color: Color(0xFFE0E7FF))),
                    ],
                  ),
                ),
                const SizedBox(width: 14),
                SizedBox(
                  width: 262,
                  height: 88,
                  child: Column(
                    mainAxisAlignment: MainAxisAlignment.center,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: const [
                      Text('COMPILER WEEKLY • 42 MIN', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: Color(0xFFA5B4FC))),
                      SizedBox(height: 6),
                      Text('Zero-Copy UI Layout Engines', style: TextStyle(fontSize: 18, fontWeight: FontWeight.bold, color: Color(0xFFFAFAFA))),
                      SizedBox(height: 6),
                      Text('Sub-millisecond arena trees & glyph shaping', style: TextStyle(fontSize: 13, color: Color(0xFFA1A1AA))),
                    ],
                  ),
                ),
              ],
            ),
          ),
          const SizedBox(height: 14),
          Container(
            width: 364,
            height: 50,
            padding: const EdgeInsets.symmetric(horizontal: 14),
            decoration: BoxDecoration(color: const Color(0xFF27272A), borderRadius: BorderRadius.circular(12)),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                Row(
                  children: [
                    Container(width: 12, height: 12, decoration: BoxDecoration(color: const Color(0xFF22C55E), borderRadius: BorderRadius.circular(6))),
                    const SizedBox(width: 8),
                    const Text('Playing • 18:24 / 42:10', style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold, color: Color(0xFFF4F4F5))),
                  ],
                ),
                Container(
                  width: 92,
                  height: 32,
                  alignment: Alignment.center,
                  decoration: BoxDecoration(color: const Color(0xFF4F46E5), borderRadius: BorderRadius.circular(8)),
                  child: const Text('1.5x SPEED', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
`,
    swift: `import SwiftUI

struct PodcastEpisodeCard: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 14) {
                VStack {
                    Text("EP 84").font(.system(size: 22, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255))
                    Text("SYSTEMS").font(.system(size: 11)).foregroundStyle(Color(red: 224 / 255, green: 231 / 255, blue: 255 / 255))
                }
                .frame(width: 88, height: 88)
                .background(Color(red: 99 / 255, green: 102 / 255, blue: 241 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 14))

                VStack(alignment: .leading, spacing: 6) {
                    Text("COMPILER WEEKLY • 42 MIN").font(.system(size: 12, weight: .bold)).foregroundStyle(Color(red: 165 / 255, green: 180 / 255, blue: 252 / 255))
                    Text("Zero-Copy UI Layout Engines").font(.system(size: 18, weight: .bold)).foregroundStyle(Color(red: 250 / 255, green: 250 / 255, blue: 250 / 255))
                    Text("Sub-millisecond arena trees & glyph shaping").font(.system(size: 13)).foregroundStyle(Color(red: 161 / 255, green: 161 / 255, blue: 170 / 255))
                }
                .frame(width: 262, height: 88, alignment: .leading)
            }
            .frame(width: 364, height: 96)

            HStack {
                HStack(spacing: 8) {
                    Circle().fill(Color(red: 34 / 255, green: 197 / 255, blue: 94 / 255)).frame(width: 12, height: 12)
                    Text("Playing • 18:24 / 42:10").font(.system(size: 13, weight: .bold)).foregroundStyle(Color(red: 244 / 255, green: 244 / 255, blue: 245 / 255))
                }
                Spacer()
                HStack {
                    Text("1.5x SPEED").font(.system(size: 12, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255))
                }
                .frame(width: 92, height: 32)
                .background(Color(red: 79 / 255, green: 70 / 255, blue: 229 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 8))
            }
            .padding(.horizontal, 14)
            .frame(width: 364, height: 50)
            .background(Color(red: 39 / 255, green: 39 / 255, blue: 42 / 255))
            .clipShape(RoundedRectangle(cornerRadius: 12))
        }
        .padding(18)
        .frame(width: 400, height: 200)
        .background(Color(red: 24 / 255, green: 24 / 255, blue: 27 / 255))
    }
}
`,
  },
  d2c_03: {
    jsx: `export default function NeobankVirtualCard() {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', width: 380, height: 230, padding: 22, backgroundColor: '#0F172A' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 336, height: 34 }}>
        <span style={{ fontSize: 16, fontWeight: 'bold', color: '#F8FAFC' }}>AETHER TITANIUM</span>
        <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', paddingLeft: 10, paddingRight: 10, height: 26, backgroundColor: '#1E293B', borderRadius: 13 }}>
          <span style={{ fontSize: 11, fontWeight: 'bold', color: '#38BDF8' }}>VIRTUAL • ACTIVE</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', gap: 6, width: 336 }}>
        <span style={{ fontSize: 12, color: '#94A3B8' }}>AVAILABLE BALANCE</span>
        <span style={{ fontSize: 32, fontWeight: 'bold', color: '#FFFFFF' }}>$18,420.50</span>
        <span style={{ fontSize: 14, fontWeight: 'bold', color: '#CBD5E1' }}>•••• •••• •••• 4819   EXP 09/29</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 336, height: 36, paddingLeft: 12, paddingRight: 12, backgroundColor: '#1E293B', borderRadius: 8 }}>
        <span style={{ fontSize: 12, color: '#94A3B8' }}>MONTHLY LIMIT</span>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: '#34D399' }}>$3,200 / $10,000 USED</span>
      </div>
    </div>
  );
}
`,
    kt: `package com.example.evals

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*

@Composable
fun NeobankVirtualCard() {
  Column(
    modifier = Modifier.width(380.dp).height(230.dp).padding(22.dp).background(Color(0xFF0F172A)),
    verticalArrangement = Arrangement.SpaceBetween
  ) {
    Row(modifier = Modifier.width(336.dp).height(34.dp), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
      Text("AETHER TITANIUM", fontSize = 16.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF8FAFC))
      Row(modifier = Modifier.padding(horizontal = 10.dp).height(26.dp).background(Color(0xFF1E293B), RoundedCornerShape(13.dp)), verticalAlignment = Alignment.CenterVertically) {
        Text("VIRTUAL • ACTIVE", fontSize = 11.sp, fontWeight = FontWeight.Bold, color = Color(0xFF38BDF8))
      }
    }
    Column(modifier = Modifier.width(336.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
      Text("AVAILABLE BALANCE", fontSize = 12.sp, color = Color(0xFF94A3B8))
      Text("$18,420.50", fontSize = 32.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
      Text("•••• •••• •••• 4819   EXP 09/29", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFCBD5E1))
    }
    Row(
      modifier = Modifier.width(336.dp).height(36.dp).padding(horizontal = 12.dp).background(Color(0xFF1E293B), RoundedCornerShape(8.dp)),
      horizontalArrangement = Arrangement.SpaceBetween,
      verticalAlignment = Alignment.CenterVertically
    ) {
      Text("MONTHLY LIMIT", fontSize = 12.sp, color = Color(0xFF94A3B8))
      Text("$3,200 / $10,000 USED", fontSize = 13.sp, fontWeight = FontWeight.Bold, color = Color(0xFF34D399))
    }
  }
}
`,
    dart: `import 'package:flutter/material.dart';

class NeobankVirtualCard extends StatelessWidget {
  const NeobankVirtualCard({super.key});

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 380,
      height: 230,
      padding: const EdgeInsets.all(22),
      color: const Color(0xFF0F172A),
      child: Column(
        mainAxisAlignment: MainAxisAlignment.spaceBetween,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 336,
            height: 34,
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                const Text('AETHER TITANIUM', style: TextStyle(fontSize: 16, fontWeight: FontWeight.bold, color: Color(0xFFF8FAFC))),
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 10),
                  height: 26,
                  alignment: Alignment.center,
                  decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(13)),
                  child: const Text('VIRTUAL • ACTIVE', style: TextStyle(fontSize: 11, fontWeight: FontWeight.bold, color: Color(0xFF38BDF8))),
                ),
              ],
            ),
          ),
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: const [
              Text('AVAILABLE BALANCE', style: TextStyle(fontSize: 12, color: Color(0xFF94A3B8))),
              SizedBox(height: 6),
              Text('\\$18,420.50', style: TextStyle(fontSize: 32, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))),
              SizedBox(height: 6),
              Text('•••• •••• •••• 4819   EXP 09/29', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFCBD5E1))),
            ],
          ),
          Container(
            width: 336,
            height: 36,
            padding: const EdgeInsets.symmetric(horizontal: 12),
            decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(8)),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: const [
                Text('MONTHLY LIMIT', style: TextStyle(fontSize: 12, color: Color(0xFF94A3B8))),
                Text('\\$3,200 / \\$10,000 USED', style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold, color: Color(0xFF34D399))),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
`,
    swift: `import SwiftUI

struct NeobankVirtualCard: View {
    var body: some View {
        VStack(alignment: .leading) {
            HStack {
                Text("AETHER TITANIUM").font(.system(size: 16, weight: .bold)).foregroundStyle(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
                Spacer()
                HStack {
                    Text("VIRTUAL • ACTIVE").font(.system(size: 11, weight: .bold)).foregroundStyle(Color(red: 56 / 255, green: 189 / 255, blue: 248 / 255))
                }
                .padding(.horizontal, 10)
                .frame(height: 26)
                .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 13))
            }
            .frame(width: 336, height: 34)

            Spacer()

            VStack(alignment: .leading, spacing: 6) {
                Text("AVAILABLE BALANCE").font(.system(size: 12)).foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                Text("$18,420.50").font(.system(size: 32, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255))
                Text("•••• •••• •••• 4819   EXP 09/29").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 203 / 255, green: 213 / 255, blue: 225 / 255))
            }
            .frame(width: 336, alignment: .leading)

            Spacer()

            HStack {
                Text("MONTHLY LIMIT").font(.system(size: 12)).foregroundStyle(Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255))
                Spacer()
                Text("$3,200 / $10,000 USED").font(.system(size: 13, weight: .bold)).foregroundStyle(Color(red: 52 / 255, green: 211 / 255, blue: 153 / 255))
            }
            .padding(.horizontal, 12)
            .frame(width: 336, height: 36)
            .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
            .clipShape(RoundedRectangle(cornerRadius: 8))
        }
        .padding(22)
        .frame(width: 380, height: 230)
        .background(Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255))
    }
}
`,
  },
  d2c_06: {
    jsx: `export default function EspressoCustomizer() {
  const [shots, setShots] = useState(1);
  const [milk, setMilk] = useState('Whole');
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 380, height: 320, padding: 20, gap: 14, backgroundColor: '#1C1917' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 340, height: 36 }}>
        <span style={{ fontSize: 20, fontWeight: 'bold', color: '#FAFAF9' }}>CORTADO RESERVE</span>
        <span style={{ fontSize: 18, fontWeight: 'bold', color: '#F59E0B' }}>
          {shots === 1 ? '$4.50' : shots === 2 ? '$5.25' : '$6.00'}
        </span>
      </div>
      <span style={{ fontSize: 12, fontWeight: 'bold', color: '#A8A29E' }}>ESPRESSO SHOTS</span>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 340, height: 48, gap: 10 }}>
        <div onClick={() => setShots(1)} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 106, height: 48, backgroundColor: shots === 1 ? '#D97706' : '#292524', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Single (1)</span>
        </div>
        <div onClick={() => setShots(2)} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 106, height: 48, backgroundColor: shots === 2 ? '#D97706' : '#292524', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Double (2)</span>
        </div>
        <div onClick={() => setShots(3)} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 106, height: 48, backgroundColor: shots === 3 ? '#D97706' : '#292524', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Triple (3)</span>
        </div>
      </div>
      <span style={{ fontSize: 12, fontWeight: 'bold', color: '#A8A29E' }}>STEAMED MILK</span>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 340, height: 48, gap: 10 }}>
        <div onClick={() => setMilk('Whole')} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 106, height: 48, backgroundColor: milk === 'Whole' ? '#059669' : '#292524', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Whole</span>
        </div>
        <div onClick={() => setMilk('Oat')} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 106, height: 48, backgroundColor: milk === 'Oat' ? '#059669' : '#292524', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Oat</span>
        </div>
        <div onClick={() => setMilk('Almond')} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 106, height: 48, backgroundColor: milk === 'Almond' ? '#059669' : '#292524', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Almond</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 340, height: 52, paddingLeft: 14, paddingRight: 14, backgroundColor: '#292524', borderRadius: 12 }}>
        <span style={{ fontSize: 14, fontWeight: 'bold', color: '#F5F5F4' }}>
          {shots === 1 ? '75mg Caffeine' : shots === 2 ? '150mg Caffeine' : '225mg Caffeine'}
        </span>
        <span style={{ fontSize: 14, fontWeight: 'bold', color: '#34D399' }}>{milk} Milk Selected</span>
      </div>
    </div>
  );
}
`,
    kt: `package com.example.evals

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*

@Composable
fun EspressoCustomizer() {
  var shots by remember { mutableIntStateOf(1) }
  var milk by remember { mutableStateOf("Whole") }
  Column(
    modifier = Modifier.width(380.dp).height(320.dp).padding(20.dp).background(Color(0xFF1C1917)),
    verticalArrangement = Arrangement.spacedBy(14.dp)
  ) {
    Row(modifier = Modifier.width(340.dp).height(36.dp), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
      Text("CORTADO RESERVE", fontSize = 20.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFAFAF9))
      Text(if (shots == 1) "$4.50" else if (shots == 2) "$5.25" else "$6.00", fontSize = 18.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF59E0B))
    }
    Text("ESPRESSO SHOTS", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = Color(0xFFA8A29E))
    Row(modifier = Modifier.width(340.dp).height(48.dp), horizontalArrangement = Arrangement.SpaceBetween) {
      Box(modifier = Modifier.width(106.dp).height(48.dp).background(if (shots == 1) Color(0xFFD97706) else Color(0xFF292524), RoundedCornerShape(10.dp)).clickable { shots = 1 }, contentAlignment = Alignment.Center) {
        Text("Single (1)", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
      }
      Box(modifier = Modifier.width(106.dp).height(48.dp).background(if (shots == 2) Color(0xFFD97706) else Color(0xFF292524), RoundedCornerShape(10.dp)).clickable { shots = 2 }, contentAlignment = Alignment.Center) {
        Text("Double (2)", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
      }
      Box(modifier = Modifier.width(106.dp).height(48.dp).background(if (shots == 3) Color(0xFFD97706) else Color(0xFF292524), RoundedCornerShape(10.dp)).clickable { shots = 3 }, contentAlignment = Alignment.Center) {
        Text("Triple (3)", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
      }
    }
    Text("STEAMED MILK", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = Color(0xFFA8A29E))
    Row(modifier = Modifier.width(340.dp).height(48.dp), horizontalArrangement = Arrangement.SpaceBetween) {
      Box(modifier = Modifier.width(106.dp).height(48.dp).background(if (milk == "Whole") Color(0xFF059669) else Color(0xFF292524), RoundedCornerShape(10.dp)).clickable { milk = "Whole" }, contentAlignment = Alignment.Center) {
        Text("Whole", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
      }
      Box(modifier = Modifier.width(106.dp).height(48.dp).background(if (milk == "Oat") Color(0xFF059669) else Color(0xFF292524), RoundedCornerShape(10.dp)).clickable { milk = "Oat" }, contentAlignment = Alignment.Center) {
        Text("Oat", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
      }
      Box(modifier = Modifier.width(106.dp).height(48.dp).background(if (milk == "Almond") Color(0xFF059669) else Color(0xFF292524), RoundedCornerShape(10.dp)).clickable { milk = "Almond" }, contentAlignment = Alignment.Center) {
        Text("Almond", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
      }
    }
    Row(
      modifier = Modifier.width(340.dp).height(52.dp).padding(horizontal = 14.dp).background(Color(0xFF292524), RoundedCornerShape(12.dp)),
      horizontalArrangement = Arrangement.SpaceBetween,
      verticalAlignment = Alignment.CenterVertically
    ) {
      Text(if (shots == 1) "75mg Caffeine" else if (shots == 2) "150mg Caffeine" else "225mg Caffeine", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF5F5F4))
      Text("$milk Milk Selected", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFF34D399))
    }
  }
}
`,
    dart: `import 'package:flutter/material.dart';

class EspressoCustomizer extends StatefulWidget {
  const EspressoCustomizer({super.key});

  @override
  State<EspressoCustomizer> createState() => _EspressoCustomizerState();
}

class _EspressoCustomizerState extends State<EspressoCustomizer> {
  int shots = 1;
  String milk = 'Whole';

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 380,
      height: 320,
      padding: const EdgeInsets.all(20),
      color: const Color(0xFF1C1917),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 340,
            height: 36,
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                const Text('CORTADO RESERVE', style: TextStyle(fontSize: 20, fontWeight: FontWeight.bold, color: Color(0xFFFAFAF9))),
                Text(shots == 1 ? '\\$4.50' : shots == 2 ? '\\$5.25' : '\\$6.00', style: const TextStyle(fontSize: 18, fontWeight: FontWeight.bold, color: Color(0xFFF59E0B))),
              ],
            ),
          ),
          const SizedBox(height: 14),
          const Text('ESPRESSO SHOTS', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: Color(0xFFA8A29E))),
          const SizedBox(height: 14),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              GestureDetector(onTap: () => setState(() { shots = 1; }), child: Container(width: 106, height: 48, alignment: Alignment.center, decoration: BoxDecoration(color: shots == 1 ? const Color(0xFFD97706) : const Color(0xFF292524), borderRadius: BorderRadius.circular(10)), child: const Text('Single (1)', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))))),
              GestureDetector(onTap: () => setState(() { shots = 2; }), child: Container(width: 106, height: 48, alignment: Alignment.center, decoration: BoxDecoration(color: shots == 2 ? const Color(0xFFD97706) : const Color(0xFF292524), borderRadius: BorderRadius.circular(10)), child: const Text('Double (2)', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))))),
              GestureDetector(onTap: () => setState(() { shots = 3; }), child: Container(width: 106, height: 48, alignment: Alignment.center, decoration: BoxDecoration(color: shots == 3 ? const Color(0xFFD97706) : const Color(0xFF292524), borderRadius: BorderRadius.circular(10)), child: const Text('Triple (3)', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))))),
            ],
          ),
          const SizedBox(height: 14),
          const Text('STEAMED MILK', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: Color(0xFFA8A29E))),
          const SizedBox(height: 14),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              GestureDetector(onTap: () => setState(() { milk = 'Whole'; }), child: Container(width: 106, height: 48, alignment: Alignment.center, decoration: BoxDecoration(color: milk == 'Whole' ? const Color(0xFF059669) : const Color(0xFF292524), borderRadius: BorderRadius.circular(10)), child: const Text('Whole', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))))),
              GestureDetector(onTap: () => setState(() { milk = 'Oat'; }), child: Container(width: 106, height: 48, alignment: Alignment.center, decoration: BoxDecoration(color: milk == 'Oat' ? const Color(0xFF059669) : const Color(0xFF292524), borderRadius: BorderRadius.circular(10)), child: const Text('Oat', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))))),
              GestureDetector(onTap: () => setState(() { milk = 'Almond'; }), child: Container(width: 106, height: 48, alignment: Alignment.center, decoration: BoxDecoration(color: milk == 'Almond' ? const Color(0xFF059669) : const Color(0xFF292524), borderRadius: BorderRadius.circular(10)), child: const Text('Almond', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))))),
            ],
          ),
          const SizedBox(height: 14),
          Container(
            width: 340,
            height: 52,
            padding: const EdgeInsets.symmetric(horizontal: 14),
            decoration: BoxDecoration(color: const Color(0xFF292524), borderRadius: BorderRadius.circular(12)),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                Text(shots == 1 ? '75mg Caffeine' : shots == 2 ? '150mg Caffeine' : '225mg Caffeine', style: const TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFF5F5F4))),
                Text('$milk Milk Selected', style: const TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFF34D399))),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
`,
    swift: `import SwiftUI

struct EspressoCustomizer: View {
    @State private var shots = 1
    @State private var milk = "Whole"

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text("CORTADO RESERVE").font(.system(size: 20, weight: .bold)).foregroundStyle(Color(red: 250 / 255, green: 250 / 255, blue: 249 / 255))
                Spacer()
                Text(shots == 1 ? "$4.50" : (shots == 2 ? "$5.25" : "$6.00"))
                    .font(.system(size: 18, weight: .bold))
                    .foregroundStyle(Color(red: 245 / 255, green: 158 / 255, blue: 11 / 255))
            }
            .frame(width: 340, height: 36)

            Text("ESPRESSO SHOTS").font(.system(size: 12, weight: .bold)).foregroundStyle(Color(red: 168 / 255, green: 162 / 255, blue: 158 / 255))

            HStack(spacing: 10) {
                HStack { Text("Single (1)").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255)) }
                    .frame(width: 106, height: 48)
                    .background(shots == 1 ? Color(red: 217 / 255, green: 119 / 255, blue: 6 / 255) : Color(red: 41 / 255, green: 37 / 255, blue: 36 / 255))
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                    .onTapGesture { shots = 1 }

                HStack { Text("Double (2)").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255)) }
                    .frame(width: 106, height: 48)
                    .background(shots == 2 ? Color(red: 217 / 255, green: 119 / 255, blue: 6 / 255) : Color(red: 41 / 255, green: 37 / 255, blue: 36 / 255))
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                    .onTapGesture { shots = 2 }

                HStack { Text("Triple (3)").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255)) }
                    .frame(width: 106, height: 48)
                    .background(shots == 3 ? Color(red: 217 / 255, green: 119 / 255, blue: 6 / 255) : Color(red: 41 / 255, green: 37 / 255, blue: 36 / 255))
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                    .onTapGesture { shots = 3 }
            }
            .frame(width: 340, height: 48)

            Text("STEAMED MILK").font(.system(size: 12, weight: .bold)).foregroundStyle(Color(red: 168 / 255, green: 162 / 255, blue: 158 / 255))

            HStack(spacing: 10) {
                HStack { Text("Whole").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255)) }
                    .frame(width: 106, height: 48)
                    .background(milk == "Whole" ? Color(red: 5 / 255, green: 150 / 255, blue: 105 / 255) : Color(red: 41 / 255, green: 37 / 255, blue: 36 / 255))
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                    .onTapGesture { milk = "Whole" }

                HStack { Text("Oat").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255)) }
                    .frame(width: 106, height: 48)
                    .background(milk == "Oat" ? Color(red: 5 / 255, green: 150 / 255, blue: 105 / 255) : Color(red: 41 / 255, green: 37 / 255, blue: 36 / 255))
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                    .onTapGesture { milk = "Oat" }

                HStack { Text("Almond").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255)) }
                    .frame(width: 106, height: 48)
                    .background(milk == "Almond" ? Color(red: 5 / 255, green: 150 / 255, blue: 105 / 255) : Color(red: 41 / 255, green: 37 / 255, blue: 36 / 255))
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                    .onTapGesture { milk = "Almond" }
            }
            .frame(width: 340, height: 48)

            HStack {
                Text(shots == 1 ? "75mg Caffeine" : (shots == 2 ? "150mg Caffeine" : "225mg Caffeine"))
                    .font(.system(size: 14, weight: .bold))
                    .foregroundStyle(Color(red: 245 / 255, green: 245 / 255, blue: 244 / 255))
                Spacer()
                Text("\\(milk) Milk Selected")
                    .font(.system(size: 14, weight: .bold))
                    .foregroundStyle(Color(red: 52 / 255, green: 211 / 255, blue: 153 / 255))
            }
            .padding(.horizontal, 14)
            .frame(width: 340, height: 52)
            .background(Color(red: 41 / 255, green: 37 / 255, blue: 36 / 255))
            .clipShape(RoundedRectangle(cornerRadius: 12))
        }
        .padding(20)
        .frame(width: 380, height: 320)
        .background(Color(red: 28 / 255, green: 25 / 255, blue: 23 / 255))
    }
}
`,
  },
  d2c_07: {
    jsx: `export default function CabinSeatPicker() {
  const [seat, setSeat] = useState('1A');
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 380, height: 340, padding: 20, gap: 14, backgroundColor: '#0F172A' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 340, height: 36 }}>
        <span style={{ fontSize: 18, fontWeight: 'bold', color: '#F8FAFC' }}>A350 BUSINESS CABIN</span>
        <span style={{ fontSize: 14, fontWeight: 'bold', color: '#38BDF8' }}>SEAT {seat}</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 340, height: 68, gap: 16 }}>
        <div onClick={() => setSeat('1A')} style={{ display: 'flex', flexDirection: 'column', justifyContent: 'center', alignItems: 'center', width: 160, height: 68, backgroundColor: seat === '1A' ? '#2563EB' : '#1E293B', borderRadius: 12 }}>
          <span style={{ fontSize: 18, fontWeight: 'bold', color: '#FFFFFF' }}>1A • WINDOW</span>
          <span style={{ fontSize: 12, color: '#CBD5E1' }}>Row 1 Port</span>
        </div>
        <div onClick={() => setSeat('1B')} style={{ display: 'flex', flexDirection: 'column', justifyContent: 'center', alignItems: 'center', width: 160, height: 68, backgroundColor: seat === '1B' ? '#2563EB' : '#1E293B', borderRadius: 12 }}>
          <span style={{ fontSize: 18, fontWeight: 'bold', color: '#FFFFFF' }}>1B • AISLE</span>
          <span style={{ fontSize: 12, color: '#CBD5E1' }}>Row 1 Starboard</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 340, height: 68, gap: 16 }}>
        <div onClick={() => setSeat('2A')} style={{ display: 'flex', flexDirection: 'column', justifyContent: 'center', alignItems: 'center', width: 160, height: 68, backgroundColor: seat === '2A' ? '#2563EB' : '#1E293B', borderRadius: 12 }}>
          <span style={{ fontSize: 18, fontWeight: 'bold', color: '#FFFFFF' }}>2A • WINDOW</span>
          <span style={{ fontSize: 12, color: '#CBD5E1' }}>Row 2 Quiet Zone</span>
        </div>
        <div onClick={() => setSeat('2B')} style={{ display: 'flex', flexDirection: 'column', justifyContent: 'center', alignItems: 'center', width: 160, height: 68, backgroundColor: seat === '2B' ? '#2563EB' : '#1E293B', borderRadius: 12 }}>
          <span style={{ fontSize: 18, fontWeight: 'bold', color: '#FFFFFF' }}>2B • AISLE</span>
          <span style={{ fontSize: 12, color: '#CBD5E1' }}>Row 2 Extra Storage</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 340, height: 56, paddingLeft: 16, paddingRight: 16, backgroundColor: '#1E293B', borderRadius: 12 }}>
        <span style={{ fontSize: 14, fontWeight: 'bold', color: '#F8FAFC' }}>Selected Suite: {seat}</span>
        <span style={{ fontSize: 14, fontWeight: 'bold', color: '#34D399' }}>Direct Aisle Access</span>
      </div>
    </div>
  );
}
`,
    kt: `package com.example.evals

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*

@Composable
fun CabinSeatPicker() {
  var seat by remember { mutableStateOf("1A") }
  Column(
    modifier = Modifier.width(380.dp).height(340.dp).padding(20.dp).background(Color(0xFF0F172A)),
    verticalArrangement = Arrangement.spacedBy(14.dp)
  ) {
    Row(modifier = Modifier.width(340.dp).height(36.dp), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
      Text("A350 BUSINESS CABIN", fontSize = 18.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF8FAFC))
      Text("SEAT $seat", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFF38BDF8))
    }
    Row(modifier = Modifier.width(340.dp).height(68.dp), horizontalArrangement = Arrangement.SpaceBetween) {
      Column(modifier = Modifier.width(160.dp).height(68.dp).background(if (seat == "1A") Color(0xFF2563EB) else Color(0xFF1E293B), RoundedCornerShape(12.dp)).clickable { seat = "1A" }, horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        Text("1A • WINDOW", fontSize = 18.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
        Text("Row 1 Port", fontSize = 12.sp, color = Color(0xFFCBD5E1))
      }
      Column(modifier = Modifier.width(160.dp).height(68.dp).background(if (seat == "1B") Color(0xFF2563EB) else Color(0xFF1E293B), RoundedCornerShape(12.dp)).clickable { seat = "1B" }, horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        Text("1B • AISLE", fontSize = 18.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
        Text("Row 1 Starboard", fontSize = 12.sp, color = Color(0xFFCBD5E1))
      }
    }
    Row(modifier = Modifier.width(340.dp).height(68.dp), horizontalArrangement = Arrangement.SpaceBetween) {
      Column(modifier = Modifier.width(160.dp).height(68.dp).background(if (seat == "2A") Color(0xFF2563EB) else Color(0xFF1E293B), RoundedCornerShape(12.dp)).clickable { seat = "2A" }, horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        Text("2A • WINDOW", fontSize = 18.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
        Text("Row 2 Quiet Zone", fontSize = 12.sp, color = Color(0xFFCBD5E1))
      }
      Column(modifier = Modifier.width(160.dp).height(68.dp).background(if (seat == "2B") Color(0xFF2563EB) else Color(0xFF1E293B), RoundedCornerShape(12.dp)).clickable { seat = "2B" }, horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        Text("2B • AISLE", fontSize = 18.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
        Text("Row 2 Extra Storage", fontSize = 12.sp, color = Color(0xFFCBD5E1))
      }
    }
    Row(modifier = Modifier.width(340.dp).height(56.dp).padding(horizontal = 16.dp).background(Color(0xFF1E293B), RoundedCornerShape(12.dp)), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
      Text("Selected Suite: $seat", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFFF8FAFC))
      Text("Direct Aisle Access", fontSize = 14.sp, fontWeight = FontWeight.Bold, color = Color(0xFF34D399))
    }
  }
}
`,
    dart: `import 'package:flutter/material.dart';

class CabinSeatPicker extends StatefulWidget {
  const CabinSeatPicker({super.key});

  @override
  State<CabinSeatPicker> createState() => _CabinSeatPickerState();
}

class _CabinSeatPickerState extends State<CabinSeatPicker> {
  String seat = '1A';

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 380,
      height: 340,
      padding: const EdgeInsets.all(20),
      color: const Color(0xFF0F172A),
      child: Column(
        children: [
          SizedBox(
            width: 340,
            height: 36,
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                const Text('A350 BUSINESS CABIN', style: TextStyle(fontSize: 18, fontWeight: FontWeight.bold, color: Color(0xFFF8FAFC))),
                Text('SEAT $seat', style: const TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFF38BDF8))),
              ],
            ),
          ),
          const SizedBox(height: 14),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              GestureDetector(
                onTap: () => setState(() { seat = '1A'; }),
                child: Container(width: 160, height: 68, decoration: BoxDecoration(color: seat == '1A' ? const Color(0xFF2563EB) : const Color(0xFF1E293B), borderRadius: BorderRadius.circular(12)), child: Column(mainAxisAlignment: MainAxisAlignment.center, children: const [Text('1A • WINDOW', style: TextStyle(fontSize: 18, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))), Text('Row 1 Port', style: TextStyle(fontSize: 12, color: Color(0xFFCBD5E1)))])),
              ),
              GestureDetector(
                onTap: () => setState(() { seat = '1B'; }),
                child: Container(width: 160, height: 68, decoration: BoxDecoration(color: seat == '1B' ? const Color(0xFF2563EB) : const Color(0xFF1E293B), borderRadius: BorderRadius.circular(12)), child: Column(mainAxisAlignment: MainAxisAlignment.center, children: const [Text('1B • AISLE', style: TextStyle(fontSize: 18, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))), Text('Row 1 Starboard', style: TextStyle(fontSize: 12, color: Color(0xFFCBD5E1)))])),
              ),
            ],
          ),
          const SizedBox(height: 14),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              GestureDetector(
                onTap: () => setState(() { seat = '2A'; }),
                child: Container(width: 160, height: 68, decoration: BoxDecoration(color: seat == '2A' ? const Color(0xFF2563EB) : const Color(0xFF1E293B), borderRadius: BorderRadius.circular(12)), child: Column(mainAxisAlignment: MainAxisAlignment.center, children: const [Text('2A • WINDOW', style: TextStyle(fontSize: 18, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))), Text('Row 2 Quiet Zone', style: TextStyle(fontSize: 12, color: Color(0xFFCBD5E1)))])),
              ),
              GestureDetector(
                onTap: () => setState(() { seat = '2B'; }),
                child: Container(width: 160, height: 68, decoration: BoxDecoration(color: seat == '2B' ? const Color(0xFF2563EB) : const Color(0xFF1E293B), borderRadius: BorderRadius.circular(12)), child: Column(mainAxisAlignment: MainAxisAlignment.center, children: const [Text('2B • AISLE', style: TextStyle(fontSize: 18, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF))), Text('Row 2 Extra Storage', style: TextStyle(fontSize: 12, color: Color(0xFFCBD5E1)))])),
              ),
            ],
          ),
          const SizedBox(height: 14),
          Container(
            width: 340,
            height: 56,
            padding: const EdgeInsets.symmetric(horizontal: 16),
            decoration: BoxDecoration(color: const Color(0xFF1E293B), borderRadius: BorderRadius.circular(12)),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                Text('Selected Suite: $seat', style: const TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFF8FAFC))),
                const Text('Direct Aisle Access', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFF34D399))),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
`,
    swift: `import SwiftUI

struct CabinSeatPicker: View {
    @State private var seat = "1A"

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text("A350 BUSINESS CABIN").font(.system(size: 18, weight: .bold)).foregroundStyle(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
                Spacer()
                Text("SEAT \\(seat)").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 56 / 255, green: 189 / 255, blue: 248 / 255))
            }
            .frame(width: 340, height: 36)

            HStack(spacing: 16) {
                VStack {
                    Text("1A • WINDOW").font(.system(size: 18, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255))
                    Text("Row 1 Port").font(.system(size: 12)).foregroundStyle(Color(red: 203 / 255, green: 213 / 255, blue: 225 / 255))
                }
                .frame(width: 160, height: 68)
                .background(seat == "1A" ? Color(red: 37 / 255, green: 99 / 255, blue: 235 / 255) : Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 12))
                .onTapGesture { seat = "1A" }

                VStack {
                    Text("1B • AISLE").font(.system(size: 18, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255))
                    Text("Row 1 Starboard").font(.system(size: 12)).foregroundStyle(Color(red: 203 / 255, green: 213 / 255, blue: 225 / 255))
                }
                .frame(width: 160, height: 68)
                .background(seat == "1B" ? Color(red: 37 / 255, green: 99 / 255, blue: 235 / 255) : Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 12))
                .onTapGesture { seat = "1B" }
            }
            .frame(width: 340, height: 68)

            HStack(spacing: 16) {
                VStack {
                    Text("2A • WINDOW").font(.system(size: 18, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255))
                    Text("Row 2 Quiet Zone").font(.system(size: 12)).foregroundStyle(Color(red: 203 / 255, green: 213 / 255, blue: 225 / 255))
                }
                .frame(width: 160, height: 68)
                .background(seat == "2A" ? Color(red: 37 / 255, green: 99 / 255, blue: 235 / 255) : Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 12))
                .onTapGesture { seat = "2A" }

                VStack {
                    Text("2B • AISLE").font(.system(size: 18, weight: .bold)).foregroundStyle(Color(red: 255 / 255, green: 255 / 255, blue: 255 / 255))
                    Text("Row 2 Extra Storage").font(.system(size: 12)).foregroundStyle(Color(red: 203 / 255, green: 213 / 255, blue: 225 / 255))
                }
                .frame(width: 160, height: 68)
                .background(seat == "2B" ? Color(red: 37 / 255, green: 99 / 255, blue: 235 / 255) : Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 12))
                .onTapGesture { seat = "2B" }
            }
            .frame(width: 340, height: 68)

            HStack {
                Text("Selected Suite: \\(seat)").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
                Spacer()
                Text("Direct Aisle Access").font(.system(size: 14, weight: .bold)).foregroundStyle(Color(red: 52 / 255, green: 211 / 255, blue: 153 / 255))
            }
            .padding(.horizontal, 16)
            .frame(width: 340, height: 56)
            .background(Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255))
            .clipShape(RoundedRectangle(cornerRadius: 12))
        }
        .padding(20)
        .frame(width: 380, height: 340)
        .background(Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255))
    }
}
`,
  },
};

const TUTORIAL_CANONICAL_STEMS: Record<string, string> = {
  '00_home': 'index',
  '01_hub': '00_overview_hub',
  '02_layout': '01_layout_fundamentals',
  '03_state': '02_interactive_states',
  '04_tokens': '03_design_tokens_theming',
  '05_routing': '04_navigation_routing',
  '06_feeds': '05_scroll_repeating_feeds',
  '07_gestures': '06_gestures_animations',
  '08_canvas': '07_vector_canvas',
  '09_native': '08_rich_third_party_views',
  '10_todomvc': '09_todomvc',
  '11_device': '10_device_integrations',
  '12_inpage': '11_inpage_navigation',
  '13_ssr': '12_streaming_ssr',
  '14_gallery': '13_component_gallery',
  '15_offline': '14_offline',
  '16_async': '15_async_resources',
  '17_entities': '16_entities',
  '18_i18n': '17_i18n',
};

export function resolveTutorialCanonicalStem(
  taskId: string,
  canonicalStem?: string,
): string | undefined {
  if (canonicalStem) return canonicalStem;
  if (!taskId.startsWith('tut_')) return undefined;
  const suffix = taskId.replace(/^tut_(?:p2c|d2c)_/, '');
  return TUTORIAL_CANONICAL_STEMS[suffix];
}

export function getSmokeCode(
  repoRoot: string,
  taskId: string,
  dialect: Dialect,
  canonicalStem?: string,
): string {
  const tutStem = resolveTutorialCanonicalStem(taskId, canonicalStem);
  if (tutStem) {
    // Decision 1: `index.tsx` is the canonical smoke source for all 4 dialects on `tut_*_00_home`.
    if (tutStem === 'index') {
      const indexTsx = path.join(
        repoRoot,
        'apps',
        'aetherux',
        'src',
        'index.tsx',
      );
      if (fs.existsSync(indexTsx)) {
        return fs.readFileSync(indexTsx, 'utf8');
      }
    }
    const dialectDir =
      dialect === 'jsx'
        ? 'jsx'
        : dialect === 'kt'
          ? 'compose'
          : dialect === 'dart'
            ? 'flutter'
            : 'swiftui';
    const ext = dialect === 'jsx' ? 'tsx' : dialect;
    const srcFile = path.join(
      repoRoot,
      'apps',
      'aetherux',
      'src',
      dialectDir,
      `${tutStem}.${ext}`,
    );
    if (fs.existsSync(srcFile)) {
      return fs.readFileSync(srcFile, 'utf8');
    }
  }
  const diskOverride = path.join(
    repoRoot,
    'evals',
    'scripts',
    'smoke',
    `${taskId}.${dialect === 'jsx' ? 'tsx' : dialect}`,
  );
  if (fs.existsSync(diskOverride)) {
    return fs.readFileSync(diskOverride, 'utf8');
  }
  const byDialect = SMOKE_FIXTURES[taskId];
  if (byDialect && byDialect[dialect]) {
    return byDialect[dialect];
  }
  return SMOKE_FIXTURES.p2c_01[dialect];
}
