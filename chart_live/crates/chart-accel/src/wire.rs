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

//! Byte-level entry points of the d3-live kernels, shared by every host.
//!
//! A host binds each kernel as a JS global named [`DELAUNAY_GLOBAL`], ... that
//! takes typed arrays and numbers and returns a `Uint8Array`; `d3-live`'s
//! `accel.ts` encodes the inputs and decodes the outputs. The standalone
//! `d3-live` crate binds these functions directly; native apps load them as a
//! C ABI v1 kernel extension (`d3-kernels`), whose signatures use the grammar
//! `b` = typed array bytes, `f` = number, `u8` = `Uint8Array` result.
//!
//! All numbers are native-endian, matching JS typed arrays on the same
//! machine. Outputs:
//!
//! * Delaunay: `[triangle_count: u32][hull_count: u32][triangles: u32 ...][hull: u32 ...]`.
//! * Contours: an `f64` stream `band_count, (value, polygon_count, (ring_count,
//!   (point_count, (x, y)*)*)*)*`.
//! * Force: an `f64` stream `alpha, random_state, (x, y, vx, vy)*` (see [`force_wire`]).

use crate::force::{self, Force, Lcg, Link, Nodes, Simulation};
use crate::{contours, delaunay, MAX_CONTOUR_CELLS, MAX_KERNEL_POINTS};

/// JS global name and C ABI signature of the Delaunay kernel.
pub const DELAUNAY_GLOBAL: &str = "__d3_live_delaunay__";
/// C ABI v1 signature of [`delaunay_wire`].
pub const DELAUNAY_SIGNATURE: &str = "(b)->u8";
/// JS global name of the contours kernel.
pub const CONTOURS_GLOBAL: &str = "__d3_live_contours__";
/// C ABI v1 signature of [`contours_wire`].
pub const CONTOURS_SIGNATURE: &str = "(b,f,f,b)->u8";
/// JS global name of the force simulation kernel.
pub const FORCE_GLOBAL: &str = "__d3_live_force__";
/// C ABI v1 signature of [`force_wire`].
pub const FORCE_SIGNATURE: &str = "(b,b)->u8";
/// Version of [`force_wire`]'s configuration layout.
pub const FORCE_WIRE_VERSION: f64 = 1.0;
/// Values per node in [`force_wire`]'s node array.
pub const FORCE_NODE_STRIDE: usize = 6;
/// Most thresholds one contours call accepts.
pub const MAX_CONTOUR_THRESHOLDS: usize = 1024;

/// Why a kernel call failed. Hosts surface both as JS errors; `d3-live` then
/// runs upstream D3 instead.
#[derive(Debug, Clone, PartialEq)]
pub enum WireError {
    /// Malformed or non-finite input.
    InvalidArgument(String),
    /// Input over a size limit.
    TooLarge(String),
}

impl WireError {
    /// The C ABI v1 status code (`1` invalid argument, `2` over quota).
    pub fn status(&self) -> u32 {
        match self {
            WireError::InvalidArgument(_) => 1,
            WireError::TooLarge(_) => 2,
        }
    }

    /// The error message.
    pub fn message(&self) -> &str {
        match self {
            WireError::InvalidArgument(m) | WireError::TooLarge(m) => m,
        }
    }
}

impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

/// Reads native-endian `f64`s, at most `max` of them.
pub fn read_f64s(bytes: &[u8], max: usize, what: &str) -> Result<Vec<f64>, WireError> {
    if bytes.len() % 8 != 0 {
        return Err(WireError::InvalidArgument(format!("{what}: not a Float64Array")));
    }
    if bytes.len() / 8 > max {
        return Err(WireError::TooLarge(format!("{what}: more than {max} values")));
    }
    Ok(bytes
        .chunks_exact(8)
        .map(|c| f64::from_ne_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]))
        .collect())
}

