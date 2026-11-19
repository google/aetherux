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

//! Deterministic generator for the 30 Design-to-Code (`d2c_01`..`d2c_30`:
//! 5 smoke + 25 active v2 benchmark) reference mock PNGs and `aether inspect`
//! calibration bundles in `evals/tasks/design_to_code/`.
//!
//! Rendering the ground-truth mocks with `aether_render_lib` (bundled `Roboto` +
//! `Noto Color Emoji` + `tiny_skia`) ensures that a faithful JSX, Kotlin Compose,
//! or Flutter/Dart implementation can achieve 95%–100% pixel similarity across
//! Linux and macOS without proprietary OS font mismatch noise.

use aether_compiler::{
    compile_screen, CompileOptions, CompilerProfile, DiagnosticSink, MemoryFileResolver, Source,
    Trust,
};
use aether_mock_inspect::{emit_markdown, emit_overlay, inspect, InspectInputs, InspectOptions};
use aether_render_lib::{RenderOptions, RenderSession};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct D2cSeedSpec {
    id: &'static str,
    slug: &'static str,
    title: &'static str,
    width_dp: f32,
    height_dp: f32,
    density: f32,
    steps: &'static str,
    has_interactive_states: bool,
    tsx: &'static str,
}

const SPECS: &[D2cSeedSpec] = &[
    D2cSeedSpec {
        id: "d2c_01",
        slug: "d2c_01_ev_charging",
        title: "EV Fast Charging Status Card",
        width_dp: 380.0,
        height_dp: 240.0,
        density: 1.5,
        steps: "capture initial.png\n",
        has_interactive_states: false,
        tsx: r##"
export default function EvChargingCard() {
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
"##,
    },
    D2cSeedSpec {
        id: "d2c_02",
        slug: "d2c_02_podcast_episode",
        title: "Podcast Episode Lockup Card",
        width_dp: 400.0,
        height_dp: 200.0,
        density: 1.5,
        steps: "capture initial.png\n",
        has_interactive_states: false,
        tsx: r##"
export default function PodcastEpisodeCard() {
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
          <span style={{ fontSize: 13, color: '#A1A1AA' }}>Sub-millisecond arena trees & glyph shaping</span>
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
"##,
    },
    D2cSeedSpec {
        id: "d2c_03",
        slug: "d2c_03_neobank_card",
        title: "Neobank Virtual Metal Card",
        width_dp: 380.0,
        height_dp: 230.0,
        density: 1.5,
        steps: "capture initial.png\n",
        has_interactive_states: false,
        tsx: r##"
export default function NeobankVirtualCard() {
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
"##,
    },
    D2cSeedSpec {
        id: "d2c_04",
        slug: "d2c_04_transit_departures",
        title: "Transit Live Departure Board",
        width_dp: 400.0,
        height_dp: 280.0,
        density: 1.5,
        steps: "capture initial.png\n",
        has_interactive_states: false,
        tsx: r##"
export default function TransitDepartureBoard() {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 400, height: 280, padding: 18, gap: 12, backgroundColor: '#090D16' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 32 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#F8FAFC' }}>EMBARCADERO STATION</span>
        <span style={{ fontSize: 12, fontWeight: 'bold', color: '#F59E0B' }}>LIVE GPS</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 62, paddingLeft: 12, paddingRight: 12, backgroundColor: '#1E293B', borderRadius: 10 }}>
        <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 12 }}>
          <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 44, height: 36, backgroundColor: '#EF4444', borderRadius: 8 }}>
            <span style={{ fontSize: 15, fontWeight: 'bold', color: '#FFFFFF' }}>R1</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column' }}>
            <span style={{ fontSize: 15, fontWeight: 'bold', color: '#F8FAFC' }}>Millbrae / SFO Airport</span>
            <span style={{ fontSize: 12, color: '#94A3B8' }}>Platform 2 • 10-Car Train</span>
          </div>
        </div>
        <span style={{ fontSize: 16, fontWeight: 'bold', color: '#34D399' }}>2 min</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 62, paddingLeft: 12, paddingRight: 12, backgroundColor: '#1E293B', borderRadius: 10 }}>
        <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 12 }}>
          <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 44, height: 36, backgroundColor: '#F59E0B', borderRadius: 8 }}>
            <span style={{ fontSize: 15, fontWeight: 'bold', color: '#0F172A' }}>YL</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column' }}>
            <span style={{ fontSize: 15, fontWeight: 'bold', color: '#F8FAFC' }}>Antioch Express</span>
            <span style={{ fontSize: 12, color: '#94A3B8' }}>Platform 1 • 8-Car Train</span>
          </div>
        </div>
        <span style={{ fontSize: 16, fontWeight: 'bold', color: '#38BDF8' }}>6 min</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 62, paddingLeft: 12, paddingRight: 12, backgroundColor: '#1E293B', borderRadius: 10 }}>
        <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 12 }}>
          <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 44, height: 36, backgroundColor: '#3B82F6', borderRadius: 8 }}>
            <span style={{ fontSize: 15, fontWeight: 'bold', color: '#FFFFFF' }}>BL</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column' }}>
            <span style={{ fontSize: 15, fontWeight: 'bold', color: '#F8FAFC' }}>Dublin / Pleasanton</span>
            <span style={{ fontSize: 12, color: '#94A3B8' }}>Platform 2 • 6-Car Train</span>
          </div>
        </div>
        <span style={{ fontSize: 16, fontWeight: 'bold', color: '#E2E8F0' }}>11 min</span>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_05",
        slug: "d2c_05_smart_lock_log",
        title: "Smart Lock Security Access Log",
        width_dp: 380.0,
        height_dp: 300.0,
        density: 1.5,
        steps: "capture initial.png\n",
        has_interactive_states: false,
        tsx: r##"
