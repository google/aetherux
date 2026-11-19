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

//! SVG path data (`d="..."`) to absolute segments: every command (`M L H V C S Q T A Z`,
//! absolute and relative) becomes a move, line, quadratic, cubic or close; arcs become
//! cubics, so a renderer needs only four drawing operations.

/// One absolute path segment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    MoveTo(f64, f64),
    LineTo(f64, f64),
    QuadTo(f64, f64, f64, f64),
    CubicTo(f64, f64, f64, f64, f64, f64),
    Close,
}

/// Parses SVG path data. Malformed data stops at the first unreadable token, keeping what
/// came before (as browsers do).
pub fn parse_path(d: &str) -> Vec<Segment> {
    let mut out = Vec::new();
    let mut lex = Lexer { s: d.as_bytes(), i: 0 };
    let (mut cx, mut cy) = (0.0f64, 0.0f64);
    let (mut sx, mut sy) = (0.0f64, 0.0f64);
    // The last control point, for `S` / `T` reflection.
    let mut last_cubic: Option<(f64, f64)> = None;
    let mut last_quad: Option<(f64, f64)> = None;
    let mut cmd = b'M';
    loop {
        lex.skip_separators();
        if lex.done() {
            break;
        }
        if let Some(c) = lex.command() {
            cmd = c;
        } else if cmd == b'Z' || cmd == b'z' {
            // Numbers after Z with no command: malformed.
            break;
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (cx, cy) } else { (0.0, 0.0) };
        let upper = cmd.to_ascii_uppercase();
        let mut next_cubic = None;
        let mut next_quad = None;
        let before = out.len();
        match upper {
            b'M' => {
                let Some((x, y)) = lex.pair() else { break };
                cx = ox + x;
                cy = oy + y;
                sx = cx;
                sy = cy;
                out.push(Segment::MoveTo(cx, cy));
                // Further pairs after M are implicit L (l for m).
                cmd = if rel { b'l' } else { b'L' };
            }
            b'L' => {
                let Some((x, y)) = lex.pair() else { break };
                cx = ox + x;
                cy = oy + y;
                out.push(Segment::LineTo(cx, cy));
            }
            b'H' => {
                let Some(x) = lex.number() else { break };
                cx = ox + x;
                out.push(Segment::LineTo(cx, cy));
            }
            b'V' => {
                let Some(y) = lex.number() else { break };
                cy = (if rel { cy } else { 0.0 }) + y;
                out.push(Segment::LineTo(cx, cy));
            }
            b'C' => {
                let (Some((x1, y1)), Some((x2, y2)), Some((x, y))) =
                    (lex.pair(), lex.pair(), lex.pair())
                else {
                    break;
                };
                let (x1, y1, x2, y2) = (ox + x1, oy + y1, ox + x2, oy + y2);
                cx = ox + x;
                cy = oy + y;
                out.push(Segment::CubicTo(x1, y1, x2, y2, cx, cy));
                next_cubic = Some((x2, y2));
            }
            b'S' => {
                let (Some((x2, y2)), Some((x, y))) = (lex.pair(), lex.pair()) else { break };
                let (x1, y1) = match last_cubic {
                    Some((px, py)) => (2.0 * cx - px, 2.0 * cy - py),
                    None => (cx, cy),
                };
                let (x2, y2) = (ox + x2, oy + y2);
                cx = ox + x;
                cy = oy + y;
                out.push(Segment::CubicTo(x1, y1, x2, y2, cx, cy));
                next_cubic = Some((x2, y2));
            }
            b'Q' => {
                let (Some((x1, y1)), Some((x, y))) = (lex.pair(), lex.pair()) else { break };
                let (x1, y1) = (ox + x1, oy + y1);
                cx = ox + x;
                cy = oy + y;
                out.push(Segment::QuadTo(x1, y1, cx, cy));
                next_quad = Some((x1, y1));
            }
            b'T' => {
                let Some((x, y)) = lex.pair() else { break };
                let (x1, y1) = match last_quad {
                    Some((px, py)) => (2.0 * cx - px, 2.0 * cy - py),
                    None => (cx, cy),
                };
                cx = ox + x;
                cy = oy + y;
                out.push(Segment::QuadTo(x1, y1, cx, cy));
                next_quad = Some((x1, y1));
            }
            b'A' => {
                let (Some(rx), Some(ry), Some(rot), Some(large), Some(sweep), Some((x, y))) =
                    (lex.number(), lex.number(), lex.number(), lex.flag(), lex.flag(), lex.pair())
                else {
                    break;
                };
                let (x, y) = (ox + x, oy + y);
                arc_to_cubics(&mut out, (cx, cy), (rx, ry), rot, large, sweep, (x, y));
                cx = x;
                cy = y;
            }
            b'Z' => {
                out.push(Segment::Close);
                cx = sx;
                cy = sy;
            }
            _ => break,
        }
        last_cubic = next_cubic;
        last_quad = next_quad;
        if !out[before..].iter().all(segment_is_finite) {
            out.truncate(before);
            break;
        }
    }
    out
}

