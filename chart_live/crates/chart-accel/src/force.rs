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

//! A bit-exact port of `d3-force` v3 simulation ticks (`simulation.tick(n)`)
//! and the `d3-quadtree` v3 operations they use.
//!
//! Every force runs the same floating-point operations in the same order as
//! upstream, including Barnes–Hut traversal order, coincident-point chains,
//! and every `jiggle` draw from the simulation's linear congruential random
//! source, so positions, velocities, `alpha` and the random state come out
//! identical to running D3 itself. Accessors are not evaluated here: like
//! D3, the caller passes the per-node and per-link values D3 cached when the
//! force was initialized.

/// Most nodes one simulation may hold.
pub const MAX_FORCE_NODES: usize = 100_000;
/// Most links one link force may hold.
pub const MAX_FORCE_LINKS: usize = 400_000;
/// Most ticks one call may advance.
pub const MAX_FORCE_TICKS: u32 = 10_000;
/// Most iterations of one link or collision force per tick.
pub const MAX_FORCE_ITERATIONS: f64 = 64.0;
/// Most forces one simulation may hold.
pub const MAX_FORCES: usize = 64;

/// `d3-force`'s `lcg.js`: `s = (1664525 * s + 1013904223) % 2^32`, returning `s / 2^32`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lcg {
    /// The generator state, in `[0, 2^32)` (D3 starts at 1).
    pub state: u64,
}

impl Lcg {
    /// The next value in `[0, 1)`.
    pub fn next_f64(&mut self) -> f64 {
        // Exact in doubles in JS (the product stays below 2^53), so integer math matches.
        self.state = (1_664_525 * self.state + 1_013_904_223) % 4_294_967_296;
        self.state as f64 / 4_294_967_296.0
    }

    /// `jiggle(random)`: `(random() - 0.5) * 1e-6`.
    fn jiggle(&mut self) -> f64 {
        (self.next_f64() - 0.5) * 1e-6
    }
}

/// Node state; `fx` / `fy` are `None` where D3's are `null` or `undefined`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Nodes {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub vx: Vec<f64>,
    pub vy: Vec<f64>,
    pub fx: Vec<Option<f64>>,
    pub fy: Vec<Option<f64>>,
}

impl Nodes {
    /// The number of nodes.
    pub fn len(&self) -> usize {
        self.x.len()
    }

    /// Whether there are no nodes.
    pub fn is_empty(&self) -> bool {
        self.x.is_empty()
    }
}

/// One resolved link of a link force, with the values D3 cached for it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Link {
    pub source: usize,
    pub target: usize,
    pub strength: f64,
    pub distance: f64,
    pub bias: f64,
}

/// A built-in force with the values D3 cached at its last initialization.
#[derive(Debug, Clone, PartialEq)]
pub enum Force {
    /// `d3.forceCenter(x, y).strength(strength)`.
    Center { x: f64, y: f64, strength: f64 },
    /// `d3.forceManyBody()`: squared `theta` / `distanceMin` / `distanceMax`, per-node strengths.
    ManyBody { theta2: f64, distance_min2: f64, distance_max2: f64, strengths: Vec<f64> },
    /// `d3.forceLink(links)`.
    Link { iterations: f64, links: Vec<Link> },
    /// `d3.forceCollide()`: per-node radii.
    Collide { iterations: f64, strength: f64, radii: Vec<f64> },
    /// `d3.forceX()`: per-node targets and strengths (strength 0 where the target is NaN).
    X { targets: Vec<f64>, strengths: Vec<f64> },
    /// `d3.forceY()`.
    Y { targets: Vec<f64>, strengths: Vec<f64> },
    /// `d3.forceRadial()`: per-node radii and strengths (strength 0 where the radius is NaN).
    Radial { x: f64, y: f64, radii: Vec<f64>, strengths: Vec<f64> },
}

/// The simulation parameters `tick` reads and updates.
#[derive(Debug, Clone, PartialEq)]
pub struct Simulation {
    pub alpha: f64,
    pub alpha_target: f64,
    pub alpha_decay: f64,
    /// D3's internal `velocityDecay`, i.e. `1 - simulation.velocityDecay()`.
    pub velocity_decay: f64,
    pub random: Lcg,
    /// Forces in insertion order (D3's `Map` iteration order).
    pub forces: Vec<Force>,
}

