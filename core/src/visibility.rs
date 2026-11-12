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

//! Visibility semantics shared by every client (STATE_SEMANTICS.md §11).
//!
//! The clients measure geometry themselves (Compose `boundsInWindow`, SwiftUI geometry, the
//! DOM's IntersectionObserver) and mirror [`crossing`]; this module is the reference the
//! shared test vectors ([`CROSSING_VECTORS`]) pin, and the Kotlin, Swift and TypeScript tests
//! replay the same table.

/// The thresholds of one visibility action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thresholds {
    /// `Action.intersection_ratio`: entering needs at least this ratio; 0 means any pixel.
    pub enter: f32,
    /// `Action.intersection_exit_ratio` (defaults to `enter`), clamped to at most `enter`:
    /// leaving needs a ratio below it, or exactly 0 when it is 0. Keeping it at or below the
    /// enter ratio makes the pair a hysteresis band, so a ratio that sits on one threshold
    /// never flips the state on every frame.
    pub exit: f32,
}

impl Thresholds {
    /// From the proto fields; `exit` is `None` when `intersection_exit_ratio` is unset.
    pub fn new(enter: f32, exit: Option<f32>) -> Self {
        let enter = if enter.is_finite() { enter.clamp(0.0, 1.0) } else { 0.0 };
        let exit = exit.filter(|e| e.is_finite()).map_or(enter, |e| e.clamp(0.0, 1.0)).min(enter);
        Self { enter, exit }
    }
}

/// A change of a node's entered state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crossing {
    /// INCREASE: the node entered (`onVisible` by default).
    Enter,
    /// DECREASE: the node left (`onHidden` by default).
    Exit,
}

/// The crossing a new visible `ratio` causes, given whether the node is currently `entered`.
/// A node starts not entered (ratio 0), so its first measurement can enter it.
pub fn crossing(entered: bool, ratio: f32, t: Thresholds) -> Option<Crossing> {
    let ratio = if ratio.is_finite() { ratio.clamp(0.0, 1.0) } else { 0.0 };
    if !entered {
        let enters = if t.enter <= 0.0 { ratio > 0.0 } else { ratio >= t.enter };
        enters.then_some(Crossing::Enter)
    } else {
        let exits = if t.exit <= 0.0 { ratio <= 0.0 } else { ratio < t.exit };
        exits.then_some(Crossing::Exit)
    }
}