fn segment_is_finite(s: &Segment) -> bool {
    match *s {
        Segment::MoveTo(a, b) | Segment::LineTo(a, b) => a.is_finite() && b.is_finite(),
        Segment::QuadTo(a, b, c, d) => [a, b, c, d].iter().all(|v| v.is_finite()),
        Segment::CubicTo(a, b, c, d, e, f) => [a, b, c, d, e, f].iter().all(|v| v.is_finite()),
        Segment::Close => true,
    }
}

/// Appends cubics approximating the SVG elliptical arc from `p0` to `p1` (SVG 1.1 F.6).
fn arc_to_cubics(
    out: &mut Vec<Segment>,
    p0: (f64, f64),
    radii: (f64, f64),
    rotation_deg: f64,
    large_arc: bool,
    sweep: bool,
    p1: (f64, f64),
) {
    let (x0, y0) = p0;
    let (x1, y1) = p1;
    let (mut rx, mut ry) = (radii.0.abs(), radii.1.abs());
    if (x0 == x1 && y0 == y1) || rx == 0.0 || ry == 0.0 {
        if x0 != x1 || y0 != y1 {
            out.push(Segment::LineTo(x1, y1));
        }
        return;
    }
    let phi = rotation_deg.to_radians();
    let (sin_phi, cos_phi) = crate::numfmt::sin_cos(phi);
    let dx = (x0 - x1) / 2.0;
    let dy = (y0 - y1) / 2.0;
    let x1p = cos_phi * dx + sin_phi * dy;
    let y1p = -sin_phi * dx + cos_phi * dy;
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let mut coef = if den == 0.0 { 0.0 } else { (num / den).max(0.0).sqrt() };
    if large_arc == sweep {
        coef = -coef;
    }
    let cxp = coef * rx * y1p / ry;
    let cyp = -coef * ry * x1p / rx;
    let cx = cos_phi * cxp - sin_phi * cyp + (x0 + x1) / 2.0;
    let cy = sin_phi * cxp + cos_phi * cyp + (y0 + y1) / 2.0;
    let angle = |ux: f64, uy: f64, vx: f64, vy: f64| {
        crate::numfmt::atan2_f64(ux * vy - uy * vx, ux * vx + uy * vy)
    };
    let theta1 = angle(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut delta = angle((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry);
    let tau = std::f64::consts::TAU;
    if !sweep && delta > 0.0 {
        delta -= tau;
    } else if sweep && delta < 0.0 {
        delta += tau;
    }
    let pieces = (delta.abs() / std::f64::consts::FRAC_PI_2).ceil().max(1.0) as usize;
    let step = delta / pieces as f64;
    let k = 4.0 / 3.0 * crate::numfmt::tan_f64(step / 4.0);
    let point = |t: f64| {
        let (s, c) = crate::numfmt::sin_cos(t);
        (cx + rx * c * cos_phi - ry * s * sin_phi, cy + rx * c * sin_phi + ry * s * cos_phi)
    };
    let deriv = |t: f64| {
        let (s, c) = crate::numfmt::sin_cos(t);
        (-rx * s * cos_phi - ry * c * sin_phi, -rx * s * sin_phi + ry * c * cos_phi)
    };
    let mut t = theta1;
    for i in 0..pieces {
        let t2 = t + step;
        let (ax, ay) = point(t);
        let (bx, by) = if i + 1 == pieces { (x1, y1) } else { point(t2) };
        let (dax, day) = deriv(t);
        let (dbx, dby) = deriv(t2);
        out.push(Segment::CubicTo(ax + k * dax, ay + k * day, bx - k * dbx, by - k * dby, bx, by));
        t = t2;
    }
}

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
}

impl Lexer<'_> {
    fn done(&self) -> bool {
        self.i >= self.s.len()
    }

    fn skip_separators(&mut self) {
        while self.i < self.s.len()
            && (self.s[self.i].is_ascii_whitespace() || self.s[self.i] == b',')
        {
            self.i += 1;
        }
    }

    fn command(&mut self) -> Option<u8> {
        let c = *self.s.get(self.i)?;
        if b"MmLlHhVvCcSsQqTtAaZz".contains(&c) {
            self.i += 1;
            Some(c)
        } else {
            None
        }
    }

    fn number(&mut self) -> Option<f64> {
        self.skip_separators();
        let start = self.i;
        let s = self.s;
        let mut i = self.i;
        if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
            i += 1;
        }
        let mut digits = 0;
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
        if i < s.len() && s[i] == b'.' {
            i += 1;
            while i < s.len() && s[i].is_ascii_digit() {
                i += 1;
                digits += 1;
            }
        }
        if digits == 0 {
            return None;
        }
        if i < s.len() && (s[i] == b'e' || s[i] == b'E') {
            let mut j = i + 1;
            if j < s.len() && (s[j] == b'+' || s[j] == b'-') {
                j += 1;
            }
            let exp_start = j;
            while j < s.len() && s[j].is_ascii_digit() {
                j += 1;
            }
            if j > exp_start {
                i = j;
            }
        }
        self.i = i;
        std::str::from_utf8(&s[start..i]).ok().and_then(crate::numfmt::parse_f64)
    }

    fn pair(&mut self) -> Option<(f64, f64)> {
        Some((self.number()?, self.number()?))
    }

    /// An arc flag: a single `0` or `1`, which may run into the next number (`a1 1 0 1150,0`).
    fn flag(&mut self) -> Option<bool> {
        self.skip_separators();
        match self.s.get(self.i)? {
            b'0' => {
                self.i += 1;
                Some(false)
            }
            b'1' => {
                self.i += 1;
                Some(true)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn absolute_and_relative_commands_resolve_to_absolute_segments() {
        let segs = parse_path("M 10 10 L 20 10 h 5 v 5 H 0 V 0 l 1,1 Z m 2 2 l 1 1");
        assert_eq!(
            segs,
            vec![
                Segment::MoveTo(10.0, 10.0),
                Segment::LineTo(20.0, 10.0),
                Segment::LineTo(25.0, 10.0),
                Segment::LineTo(25.0, 15.0),
                Segment::LineTo(0.0, 15.0),
                Segment::LineTo(0.0, 0.0),
                Segment::LineTo(1.0, 1.0),
                Segment::Close,
                Segment::MoveTo(12.0, 12.0),
                Segment::LineTo(13.0, 13.0),
            ]
        );
    }

    #[test]
    fn implicit_lines_after_move_and_smooth_curves_reflect() {
        let segs = parse_path("M0,0 10,0 C 0 10 10 10 10 20 S 20 30 20 40 Q 30 40 30 50 T 30 70");
        assert_eq!(segs[1], Segment::LineTo(10.0, 0.0));
        assert_eq!(segs[3], Segment::CubicTo(10.0, 30.0, 20.0, 30.0, 20.0, 40.0));
        assert_eq!(segs[5], Segment::QuadTo(30.0, 60.0, 30.0, 70.0));
    }

    #[test]
    fn arcs_become_cubics_that_end_exactly_at_the_target() {
        // A full circle as two half arcs (what the pie chart writes for one slice).
        let segs = parse_path("M 50 0 A 50 50 0 1 1 50 100 A 50 50 0 1 1 50 0 Z");
        let cubics: Vec<_> = segs.iter().filter(|s| matches!(s, Segment::CubicTo(..))).collect();
        assert_eq!(cubics.len(), 4, "{segs:?}");
        let Segment::CubicTo(.., x, y) = segs[2] else { panic!() };
        assert!(close(x, 50.0) && close(y, 100.0), "{segs:?}");
        // Packed flags: `a25,25 0 0,1 50,0` and `a25 25 0 0150 0` read the same.
        assert_eq!(parse_path("M0 0 a25,25 0 0,1 50,0"), parse_path("M0 0 a25 25 0 0150 0"));
        // A zero radius is a line.
        assert_eq!(parse_path("M0 0 A 0 5 0 0 1 10 0")[1], Segment::LineTo(10.0, 0.0));
    }

    #[test]
    fn numbers_in_every_form_and_malformed_tails() {
        let segs = parse_path("M-1.5-2.5L.5.5L1e1,2E-1");
        assert_eq!(
            segs,
            vec![
                Segment::MoveTo(-1.5, -2.5),
                Segment::LineTo(0.5, 0.5),
                Segment::LineTo(10.0, 0.2)
            ]
        );
        assert_eq!(parse_path("M 0 0 L 5 x 7"), vec![Segment::MoveTo(0.0, 0.0)]);
        assert!(parse_path("").is_empty());
        assert!(parse_path("garbage").is_empty());
        assert_eq!(parse_path("M 0 0 L 1e999 0"), vec![Segment::MoveTo(0.0, 0.0)]);
    }
}