fn dimension(v: f64, what: &str) -> Result<usize, WireError> {
    if !(v.is_finite() && v >= 0.0 && v.fract() == 0.0) {
        return Err(WireError::InvalidArgument(format!("{what} must be a non-negative integer")));
    }
    if v > MAX_CONTOUR_CELLS as f64 {
        return Err(WireError::TooLarge(format!("{what} is over {MAX_CONTOUR_CELLS}")));
    }
    Ok(v as usize)
}

/// Delaunay triangulation of `coords` (`Float64Array` bytes of `x0, y0, x1, y1, ...`).
pub fn delaunay_wire(coords: &[u8]) -> Result<Vec<u8>, WireError> {
    let coords = read_f64s(coords, MAX_KERNEL_POINTS * 2, "delaunay coordinates")?;
    let res = delaunay(&coords).map_err(WireError::InvalidArgument)?;
    let mut out = Vec::with_capacity(8 + 4 * (res.triangles.len() + res.hull.len()));
    for n in [res.triangles.len(), res.hull.len()] {
        let n = u32::try_from(n)
            .map_err(|_| WireError::TooLarge("delaunay: too many triangles".to_string()))?;
        out.extend_from_slice(&n.to_ne_bytes());
    }
    for v in res.triangles.iter().chain(&res.hull) {
        out.extend_from_slice(&v.to_ne_bytes());
    }
    Ok(out)
}

/// `d3.contours()` bands of a `width × height` grid (`Float64Array` bytes, row-major) at each
/// threshold (`Float64Array` bytes).
pub fn contours_wire(
    values: &[u8],
    width: f64,
    height: f64,
    thresholds: &[u8],
) -> Result<Vec<u8>, WireError> {
    let width = dimension(width, "contours width")?;
    let height = dimension(height, "contours height")?;
    let values = read_f64s(values, MAX_CONTOUR_CELLS, "contours values")?;
    let thresholds = read_f64s(thresholds, MAX_CONTOUR_THRESHOLDS, "contours thresholds")?;
    let bands = contours(&values, width, height, &thresholds).map_err(|e| {
        if e.contains("exceeds") || e.contains("overflow") {
            WireError::TooLarge(e)
        } else {
            WireError::InvalidArgument(e)
        }
    })?;
    let mut out = Vec::new();
    let mut push = |v: f64| out.extend_from_slice(&v.to_ne_bytes());
    push(bands.len() as f64);
    for band in &bands {
        push(band.value);
        push(band.coordinates.len() as f64);
        for polygon in &band.coordinates {
            push(polygon.len() as f64);
            for ring in polygon {
                push(ring.len() as f64);
                for pt in ring {
                    push(pt[0]);
                    push(pt[1]);
                }
            }
        }
    }
    Ok(out)
}

/// Reads a [`force_wire`] configuration stream.
struct Reader<'a> {
    values: &'a [f64],
    at: usize,
}

impl Reader<'_> {
    fn next(&mut self) -> Result<f64, WireError> {
        let v = self.values.get(self.at).copied();
        self.at += 1;
        v.ok_or_else(|| WireError::InvalidArgument("force config: truncated".to_string()))
    }

    fn take(&mut self, n: usize) -> Result<Vec<f64>, WireError> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.values.len());
        let end = end.ok_or_else(|| WireError::InvalidArgument("force config: truncated".to_string()))?;
        let out = self.values[self.at..end].to_vec();
        self.at = end;
        Ok(out)
    }

    fn index(&mut self, n: usize) -> Result<usize, WireError> {
        let v = self.next()?;
        if v.fract() == 0.0 && v >= 0.0 && v < n as f64 {
            Ok(v as usize)
        } else {
            Err(WireError::InvalidArgument("force config: bad node index".to_string()))
        }
    }

    fn count(&mut self, max: usize) -> Result<usize, WireError> {
        let v = self.next()?;
        if !(v.fract() == 0.0 && v >= 0.0) {
            return Err(WireError::InvalidArgument("force config: bad count".to_string()));
        }
        if v > max as f64 {
            return Err(WireError::TooLarge(format!("force config: more than {max}")));
        }
        Ok(v as usize)
    }
}

