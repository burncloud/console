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
                let radius = if land { 1.55 } else { 0.38 };
                let class = if land { "world-land" } else { "world-sea-dot" };
                let _ = write!(
                    marks,
                    "<circle class=\"{class}\" cx=\"{sx:.1}\" cy=\"{sy:.1}\" r=\"{radius:.2}\"/>"
                );
            }
            lon += if land_step(lat) { 2.4 } else { 3.2 };
        }
        lat += 2.6;
    }
    marks
}

fn land_step(lat: f64) -> bool {
    lat.abs() < 72.0
}

fn arc_path(map: Projection, hub: Point) -> String {
    let mut path = String::new();
    for step in 0..=24 {
        let t = f64::from(step) / 24.0;
        let (sx, sy) = xy(map.curve(hub, t));
        if step == 0 {
            let _ = write!(path, "M{sx:.1} {sy:.1}");
        } else {
            let _ = write!(path, "L{sx:.1} {sy:.1}");
        }
    }
    path
}

fn beacons(map: Projection) -> String {
    let mut marks = String::new();
    let (origin, _) = map.project(map.origin);
    let (ox, oy) = xy(origin);
    let _ = write!(
        marks,
        "<circle class=\"world-origin\" cx=\"{ox:.1}\" cy=\"{oy:.1}\" r=\"3.6\"/>"
    );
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
    let mut path = String::new();
    for hub in map.hubs {
        if map.project(hub).1 < 0.0 {
            continue;
        }
        path.push_str(&arc_path(map, hub));
    }
    path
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
        "<svg id=\"globe\" class=\"world-svg\" viewBox=\"0 0 400 460\" role=\"img\" aria-hidden=\"true\" focusable=\"false\"><defs><radialGradient id=\"world-fill\" cx=\"36%\" cy=\"30%\" r=\"72%\"><stop offset=\"0%\" stop-color=\"#123a86\"/><stop offset=\"55%\" stop-color=\"#07183f\"/><stop offset=\"100%\" stop-color=\"#030b22\"/></radialGradient><radialGradient id=\"world-glow\" cx=\"50%\" cy=\"50%\" r=\"50%\"><stop offset=\"62%\" stop-color=\"#4d8dff\" stop-opacity=\"0\"/><stop offset=\"100%\" stop-color=\"#8fd0ff\" stop-opacity=\".7\"/></radialGradient><filter id=\"world-soft\"><feGaussianBlur stdDeviation=\"1.4\"/></filter><clipPath id=\"world-clip\"><circle cx=\"200\" cy=\"200\" r=\"148\"/></clipPath></defs><ellipse class=\"world-orbit\" cx=\"200\" cy=\"200\" rx=\"188\" ry=\"62\"/><ellipse class=\"world-orbit alt\" cx=\"200\" cy=\"200\" rx=\"168\" ry=\"78\"/><circle class=\"world-halo\" cx=\"200\" cy=\"200\" r=\"168\"/><circle class=\"world-sea\" cx=\"200\" cy=\"200\" r=\"148\"/><g clip-path=\"url(#world-clip)\">{}</g><path class=\"world-arc\" d=\"{}\"/>{}<path class=\"world-wave\" d=\"M8 392 C 70 360, 120 430, 190 404 S 310 360, 392 398\"/><path class=\"world-wave alt\" d=\"M0 418 C 80 386, 140 448, 210 420 S 330 378, 400 416\"/></svg>",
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
            assert!(svg.contains("world-origin"), "{}", region.code);
            assert!(svg.contains("world-arc"), "{}", region.code);
            assert!(svg.contains("world-wave"), "{}", region.code);
            assert!(!svg.contains("NaN"), "{}", region.code);
        }
    }
}