export default function SmartLockAccessLog() {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 380, height: 300, padding: 18, gap: 12, backgroundColor: '#111827' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 344, height: 54, paddingLeft: 14, paddingRight: 14, backgroundColor: '#064E3B', borderRadius: 12 }}>
        <div style={{ display: 'flex', flexDirection: 'column' }}>
          <span style={{ fontSize: 15, fontWeight: 'bold', color: '#ECFDF5' }}>FRONT STUDIO DOOR</span>
          <span style={{ fontSize: 12, color: '#6EE7B7' }}>Deadbolt Engaged • Auto-Lock 30s</span>
        </div>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: '#34D399' }}>LOCKED</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 344, height: 56, paddingLeft: 12, paddingRight: 12, backgroundColor: '#1F2937', borderRadius: 10 }}>
        <div style={{ display: 'flex', flexDirection: 'column' }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#F9FAFB' }}>Maya Lin • NFC Keycard</span>
          <span style={{ fontSize: 12, color: '#9CA3AF' }}>Unlocked from outside</span>
        </div>
        <span style={{ fontSize: 12, fontWeight: 'bold', color: '#38BDF8' }}>09:14 AM</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 344, height: 56, paddingLeft: 12, paddingRight: 12, backgroundColor: '#1F2937', borderRadius: 10 }}>
        <div style={{ display: 'flex', flexDirection: 'column' }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#F9FAFB' }}>Courier PIN #4402</span>
          <span style={{ fontSize: 12, color: '#9CA3AF' }}>One-time delivery code</span>
        </div>
        <span style={{ fontSize: 12, fontWeight: 'bold', color: '#FBBF24' }}>08:42 AM</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 344, height: 56, paddingLeft: 12, paddingRight: 12, backgroundColor: '#1F2937', borderRadius: 10 }}>
        <div style={{ display: 'flex', flexDirection: 'column' }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#F9FAFB' }}>Night Schedule Armed</span>
          <span style={{ fontSize: 12, color: '#9CA3AF' }}>Perimeter routine verify</span>
        </div>
        <span style={{ fontSize: 12, fontWeight: 'bold', color: '#A78BFA' }}>11:00 PM</span>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_06",
        slug: "d2c_06_espresso_customizer",
        title: "Espresso Shot & Milk Customizer",
        width_dp: 380.0,
        height_dp: 320.0,
        density: 1.5,
        steps: "capture initial.png\ntap 190 118\ntap 190 198\ncapture step_1.png\ntap 306 118\ntap 306 198\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function EspressoCustomizer() {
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
"##,
    },
    D2cSeedSpec {
        id: "d2c_07",
        slug: "d2c_07_flight_seat_picker",
        title: "Cabin Seat Map Picker",
        width_dp: 380.0,
        height_dp: 340.0,
        density: 1.5,
        steps: "capture initial.png\ntap 265 130\ncapture step_1.png\ntap 115 210\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function CabinSeatPicker() {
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
"##,
    },
    D2cSeedSpec {
        id: "d2c_08",
        slug: "d2c_08_synth_equalizer",
        title: "Studio Equalizer Preset Rack",
        width_dp: 400.0,
        height_dp: 300.0,
        density: 1.5,
        steps: "capture initial.png\ntap 200 84\ncapture step_1.png\ntap 320 84\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function SynthEqualizerRack() {
  const [preset, setPreset] = useState('Flat');
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 400, height: 300, padding: 18, gap: 14, backgroundColor: '#09090B' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 32 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#FAFAFA' }}>PARAMETRIC EQ-4</span>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: '#A855F7' }}>PRESET: {preset}</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 364, height: 48, gap: 10 }}>
        <div onClick={() => setPreset('Flat')} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: preset === 'Flat' ? '#7C3AED' : '#27272A', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Flat</span>
        </div>
        <div onClick={() => setPreset('Bass Boost')} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: preset === 'Bass Boost' ? '#7C3AED' : '#27272A', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Bass Boost</span>
        </div>
        <div onClick={() => setPreset('Vocal')} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: preset === 'Vocal' ? '#7C3AED' : '#27272A', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Vocal</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'flex-end', width: 364, height: 150, padding: 14, backgroundColor: '#18181B', borderRadius: 12 }}>
        <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 6, width: 72 }}>
          <div style={{ width: 36, height: preset === 'Bass Boost' ? 96 : preset === 'Vocal' ? 40 : 64, backgroundColor: '#38BDF8', borderRadius: 6 }} />
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#E4E4E7' }}>80 Hz</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 6, width: 72 }}>
          <div style={{ width: 36, height: preset === 'Bass Boost' ? 78 : preset === 'Vocal' ? 84 : 64, backgroundColor: '#10B981', borderRadius: 6 }} />
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#E4E4E7' }}>400 Hz</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 6, width: 72 }}>
          <div style={{ width: 36, height: preset === 'Bass Boost' ? 48 : preset === 'Vocal' ? 100 : 64, backgroundColor: '#F59E0B', borderRadius: 6 }} />
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#E4E4E7' }}>2.5 kHz</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 6, width: 72 }}>
          <div style={{ width: 36, height: preset === 'Bass Boost' ? 60 : preset === 'Vocal' ? 76 : 64, backgroundColor: '#EC4899', borderRadius: 6 }} />
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#E4E4E7' }}>12 kHz</span>
        </div>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_09",
        slug: "d2c_09_kanban_mover",
        title: "Kanban Sprint Status Switcher",
        width_dp: 400.0,
        height_dp: 320.0,
        density: 1.5,
        steps: "capture initial.png\ntap 200 84\ncapture step_1.png\ntap 320 84\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function KanbanMoverCard() {
  const [col, setCol] = useState('Backlog');
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 400, height: 320, padding: 18, gap: 14, backgroundColor: '#0F172A' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 32 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#F8FAFC' }}>SPRINT 14 BOARD</span>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: '#38BDF8' }}>{col} Column</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 364, height: 48, gap: 10 }}>
        <div onClick={() => setCol('Backlog')} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: col === 'Backlog' ? '#475569' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Backlog</span>
        </div>
        <div onClick={() => setCol('Active')} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: col === 'Active' ? '#0284C7' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Active</span>
        </div>
        <div onClick={() => setCol('Done')} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: col === 'Done' ? '#059669' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Done</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', width: 364, height: 170, padding: 16, backgroundColor: '#1E293B', borderRadius: 12 }}>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 332 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#94A3B8' }}>TASK #AE-409</span>
          <span style={{ fontSize: 12, fontWeight: 'bold', color: col === 'Done' ? '#34D399' : col === 'Active' ? '#38BDF8' : '#FBBF24' }}>
            {col === 'Done' ? 'VERIFIED' : col === 'Active' ? 'IN REVIEW' : 'QUEUED'}
          </span>
        </div>
        <span style={{ fontSize: 18, fontWeight: 'bold', color: '#F8FAFC' }}>
          {col === 'Done' ? 'Ship Multi-Viewport Layout Auditor' : col === 'Active' ? 'Optimize Subpixel Text Shaping' : 'Draft Offline Golden Suite'}
        </span>
        <span style={{ fontSize: 13, color: '#CBD5E1' }}>Owner: Core Runtime Team • 5 Story Points</span>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_10",
        slug: "d2c_10_flashcard_deck",
        title: "Spaced Repetition Flashcard",
        width_dp: 380.0,
        height_dp: 300.0,
        density: 1.5,
        steps: "capture initial.png\ntap 110 245\ncapture step_1.png\ntap 270 245\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function FlashcardDeck() {
  const [stage, setStage] = useState(0);
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 380, height: 300, padding: 20, gap: 14, backgroundColor: '#111827' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 340, height: 30 }}>
        <span style={{ fontSize: 15, fontWeight: 'bold', color: '#E5E7EB' }}>RUST MEMORY DECK • 12 / 20</span>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: stage === 2 ? '#34D399' : '#60A5FA' }}>
          {stage === 0 ? 'PROMPT' : stage === 1 ? 'ANSWER' : 'MASTERED'}
        </span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'center', alignItems: 'center', width: 340, height: 150, padding: 18, gap: 8, backgroundColor: stage === 2 ? '#064E3B' : '#1F2937', borderRadius: 14 }}>
        <span style={{ fontSize: 18, fontWeight: 'bold', color: '#F9FAFB' }}>
          {stage === 0 ? 'What does Arena Allocation guarantee?' : stage === 1 ? 'O(1) bump allocation & single-drop teardown' : 'Card #12 Scheduled for +7 Days'}
        </span>
        <span style={{ fontSize: 13, color: '#9CA3AF' }}>
          {stage === 0 ? 'Tap Reveal Answer below to flip card' : stage === 1 ? 'Zero per-node heap fragmentation across frames' : 'Streak: 14 cards in a row'}
        </span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 340, height: 52, gap: 12 }}>
        <div onClick={() => setStage(1)} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 164, height: 52, backgroundColor: '#2563EB', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Reveal Answer</span>
        </div>
        <div onClick={() => setStage(2)} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 164, height: 52, backgroundColor: '#059669', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Mark Mastered</span>
        </div>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_11",
        slug: "d2c_11_lighting_dimmer",
        title: "Smart Scene Lighting Dimmer",
        width_dp: 380.0,
        height_dp: 300.0,
        density: 1.5,
        steps: "capture initial.png\ntap 230 235\ncapture step_1.png\ntap 65 235\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function LightingSceneDimmer() {
  const [level, setLevel] = useState(50);
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 380, height: 300, padding: 20, gap: 14, backgroundColor: '#0F172A' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 340, height: 36 }}>
        <span style={{ fontSize: 18, fontWeight: 'bold', color: '#F8FAFC' }}>LIVING ROOM PENDANT</span>
        <span style={{ fontSize: 22, fontWeight: 'bold', color: '#FBBF24' }}>{level}%</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'center', width: 340, height: 112, padding: 16, gap: 12, backgroundColor: '#1E293B', borderRadius: 14 }}>
        <span style={{ fontSize: 13, color: '#CBD5E1' }}>
          {level >= 75 ? 'Warm Daylight • 3200K Studio' : level <= 25 ? 'Cinema Night • 2200K Dimmed' : 'Balanced Evening • 2700K'}
        </span>
        <div style={{ display: 'flex', flexDirection: 'row', width: 308, height: 20, backgroundColor: '#0F172A', borderRadius: 10 }}>
          <div style={{ width: level === 25 ? 77 : level === 50 ? 154 : level === 75 ? 231 : 308, height: 20, backgroundColor: '#F59E0B', borderRadius: 10 }} />
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 340, height: 56, gap: 8 }}>
        <div onClick={() => setLevel(25)} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 78, height: 56, backgroundColor: level === 25 ? '#D97706' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>25%</span>
        </div>
        <div onClick={() => setLevel(50)} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 78, height: 56, backgroundColor: level === 50 ? '#D97706' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>50%</span>
        </div>
        <div onClick={() => setLevel(75)} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 78, height: 56, backgroundColor: level === 75 ? '#D97706' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>75%</span>
        </div>
        <div onClick={() => setLevel(100)} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 78, height: 56, backgroundColor: level === 100 ? '#D97706' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>100%</span>
        </div>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_12",
        slug: "d2c_12_audio_trim",
        title: "Audio Timeline Scrubber",
        width_dp: 400.0,
        height_dp: 280.0,
        density: 1.5,
        steps: "capture initial.png\ntap 200 220\ncapture step_1.png\ntap 320 220\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function AudioTimelineScrubber() {
  const [pos, setPos] = useState(0);
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 400, height: 280, padding: 18, gap: 14, backgroundColor: '#090D16' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 32 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#F8FAFC' }}>MASTER TAKE_04.WAV</span>
        <span style={{ fontSize: 16, fontWeight: 'bold', color: '#38BDF8' }}>
          {pos === 0 ? '00:00.0' : pos === 1 ? '00:30.0' : '01:00.0'}
        </span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'center', width: 364, height: 112, padding: 16, gap: 12, backgroundColor: '#1E293B', borderRadius: 12 }}>
        <span style={{ fontSize: 13, color: '#94A3B8' }}>48kHz / 24-bit Stereo • Non-Destructive Trim</span>
        <div style={{ display: 'flex', flexDirection: 'row', width: 332, height: 22, backgroundColor: '#0F172A', borderRadius: 11 }}>
          <div style={{ width: pos === 0 ? 64 : pos === 1 ? 184 : 312, height: 22, backgroundColor: '#06B6D4', borderRadius: 11 }} />
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 364, height: 52, gap: 10 }}>
        <div onClick={() => setPos(0)} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 114, height: 52, backgroundColor: pos === 0 ? '#0284C7' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>0:00 Start</span>
        </div>
        <div onClick={() => setPos(1)} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 114, height: 52, backgroundColor: pos === 1 ? '#0284C7' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>0:30 Verse</span>
        </div>
        <div onClick={() => setPos(2)} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 114, height: 52, backgroundColor: pos === 2 ? '#0284C7' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>1:00 Chorus</span>
        </div>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_13",
        slug: "d2c_13_priority_playlist",
        title: "Priority Queue Filter & Order",
        width_dp: 380.0,
        height_dp: 320.0,
        density: 1.5,
        steps: "capture initial.png\ntap 190 84\ncapture step_1.png\ntap 305 84\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function PriorityQueuePlaylist() {
  const [filter, setFilter] = useState('All');
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 380, height: 320, padding: 18, gap: 12, backgroundColor: '#111827' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 344, height: 32 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#F9FAFB' }}>DEPLOY QUEUE</span>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: '#34D399' }}>MODE: {filter}</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 344, height: 48, gap: 10 }}>
        <div onClick={() => setFilter('All')} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 108, height: 48, backgroundColor: filter === 'All' ? '#4F46E5' : '#1F2937', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>All (3)</span>
        </div>
        <div onClick={() => setFilter('Starred')} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 108, height: 48, backgroundColor: filter === 'Starred' ? '#4F46E5' : '#1F2937', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Starred</span>
        </div>
        <div onClick={() => setFilter('Compact')} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 108, height: 48, backgroundColor: filter === 'Compact' ? '#4F46E5' : '#1F2937', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Compact</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', gap: 10, width: 344, height: 176 }}>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 344, height: 52, paddingLeft: 14, paddingRight: 14, backgroundColor: '#1F2937', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#F9FAFB' }}>1. Edge Router Rollout</span>
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#38BDF8' }}>CANARY READY</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 344, height: 52, paddingLeft: 14, paddingRight: 14, backgroundColor: '#1F2937', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#F9FAFB' }}>
            {filter === 'Starred' ? '2. Zero-Downtime TLS Rotate' : '2. Asset CDN Prewarm'}
          </span>
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#FBBF24' }}>
            {filter === 'Compact' ? 'FAST-TRACK' : 'PRIORITY P1'}
          </span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 344, height: 52, paddingLeft: 14, paddingRight: 14, backgroundColor: '#1F2937', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#F9FAFB' }}>3. Proto Wire Verification</span>
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#34D399' }}>VERIFIED</span>
        </div>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_14",
        slug: "d2c_14_responsive_hotel_card",
        title: "Responsive Hotel Booking Card",
        width_dp: 360.0,
        height_dp: 360.0,
        density: 1.5,
        steps: "capture initial.png\nresize 640 240\ncapture step_1.png\ntap 520 185\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function ResponsiveHotelCard() {
  const { width } = useWindowDimensions();
  const [upgraded, setUpgraded] = useState(false);
  const isWide = width >= 500;
  return (
    <div style={{ display: 'flex', flexDirection: isWide ? 'row' : 'column', width: isWide ? 640 : 360, height: isWide ? 240 : 360, padding: 20, gap: 16, backgroundColor: '#0F172A' }}>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', width: isWide ? 260 : 320, height: isWide ? 200 : 140, padding: 16, backgroundColor: '#1E3A8A', borderRadius: 14 }}>
        <span style={{ fontSize: 12, fontWeight: 'bold', color: '#93C5FD' }}>KYOTO DESIGN HOTEL</span>
        <span style={{ fontSize: 22, fontWeight: 'bold', color: '#FFFFFF' }}>Arashiyama Cedar Suite</span>
        <span style={{ fontSize: 13, color: '#DBEAFE' }}>4.9 ★ (312 Reviews) • Private Onsen</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', width: isWide ? 324 : 320, height: isWide ? 200 : 164, padding: 16, backgroundColor: '#1E293B', borderRadius: 14 }}>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' }}>
          <span style={{ fontSize: 24, fontWeight: 'bold', color: '#34D399' }}>{upgraded ? '$410 / night' : '$320 / night'}</span>
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#FBBF24' }}>{upgraded ? 'GARDEN VIEW' : 'STANDARD'}</span>
        </div>
        <span style={{ fontSize: 13, color: '#CBD5E1' }}>Includes breakfast & flex cancellation</span>
        <div onClick={() => setUpgraded(!upgraded)} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: isWide ? 292 : 288, height: 48, backgroundColor: upgraded ? '#059669' : '#2563EB', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>{upgraded ? 'Garden Suite Selected' : 'Upgrade to Garden View'}</span>
        </div>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_15",
        slug: "d2c_15_tic_tac_toe_arena",
        title: "Tic-Tac-Toe Neon Arena",
        width_dp: 360.0,
        height_dp: 380.0,
        density: 1.5,
        steps: "capture initial.png\ntap 180 330\ncapture step_1.png\ntap 285 330\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function TicTacToeNeonArena() {
  const [phase, setPhase] = useState(0);
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 360, height: 380, padding: 20, gap: 14, backgroundColor: '#090D16' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 320, height: 34 }}>
        <span style={{ fontSize: 18, fontWeight: 'bold', color: '#F8FAFC' }}>NEON GRID ARENA</span>
        <span style={{ fontSize: 14, fontWeight: 'bold', color: phase === 2 ? '#34D399' : '#38BDF8' }}>
          {phase === 0 ? 'TURN: X' : phase === 1 ? 'TURN: O' : 'X WINS!'}
        </span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', gap: 8, width: 320, height: 220, padding: 12, backgroundColor: '#1E293B', borderRadius: 14 }}>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', height: 60 }}>
          <div style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 92, height: 60, backgroundColor: '#0F172A', borderRadius: 10 }}>
            <span style={{ fontSize: 24, fontWeight: 'bold', color: '#38BDF8' }}>X</span>
          </div>
          <div style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 92, height: 60, backgroundColor: '#0F172A', borderRadius: 10 }}>
            <span style={{ fontSize: 24, fontWeight: 'bold', color: '#F43F5E' }}>{phase >= 1 ? 'O' : ''}</span>
          </div>
          <div style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 92, height: 60, backgroundColor: '#0F172A', borderRadius: 10 }}>
            <span style={{ fontSize: 24, fontWeight: 'bold', color: '#38BDF8' }}>X</span>
          </div>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', height: 60 }}>
          <div style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 92, height: 60, backgroundColor: '#0F172A', borderRadius: 10 }}>
            <span style={{ fontSize: 24, fontWeight: 'bold', color: '#F43F5E' }}>O</span>
          </div>
          <div style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 92, height: 60, backgroundColor: '#0F172A', borderRadius: 10 }}>
            <span style={{ fontSize: 24, fontWeight: 'bold', color: '#38BDF8' }}>{phase >= 1 ? 'X' : ''}</span>
          </div>
          <div style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 92, height: 60, backgroundColor: '#0F172A', borderRadius: 10 }}>
            <span style={{ fontSize: 24, fontWeight: 'bold', color: '#F43F5E' }}>O</span>
          </div>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', height: 60 }}>
          <div style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 92, height: 60, backgroundColor: '#0F172A', borderRadius: 10 }}>
            <span style={{ fontSize: 24, fontWeight: 'bold', color: '#38BDF8' }}></span>
          </div>
          <div style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 92, height: 60, backgroundColor: '#0F172A', borderRadius: 10 }}>
            <span style={{ fontSize: 24, fontWeight: 'bold', color: '#F43F5E' }}></span>
          </div>
          <div style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 92, height: 60, backgroundColor: phase === 2 ? '#064E3B' : '#0F172A', borderRadius: 10 }}>
            <span style={{ fontSize: 24, fontWeight: 'bold', color: '#34D399' }}>{phase === 2 ? 'X' : ''}</span>
          </div>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 320, height: 52, gap: 10 }}>
        <div onClick={() => setPhase(0)} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 100, height: 52, backgroundColor: phase === 0 ? '#2563EB' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>Opening</span>
        </div>
        <div onClick={() => setPhase(1)} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 100, height: 52, backgroundColor: phase === 1 ? '#2563EB' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>Midgame</span>
        </div>
        <div onClick={() => setPhase(2)} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 100, height: 52, backgroundColor: phase === 2 ? '#059669' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>X Wins</span>
        </div>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_16",
        slug: "d2c_16_options_chain_matrix",
        title: "Options Chain Strike Matrix",
        width_dp: 420.0,
        height_dp: 340.0,
        density: 1.5,
        steps: "capture initial.png\ntap 210 84\ncapture step_1.png\ntap 342 84\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function OptionsChainMatrix() {
  const [expiry, setExpiry] = useState('0DTE');
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 420, height: 340, padding: 18, gap: 12, backgroundColor: '#090D16' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 384, height: 30 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#F8FAFC' }}>NVDA OPTIONS CHAIN</span>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: '#38BDF8' }}>
          {expiry === '0DTE' ? 'IV 48.2% • EXP TODAY' : expiry === 'Weekly' ? 'IV 41.6% • 5 DTE' : 'IV 36.9% • 30 DTE'}
        </span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 384, height: 48, gap: 12 }}>
        <div onClick={() => setExpiry('0DTE')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: expiry === '0DTE' ? '#2563EB' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>0DTE</span>
        </div>
        <div onClick={() => setExpiry('Weekly')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: expiry === 'Weekly' ? '#2563EB' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Weekly</span>
        </div>
        <div onClick={() => setExpiry('Monthly')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: expiry === 'Monthly' ? '#2563EB' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Monthly</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', gap: 8, width: 384, height: 202, padding: 12, backgroundColor: '#111827', borderRadius: 12 }}>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 360, height: 22 }}>
          <span style={{ fontSize: 11, fontWeight: 'bold', color: '#94A3B8' }}>CALL BID</span>
          <span style={{ fontSize: 11, fontWeight: 'bold', color: '#94A3B8' }}>STRIKE</span>
          <span style={{ fontSize: 11, fontWeight: 'bold', color: '#94A3B8' }}>PUT ASK</span>
          <span style={{ fontSize: 11, fontWeight: 'bold', color: '#94A3B8' }}>DELTA</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 360, height: 44, paddingLeft: 12, paddingRight: 12, backgroundColor: '#064E3B', borderRadius: 8 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#34D399' }}>{expiry === '0DTE' ? '$6.40' : expiry === 'Weekly' ? '$9.80' : '$16.20'}</span>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>$135 ITM</span>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#F87171' }}>{expiry === '0DTE' ? '$1.15' : expiry === 'Weekly' ? '$3.90' : '$8.45'}</span>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#A7F3D0' }}>+0.68</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 360, height: 44, paddingLeft: 12, paddingRight: 12, backgroundColor: '#1E293B', borderRadius: 8 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#34D399' }}>{expiry === '0DTE' ? '$3.10' : expiry === 'Weekly' ? '$6.25' : '$12.50'}</span>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#38BDF8' }}>$140 ATM</span>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#F87171' }}>{expiry === '0DTE' ? '$3.25' : expiry === 'Weekly' ? '$6.40' : '$12.80'}</span>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#CBD5E1' }}>+0.50</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 360, height: 44, paddingLeft: 12, paddingRight: 12, backgroundColor: '#1E293B', borderRadius: 8 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#34D399' }}>{expiry === '0DTE' ? '$0.95' : expiry === 'Weekly' ? '$3.40' : '$9.10'}</span>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#E2E8F0' }}>$145 OTM</span>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#F87171' }}>{expiry === '0DTE' ? '$6.10' : expiry === 'Weekly' ? '$9.75' : '$16.05'}</span>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#CBD5E1' }}>+0.31</span>
        </div>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_17",
        slug: "d2c_17_k8s_pod_quotas",
        title: "Kubernetes Namespace Quota Matrix",
        width_dp: 420.0,
        height_dp: 340.0,
        density: 1.5,
        steps: "capture initial.png\ntap 210 84\ncapture step_1.png\ntap 342 84\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function K8sPodQuotasCard() {
  const [region, setRegion] = useState('us-east');
  const cpuW = region === 'us-east' ? 240 : region === 'eu-west' ? 170 : 310;
  const memW = region === 'us-east' ? 210 : region === 'eu-west' ? 260 : 295;
  const gpuW = region === 'us-east' ? 280 : region === 'eu-west' ? 140 : 324;
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 420, height: 340, padding: 18, gap: 12, backgroundColor: '#0F172A' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 384, height: 30 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#F8FAFC' }}>K8S INFERENCE QUOTAS</span>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: region === 'ap-south' ? '#FBBF24' : '#34D399' }}>
          {region === 'us-east' ? '48 PODS • HEALTHY' : region === 'eu-west' ? '32 PODS • NOMINAL' : '62 PODS • THROTTLED'}
        </span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 384, height: 48, gap: 12 }}>
        <div onClick={() => setRegion('us-east')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: region === 'us-east' ? '#4F46E5' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>us-east</span>
        </div>
        <div onClick={() => setRegion('eu-west')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: region === 'eu-west' ? '#4F46E5' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>eu-west</span>
        </div>
        <div onClick={() => setRegion('ap-south')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: region === 'ap-south' ? '#D97706' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>ap-south</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', width: 384, height: 202, padding: 14, backgroundColor: '#1E293B', borderRadius: 12 }}>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 6, width: 356 }}>
          <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between' }}>
            <span style={{ fontSize: 13, fontWeight: 'bold', color: '#E2E8F0' }}>vCPU Cores</span>
            <span style={{ fontSize: 13, fontWeight: 'bold', color: '#38BDF8' }}>{region === 'us-east' ? '68 / 96' : region === 'eu-west' ? '46 / 96' : '88 / 96'}</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'row', width: 356, height: 14, backgroundColor: '#0F172A', borderRadius: 7 }}>
            <div style={{ width: cpuW, height: 14, backgroundColor: '#38BDF8', borderRadius: 7 }} />
          </div>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 6, width: 356 }}>
          <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between' }}>
            <span style={{ fontSize: 13, fontWeight: 'bold', color: '#E2E8F0' }}>DDR5 Memory</span>
            <span style={{ fontSize: 13, fontWeight: 'bold', color: '#A78BFA' }}>{region === 'us-east' ? '310 / 512 GB' : region === 'eu-west' ? '380 / 512 GB' : '440 / 512 GB'}</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'row', width: 356, height: 14, backgroundColor: '#0F172A', borderRadius: 7 }}>
            <div style={{ width: memW, height: 14, backgroundColor: '#8B5CF6', borderRadius: 7 }} />
          </div>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 6, width: 356 }}>
          <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between' }}>
            <span style={{ fontSize: 13, fontWeight: 'bold', color: '#E2E8F0' }}>H100 Tensor GPUs</span>
            <span style={{ fontSize: 13, fontWeight: 'bold', color: '#34D399' }}>{region === 'us-east' ? '12 / 16' : region === 'eu-west' ? '6 / 16' : '15 / 16'}</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'row', width: 356, height: 14, backgroundColor: '#0F172A', borderRadius: 7 }}>
            <div style={{ width: gpuW, height: 14, backgroundColor: '#10B981', borderRadius: 7 }} />
          </div>
        </div>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_18",
        slug: "d2c_18_flight_fare_comparison",
        title: "Airline Cabin Fare Matrix",
        width_dp: 420.0,
        height_dp: 360.0,
        density: 1.5,
        steps: "capture initial.png\ntap 210 84\ncapture step_1.png\ntap 342 84\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function FlightFareComparison() {
  const [tier, setTier] = useState('Economy');
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 420, height: 360, padding: 18, gap: 12, backgroundColor: '#0B1120' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 384, height: 30 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#F8FAFC' }}>SFO → LHR CABIN SELECT</span>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: '#38BDF8' }}>
          {tier === 'Economy' ? '1X MILES' : tier === 'Main Plus' ? '2X MILES' : '4X MILES'}
        </span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 384, height: 48, gap: 12 }}>
        <div onClick={() => setTier('Economy')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: tier === 'Economy' ? '#0284C7' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Economy</span>
        </div>
        <div onClick={() => setTier('Main Plus')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: tier === 'Main Plus' ? '#0284C7' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Main Plus</span>
        </div>
        <div onClick={() => setTier('Polaris')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: tier === 'Polaris' ? '#7C3AED' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Polaris</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', gap: 8, width: 384, height: 156 }}>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 384, height: 46, paddingLeft: 14, paddingRight: 14, backgroundColor: '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, color: '#CBD5E1' }}>Checked Baggage</span>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#F8FAFC' }}>{tier === 'Economy' ? '1 Bag (23kg)' : tier === 'Main Plus' ? '2 Bags (23kg)' : '2 Priority (32kg)'}</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 384, height: 46, paddingLeft: 14, paddingRight: 14, backgroundColor: '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, color: '#CBD5E1' }}>Seat Pitch & Lounge</span>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#34D399' }}>{tier === 'Economy' ? '31" Standard' : tier === 'Main Plus' ? '36" Extra Legroom' : '78" Lie-Flat + Lounge'}</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 384, height: 46, paddingLeft: 14, paddingRight: 14, backgroundColor: '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, color: '#CBD5E1' }}>Change / Refund</span>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FBBF24' }}>{tier === 'Economy' ? '$150 Fee' : tier === 'Main Plus' ? 'Free eCredit' : '100% Refundable'}</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 384, height: 54, paddingLeft: 16, paddingRight: 16, backgroundColor: '#172554', borderRadius: 12 }}>
        <span style={{ fontSize: 14, fontWeight: 'bold', color: '#93C5FD' }}>ROUNDTRIP TOTAL</span>
        <span style={{ fontSize: 22, fontWeight: 'bold', color: '#FFFFFF' }}>{tier === 'Economy' ? '$740' : tier === 'Main Plus' ? '$1,180' : '$3,490'}</span>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_19",
        slug: "d2c_19_sql_query_profiler",
        title: "SQL Execution Plan Flame-Bar Card",
        width_dp: 420.0,
        height_dp: 340.0,
        density: 1.5,
        steps: "capture initial.png\ntap 210 84\ncapture step_1.png\ntap 342 84\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function SqlQueryProfiler() {
  const [plan, setPlan] = useState('Seq Scan');
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 420, height: 340, padding: 18, gap: 12, backgroundColor: '#09090B' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 384, height: 30 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#FAFAFA' }}>EXPLAIN ANALYZE • ORDERS</span>
        <span style={{ fontSize: 15, fontWeight: 'bold', color: plan === 'Seq Scan' ? '#F87171' : plan === 'B-Tree Idx' ? '#FBBF24' : '#34D399' }}>
          {plan === 'Seq Scan' ? '142.8 ms' : plan === 'B-Tree Idx' ? '18.4 ms' : '2.9 ms'}
        </span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 384, height: 48, gap: 12 }}>
        <div onClick={() => setPlan('Seq Scan')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: plan === 'Seq Scan' ? '#DC2626' : '#27272A', borderRadius: 10 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>Seq Scan</span>
        </div>
        <div onClick={() => setPlan('B-Tree Idx')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: plan === 'B-Tree Idx' ? '#D97706' : '#27272A', borderRadius: 10 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>B-Tree Idx</span>
        </div>
        <div onClick={() => setPlan('Covering Idx')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: plan === 'Covering Idx' ? '#059669' : '#27272A', borderRadius: 10 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>Covering Idx</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', width: 384, height: 202, padding: 14, backgroundColor: '#18181B', borderRadius: 12 }}>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
          <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between' }}>
            <span style={{ fontSize: 13, fontWeight: 'bold', color: '#E4E4E7' }}>1. Storage Table / Index Access</span>
            <span style={{ fontSize: 12, fontWeight: 'bold', color: '#A1A1AA' }}>{plan === 'Seq Scan' ? '1.2M rows' : plan === 'B-Tree Idx' ? '8.4k rows' : '320 rows'}</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'row', width: 356, height: 16, backgroundColor: '#27272A', borderRadius: 8 }}>
            <div style={{ width: plan === 'Seq Scan' ? 330 : plan === 'B-Tree Idx' ? 140 : 48, height: 16, backgroundColor: '#EF4444', borderRadius: 8 }} />
          </div>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
          <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between' }}>
            <span style={{ fontSize: 13, fontWeight: 'bold', color: '#E4E4E7' }}>2. Hash Join (customers_pk)</span>
            <span style={{ fontSize: 12, fontWeight: 'bold', color: '#A1A1AA' }}>{plan === 'Covering Idx' ? 'Index-Only' : 'Heap Fetch'}</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'row', width: 356, height: 16, backgroundColor: '#27272A', borderRadius: 8 }}>
            <div style={{ width: plan === 'Seq Scan' ? 210 : plan === 'B-Tree Idx' ? 96 : 36, height: 16, backgroundColor: '#F59E0B', borderRadius: 8 }} />
          </div>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
          <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between' }}>
            <span style={{ fontSize: 13, fontWeight: 'bold', color: '#E4E4E7' }}>3. Top-K Sort & Limit 50</span>
            <span style={{ fontSize: 12, fontWeight: 'bold', color: '#34D399' }}>quicksort 24kB</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'row', width: 356, height: 16, backgroundColor: '#27272A', borderRadius: 8 }}>
            <div style={{ width: plan === 'Seq Scan' ? 92 : 28, height: 16, backgroundColor: '#10B981', borderRadius: 8 }} />
          </div>
        </div>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_20",
        slug: "d2c_20_nutrition_meal_planner",
        title: "Macro Meal Day Switcher",
        width_dp: 400.0,
        height_dp: 360.0,
        density: 1.5,
        steps: "capture initial.png\ntap 200 84\ncapture step_1.png\ntap 325 84\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function NutritionMealPlanner() {
  const [day, setDay] = useState('Training');
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 400, height: 360, padding: 18, gap: 12, backgroundColor: '#111827' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 30 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#F9FAFB' }}>ATHLETE MACRO PLAN</span>
        <span style={{ fontSize: 16, fontWeight: 'bold', color: '#34D399' }}>
          {day === 'Training' ? '2,850 kcal' : day === 'Rest Day' ? '2,150 kcal' : '3,200 kcal'}
        </span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 364, height: 48, gap: 11 }}>
        <div onClick={() => setDay('Training')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: day === 'Training' ? '#059669' : '#1F2937', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Training</span>
        </div>
        <div onClick={() => setDay('Rest Day')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: day === 'Rest Day' ? '#0284C7' : '#1F2937', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Rest Day</span>
        </div>
        <div onClick={() => setDay('Refeed')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: day === 'Refeed' ? '#D97706' : '#1F2937', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Refeed</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', width: 364, height: 16, gap: 4 }}>
        <div style={{ width: day === 'Training' ? 120 : day === 'Rest Day' ? 150 : 96, height: 16, backgroundColor: '#06B6D4', borderRadius: 6 }} />
        <div style={{ width: day === 'Training' ? 168 : day === 'Rest Day' ? 110 : 210, height: 16, backgroundColor: '#F59E0B', borderRadius: 6 }} />
        <div style={{ width: day === 'Training' ? 68 : day === 'Rest Day' ? 96 : 50, height: 16, backgroundColor: '#F43F5E', borderRadius: 6 }} />
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', gap: 8, width: 364, height: 194 }}>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 56, paddingLeft: 14, paddingRight: 14, backgroundColor: '#1F2937', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#F9FAFB' }}>Protein (Cyan)</span>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#22D3EE' }}>{day === 'Training' ? '190g • 27%' : day === 'Rest Day' ? '185g • 34%' : '165g • 21%'}</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 56, paddingLeft: 14, paddingRight: 14, backgroundColor: '#1F2937', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#F9FAFB' }}>Carbohydrates (Amber)</span>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FBBF24' }}>{day === 'Training' ? '360g • 50%' : day === 'Rest Day' ? '180g • 33%' : '510g • 64%'}</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 56, paddingLeft: 14, paddingRight: 14, backgroundColor: '#1F2937', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#F9FAFB' }}>Dietary Fats (Rose)</span>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FB7185' }}>{day === 'Training' ? '72g • 23%' : day === 'Rest Day' ? '78g • 33%' : '54g • 15%'}</span>
        </div>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_21",
        slug: "d2c_21_svg_portfolio_candlestick",
        title: "SVG Portfolio Area & Sparkline Card",
        width_dp: 420.0,
        height_dp: 340.0,
        density: 1.5,
        steps: "capture initial.png\ntap 210 294\ncapture step_1.png\ntap 342 294\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function SvgPortfolioChartCard() {
  const [tf, setTf] = useState('1D');
  const pts = tf === '1D'
    ? '16,118 76,102 136,110 196,74 256,82 316,44 352,32'
    : tf === '1M'
    ? '16,126 76,114 136,88 196,96 256,58 316,52 352,24'
    : '16,134 76,122 136,104 196,78 256,64 316,38 352,18';
  const peakY = tf === '1D' ? 32 : tf === '1M' ? 24 : 18;
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 420, height: 340, padding: 18, gap: 12, backgroundColor: '#090D16' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 384, height: 32 }}>
        <span style={{ fontSize: 22, fontWeight: 'bold', color: '#F8FAFC' }}>
          {tf === '1D' ? '$148,920' : tf === '1M' ? '$156,410' : '$184,250'}
        </span>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: '#34D399' }}>
          {tf === '1D' ? '+2.4% TODAY' : tf === '1M' ? '+8.9% 1M' : '+31.4% 1Y'}
        </span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'center', alignItems: 'center', width: 384, height: 196, padding: 8, backgroundColor: '#111827', borderRadius: 14 }}>
        <svg width="368" height="156" viewBox="0 0 368 156">
          <line x1="16" y1="40" x2="352" y2="40" stroke="#1E293B" strokeWidth="1" />
          <line x1="16" y1="90" x2="352" y2="90" stroke="#1E293B" strokeWidth="1" />
          <line x1="16" y1="140" x2="352" y2="140" stroke="#1E293B" strokeWidth="1" />
          <polyline points={pts} fill="none" stroke="#10B981" strokeWidth="3.5" />
          <circle cx="352" cy={peakY} r="6" fill="#34D399" />
        </svg>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 384, height: 48, gap: 12 }}>
        <div onClick={() => setTf('1D')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: tf === '1D' ? '#059669' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>1D</span>
        </div>
        <div onClick={() => setTf('1M')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: tf === '1M' ? '#059669' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>1M</span>
        </div>
        <div onClick={() => setTf('1Y')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: tf === '1Y' ? '#059669' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>1Y</span>
        </div>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_22",
        slug: "d2c_22_svg_radar_telemetry",
        title: "SVG Hexagon Performance Radar Card",
        width_dp: 400.0,
        height_dp: 360.0,
        density: 1.5,
        steps: "capture initial.png\ntap 200 312\ncapture step_1.png\ntap 325 312\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function SvgRadarTelemetryCard() {
  const [profile, setProfile] = useState('Debug');
  const poly = profile === 'Debug'
    ? '182,58 228,88 214,142 150,142 136,88'
    : profile === 'Release'
    ? '182,34 252,78 234,154 130,154 112,78'
    : '182,20 268,72 246,164 118,164 96,72';
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 400, height: 360, padding: 18, gap: 12, backgroundColor: '#0F172A' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 30 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#F8FAFC' }}>RUNTIME RADAR</span>
        <span style={{ fontSize: 14, fontWeight: 'bold', color: '#38BDF8' }}>
          {profile === 'Debug' ? 'SCORE: 62 / 100' : profile === 'Release' ? 'SCORE: 88 / 100' : 'SCORE: 97 / 100'}
        </span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'center', alignItems: 'center', width: 364, height: 216, backgroundColor: '#1E293B', borderRadius: 14 }}>
        <svg width="364" height="196" viewBox="0 0 364 196">
          <polygon points="182,16 274,70 250,168 114,168 90,70" fill="none" stroke="#334155" strokeWidth="1.5" />
          <polygon points="182,52 238,86 222,144 142,144 126,86" fill="none" stroke="#334155" strokeWidth="1" />
          <polygon points={poly} fill="#38BDF8" fillOpacity="0.32" stroke="#38BDF8" strokeWidth="3" />
          <circle cx="182" cy="98" r="4" fill="#F8FAFC" />
        </svg>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 364, height: 48, gap: 11 }}>
        <div onClick={() => setProfile('Debug')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: profile === 'Debug' ? '#2563EB' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Debug</span>
        </div>
        <div onClick={() => setProfile('Release')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: profile === 'Release' ? '#2563EB' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Release</span>
        </div>
        <div onClick={() => setProfile('PGO')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: profile === 'PGO' ? '#7C3AED' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>PGO</span>
        </div>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_23",
        slug: "d2c_23_svg_battery_thermal_curve",
        title: "SVG EV Charging Curve & Thermal Telemetry",
        width_dp: 420.0,
        height_dp: 340.0,
        density: 1.5,
        steps: "capture initial.png\ntap 210 84\ncapture step_1.png\ntap 342 84\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function SvgBatteryThermalCurve() {
  const [pack, setPack] = useState('Cold');
  const curve = pack === 'Cold'
    ? '20,124 90,96 170,92 250,104 348,132'
    : pack === 'Optimal'
    ? '20,88 90,26 170,32 250,68 348,116'
    : '20,76 90,48 170,84 250,114 348,138';
  const stroke = pack === 'Cold' ? '#38BDF8' : pack === 'Optimal' ? '#10B981' : '#F97316';
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 420, height: 340, padding: 18, gap: 12, backgroundColor: '#090D16' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 384, height: 30 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#F8FAFC' }}>800V TAPER CURVE</span>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: stroke }}>
          {pack === 'Cold' ? '92 kW • 41 MIN' : pack === 'Optimal' ? '270 kW • 18 MIN' : '165 kW • 29 MIN'}
        </span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 384, height: 48, gap: 12 }}>
        <div onClick={() => setPack('Cold')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: pack === 'Cold' ? '#0284C7' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>Cold 5°C</span>
        </div>
        <div onClick={() => setPack('Optimal')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: pack === 'Optimal' ? '#059669' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>Optimal 25°C</span>
        </div>
        <div onClick={() => setPack('Hot')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: pack === 'Hot' ? '#EA580C' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>Hot 42°C</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'center', alignItems: 'center', width: 384, height: 202, padding: 10, backgroundColor: '#111827', borderRadius: 14 }}>
        <svg width="364" height="156" viewBox="0 0 364 156">
          <line x1="20" y1="30" x2="348" y2="30" stroke="#1E293B" strokeWidth="1" />
          <line x1="20" y1="85" x2="348" y2="85" stroke="#1E293B" strokeWidth="1" />
          <line x1="20" y1="140" x2="348" y2="140" stroke="#334155" strokeWidth="1.5" />
          <polyline points={curve} fill="none" stroke={stroke} strokeWidth="4" />
        </svg>
        <span style={{ fontSize: 12, color: '#94A3B8' }}>State of Charge: 10% → 80% Fast-Charge Envelope</span>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_24",
        slug: "d2c_24_svg_pendulum_phase_card",
        title: "SVG Harmonic Oscillator Phase Card",
        width_dp: 400.0,
        height_dp: 360.0,
        density: 1.5,
        steps: "capture initial.png\ntap 200 84\ncapture step_1.png\ntap 325 84\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function SvgPendulumPhaseCard() {
  const [regime, setRegime] = useState('Undamped');
  const wave = regime === 'Undamped'
    ? '16,84 60,24 104,144 148,24 192,144 236,24 280,144 328,84'
    : regime === 'Underdamped'
    ? '16,84 60,30 104,126 148,52 192,108 236,68 280,94 328,84'
    : '16,24 68,58 124,74 180,81 236,83 284,84 328,84';
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 400, height: 360, padding: 18, gap: 12, backgroundColor: '#0F172A' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 30 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#F8FAFC' }}>DAMPED OSCILLATOR</span>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: '#A78BFA' }}>
          {regime === 'Undamped' ? 'ζ = 0.00 • Q = ∞' : regime === 'Underdamped' ? 'ζ = 0.18 • Q = 2.8' : 'ζ = 1.00 • Q = 0.5'}
        </span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 364, height: 48, gap: 11 }}>
        <div onClick={() => setRegime('Undamped')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: regime === 'Undamped' ? '#7C3AED' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>Undamped</span>
        </div>
        <div onClick={() => setRegime('Underdamped')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: regime === 'Underdamped' ? '#7C3AED' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>Underdamped</span>
        </div>
        <div onClick={() => setRegime('Critical')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: regime === 'Critical' ? '#7C3AED' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>Critical</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 222, padding: 12, backgroundColor: '#1E293B', borderRadius: 14 }}>
        <svg width="340" height="168" viewBox="0 0 340 168">
          <line x1="16" y1="84" x2="328" y2="84" stroke="#475569" strokeWidth="1.5" />
          <polyline points={wave} fill="none" stroke="#C084FC" strokeWidth="3.5" />
        </svg>
        <span style={{ fontSize: 12, fontWeight: 'bold', color: '#CBD5E1' }}>
          {regime === 'Undamped' ? 'Conservation of Mechanical Energy' : regime === 'Underdamped' ? 'Exponential Envelope Decay' : 'Fastest Non-Oscillatory Return'}
        </span>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_25",
        slug: "d2c_25_svg_solar_inverter_flow",
        title: "SVG Home Solar & Grid Power Flow",
        width_dp: 420.0,
        height_dp: 350.0,
        density: 1.5,
        steps: "capture initial.png\ntap 210 84\ncapture step_1.png\ntap 342 84\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function SvgSolarInverterFlow() {
  const [scene, setScene] = useState('Peak Sun');
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 420, height: 350, padding: 18, gap: 12, backgroundColor: '#090D16' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 384, height: 30 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#F8FAFC' }}>MICROGRID INVERTER</span>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: scene === 'Backup' ? '#F59E0B' : '#34D399' }}>
          {scene === 'Peak Sun' ? 'EXPORTING 4.2 kW' : scene === 'Evening' ? 'BATTERY DISCHARGE' : 'ISLANDED BACKUP'}
        </span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 384, height: 48, gap: 12 }}>
        <div onClick={() => setScene('Peak Sun')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: scene === 'Peak Sun' ? '#059669' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>Peak Sun</span>
        </div>
        <div onClick={() => setScene('Evening')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: scene === 'Evening' ? '#2563EB' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>Evening</span>
        </div>
        <div onClick={() => setScene('Backup')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 120, height: 48, backgroundColor: scene === 'Backup' ? '#D97706' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>Backup</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', width: 384, height: 212, padding: 14, backgroundColor: '#111827', borderRadius: 14 }}>
        <svg width="356" height="118" viewBox="0 0 356 118">
          <line x1="60" y1="59" x2="178" y2="59" stroke={scene === 'Peak Sun' ? '#FBBF24' : '#334155'} strokeWidth="4" />
          <line x1="178" y1="59" x2="296" y2="30" stroke="#38BDF8" strokeWidth="4" />
          <line x1="178" y1="59" x2="296" y2="88" stroke="#10B981" strokeWidth="4" />
          <circle cx="60" cy="59" r="22" fill="#F59E0B" />
          <circle cx="178" cy="59" r="24" fill="#1E293B" stroke="#94A3B8" strokeWidth="3" />
          <circle cx="296" cy="30" r="18" fill="#0284C7" />
          <circle cx="296" cy="88" r="18" fill="#059669" />
        </svg>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 356 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FBBF24' }}>PV: {scene === 'Peak Sun' ? '8.6 kW' : scene === 'Evening' ? '0.2 kW' : '3.4 kW'}</span>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#38BDF8' }}>HOME: {scene === 'Peak Sun' ? '2.1 kW' : scene === 'Evening' ? '3.8 kW' : '1.9 kW'}</span>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#34D399' }}>BATT: {scene === 'Peak Sun' ? '94%' : scene === 'Evening' ? '68%' : '82%'}</span>
        </div>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_26",
        slug: "d2c_26_checkout_promo_stepper",
        title: "Multi-Step Cart Quantity & Promo Card",
        width_dp: 400.0,
        height_dp: 360.0,
        density: 1.5,
        steps: "capture initial.png\ntap 356 92\ntap 106 160\ncapture step_1.png\ntap 294 160\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function CheckoutPromoStepper() {
  const [qty, setQty] = useState(1);
  const [promo, setPromo] = useState(false);
  const [express, setExpress] = useState(false);
  const subtotal = qty * 150;
  const discount = promo ? Math.round(subtotal * 0.2) : 0;
  const ship = express ? 20 : 0;
  const total = subtotal - discount + ship;
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 400, height: 360, padding: 18, gap: 12, backgroundColor: '#0F172A' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 30 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#F8FAFC' }}>ORDER SUMMARY</span>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: '#38BDF8' }}>{qty} ITEM(S)</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 64, paddingLeft: 14, paddingRight: 8, backgroundColor: '#1E293B', borderRadius: 12 }}>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
          <span style={{ fontSize: 15, fontWeight: 'bold', color: '#FFFFFF' }}>Studio Monitor Pair</span>
          <span style={{ fontSize: 12, color: '#94A3B8' }}>$150 each • In Stock</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 8 }}>
          <div onClick={() => setQty(qty > 1 ? qty - 1 : 1)} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 48, height: 48, backgroundColor: '#334155', borderRadius: 8 }}>
            <span style={{ fontSize: 18, fontWeight: 'bold', color: '#FFFFFF' }}>-</span>
          </div>
          <span style={{ fontSize: 16, fontWeight: 'bold', color: '#F8FAFC' }}>{qty}</span>
          <div onClick={() => setQty(qty + 1)} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 48, height: 48, backgroundColor: '#2563EB', borderRadius: 8 }}>
            <span style={{ fontSize: 18, fontWeight: 'bold', color: '#FFFFFF' }}>+</span>
          </div>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 364, height: 48, gap: 12 }}>
        <div onClick={() => setPromo(!promo)} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 176, height: 48, backgroundColor: promo ? '#059669' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>SAVE20 (-20%)</span>
        </div>
        <div onClick={() => setExpress(!express)} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 176, height: 48, backgroundColor: express ? '#7C3AED' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>Express +$20</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', width: 364, height: 146, padding: 14, backgroundColor: '#111827', borderRadius: 12 }}>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between' }}>
          <span style={{ fontSize: 13, color: '#94A3B8' }}>Subtotal</span>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#E2E8F0' }}>${subtotal}</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between' }}>
          <span style={{ fontSize: 13, color: '#94A3B8' }}>Promo & Shipping</span>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: promo ? '#34D399' : '#CBD5E1' }}>-${discount} / +${ship}</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' }}>
          <span style={{ fontSize: 16, fontWeight: 'bold', color: '#F8FAFC' }}>TOTAL DUE</span>
          <span style={{ fontSize: 24, fontWeight: 'bold', color: '#34D399' }}>${total}</span>
        </div>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_27",
        slug: "d2c_27_thermostat_zone_matrix",
        title: "Multi-Zone HVAC Schedule Matrix",
        width_dp: 400.0,
        height_dp: 360.0,
        density: 1.5,
        steps: "capture initial.png\ntap 200 84\ntap 200 300\ncapture step_1.png\ntap 325 84\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function ThermostatZoneMatrix() {
  const [zone, setZone] = useState('Upstairs');
  const [eco, setEco] = useState(false);
  const baseTemp = zone === 'Upstairs' ? 71 : zone === 'Main' ? 69 : 67;
  const target = eco ? baseTemp + 3 : baseTemp;
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 400, height: 360, padding: 18, gap: 12, backgroundColor: '#090D16' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 30 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#F8FAFC' }}>HVAC ZONE MATRIX</span>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: eco ? '#34D399' : '#38BDF8' }}>
          {eco ? 'ECO LEAF ACTIVE' : 'COMFORT HOLD'}
        </span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 364, height: 48, gap: 11 }}>
        <div onClick={() => setZone('Upstairs')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: zone === 'Upstairs' ? '#2563EB' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Upstairs</span>
        </div>
        <div onClick={() => setZone('Main')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: zone === 'Main' ? '#2563EB' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Main</span>
        </div>
        <div onClick={() => setZone('Studio')} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: zone === 'Studio' ? '#2563EB' : '#1E293B', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>Studio</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 142, padding: 18, backgroundColor: '#1E293B', borderRadius: 14 }}>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#94A3B8' }}>ZONE TARGET ({zone})</span>
          <span style={{ fontSize: 38, fontWeight: 'bold', color: '#FFFFFF' }}>{target}°F</span>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'flex-end', gap: 8 }}>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#38BDF8' }}>Damper: {zone === 'Upstairs' ? '80%' : zone === 'Main' ? '100%' : '55%'}</span>
          <span style={{ fontSize: 13, color: '#CBD5E1' }}>Est: {eco ? '0.9 kWh/h' : '1.6 kWh/h'}</span>
        </div>
      </div>
      <div onClick={() => setEco(!eco)} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: 364, height: 52, backgroundColor: eco ? '#059669' : '#334155', borderRadius: 12 }}>
        <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>{eco ? 'Eco Leaf Enabled (+3°F Offset)' : 'Enable Eco Leaf (+3°F Save)'}</span>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_28",
        slug: "d2c_28_synth_step_matrix",
        title: "4x4 Sequencer & BPM Preset Matrix",
        width_dp: 400.0,
        height_dp: 360.0,
        density: 1.5,
        steps: "capture initial.png\ntap 200 84\ntap 153 148\ncapture step_1.png\ntap 325 84\ntap 247 148\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function SynthStepMatrix() {
  const [bpm, setBpm] = useState(90);
  const [pad2, setPad2] = useState(false);
  const [pad3, setPad3] = useState(false);
  const activeCount = 3 + (pad2 ? 1 : 0) + (pad3 ? 1 : 0);
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 400, height: 360, padding: 18, gap: 12, backgroundColor: '#09090B' }}>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 30 }}>
        <span style={{ fontSize: 17, fontWeight: 'bold', color: '#FAFAFA' }}>STEP SEQUENCER</span>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: '#EC4899' }}>{bpm} BPM • {activeCount} ACTIVE</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 364, height: 48, gap: 11 }}>
        <div onClick={() => setBpm(90)} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: bpm === 90 ? '#DB2777' : '#27272A', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>90 BPM</span>
        </div>
        <div onClick={() => setBpm(120)} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: bpm === 120 ? '#DB2777' : '#27272A', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>120 BPM</span>
        </div>
        <div onClick={() => setBpm(140)} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 114, height: 48, backgroundColor: bpm === 140 ? '#DB2777' : '#27272A', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>140 BPM</span>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', gap: 12, width: 364, height: 124 }}>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 364, height: 56 }}>
          <div style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 83, height: 56, backgroundColor: '#06B6D4', borderRadius: 10 }}>
            <span style={{ fontSize: 13, fontWeight: 'bold', color: '#09090B' }}>KICK 1</span>
          </div>
          <div onClick={() => setPad2(!pad2)} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 83, height: 56, backgroundColor: pad2 ? '#06B6D4' : '#27272A', borderRadius: 10 }}>
            <span style={{ fontSize: 13, fontWeight: 'bold', color: pad2 ? '#09090B' : '#E4E4E7' }}>KICK 2</span>
          </div>
          <div onClick={() => setPad3(!pad3)} style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 83, height: 56, backgroundColor: pad3 ? '#06B6D4' : '#27272A', borderRadius: 10 }}>
            <span style={{ fontSize: 13, fontWeight: 'bold', color: pad3 ? '#09090B' : '#E4E4E7' }}>KICK 3</span>
          </div>
          <div style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 83, height: 56, backgroundColor: '#27272A', borderRadius: 10 }}>
            <span style={{ fontSize: 13, fontWeight: 'bold', color: '#E4E4E7' }}>KICK 4</span>
          </div>
        </div>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', width: 364, height: 56 }}>
          <div style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 83, height: 56, backgroundColor: '#27272A', borderRadius: 10 }}>
            <span style={{ fontSize: 13, fontWeight: 'bold', color: '#E4E4E7' }}>HAT 1</span>
          </div>
          <div style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 83, height: 56, backgroundColor: '#A855F7', borderRadius: 10 }}>
            <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>HAT 2</span>
          </div>
          <div style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 83, height: 56, backgroundColor: '#27272A', borderRadius: 10 }}>
            <span style={{ fontSize: 13, fontWeight: 'bold', color: '#E4E4E7' }}>HAT 3</span>
          </div>
          <div style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', width: 83, height: 56, backgroundColor: '#A855F7', borderRadius: 10 }}>
            <span style={{ fontSize: 13, fontWeight: 'bold', color: '#FFFFFF' }}>HAT 4</span>
          </div>
        </div>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', width: 364, height: 56, paddingLeft: 16, paddingRight: 16, backgroundColor: '#18181B', borderRadius: 12 }}>
        <span style={{ fontSize: 13, color: '#A1A1AA' }}>SWING: 54% • 1/16 NOTE</span>
        <span style={{ fontSize: 14, fontWeight: 'bold', color: '#34D399' }}>LOOP READY</span>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_29",
        slug: "d2c_29_responsive_flight_cockpit",
        title: "Responsive Flight Telemetry Split-Card",
        width_dp: 360.0,
        height_dp: 380.0,
        density: 1.5,
        steps: "capture initial.png\nresize 680 240\ncapture step_1.png\ntap 520 185\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function ResponsiveFlightCockpit() {
  const { width } = useWindowDimensions();
  const [vnav, setVnav] = useState(false);
  const isWide = width >= 500;
  return (
    <div style={{ display: 'flex', flexDirection: isWide ? 'row' : 'column', width: isWide ? 680 : 360, height: isWide ? 240 : 380, padding: 20, gap: 16, backgroundColor: '#090D16' }}>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', width: isWide ? 290 : 320, height: isWide ? 200 : 154, padding: 16, backgroundColor: '#172554', borderRadius: 14 }}>
        <span style={{ fontSize: 12, fontWeight: 'bold', color: '#93C5FD' }}>PRIMARY FLIGHT DISPLAY</span>
        <span style={{ fontSize: 30, fontWeight: 'bold', color: '#FFFFFF' }}>FL 360 • M 0.84</span>
        <span style={{ fontSize: 13, color: '#DBEAFE' }}>HDG 284° • Wind 270/42kt</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', width: isWide ? 334 : 320, height: isWide ? 200 : 170, padding: 16, backgroundColor: '#1E293B', borderRadius: 14 }}>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' }}>
          <span style={{ fontSize: 18, fontWeight: 'bold', color: '#38BDF8' }}>{vnav ? 'AP1 • LNAV + VNAV' : 'AP1 • HDG HOLD'}</span>
          <span style={{ fontSize: 12, fontWeight: 'bold', color: '#34D399' }}>AUTOTHROTTLE</span>
        </div>
        <span style={{ fontSize: 13, color: '#CBD5E1' }}>Next Waypoint: KOA • ETA 02:14Z</span>
        <div onClick={() => setVnav(!vnav)} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: isWide ? 302 : 288, height: 48, backgroundColor: vnav ? '#059669' : '#2563EB', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>{vnav ? 'VNAV Path Coupled' : 'Engage LNAV / VNAV'}</span>
        </div>
      </div>
    </div>
  );
}
"##,
    },
    D2cSeedSpec {
        id: "d2c_30",
        slug: "d2c_30_responsive_analytics_split",
        title: "Responsive SaaS Revenue Split-Dashboard",
        width_dp: 360.0,
        height_dp: 400.0,
        density: 1.5,
        steps: "capture initial.png\nresize 680 260\ncapture step_1.png\ntap 520 198\ncapture holdout.png\n",
        has_interactive_states: true,
        tsx: r##"
import { useState } from 'react';

export default function ResponsiveAnalyticsSplit() {
  const { width } = useWindowDimensions();
  const [annual, setAnnual] = useState(false);
  const isWide = width >= 500;
  return (
    <div style={{ display: 'flex', flexDirection: isWide ? 'row' : 'column', width: isWide ? 680 : 360, height: isWide ? 260 : 400, padding: 20, gap: 16, backgroundColor: '#0F172A' }}>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', width: isWide ? 290 : 320, height: isWide ? 220 : 164, padding: 16, backgroundColor: '#1E293B', borderRadius: 14 }}>
        <span style={{ fontSize: 12, fontWeight: 'bold', color: '#A78BFA' }}>ENTERPRISE TELEMETRY</span>
        <span style={{ fontSize: 30, fontWeight: 'bold', color: '#F8FAFC' }}>{annual ? '$14.8M ARR' : '$1.24M MRR'}</span>
        <span style={{ fontSize: 13, fontWeight: 'bold', color: '#34D399' }}>Net Dollar Retention: 124%</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', width: isWide ? 334 : 320, height: isWide ? 220 : 180, padding: 16, backgroundColor: '#111827', borderRadius: 14 }}>
        <div style={{ display: 'flex', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' }}>
          <span style={{ fontSize: 15, fontWeight: 'bold', color: '#E2E8F0' }}>Enterprise Cohort</span>
          <span style={{ fontSize: 13, fontWeight: 'bold', color: '#38BDF8' }}>{annual ? 'ANNUAL RUN-RATE' : 'MONTHLY VIEW'}</span>
        </div>
        <span style={{ fontSize: 13, color: '#94A3B8' }}>Gross Margin: 84.2% • Churn: 0.6%</span>
        <div onClick={() => setAnnual(!annual)} style={{ display: 'flex', flexDirection: 'row', justifyContent: 'center', alignItems: 'center', width: isWide ? 302 : 288, height: 48, backgroundColor: annual ? '#7C3AED' : '#2563EB', borderRadius: 10 }}>
          <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FFFFFF' }}>{annual ? 'Showing Annual ARR' : 'Switch to Annual ARR'}</span>
        </div>
      </div>
    </div>
  );
}
"##,
    },
];

fn compile_tsx_to_pb(tsx: &str, virtual_name: &str) -> Result<Vec<u8>, String> {
    let path = PathBuf::from(virtual_name);
    let mut files = HashMap::new();
    files.insert(path.clone(), tsx.to_string());
    let resolver = MemoryFileResolver::new(files);
    let opts = CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: true,
        trust: Trust::Trusted,
        resolve_dir: None,
        initial_state: None,
        component_libraries: &[],
    };
    let mut sink = DiagnosticSink::new();
    let res = compile_screen(Source::File { path: &path }, &resolver, &opts, &mut sink)
        .map_err(|e| format!("{e}\n{}", sink.to_text()))?;
    Ok(res.bytes)
}