/// Runs `simulation.tick(ticks)` exactly as `d3-force` would ([`force::tick`]).
///
/// `nodes`: `Float64Array` bytes of `x, y, vx, vy, fx, fy` per node (`fx` / `fy` NaN = `null`).
/// `config`: `Float64Array` bytes of `version (1), ticks, alpha, alphaTarget, alphaDecay,
/// velocityDecay (D3's internal value, 1 - the public one), random state, force count`, then per
/// force (in the simulation's order) a kind and its cached values:
///
/// * `1` center: `x, y, strength`
/// * `2` many-body: `theta², distanceMin², distanceMax², strength × n`
/// * `3` link: `iterations, m, (source, target, strength, distance, bias) × m`
/// * `4` collide: `iterations, strength, radius × n`
/// * `5` x / `6` y: `target × n, strength × n`
/// * `7` radial: `x, y, radius × n, strength × n`
pub fn force_wire(nodes: &[u8], config: &[u8]) -> Result<Vec<u8>, WireError> {
    let raw = read_f64s(nodes, force::MAX_FORCE_NODES * FORCE_NODE_STRIDE, "force nodes")?;
    if raw.len() % FORCE_NODE_STRIDE != 0 {
        return Err(WireError::InvalidArgument("force nodes: bad length".to_string()));
    }
    let n = raw.len() / FORCE_NODE_STRIDE;
    let optional = |v: f64| if v.is_nan() { None } else { Some(v) };
    let mut state = Nodes::default();
    for node in raw.chunks_exact(FORCE_NODE_STRIDE) {
        state.x.push(node[0]);
        state.y.push(node[1]);
        state.vx.push(node[2]);
        state.vy.push(node[3]);
        state.fx.push(optional(node[4]));
        state.fy.push(optional(node[5]));
    }
    let max_config = 16 + force::MAX_FORCES * (8 + 2 * force::MAX_FORCE_NODES)
        + 5 * force::MAX_FORCE_LINKS;
    let values = read_f64s(config, max_config, "force config")?;
    let mut r = Reader { values: &values, at: 0 };
    if r.next()? != FORCE_WIRE_VERSION {
        return Err(WireError::InvalidArgument("force config: unknown version".to_string()));
    }
    let ticks = r.count(force::MAX_FORCE_TICKS as usize)? as u32;
    let (alpha, alpha_target, alpha_decay, velocity_decay) = (r.next()?, r.next()?, r.next()?, r.next()?);
    let state_raw = r.next()?;
    if !(state_raw.fract() == 0.0 && (0.0..4_294_967_296.0).contains(&state_raw)) {
        return Err(WireError::InvalidArgument("force config: bad random state".to_string()));
    }
    let force_count = r.count(force::MAX_FORCES)?;
    let mut forces = Vec::with_capacity(force_count);
    for _ in 0..force_count {
        let kind = r.next()?;
        forces.push(match kind as i64 {
            _ if kind.fract() != 0.0 => {
                return Err(WireError::InvalidArgument("force config: bad force kind".to_string()))
            }
            1 => Force::Center { x: r.next()?, y: r.next()?, strength: r.next()? },
            2 => Force::ManyBody {
                theta2: r.next()?,
                distance_min2: r.next()?,
                distance_max2: r.next()?,
                strengths: r.take(n)?,
            },
            3 => {
                let iterations = r.next()?;
                let m = r.count(force::MAX_FORCE_LINKS)?;
                let mut links = Vec::with_capacity(m);
                for _ in 0..m {
                    links.push(Link {
                        source: r.index(n)?,
                        target: r.index(n)?,
                        strength: r.next()?,
                        distance: r.next()?,
                        bias: r.next()?,
                    });
                }
                Force::Link { iterations, links }
            }
            4 => Force::Collide { iterations: r.next()?, strength: r.next()?, radii: r.take(n)? },
            5 => Force::X { targets: r.take(n)?, strengths: r.take(n)? },
            6 => Force::Y { targets: r.take(n)?, strengths: r.take(n)? },
            7 => Force::Radial { x: r.next()?, y: r.next()?, radii: r.take(n)?, strengths: r.take(n)? },
            _ => {
                return Err(WireError::InvalidArgument("force config: unknown force kind".to_string()))
            }
        });
    }
    if r.at != values.len() {
        return Err(WireError::InvalidArgument("force config: trailing values".to_string()));
    }
    let mut sim = Simulation {
        alpha,
        alpha_target,
        alpha_decay,
        velocity_decay,
        random: Lcg { state: state_raw as u64 },
        forces,
    };
    force::tick(&mut state, &mut sim, ticks).map_err(|e| WireError::InvalidArgument(e.0))?;
    let mut out = Vec::with_capacity(8 * (2 + 4 * n));
    let mut push = |v: f64| out.extend_from_slice(&v.to_ne_bytes());
    push(sim.alpha);
    push(sim.random.state as f64);
    for i in 0..n {
        push(state.x[i]);
        push(state.y[i]);
        push(state.vx[i]);
        push(state.vy[i]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f64_bytes(v: &[f64]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_ne_bytes()).collect()
    }

    fn u32_at(b: &[u8], i: usize) -> u32 {
        u32::from_ne_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]])
    }

    #[test]
    fn delaunay_wire_matches_delaunay() {
        let coords = [0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0, 5.0, 4.0];
        let expected = delaunay(&coords).unwrap();
        let out = delaunay_wire(&f64_bytes(&coords)).unwrap();
        let (nt, nh) = (u32_at(&out, 0) as usize, u32_at(&out, 1) as usize);
        assert_eq!(out.len(), 8 + 4 * (nt + nh));
        let tris: Vec<u32> = (0..nt).map(|i| u32_at(&out, 2 + i)).collect();
        let hull: Vec<u32> = (0..nh).map(|i| u32_at(&out, 2 + nt + i)).collect();
        assert_eq!(tris, expected.triangles);
        assert_eq!(hull, expected.hull);
    }

    #[test]
    fn contours_wire_encodes_every_band() {
        let grid = [0.0, 0.0, 0.0, 0.0, 5.0, 0.0, 0.0, 0.0, 0.0];
        let expected = contours(&grid, 3, 3, &[1.0, 9.0]).unwrap();
        let out = read_f64s(
            &contours_wire(&f64_bytes(&grid), 3.0, 3.0, &f64_bytes(&[1.0, 9.0])).unwrap(),
            usize::MAX,
            "out",
        )
        .unwrap();
        let mut at = 0;
        let mut next = || {
            at += 1;
            out[at - 1]
        };
        assert_eq!(next() as usize, expected.len());
        for band in &expected {
            assert_eq!(next(), band.value);
            assert_eq!(next() as usize, band.coordinates.len());
            for polygon in &band.coordinates {
                assert_eq!(next() as usize, polygon.len());
                for ring in polygon {
                    assert_eq!(next() as usize, ring.len());
                    for pt in ring {
                        assert_eq!([next(), next()], *pt);
                    }
                }
            }
        }
        assert_eq!(at, out.len());
    }

    #[test]
    fn rejects_malformed_and_oversized_inputs() {
        assert_eq!(delaunay_wire(&[0; 7]).unwrap_err().status(), 1);
        assert_eq!(contours_wire(&[], 1.5, 1.0, &[]).unwrap_err().status(), 1);
        assert_eq!(contours_wire(&[], f64::NAN, 1.0, &[]).unwrap_err().status(), 1);
        let too_many = f64_bytes(&vec![0.0; MAX_CONTOUR_THRESHOLDS + 1]);
        assert_eq!(contours_wire(&[], 0.0, 0.0, &too_many).unwrap_err().status(), 2);
    }

    fn bits_bytes(bits: &[u64]) -> Vec<u8> {
        bits.iter().flat_map(|b| f64::from_bits(*b).to_ne_bytes()).collect()
    }

    fn assert_bits_eq(name: &str, got: &[f64], expected: &[f64]) {
        assert_eq!(got.len(), expected.len(), "{name}");
        for (k, (a, b)) in got.iter().zip(expected).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "{name}: value {k}: {a} != {b}");
        }
    }

    #[test]
    fn force_wire_matches_real_d3_bit_for_bit() {
        for g in crate::force_goldens::FORCE_GOLDENS {
            let out = force_wire(&bits_bytes(g.nodes), &bits_bytes(g.config))
                .unwrap_or_else(|e| panic!("{}: {e}", g.name));
            let got = read_f64s(&out, usize::MAX, "out").unwrap();
            let expected: Vec<f64> = g.expected.iter().map(|b| f64::from_bits(*b)).collect();
            assert_bits_eq(g.name, &got, &expected);
        }
    }

    #[test]
    fn force_wire_split_calls_match_one_call() {
        for g in crate::force_goldens::FORCE_GOLDENS {
            let nodes: Vec<f64> = g.nodes.iter().map(|b| f64::from_bits(*b)).collect();
            let mut config: Vec<f64> = g.config.iter().map(|b| f64::from_bits(*b)).collect();
            let ticks = config[1];
            let first = (ticks / 3.0).floor();
            config[1] = first;
            let out = read_f64s(
                &force_wire(&f64_bytes(&nodes), &f64_bytes(&config)).unwrap(),
                usize::MAX,
                "out",
            )
            .unwrap();
            // Carry alpha, the random state and node state into the second call.
            config[1] = ticks - first;
            config[2] = out[0];
            config[6] = out[1];
            let mut next = nodes.clone();
            for (i, node) in next.chunks_exact_mut(FORCE_NODE_STRIDE).enumerate() {
                node[..4].copy_from_slice(&out[2 + 4 * i..6 + 4 * i]);
            }
            let got = read_f64s(
                &force_wire(&f64_bytes(&next), &f64_bytes(&config)).unwrap(),
                usize::MAX,
                "out",
            )
            .unwrap();
            let expected: Vec<f64> = g.expected.iter().map(|b| f64::from_bits(*b)).collect();
            assert_bits_eq(g.name, &got, &expected);
        }
    }

    #[test]
    fn force_wire_rejects_malformed_configs() {
        let nodes = f64_bytes(&[0.0, 0.0, 0.0, 0.0, f64::NAN, f64::NAN]);
        let ok = [1.0, 1.0, 1.0, 0.0, 0.02, 0.6, 1.0, 0.0];
        assert!(force_wire(&nodes, &f64_bytes(&ok)).is_ok());
        let mut bad_version = ok;
        bad_version[0] = 2.0;
        assert_eq!(force_wire(&nodes, &f64_bytes(&bad_version)).unwrap_err().status(), 1);
        let mut bad_state = ok;
        bad_state[6] = 4_294_967_296.0;
        assert_eq!(force_wire(&nodes, &f64_bytes(&bad_state)).unwrap_err().status(), 1);
        let mut too_many_ticks = ok;
        too_many_ticks[1] = 1e9;
        assert_eq!(force_wire(&nodes, &f64_bytes(&too_many_ticks)).unwrap_err().status(), 2);
        // A link to a missing node, a short per-node array, trailing values.
        let link = [&ok[..7], &[1.0, 3.0, 1.0, 1.0, 0.0, 5.0, 1.0, 30.0, 0.5]].concat();
        assert_eq!(force_wire(&nodes, &f64_bytes(&link)).unwrap_err().status(), 1);
        let short = [&ok[..7], &[1.0, 2.0, 0.81, 1.0, f64::INFINITY]].concat();
        assert_eq!(force_wire(&nodes, &f64_bytes(&short)).unwrap_err().status(), 1);
        let trailing = [&ok[..], &[0.0]].concat();
        assert_eq!(force_wire(&nodes, &f64_bytes(&trailing)).unwrap_err().status(), 1);
    }
}
