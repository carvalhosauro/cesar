//! G2 ("squircle") rounded-rectangle geometry, using Figma's corner-smoothing
//! construction: cubic → circular arc → cubic per corner, so curvature ramps up
//! from zero instead of jumping like a plain circular corner (G1).

/// Smoothing used by every Cesar corner (Figma "corner smoothing" 60%, close to iOS).
pub const CORNER_SMOOTHING: f64 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    MoveTo(Pt),
    LineTo(Pt),
    CubicTo(Pt, Pt, Pt),
    /// Always the small arc, clockwise.
    ArcTo {
        radius: f64,
        to: Pt,
    },
}

/// Inner radius of a rounded shape nested `gap` inside one of radius `outer`.
pub fn concentric(outer: f64, gap: f64) -> f64 {
    (outer - gap).max(0.0)
}

struct Corner {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    p: f64,
    arc_len: f64,
    r: f64,
}

fn corner_params(radius: f64, smoothing: f64, budget: f64) -> Option<Corner> {
    let r = radius.min(budget);
    if r <= 0.0 {
        return None;
    }
    let p = ((1.0 + smoothing) * r).min(budget);
    let smoothing = smoothing.min(budget / r - 1.0).max(0.0);
    let arc_measure = 90.0 * (1.0 - smoothing);
    let arc_len = (arc_measure / 2.0).to_radians().sin() * r * std::f64::consts::SQRT_2;
    let alpha = (90.0 - arc_measure) / 2.0;
    let p3_p4 = r * (alpha / 2.0).to_radians().tan();
    let beta = 45.0 * smoothing;
    let c = p3_p4 * beta.to_radians().cos();
    let d = c * beta.to_radians().tan();
    let b = (p - arc_len - c - d) / 3.0;
    Some(Corner {
        a: 2.0 * b,
        b,
        c,
        d,
        p,
        arc_len,
        r,
    })
}

/// Side of the square at each corner that holds the curve (the rest of the outline is
/// straight edges). 0 when the shape has no rounding.
pub fn corner_extent(width: f64, height: f64, radius: f64, smoothing: f64) -> f64 {
    corner_params(radius, smoothing, width.min(height) / 2.0).map_or(0.0, |k| k.p)
}

/// An axis-aligned rectangle: x, y, width, height.
pub type Rect = (f64, f64, f64, f64);

/// How `SquircleBin` clips a large child: three rectangle bands, plus four `side`×`side`
/// corner squares at the widget's corners that go through the curve.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipPlan {
    pub bands: [Rect; 3],
    pub side: f64,
}

/// `None` when the corners take most of the box (clip with one fill instead).
pub fn clip_plan(width: f64, height: f64, radius: f64, smoothing: f64) -> Option<ClipPlan> {
    let curve = corner_extent(width, height, radius, smoothing);
    if curve <= 0.0 {
        return None;
    }
    // One spare pixel past the curve: neighbours overlap there, on a straight edge.
    let side = curve.ceil() + 1.0;
    if 2.0 * side >= width.min(height) {
        return None;
    }
    let inner_w = width - 2.0 * side + 2.0;
    Some(ClipPlan {
        bands: [
            (0.0, side - 1.0, width, height - 2.0 * side + 2.0),
            (side - 1.0, 0.0, inner_w, side),
            (side - 1.0, height - side, inner_w, side),
        ],
        side,
    })
}