/// Why a simulation cannot run here (the caller then runs D3).
#[derive(Debug, Clone, PartialEq)]
pub struct ForceError(pub String);

impl std::fmt::Display for ForceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// `simulation.tick(iterations)`.
pub fn tick(nodes: &mut Nodes, sim: &mut Simulation, iterations: u32) -> Result<(), ForceError> {
    validate(nodes, sim)?;
    let n = nodes.len();
    for _ in 0..iterations {
        sim.alpha += (sim.alpha_target - sim.alpha) * sim.alpha_decay;
        let alpha = sim.alpha;
        for force in &sim.forces {
            match force {
                Force::Center { x, y, strength } => center(nodes, *x, *y, *strength),
                Force::ManyBody { theta2, distance_min2, distance_max2, strengths } => many_body(
                    nodes,
                    alpha,
                    *theta2,
                    *distance_min2,
                    *distance_max2,
                    strengths,
                    &mut sim.random,
                )?,
                Force::Link { iterations, links } => {
                    link(nodes, alpha, *iterations, links, &mut sim.random)
                }
                Force::Collide { iterations, strength, radii } => {
                    collide(nodes, *iterations, *strength, radii, &mut sim.random)?
                }
                Force::X { targets, strengths } => {
                    for i in 0..n {
                        nodes.vx[i] += (targets[i] - nodes.x[i]) * strengths[i] * alpha;
                    }
                }
                Force::Y { targets, strengths } => {
                    for i in 0..n {
                        nodes.vy[i] += (targets[i] - nodes.y[i]) * strengths[i] * alpha;
                    }
                }
                Force::Radial { x, y, radii, strengths } => {
                    radial(nodes, alpha, *x, *y, radii, strengths)
                }
            }
        }
        let vd = sim.velocity_decay;
        for i in 0..n {
            match nodes.fx[i] {
                None => {
                    nodes.vx[i] *= vd;
                    nodes.x[i] += nodes.vx[i];
                }
                Some(fx) => {
                    nodes.x[i] = fx;
                    nodes.vx[i] = 0.0;
                }
            }
            match nodes.fy[i] {
                None => {
                    nodes.vy[i] *= vd;
                    nodes.y[i] += nodes.vy[i];
                }
                Some(fy) => {
                    nodes.y[i] = fy;
                    nodes.vy[i] = 0.0;
                }
            }
        }
    }
    Ok(())
}

fn validate(nodes: &Nodes, sim: &Simulation) -> Result<(), ForceError> {
    let n = nodes.len();
    let err = |m: &str| Err(ForceError(m.to_string()));
    if n > MAX_FORCE_NODES {
        return err("too many nodes");
    }
    if [nodes.y.len(), nodes.vx.len(), nodes.vy.len(), nodes.fx.len(), nodes.fy.len()]
        .iter()
        .any(|&l| l != n)
    {
        return err("node arrays differ in length");
    }
    if sim.random.state >= 4_294_967_296 {
        return err("random state out of range");
    }
    if sim.forces.len() > MAX_FORCES {
        return err("too many forces");
    }
    for force in &sim.forces {
        let per_node_ok = match force {
            Force::Center { .. } => true,
            Force::ManyBody { strengths, .. } => strengths.len() == n,
            Force::Link { iterations, links } => {
                if links.len() > MAX_FORCE_LINKS || !(*iterations <= MAX_FORCE_ITERATIONS) {
                    return err("link force too large");
                }
                links.iter().all(|l| l.source < n && l.target < n)
            }
            Force::Collide { iterations, radii, .. } => {
                if !(*iterations <= MAX_FORCE_ITERATIONS) {
                    return err("collision force too large");
                }
                radii.len() == n
            }
            Force::X { targets, strengths } | Force::Y { targets, strengths } => {
                targets.len() == n && strengths.len() == n
            }
            Force::Radial { radii, strengths, .. } => radii.len() == n && strengths.len() == n,
        };
        if !per_node_ok {
            return err("force arrays do not match the nodes");
        }
    }
    Ok(())
}