/// Shared vectors: `(enter, exit, ratios, expected crossings per step)`. `exit < 0` means
/// unset. The Kotlin (`UiViewportCanvasTest`), Swift and web tests replay this table.
pub const CROSSING_VECTORS: &[(f32, f32, &[f32], &[Option<Crossing>])] = {
    use Crossing::{Enter as E, Exit as X};
    &[
        // Any pixel: enters on the first visible pixel, leaves at exactly 0.
        (0.0, -1.0, &[0.0, 0.01, 0.5, 0.0, 0.2], &[None, Some(E), None, Some(X), Some(E)]),
        // Half visible, default exit = enter: leaving needs strictly less than 0.5.
        (0.5, -1.0, &[0.4, 0.5, 0.5, 0.49, 0.6], &[None, Some(E), None, Some(X), Some(E)]),
        // Hysteresis band [0.3, 0.5): no flip inside it.
        (
            0.5,
            0.3,
            &[0.6, 0.4, 0.31, 0.29, 0.45, 0.5],
            &[Some(E), None, None, Some(X), None, Some(E)],
        ),
        // An exit above the enter ratio is clamped to it.
        (0.2, 0.9, &[0.3, 0.25, 0.19], &[Some(E), None, Some(X)]),
        // Fully visible.
        (1.0, -1.0, &[0.99, 1.0, 0.999], &[None, Some(E), Some(X)]),
        // Out-of-range input is clamped.
        (0.5, -1.0, &[2.0, f32::NAN], &[Some(E), Some(X)]),
    ]
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossing_vectors() {
        for (i, (enter, exit, ratios, expected)) in CROSSING_VECTORS.iter().enumerate() {
            let t = Thresholds::new(*enter, (*exit >= 0.0).then_some(*exit));
            let mut entered = false;
            for (step, (ratio, want)) in ratios.iter().zip(expected.iter()).enumerate() {
                let got = crossing(entered, *ratio, t);
                assert_eq!(got, *want, "vector {i} step {step} (ratio {ratio})");
                match got {
                    Some(Crossing::Enter) => entered = true,
                    Some(Crossing::Exit) => entered = false,
                    None => {}
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Visibility groups (STATE_SEMANTICS.md §15): the reference election the Android, iOS and web
// SDK trackers mirror (each SDK keeps one process-wide domain, so a group spans viewports).
// ---------------------------------------------------------------------------

/// One candidate's measurement for an election, in window coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupCandidate {
    /// Stable identity of the candidate (viewport + node in the SDKs).
    pub id: u64,
    /// The visible part of the node's box: `(left, top, right, bottom)`.
    pub visible: (f32, f32, f32, f32),
    /// The area of the node's whole box.
    pub area: f32,
    /// `intersection_ratio`.
    pub enter: f32,
    /// `intersection_exit_ratio`, clamped like [`Thresholds::exit`].
    pub exit: f32,
}

impl GroupCandidate {
    /// The visible rect after clipping off everything above `occlusion_top`.
    pub fn effective_rect(&self, occlusion_top: f32) -> (f32, f32, f32, f32) {
        let (l, t, r, b) = self.visible;
        (l, t.max(occlusion_top), r, b)
    }

    /// The visible ratio after the occlusion clip (§15 "effective visibility").
    pub fn effective_ratio(&self, occlusion_top: f32) -> f32 {
        let (l, t, r, b) = self.effective_rect(occlusion_top);
        if self.area <= 0.0 {
            return if b >= t && r >= l { 1.0 } else { 0.0 };
        }
        ((r - l).max(0.0) * (b - t).max(0.0) / self.area).clamp(0.0, 1.0)
    }
}

/// The default comparator: is `a` more prominent than `b`? Topmost effective visible rect, then
/// the leading-most (leftmost in LTR, rightmost in RTL).
pub fn more_prominent(
    a: &GroupCandidate,
    b: &GroupCandidate,
    occlusion_top: f32,
    rtl: bool,
) -> bool {
    let (al, at, ar, _) = a.effective_rect(occlusion_top);
    let (bl, bt, br, _) = b.effective_rect(occlusion_top);
    if at != bt {
        return at < bt;
    }
    if rtl {
        ar > br
    } else {
        al < bl
    }
}

/// The winner of one election: `current` is the active candidate's id, if any. Returns the new
/// active id. Eligible: effective ratio at least `enter`. The current winner keeps the slot until
/// its ratio drops below `exit` or an eligible candidate is more prominent than it.
pub fn elect(
    candidates: &[GroupCandidate],
    current: Option<u64>,
    occlusion_top: f32,
    rtl: bool,
) -> Option<u64> {
    let eligible = |c: &GroupCandidate| {
        let ratio = c.effective_ratio(occlusion_top);
        if c.enter <= 0.0 {
            ratio > 0.0
        } else {
            ratio >= c.enter
        }
    };
    let best = candidates.iter().filter(|c| eligible(c)).fold(
        None::<&GroupCandidate>,
        |best, c| match best {
            Some(b) if !more_prominent(c, b, occlusion_top, rtl) => Some(b),
            _ => Some(c),
        },
    );
    if let Some(cur) = current.and_then(|id| candidates.iter().find(|c| c.id == id)) {
        let ratio = cur.effective_ratio(occlusion_top);
        let exits = if cur.exit <= 0.0 { ratio <= 0.0 } else { ratio < cur.exit };
        let shifts = !exits
            && best.is_some_and(|b| b.id != cur.id && more_prominent(b, cur, occlusion_top, rtl));
        if !exits && !shifts {
            return Some(cur.id);
        }
    }
    best.map(|b| b.id)
}

#[cfg(test)]
mod group_tests {
    use super::*;

    fn cand(id: u64, top: f32, left: f32, ratio: f32, enter: f32, exit: f32) -> GroupCandidate {
        // A 100x100 box whose visible part starts at `top`; `ratio` sets the visible height.
        GroupCandidate {
            id,
            visible: (left, top, left + 100.0, top + 100.0 * ratio),
            area: 10_000.0,
            enter,
            exit,
        }
    }

    /// The shared group vectors (the SDK tests replay the same cases).
    #[test]
    fn group_election_vectors() {
        // Topmost eligible wins; an ineligible one above does not.
        let cs = [cand(1, 300.0, 0.0, 1.0, 0.5, 0.5), cand(2, 100.0, 0.0, 0.4, 0.5, 0.5)];
        assert_eq!(elect(&cs, None, 0.0, false), Some(1));
        let cs = [cand(1, 300.0, 0.0, 1.0, 0.5, 0.5), cand(2, 100.0, 0.0, 0.6, 0.5, 0.5)];
        assert_eq!(elect(&cs, None, 0.0, false), Some(2));
        // Hysteresis: the current one stays while above its exit ratio, even when a lower
        // candidate is more visible.
        let cs = [cand(1, 0.0, 0.0, 0.35, 0.5, 0.3), cand(2, 200.0, 0.0, 1.0, 0.5, 0.3)];
        assert_eq!(elect(&cs, Some(1), 0.0, false), Some(1));
        // ...and loses it below the exit ratio.
        let cs = [cand(1, 0.0, 0.0, 0.25, 0.5, 0.3), cand(2, 200.0, 0.0, 1.0, 0.5, 0.3)];
        assert_eq!(elect(&cs, Some(1), 0.0, false), Some(2));
        // A more prominent (higher) eligible candidate takes the slot.
        let cs = [cand(1, 200.0, 0.0, 1.0, 0.5, 0.3), cand(2, 50.0, 0.0, 0.9, 0.5, 0.3)];
        assert_eq!(elect(&cs, Some(1), 0.0, false), Some(2));
        // Occlusion: a top bar hides part of candidate 2; past half of it, 2 is no longer
        // eligible and the slot moves to 1.
        let cs = [cand(2, 0.0, 0.0, 1.0, 0.5, 0.5), cand(1, 200.0, 0.0, 1.0, 0.5, 0.5)];
        assert_eq!(elect(&cs, None, 0.0, false), Some(2));
        assert_eq!(elect(&cs, None, 40.0, false), Some(2));
        assert_eq!(elect(&cs, None, 56.0, false), Some(1));
        // A tie on top: leftmost in LTR, rightmost in RTL.
        let cs = [cand(1, 0.0, 0.0, 1.0, 0.0, 0.0), cand(2, 0.0, 200.0, 1.0, 0.0, 0.0)];
        assert_eq!(elect(&cs, None, 0.0, false), Some(1));
        assert_eq!(elect(&cs, None, 0.0, true), Some(2));
        // Nothing eligible: no winner, and a vanished current loses the slot.
        let cs = [cand(1, 0.0, 0.0, 0.1, 0.5, 0.5)];
        assert_eq!(elect(&cs, None, 0.0, false), None);
        assert_eq!(elect(&cs, Some(9), 0.0, false), None);
    }
}