pub fn seed_all_d2c_tasks(base_dir: &Path) -> Result<usize, String> {
    std::fs::create_dir_all(base_dir)
        .map_err(|e| format!("Failed to create '{}': {e}", base_dir.display()))?;

    for spec in SPECS {
        let task_dir = base_dir.join(spec.slug);
        let mocks_dir = task_dir.join("mocks");
        let inspect_dir = task_dir.join("inspect");
        std::fs::create_dir_all(&mocks_dir)
            .map_err(|e| format!("Failed to create '{}': {e}", mocks_dir.display()))?;
        std::fs::create_dir_all(&inspect_dir)
            .map_err(|e| format!("Failed to create '{}': {e}", inspect_dir.display()))?;

        let steps_path = task_dir.join("steps.txt");
        std::fs::write(&steps_path, spec.steps)
            .map_err(|e| format!("Failed to write '{}': {e}", steps_path.display()))?;

        let pb_bytes = compile_tsx_to_pb(spec.tsx, &format!("{}.tsx", spec.slug))?;
        let render_opts = RenderOptions {
            width_dp: spec.width_dp,
            height_dp: spec.height_dp,
            density: spec.density,
            font_scale: 1.0,
            is_rtl: false,
            dark: false,
            background_argb: Some(0xFFFF_FFFF),
            assets_dir: None,
            initial_state_json: None,
            ..RenderOptions::default()
        };
        let mut session = RenderSession::from_pb_bytes(&pb_bytes, render_opts)?;
        session.run_steps_script(spec.steps, &mocks_dir, None, None)?;

        let initial_png = mocks_dir.join("initial.png");
        let step1_png = mocks_dir.join("step_1.png");
        let mut inputs = InspectInputs { frame: initial_png.clone(), ..InspectInputs::default() };
        if spec.has_interactive_states && step1_png.exists() {
            if spec.steps.contains("\nresize ") {
                inputs.frames.push(("wide".to_string(), step1_png));
            } else {
                inputs.states.push(("step_1".to_string(), step1_png));
            }
        }
        let inspect_opts = InspectOptions {
            scale: Some(spec.density),
            font_family: "roboto".to_string(),
            svg: Some(Arc::new(aether_render_lib::rasterize_svg_asset)),
            time_budget_ms: 2500,
        };
        let inspection = inspect(&inputs, &inspect_opts)?;
        let calibration_md = emit_markdown::to_markdown(&inspection.ir, 1600);
        std::fs::write(inspect_dir.join("CALIBRATION.md"), &calibration_md)
            .map_err(|e| format!("Failed to write CALIBRATION.md: {e}"))?;

        let spec_md = format!(
            "# {} (`{}`)\n\n- **Viewport**: `{}x{}dp` at `{}x` density\n- **Interactive Steps**:\n```text\n{}```\n\n{}\n",
            spec.title,
            spec.id,
            spec.width_dp as u32,
            spec.height_dp as u32,
            spec.density,
            spec.steps,
            calibration_md
        );
        std::fs::write(inspect_dir.join("SPEC.md"), spec_md)
            .map_err(|e| format!("Failed to write SPEC.md: {e}"))?;

        let states_vec: Vec<_> = inspection
            .states
            .iter()
            .map(|s| (s.file_name.clone(), s.rgba.clone(), s.matched.clone(), s.changes.clone()))
            .collect();
        emit_overlay::write_overlays(
            &inspect_dir,
            &inspection.ir.frame.name,
            &inspection.frame.rgba,
            &inspection.ir,
            &states_vec,
        )?;
    }

    Ok(SPECS.len())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out_dir = args
        .get(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("evals/tasks/design_to_code"));
    match seed_all_d2c_tasks(&out_dir) {
        Ok(count) => {
            println!(
                "[seed_d2c_mocks] Generated {count} Design-to-Code mock bundles in {}",
                out_dir.display()
            );
        }
        Err(err) => {
            eprintln!("[seed_d2c_mocks Error] {err}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_all_30_d2c_mock_bundles_in_temp_dir() {
        let dir = std::env::temp_dir().join(format!("aether_seed_d2c_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let count = seed_all_d2c_tasks(&dir).expect("seed_all_d2c_tasks succeeded");
        assert_eq!(count, 30);
        for spec in SPECS {
            let task_dir = dir.join(spec.slug);
            assert!(
                task_dir.join("mocks/initial.png").exists(),
                "missing initial.png for {}",
                spec.slug
            );
            assert!(
                task_dir.join("inspect/CALIBRATION.md").exists(),
                "missing CALIBRATION.md for {}",
                spec.slug
            );
            assert!(task_dir.join("inspect/SPEC.md").exists(), "missing SPEC.md for {}", spec.slug);
            if spec.has_interactive_states {
                assert!(
                    task_dir.join("mocks/step_1.png").exists(),
                    "missing step_1.png for {}",
                    spec.slug
                );
                assert!(
                    task_dir.join("mocks/holdout.png").exists(),
                    "missing holdout.png for {}",
                    spec.slug
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