fn center(nodes: &mut Nodes, x: f64, y: f64, strength: f64) {
    let n = nodes.len();
    let (mut sx, mut sy) = (0.0, 0.0);
    for i in 0..n {
        sx += nodes.x[i];
        sy += nodes.y[i];
    }
    let sx = (sx / n as f64 - x) * strength;
    let sy = (sy / n as f64 - y) * strength;
    for i in 0..n {
        nodes.x[i] -= sx;
        nodes.y[i] -= sy;
    }
}

fn link(nodes: &mut Nodes, alpha: f64, iterations: f64, links: &[Link], random: &mut Lcg) {
    let mut k = 0.0;
    while k < iterations {
        for l in links {
            let (s, t) = (l.source, l.target);
            let mut x = nodes.x[t] + nodes.vx[t] - nodes.x[s] - nodes.vx[s];
            if x == 0.0 || x.is_nan() {
                x = random.jiggle();
            }
            let mut y = nodes.y[t] + nodes.vy[t] - nodes.y[s] - nodes.vy[s];
            if y == 0.0 || y.is_nan() {
                y = random.jiggle();
            }
            let mut len = (x * x + y * y).sqrt();
            len = (len - l.distance) / len * alpha * l.strength;
            x *= len;
            y *= len;
            let b = l.bias;
            nodes.vx[t] -= x * b;
            nodes.vy[t] -= y * b;
            let b = 1.0 - b;
            nodes.vx[s] += x * b;
            nodes.vy[s] += y * b;
        }
        k += 1.0;
    }
}

fn radial(nodes: &mut Nodes, alpha: f64, cx: f64, cy: f64, radii: &[f64], strengths: &[f64]) {
    for i in 0..nodes.len() {
        let mut dx = nodes.x[i] - cx;
        if dx == 0.0 || dx.is_nan() {
            dx = 1e-6;
        }
        let mut dy = nodes.y[i] - cy;
        if dy == 0.0 || dy.is_nan() {
            dy = 1e-6;
        }
        let r = (dx * dx + dy * dy).sqrt();
        let k = (radii[i] - r) * strengths[i] * alpha / r;
        nodes.vx[i] += dx * k;
        nodes.vy[i] += dy * k;
    }
}

// -----------------------------------------------------------------------------
// d3-quadtree
// -----------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Quad {
    Internal([Option<usize>; 4]),
    /// A point (`data` is its node index) and the next coincident point.
    Leaf { data: usize, next: Option<usize> },
}

/// A `d3.quadtree()` over node indices, with per-quad scratch values for the forces.
struct Quadtree {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    root: Option<usize>,
    quads: Vec<Quad>,
    /// Per-quad `value` / `x` / `y` (many-body) or `r` (collision).
    value: Vec<f64>,
    qx: Vec<f64>,
    qy: Vec<f64>,
}

