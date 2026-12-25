//! Server-rendered orthographic globe. The first paint includes land, orbits and city arcs.
use super::{coasts, Point, Projection};
use crate::catalog::Region;
use std::fmt::Write as _;

fn xy(point: Point) -> (f64, f64) {
    (200.0 + point.0, 200.0 - point.1)
}

fn coast_path(map: Projection) -> String {
    let Ok(rings) = coasts() else {
        return String::new();
    };
    let mut path = String::new();
    for ring in rings {
        let mut drawing = false;
        let mut last = (0.0, 0.0);
        for cell in ring.as_chunks::<2>().0 {
            let ((x, y), depth) =
                map.project((f64::from(cell[0]) / 100.0, f64::from(cell[1]) / 100.0));
            if depth < 0.0 {
                if drawing {
                    path.push('Z');
                }
                drawing = false;
                continue;
            }
            let point = xy((x, y));
            if drawing && (point.0 - last.0).hypot(point.1 - last.1) > 48.0 {
                path.push('Z');
                drawing = false;
            }
            if drawing {
                let _ = write!(path, "L{:.1} {:.1}", point.0, point.1);
            } else {
                let _ = write!(path, "M{:.1} {:.1}", point.0, point.1);
                drawing = true;
            }
            last = point;
        }
        if drawing {
            path.push('Z');
        }
    }
    path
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

fn dots(map: Projection) -> String {
    let mut marks = String::new();
    let (origin, _) = map.project(map.origin);
    let (ox, oy) = xy(origin);
    let _ = write!(
        marks,
        "<circle class=\"world-origin\" cx=\"{ox:.1}\" cy=\"{oy:.1}\" r=\"4.2\"/>"
    );
    for hub in map.hubs {
        let (point, depth) = map.project(hub);
        if depth < 0.0 {
            continue;
        }
        let (hx, hy) = xy(point);
        let _ = write!(
            marks,
            "<circle class=\"world-hub\" cx=\"{hx:.1}\" cy=\"{hy:.1}\" r=\"2.4\"/>"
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
    let land = coast_path(map);
    let routes = arcs(map);
    let cities = dots(map);
    format!(
        "<svg id=\"globe\" class=\"world-svg\" viewBox=\"0 0 400 400\" role=\"img\" aria-hidden=\"true\" focusable=\"false\"><defs><radialGradient id=\"world-fill\" cx=\"38%\" cy=\"32%\" r=\"70%\"><stop offset=\"0%\" stop-color=\"#9fd0ff\"/><stop offset=\"42%\" stop-color=\"#2d6fe0\"/><stop offset=\"100%\" stop-color=\"#0b1d44\"/></radialGradient><radialGradient id=\"world-glow\" cx=\"50%\" cy=\"50%\" r=\"50%\"><stop offset=\"70%\" stop-color=\"#4d8dff\" stop-opacity=\"0\"/><stop offset=\"100%\" stop-color=\"#7eb6ff\" stop-opacity=\".55\"/></radialGradient><clipPath id=\"world-clip\"><circle cx=\"200\" cy=\"200\" r=\"148\"/></clipPath></defs><ellipse class=\"world-orbit\" cx=\"200\" cy=\"200\" rx=\"188\" ry=\"62\" /><ellipse class=\"world-orbit alt\" cx=\"200\" cy=\"200\" rx=\"168\" ry=\"78\" /><circle class=\"world-halo\" cx=\"200\" cy=\"200\" r=\"168\"/><circle class=\"world-sea\" cx=\"200\" cy=\"200\" r=\"148\"/><g clip-path=\"url(#world-clip)\"><path class=\"world-land\" d=\"{land}\"/></g><path class=\"world-arc\" d=\"{routes}\"/>{cities}</svg>"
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
            assert!(!svg.contains("NaN"), "{}", region.code);
        }
    }
}
