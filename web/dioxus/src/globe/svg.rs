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
            if (y1 > lat) != (y2 > lat)
                && lon < (x2 - x1) * (lat - y1) / (y2 - y1 + f64::EPSILON) + x1
            {
                hit = !hit;
            }
            prev = *cur;
        }
        hit
    })
}

fn stroke(map: Projection, points: impl IntoIterator<Item = Point>) -> String {
    let mut path = String::new();
    let mut drawing = false;
    for point in points {
        let ((x, y), depth) = map.project(point);
        if depth <= 0.02 {
            drawing = false;
            continue;
        }
        let (sx, sy) = xy((x, y));
        let _ = write!(path, "{}{sx:.1} {sy:.1}", if drawing { "L" } else { "M" });
        drawing = true;
    }
    path
}

fn coasts_markup(map: Projection) -> String {
    let Ok(rings) = coasts() else {
        return String::new();
    };
    let mut marks = String::new();
    for ring in rings {
        let path = stroke(
            map,
            ring.as_chunks::<2>()
                .0
                .iter()
                .map(|c| (f64::from(c[0]) / 100.0, f64::from(c[1]) / 100.0)),
        );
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
    let mut lat = -78.0_f64;
    while lat <= 78.0 {
        let step = 1.28 / lat.to_radians().cos().max(0.28);
        let mut lon = -180.0;
        while lon < 180.0 {
            let ((x, y), depth) = map.project((lon, lat));
            if depth > 0.05 && inside(lon, lat, &rings) {
                let (sx, sy) = xy((x, y));
                let _ = write!(
                    marks,
                    "<circle class=\"world-land\" cx=\"{sx:.1}\" cy=\"{sy:.1}\" r=\"{:.2}\"/>",
                    0.72 + 0.55 * depth
                );
            }
            lon += step;
        }
        lat += 1.28;
    }
    marks
}

fn beacons(map: Projection) -> String {
    let mut marks = String::new();
    for (hub, major) in std::iter::once((map.origin, true)).chain(map.hubs.map(|hub| (hub, false)))
    {
        let (point, depth) = map.project(hub);
        if !major && depth < 0.0 {
            continue;
        }
        let (hx, hy) = xy(point);
        let (halo, core, class) = if major {
            (11.0, 3.4, "world-origin")
        } else {
            (7.0, 2.2, "world-hub")
        };
        let _ = write!(marks, "<circle class=\"world-halo-city\" cx=\"{hx:.1}\" cy=\"{hy:.1}\" r=\"{halo}\"/><circle class=\"{class}\" cx=\"{hx:.1}\" cy=\"{hy:.1}\" r=\"{core}\"/>");
    }
    marks
}

fn arcs(map: Projection) -> String {
    let mut marks = String::new();
    for hub in map.hubs {
        if map.project(hub).1 < 0.0 {
            continue;
        }
        for step in 0..=24 {
            let (sx, sy) = xy(map.curve(hub, f64::from(step) / 24.0));
            let _ = write!(
                marks,
                "{}{sx:.1} {sy:.1}",
                if step == 0 { "M" } else { "L" }
            );
        }
    }
    marks
}

fn waves() -> String {
    let mut marks = String::from("<svg class=\"hero-wave\" viewBox=\"0 0 1200 180\" preserveAspectRatio=\"none\" aria-hidden=\"true\">");
    for j in 0..18 {
        let p = f64::from(j) / 17.0;
        let mut path = String::new();
        for n in 0..=60 {
            let t = f64::from(n) / 60.0;
            let dip = ((t - 0.74).abs() * 6.0).min(1.0);
            let y = 92.0
                + 180.0
                    * ((p - 0.5) * 0.16
                        + dip
                            * (0.11 * (t * 16.5 + p * 2.8 - 1.28).sin() - 0.08
                                + 0.05 * (t * 24.0 - p * 2.3 + 0.8).sin()));
            let _ = write!(
                path,
                "{}{:.1} {y:.1}",
                if n == 0 { "M" } else { "L" },
                t * 1200.0
            );
        }
        let _ = write!(
            marks,
            "<path class=\"world-wave\" d=\"{path}\" opacity=\"{:.2}\"/>",
            0.18 + 0.42 * (1.0 - p)
        );
    }
    marks.push_str("</svg>");
    marks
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
        "<svg id=\"globe\" class=\"world-svg\" viewBox=\"0 0 400 400\" role=\"img\" aria-hidden=\"true\" focusable=\"false\"><defs><radialGradient id=\"world-fill\" cx=\"34%\" cy=\"28%\" r=\"74%\"><stop offset=\"0%\" stop-color=\"#0b4da4\"/><stop offset=\"42%\" stop-color=\"#07183f\"/><stop offset=\"100%\" stop-color=\"#030c28\"/></radialGradient><radialGradient id=\"world-glow\" cx=\"50%\" cy=\"50%\" r=\"50%\"><stop offset=\"78%\" stop-color=\"#4d8dff\" stop-opacity=\"0\"/><stop offset=\"92%\" stop-color=\"#6eb6ff\" stop-opacity=\".42\"/><stop offset=\"100%\" stop-color=\"#d7f4ff\" stop-opacity=\".8\"/></radialGradient><radialGradient id=\"world-rim\" cx=\"32%\" cy=\"24%\" r=\"78%\"><stop offset=\"0%\" stop-color=\"#f1fcff\"/><stop offset=\"45%\" stop-color=\"#62bcff\"/><stop offset=\"100%\" stop-color=\"#7a6cff\"/></radialGradient><clipPath id=\"world-clip\"><circle cx=\"200\" cy=\"200\" r=\"148\"/></clipPath></defs><circle class=\"world-air\" cx=\"200\" cy=\"200\" r=\"162\"/><ellipse class=\"world-orbit\" cx=\"200\" cy=\"200\" rx=\"186\" ry=\"58\" transform=\"rotate(-16 200 200)\"/><ellipse class=\"world-orbit alt\" cx=\"200\" cy=\"200\" rx=\"168\" ry=\"42\" transform=\"rotate(22 200 200)\"/><circle class=\"world-sea\" cx=\"200\" cy=\"200\" r=\"148\"/><g clip-path=\"url(#world-clip)\"><ellipse class=\"world-grid\" cx=\"200\" cy=\"200\" rx=\"148\" ry=\"52\"/><ellipse class=\"world-grid\" cx=\"200\" cy=\"200\" rx=\"62\" ry=\"148\"/>{}{}</g><circle class=\"world-rim\" cx=\"200\" cy=\"200\" r=\"148\"/><path class=\"world-arc\" d=\"{}\"/>{}</svg>{}",
        coasts_markup(map), dots(map), arcs(map), beacons(map), waves()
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
            assert!(
                svg.contains("id=\"globe\"")
                    && svg.contains("world-land")
                    && svg.contains("world-coast")
                    && svg.contains("world-origin")
                    && svg.contains("world-arc")
                    && svg.contains("hero-wave")
                    && !svg.contains("NaN"),
                "{}",
                region.code
            );
        }
    }
}