/// One entry of `visit` / `visitAfter`'s stack (`quad.js`).
#[derive(Clone, Copy)]
struct Visit {
    quad: usize,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Quadtree {
    fn new() -> Self {
        Quadtree {
            x0: f64::NAN,
            y0: f64::NAN,
            x1: f64::NAN,
            y1: f64::NAN,
            root: None,
            quads: Vec::new(),
            value: Vec::new(),
            qx: Vec::new(),
            qy: Vec::new(),
        }
    }

    fn push(&mut self, quad: Quad) -> usize {
        self.quads.push(quad);
        self.quads.len() - 1
    }

    fn set_child(&mut self, parent: Option<usize>, i: usize, child: usize) {
        match parent {
            Some(p) => {
                if let Quad::Internal(children) = &mut self.quads[p] {
                    children[i] = Some(child);
                }
            }
            None => self.root = Some(child),
        }
    }

    /// `quadtree(nodes, x, y)`: `addAll` of the points `(xs[i], ys[i])` (NaN = skipped).
    fn build(xs: &[f64], ys: &[f64]) -> Result<Self, ForceError> {
        let mut tree = Quadtree::new();
        let (mut x0, mut y0, mut x1, mut y1) =
            (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for i in 0..xs.len() {
            let (x, y) = (xs[i], ys[i]);
            if x.is_nan() || y.is_nan() {
                continue;
            }
            if x < x0 {
                x0 = x;
            }
            if x > x1 {
                x1 = x;
            }
            if y < y0 {
                y0 = y;
            }
            if y > y1 {
                y1 = y;
            }
        }
        if x0 > x1 || y0 > y1 {
            return Ok(tree);
        }
        tree.cover(x0, y0)?;
        tree.cover(x1, y1)?;
        for i in 0..xs.len() {
            tree.add(xs, ys, i);
        }
        let len = tree.quads.len();
        tree.value = vec![0.0; len];
        tree.qx = vec![0.0; len];
        tree.qy = vec![0.0; len];
        Ok(tree)
    }

    /// `cover.js`.
    fn cover(&mut self, x: f64, y: f64) -> Result<(), ForceError> {
        if x.is_nan() || y.is_nan() {
            return Ok(());
        }
        let (mut x0, mut y0, mut x1, mut y1) = (self.x0, self.y0, self.x1, self.y1);
        if x0.is_nan() {
            x0 = x.floor();
            x1 = x0 + 1.0;
            y0 = y.floor();
            y1 = y0 + 1.0;
        } else {
            let mut z = x1 - x0;
            if z == 0.0 || z.is_nan() {
                z = 1.0;
            }
            let internal_root = matches!(self.root.map(|r| self.quads[r]), Some(Quad::Internal(_)));
            let mut node = self.root;
            while x0 > x || x >= x1 || y0 > y || y >= y1 {
                if !z.is_finite() {
                    // D3 would never return; let it run (and hit the script's budget) itself.
                    return Err(ForceError("quadtree extent overflow".to_string()));
                }
                let i = (usize::from(y < y0) << 1) | usize::from(x < x0);
                if internal_root {
                    let mut children = [None; 4];
                    children[i] = node;
                    node = Some(self.push(Quad::Internal(children)));
                }
                z *= 2.0;
                match i {
                    0 => {
                        x1 = x0 + z;
                        y1 = y0 + z;
                    }
                    1 => {
                        x0 = x1 - z;
                        y1 = y0 + z;
                    }
                    2 => {
                        x1 = x0 + z;
                        y0 = y1 - z;
                    }
                    _ => {
                        x0 = x1 - z;
                        y0 = y1 - z;
                    }
                }
            }
            if internal_root {
                self.root = node;
            }
        }
        self.x0 = x0;
        self.y0 = y0;
        self.x1 = x1;
        self.y1 = y1;
        Ok(())
    }

    /// `add.js` `add(tree, x, y, d)` for point `d` at `(xs[d], ys[d])`.
    fn add(&mut self, xs: &[f64], ys: &[f64], d: usize) {
        let (x, y) = (xs[d], ys[d]);
        if x.is_nan() || y.is_nan() {
            return;
        }
        let leaf = self.push(Quad::Leaf { data: d, next: None });
        let (mut x0, mut y0, mut x1, mut y1) = (self.x0, self.y0, self.x1, self.y1);
        let Some(mut node) = self.root else {
            self.root = Some(leaf);
            return;
        };
        let mut parent: Option<usize> = None;
        let mut i = 0;
        while let Quad::Internal(children) = self.quads[node] {
            let xm = (x0 + x1) / 2.0;
            let right = x >= xm;
            if right {
                x0 = xm;
            } else {
                x1 = xm;
            }
            let ym = (y0 + y1) / 2.0;
            let bottom = y >= ym;
            if bottom {
                y0 = ym;
            } else {
                y1 = ym;
            }
            parent = Some(node);
            i = (usize::from(bottom) << 1) | usize::from(right);
            match children[i] {
                Some(child) => node = child,
                None => {
                    self.set_child(parent, i, leaf);
                    return;
                }
            }
        }
        let Quad::Leaf { data: existing, .. } = self.quads[node] else { unreachable!() };
        let (xp, yp) = (xs[existing], ys[existing]);
        if x == xp && y == yp {
            self.quads[leaf] = Quad::Leaf { data: d, next: Some(node) };
            self.set_child(parent, i, leaf);
            return;
        }
        loop {
            let split = self.push(Quad::Internal([None; 4]));
            self.set_child(parent, i, split);
            parent = Some(split);
            let xm = (x0 + x1) / 2.0;
            let right = x >= xm;
            if right {
                x0 = xm;
            } else {
                x1 = xm;
            }
            let ym = (y0 + y1) / 2.0;
            let bottom = y >= ym;
            if bottom {
                y0 = ym;
            } else {
                y1 = ym;
            }
            i = (usize::from(bottom) << 1) | usize::from(right);
            let j = (usize::from(yp >= ym) << 1) | usize::from(xp >= xm);
            if i != j {
                self.set_child(parent, j, node);
                self.set_child(parent, i, leaf);
                return;
            }
        }
    }

    fn root_visit(&self) -> Option<Visit> {
        self.root.map(|quad| Visit { quad, x0: self.x0, y0: self.y0, x1: self.x1, y1: self.y1 })
    }

    /// `visitAfter.js`: quads in post-order.
    fn post_order(&self) -> Vec<usize> {
        let mut quads: Vec<Visit> = self.root_visit().into_iter().collect();
        let mut next = Vec::new();
        while let Some(q) = quads.pop() {
            if let Quad::Internal(children) = self.quads[q.quad] {
                let (xm, ym) = ((q.x0 + q.x1) / 2.0, (q.y0 + q.y1) / 2.0);
                let bounds = [
                    (q.x0, q.y0, xm, ym),
                    (xm, q.y0, q.x1, ym),
                    (q.x0, ym, xm, q.y1),
                    (xm, ym, q.x1, q.y1),
                ];
                for (c, (x0, y0, x1, y1)) in children.iter().zip(bounds) {
                    if let Some(quad) = *c {
                        quads.push(Visit { quad, x0, y0, x1, y1 });
                    }
                }
            }
            next.push(q.quad);
        }
        next.reverse();
        next
    }

    /// `visit.js`: pre-order, skipping a quad's children when `callback` returns true.
    fn visit(&self, stack: &mut Vec<Visit>, mut callback: impl FnMut(&Self, Visit) -> bool) {
        stack.clear();
        stack.extend(self.root_visit());
        while let Some(q) = stack.pop() {
            if !callback(self, q) {
                if let Quad::Internal(children) = self.quads[q.quad] {
                    let (xm, ym) = ((q.x0 + q.x1) / 2.0, (q.y0 + q.y1) / 2.0);
                    if let Some(quad) = children[3] {
                        stack.push(Visit { quad, x0: xm, y0: ym, x1: q.x1, y1: q.y1 });
                    }
                    if let Some(quad) = children[2] {
                        stack.push(Visit { quad, x0: q.x0, y0: ym, x1: xm, y1: q.y1 });
                    }
                    if let Some(quad) = children[1] {
                        stack.push(Visit { quad, x0: xm, y0: q.y0, x1: q.x1, y1: ym });
                    }
                    if let Some(quad) = children[0] {
                        stack.push(Visit { quad, x0: q.x0, y0: q.y0, x1: xm, y1: ym });
                    }
                }
            }
        }
    }
}

/// JS truthiness of a number.
fn truthy(v: f64) -> bool {
    v != 0.0 && !v.is_nan()
}

fn many_body(
    nodes: &mut Nodes,
    alpha: f64,
    theta2: f64,
    distance_min2: f64,
    distance_max2: f64,
    strengths: &[f64],
    random: &mut Lcg,
) -> Result<(), ForceError> {
    let mut tree = Quadtree::build(&nodes.x, &nodes.y)?;
    // accumulate
    for q in tree.post_order() {
        let mut strength = 0.0;
        match tree.quads[q] {
            Quad::Internal(children) => {
                let (mut weight, mut x, mut y) = (0.0, 0.0, 0.0);
                for c in children.into_iter().flatten() {
                    let c_abs = tree.value[c].abs();
                    if truthy(c_abs) {
                        strength += tree.value[c];
                        weight += c_abs;
                        x += c_abs * tree.qx[c];
                        y += c_abs * tree.qy[c];
                    }
                }
                tree.qx[q] = x / weight;
                tree.qy[q] = y / weight;
            }
            Quad::Leaf { data, .. } => {
                tree.qx[q] = nodes.x[data];
                tree.qy[q] = nodes.y[data];
                let mut cur = Some(q);
                while let Some(c) = cur {
                    let Quad::Leaf { data, next } = tree.quads[c] else { break };
                    strength += strengths[data];
                    cur = next;
                }
            }
        }
        tree.value[q] = strength;
    }
    // apply
    let mut stack = Vec::new();
    for i in 0..nodes.len() {
        let (nx, ny) = (nodes.x[i], nodes.y[i]);
        let (mut vx, mut vy) = (nodes.vx[i], nodes.vy[i]);
        tree.visit(&mut stack, |tree, v| {
            let value = tree.value[v.quad];
            if !truthy(value) {
                return true;
            }
            let mut x = tree.qx[v.quad] - nx;
            let mut y = tree.qy[v.quad] - ny;
            let w = v.x1 - v.x0;
            let mut l = x * x + y * y;
            if w * w / theta2 < l {
                if l < distance_max2 {
                    if x == 0.0 {
                        x = random.jiggle();
                        l += x * x;
                    }
                    if y == 0.0 {
                        y = random.jiggle();
                        l += y * y;
                    }
                    if l < distance_min2 {
                        l = (distance_min2 * l).sqrt();
                    }
                    vx += x * value * alpha / l;
                    vy += y * value * alpha / l;
                }
                return true;
            }
            let Quad::Leaf { data, next } = tree.quads[v.quad] else {
                return false;
            };
            if l >= distance_max2 {
                return false;
            }
            if data != i || next.is_some() {
                if x == 0.0 {
                    x = random.jiggle();
                    l += x * x;
                }
                if y == 0.0 {
                    y = random.jiggle();
                    l += y * y;
                }
                if l < distance_min2 {
                    l = (distance_min2 * l).sqrt();
                }
            }
            let mut cur = Some(v.quad);
            while let Some(c) = cur {
                let Quad::Leaf { data, next } = tree.quads[c] else { break };
                if data != i {
                    let w = strengths[data] * alpha / l;
                    vx += x * w;
                    vy += y * w;
                }
                cur = next;
            }
            false
        });
        nodes.vx[i] = vx;
        nodes.vy[i] = vy;
    }
    Ok(())
}

fn collide(
    nodes: &mut Nodes,
    iterations: f64,
    strength: f64,
    radii: &[f64],
    random: &mut Lcg,
) -> Result<(), ForceError> {
    let n = nodes.len();
    let mut stack = Vec::new();
    let mut k = 0.0;
    while k < iterations {
        let xs: Vec<f64> = (0..n).map(|i| nodes.x[i] + nodes.vx[i]).collect();
        let ys: Vec<f64> = (0..n).map(|i| nodes.y[i] + nodes.vy[i]).collect();
        let mut tree = Quadtree::build(&xs, &ys)?;
        // prepare: `value` holds each quad's `r`.
        for q in tree.post_order() {
            tree.value[q] = match tree.quads[q] {
                Quad::Leaf { data, .. } => radii[data],
                Quad::Internal(children) => {
                    let mut r = 0.0;
                    for c in children.into_iter().flatten() {
                        if tree.value[c] > r {
                            r = tree.value[c];
                        }
                    }
                    r
                }
            };
        }
        for i in 0..n {
            let ri = radii[i];
            let ri2 = ri * ri;
            let xi = nodes.x[i] + nodes.vx[i];
            let yi = nodes.y[i] + nodes.vy[i];
            tree.visit(&mut stack, |tree, v| {
                let mut rj = tree.value[v.quad];
                let r = ri + rj;
                if let Quad::Leaf { data, .. } = tree.quads[v.quad] {
                    if data > i {
                        let mut x = xi - nodes.x[data] - nodes.vx[data];
                        let mut y = yi - nodes.y[data] - nodes.vy[data];
                        let mut l = x * x + y * y;
                        if l < r * r {
                            if x == 0.0 {
                                x = random.jiggle();
                                l += x * x;
                            }
                            if y == 0.0 {
                                y = random.jiggle();
                                l += y * y;
                            }
                            let root = l.sqrt();
                            l = (r - root) / root * strength;
                            x *= l;
                            y *= l;
                            rj *= rj;
                            let share = rj / (ri2 + rj);
                            nodes.vx[i] += x * share;
                            nodes.vy[i] += y * share;
                            let share = 1.0 - share;
                            nodes.vx[data] -= x * share;
                            nodes.vy[data] -= y * share;
                        }
                    }
                    return false;
                }
                v.x0 > xi + r || v.x1 < xi - r || v.y0 > yi + r || v.y1 < yi - r
            });
        }
        k += 1.0;
    }
    Ok(())
}