/// Closed clockwise outline of a `width`×`height` rectangle with G2 corners,
/// starting with a `MoveTo` on the top edge. Layout: `MoveTo`, then per corner
/// (top-right, bottom-right, bottom-left, top-left) `CubicTo, ArcTo, CubicTo, LineTo`.
pub fn squircle(width: f64, height: f64, radius: f64, smoothing: f64) -> Vec<Seg> {
    let Some(k) = corner_params(radius, smoothing, width.min(height) / 2.0) else {
        let pt = |x, y| Pt { x, y };
        return vec![
            Seg::MoveTo(pt(0.0, 0.0)),
            Seg::LineTo(pt(width, 0.0)),
            Seg::LineTo(pt(width, height)),
            Seg::LineTo(pt(0.0, height)),
            Seg::LineTo(pt(0.0, 0.0)),
        ];
    };
    // Corner deltas in the top-right frame; the other corners rotate them 90° clockwise.
    let (a, b, c, d, l) = (k.a, k.b, k.c, k.d, k.arc_len);
    let abc = a + b + c;
    let first = [(a, 0.0), (a + b, 0.0), (abc, d)];
    let arc = (l, l);
    let last = [(d, c), (d, b + c), (d, abc)];
    let starts = [
        Pt { x: width - k.p, y: 0.0 },
        Pt {
            x: width,
            y: height - k.p,
        },
        Pt { x: k.p, y: height },
        Pt { x: 0.0, y: k.p },
    ];
    let rot = |(x, y): (f64, f64), turns: usize| (0..turns).fold((x, y), |(x, y), _| (-y, x));
    let at = |o: Pt, v: (f64, f64)| Pt {
        x: o.x + v.0,
        y: o.y + v.1,
    };

    let mut segs = vec![Seg::MoveTo(starts[0])];
    for (turn, &start) in starts.iter().enumerate() {
        let c1 = at(start, rot(first[0], turn));
        let c2 = at(start, rot(first[1], turn));
        let e1 = at(start, rot(first[2], turn));
        segs.push(Seg::CubicTo(c1, c2, e1));
        let e2 = at(e1, rot(arc, turn));
        segs.push(Seg::ArcTo { radius: k.r, to: e2 });
        let d1 = at(e2, rot(last[0], turn));
        let d2 = at(e2, rot(last[1], turn));
        let e3 = at(e2, rot(last[2], turn));
        segs.push(Seg::CubicTo(d1, d2, e3));
        segs.push(Seg::LineTo(starts[(turn + 1) % 4]));
    }
    segs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dist(a: Pt, b: Pt) -> f64 {
        ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
    }

    fn end_point(s: &Seg) -> Pt {
        match *s {
            Seg::MoveTo(p) | Seg::LineTo(p) | Seg::CubicTo(_, _, p) => p,
            Seg::ArcTo { to, .. } => to,
        }
    }

    fn points(segs: &[Seg]) -> Vec<Pt> {
        segs.iter()
            .flat_map(|s| match *s {
                Seg::MoveTo(p) | Seg::LineTo(p) => vec![p],
                Seg::CubicTo(a, b, c) => vec![a, b, c],
                Seg::ArcTo { to, .. } => vec![to],
            })
            .collect()
    }

    /// Point where segment `i` starts (= end of segment `i - 1`).
    fn start_of(segs: &[Seg], i: usize) -> Pt {
        end_point(&segs[i - 1])
    }

    /// Top-right corner = segments 1 (cubic), 2 (arc), 3 (cubic).
    fn start_of_corner(segs: &[Seg], corner: usize) -> Pt {
        start_of(segs, 1 + corner * 4)
    }

    fn end_of_corner(segs: &[Seg], corner: usize) -> Pt {
        end_point(&segs[3 + corner * 4])
    }

    fn cubic_end_tangent(segs: &[Seg], i: usize) -> (f64, f64) {
        match segs[i] {
            Seg::CubicTo(_, c2, p) => (p.x - c2.x, p.y - c2.y),
            _ => panic!("segment {i} is not a cubic"),
        }
    }

    /// Clockwise tangent of the circle of radius `r` through the arc's start and end.
    fn arc_start_tangent(segs: &[Seg], i: usize, r: f64) -> (f64, f64) {
        let a = start_of(segs, i);
        let b = end_point(&segs[i]);
        let (mx, my) = ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let half = (dx * dx + dy * dy).sqrt() / 2.0;
        let h = (r * r - half * half).max(0.0).sqrt();
        let (nx, ny) = (-dy / (2.0 * half), dx / (2.0 * half));
        let center = Pt {
            x: mx + nx * h,
            y: my + ny * h,
        };
        let (rx, ry) = (a.x - center.x, a.y - center.y);
        (-ry, rx) // clockwise in screen coordinates (y down)
    }

    fn angle_between(a: (f64, f64), b: (f64, f64)) -> f64 {
        let dot = a.0 * b.0 + a.1 * b.1;
        let n = (a.0.hypot(a.1)) * (b.0.hypot(b.1));
        (dot / n).clamp(-1.0, 1.0).acos()
    }

    #[test]
    fn path_is_closed_and_inside_bounds() {
        for &(w, h, r) in &[(100.0, 60.0, 14.0), (20.0, 20.0, 50.0), (300.0, 40.0, 16.0)] {
            let s = squircle(w, h, r, CORNER_SMOOTHING);
            let Seg::MoveTo(first) = s[0] else {
                panic!("must start with MoveTo")
            };
            assert!(dist(first, end_point(s.last().unwrap())) < 1e-9);
            assert!(
                points(&s)
                    .iter()
                    .all(|p| p.x >= -1e-9 && p.x <= w + 1e-9 && p.y >= -1e-9 && p.y <= h + 1e-9)
            );
        }
    }

    #[test]
    fn smoothing_extends_corner_to_1_6_r() {
        let s = squircle(200.0, 200.0, 10.0, 0.6);
        assert!(
            dist(
                match s[0] {
                    Seg::MoveTo(p) => p,
                    _ => panic!(),
                },
                Pt { x: 184.0, y: 0.0 }
            ) < 1e-9
        );
    }

    #[test]
    fn zero_smoothing_is_a_plain_circular_corner() {
        let s = squircle(100.0, 100.0, 10.0, 0.0);
        assert!(dist(start_of_corner(&s, 0), Pt { x: 90.0, y: 0.0 }) < 1e-9);
        assert!(dist(end_of_corner(&s, 0), Pt { x: 100.0, y: 10.0 }) < 1e-9);
    }

    #[test]
    fn tangent_is_continuous_between_cubic_and_arc() {
        let s = squircle(200.0, 200.0, 20.0, 0.6);
        assert!(angle_between(cubic_end_tangent(&s, 1), arc_start_tangent(&s, 2, 20.0)) < 1e-6);
    }

    #[test]
    fn zero_radius_is_a_rectangle() {
        assert!(
            squircle(10.0, 10.0, 0.0, 0.6)
                .iter()
                .all(|s| matches!(s, Seg::MoveTo(_) | Seg::LineTo(_)))
        );
    }

    #[test]
    fn corner_extent_matches_corner_params() {
        assert!((corner_extent(800.0, 600.0, 6.0, 0.6) - 9.6).abs() < 1e-9);
        // A narrow box limits the corner to half its smaller side.
        assert!((corner_extent(10.0, 100.0, 6.0, 0.6) - 5.0).abs() < 1e-9);
        assert_eq!(corner_extent(100.0, 100.0, 0.0, 0.6), 0.0);
    }

    #[test]
    fn corner_patches_cover_the_curve() {
        for &(w, h, r) in &[(800.0, 600.0, 6.0), (300.0, 40.0, 16.0), (64.0, 64.0, 30.0)] {
            let e = corner_extent(w, h, r, CORNER_SMOOTHING);
            let on_edge =
                |p: &Pt| p.x.abs() < 1e-9 || (p.x - w).abs() < 1e-9 || p.y.abs() < 1e-9 || (p.y - h).abs() < 1e-9;
            let in_corner =
                |p: &Pt| (p.x <= e + 1e-9 || p.x >= w - e - 1e-9) && (p.y <= e + 1e-9 || p.y >= h - e - 1e-9);
            // Control points bound each cubic (convex hull); arcs stay between their ends.
            let off_edge: Vec<Pt> = points(&squircle(w, h, r, CORNER_SMOOTHING))
                .into_iter()
                .filter(|p| !on_edge(p))
                .collect();
            assert!(!off_edge.is_empty());
            assert!(off_edge.iter().all(in_corner), "{w}x{h} r{r}: {off_edge:?}");
        }
    }

    fn covered(plan: &ClipPlan, w: f64, h: f64, x: f64, y: f64) -> bool {
        let inside = |&(rx, ry, rw, rh): &Rect| x >= rx && x <= rx + rw && y >= ry && y <= ry + rh;
        let e = plan.side;
        let corners = [
            (0.0, 0.0, e, e),
            (w - e, 0.0, e, e),
            (0.0, h - e, e, e),
            (w - e, h - e, e, e),
        ];
        plan.bands.iter().any(inside) || corners.iter().any(inside)
    }

    #[test]
    fn clip_plan_covers_the_box() {
        let (w, h) = (801.0, 603.0);
        let plan = clip_plan(w, h, 6.0, CORNER_SMOOTHING).expect("big box");
        for i in 0..=400 {
            for j in 0..=300 {
                let (x, y) = (w * f64::from(i) / 400.0, h * f64::from(j) / 300.0);
                assert!(covered(&plan, w, h, x, y), "gap at {x},{y}");
            }
        }
    }

    #[test]
    fn clip_plan_seams_overlap_away_from_the_curve() {
        // Neighbouring regions overlap by 1 px, so at fractional scale no antialiased
        // seam shows the background; the overlap lies where the outline is straight.
        let (w, h, r) = (800.0, 600.0, 6.0);
        let curve = corner_extent(w, h, r, CORNER_SMOOTHING);
        let plan = clip_plan(w, h, r, CORNER_SMOOTHING).expect("big box");
        let [mid, top, bottom] = plan.bands;
        assert!(curve <= plan.side - 1.0);
        assert!(mid.1 <= plan.side - 1.0 && mid.1 + mid.3 >= h - plan.side + 1.0);
        assert!(top.0 <= plan.side - 1.0 && top.0 + top.2 >= w - plan.side + 1.0);
        assert_eq!((top.1, top.3), (0.0, plan.side));
        assert_eq!((bottom.1 + bottom.3, bottom.0, bottom.2), (h, top.0, top.2));
        // The bands never reach into the curved part of a corner.
        assert!(mid.1 >= curve && top.0 >= curve);
    }

    #[test]
    fn clip_plan_gives_up_on_small_boxes() {
        assert_eq!(clip_plan(30.0, 30.0, 10.0, CORNER_SMOOTHING), None);
        assert_eq!(clip_plan(300.0, 300.0, 0.0, CORNER_SMOOTHING), None);
    }

    #[test]
    fn concentric_radii() {
        assert_eq!(concentric(14.0, 8.0), 6.0);
        assert_eq!(concentric(6.0, 8.0), 0.0);
    }
}
