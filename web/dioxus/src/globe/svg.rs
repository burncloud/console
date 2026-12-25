//! Server-rendered dotted globe. First paint includes coast lights, glow, orbits and city beacons.
use super::{coasts, Point, Projection};
use crate::catalog::Region;
use std::fmt::Write as _;

fn xy(point: Point) -> (f64, f64) {
    (200.0 + point.0, 200.0 - point.1)
}

fn inside(lon: f64, lat: f64, rings: &[Vec<i16>]) -> bool {
    rings.iter().any(|ring| {
        let mut hit = false;
        let pts = ring.as_chunks::<2>().0;
        let mut prev = pts.last().copied().unwrap_or([0, 0]);
        for cur in pts {
            let (x1, y1) = (f64::from(prev[0]) / 100.0, f64::from(prev[1]) / 100.0);
            let (x2, y2) = (f64::from(cur[0]) / 100.0, f64::from(cur[1]) / 100.0);
            if (y1 > lat) != (y2 > lat) {
                let at = (x2 - x1) * (lat - y1) / (y2 - y1 + f64::EPSILON) + x1;
                if lon < at {
                    hit = !hit;
                }
            }
            prev = *cur;
        }
        hit
    })
}

fn coasts_markup(map: Projection) -> String {
    let Ok(rings) = coasts() else {
        return String::new();
    };
    let mut marks = String::new();
    for ring in rings {
        let pts = ring.as_chunks::<2>().0;
        let mut path = String::new();
        let mut drawing = false;
        for cur in pts {
            let lon = f64::from(cur[0]) / 100.0;
            let lat = f64::from(cur[1]) / 100.0;
            let ((x, y), depth) = map.project((lon, lat));
            if depth <= 0.02 {
                drawing = false;
                continue;
            }
            let (sx, sy) = xy((x, y));
            if drawing {
                let _ = write!(path, "L{sx:.1} {sy:.1}");
            } else {
                let _ = write!(path, "M{sx:.1} {sy:.1}");
                drawing = true;
            }
        }
        if !path.is_empty() {
            let _ = write!(marks, "<path class=\"world-coast\" d=\"{path}\"/>");
        }
    }
    marks
}

fn dots(map: Projection) -> String {
    let Ok(rings) = coasts() else {
        return String::new();
    };
    let mut marks = String::new();
    let mut lat = -80.0;
    while lat <= 80.0 {
        let mut lon = -180.0;
        while lon < 180.0 {
            let ((x, y), depth) = map.project((lon, lat));
            if depth > 0.08 {
                let land = inside(lon, lat, &rings);
                let (sx, sy) = xy((x, y));
                let radius = if land { 1.35 } else { 0.28 };
                let class = if land { "world-land" } else { "world-sea-dot" };
                let _ = write!(
                    marks,
                    "<circle class=\"{class}\" cx=\"{sx:.1}\" cy=\"{sy:.1}\" r=\"{radius:.2}\"/>"
                );
            }
            lon += 1.7;
        }
        lat += 1.7;
    }
    marks
}

fn arc_path(map: Projection, hub: Point) -> String {
    let mut path = String::new();
    for step in 0..=24 {
        let (sx, sy) = xy(map.curve(hub, f64::from(step) / 24.0));
        let _ = write!(path, "{}{sx:.1} {sy:.1}", if step == 0 { "M" } else { "L" });
    }
    path
}

fn beacons(map: Projection) -> String {
    let (ox, oy) = xy(map.project(map.origin).0);
    let mut marks =
        format!("<circle class=\"world-origin\" cx=\"{ox:.1}\" cy=\"{oy:.1}\" r=\"3.6\"/>");
    for hub in map.hubs {
        let (point, depth) = map.project(hub);
        if depth < 0.0 {
            continue;
        }
        let (hx, hy) = xy(point);
        let _ = write!(
            marks,
            "<circle class=\"world-hub\" cx=\"{hx:.1}\" cy=\"{hy:.1}\" r=\"2.1\"/>"
        );
    }
    marks
}

fn arcs(map: Projection) -> String {
    map.hubs
        .iter()
        .filter(|hub| map.project(**hub).1 >= 0.0)
        .map(|hub| arc_path(map, *hub))
        .collect()
}

#[must_use]
pub(crate) fn markup(region: Region) -> String {
    let Some((east, north)) = region.position.split_once(',') else {
        return String::new();
    };
    let (Ok(lon), Ok(lat)) = (east.parse::<f64>(), north.parse::<f64>()) else {
        return String::new();
    };
    let map = Projection::new(region.code, (lon, lat));
    format!(
        "<svg id=\"globe\" class=\"world-svg\" viewBox=\"0 0 400 460\" role=\"img\" aria-hidden=\"true\" focusable=\"false\"><defs><radialGradient id=\"world-fill\" cx=\"36%\" cy=\"30%\" r=\"72%\"><stop offset=\"0%\" stop-color=\"#123a86\"/><stop offset=\"55%\" stop-color=\"#07183f\"/><stop offset=\"100%\" stop-color=\"#030b22\"/></radialGradient><radialGradient id=\"world-glow\" cx=\"50%\" cy=\"50%\" r=\"50%\"><stop offset=\"62%\" stop-color=\"#4d8dff\" stop-opacity=\"0\"/><stop offset=\"100%\" stop-color=\"#8fd0ff\" stop-opacity=\".7\"/></radialGradient><filter id=\"world-soft\"><feGaussianBlur stdDeviation=\"1.4\"/></filter><clipPath id=\"world-clip\"><circle cx=\"200\" cy=\"200\" r=\"148\"/></clipPath></defs><ellipse class=\"world-orbit\" cx=\"200\" cy=\"200\" rx=\"188\" ry=\"62\"/><ellipse class=\"world-orbit alt\" cx=\"200\" cy=\"200\" rx=\"168\" ry=\"78\"/><circle class=\"world-halo\" cx=\"200\" cy=\"200\" r=\"156\"/><circle class=\"world-sea\" cx=\"200\" cy=\"200\" r=\"148\"/><g clip-path=\"url(#world-clip)\">{}{}</g><path class=\"world-arc\" d=\"{}\"/>{}<path class=\"world-wave\" d=\"M-20 404 C 60 368, 130 438, 200 408 S 330 362, 420 404\"/><path class=\"world-wave alt\" d=\"M-30 428 C 70 392, 150 452, 220 422 S 340 378, 430 422\"/></svg>",
        coasts_markup(map),
        dots(map),
        arcs(map),
        beacons(map)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::REGIONS;

    #[test]
    fn every_locale_globe_contains_land_and_the_origin_city() {
        for region in REGIONS {
            let svg = markup(*region);
            assert!(svg.contains("id=\"globe\""), "{}", region.code);
            assert!(svg.contains("world-land"), "{}", region.code);
            assert!(svg.contains("world-coast"), "{}", region.code);
            assert!(svg.contains("world-origin"), "{}", region.code);
            assert!(svg.contains("world-arc"), "{}", region.code);
            assert!(svg.contains("world-wave"), "{}", region.code);
            assert!(!svg.contains("NaN"), "{}", region.code);
        }
    }
}
