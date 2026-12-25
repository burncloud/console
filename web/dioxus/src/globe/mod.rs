//! Orthographic projection for the Dioxus globe. All coordinates use
//! longitude first and latitude second, in degrees east and north.
//! Coastline data from Natural Earth 1:110m via vega-datasets uses hundredths of a degree.
#[cfg(target_arch = "wasm32")]
mod canvas;
#[cfg(target_arch = "wasm32")]
mod modern;
#[cfg(not(target_arch = "wasm32"))]
mod paint;
#[cfg(target_arch = "wasm32")]
mod phosphor;
#[cfg(not(target_arch = "wasm32"))]
mod svg;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use paint::SCRIPT as PAINT;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use svg::markup;
#[cfg(target_arch = "wasm32")]
pub(crate) fn markup(_region: crate::catalog::Region) -> String {
    String::new()
}

type Point = (f64, f64);
#[derive(Clone, Copy)]
struct Projection {
    center: Point,
    origin: Point,
    hubs: [Point; 9],
}

impl Projection {
    fn new(code: &str, origin: Point) -> Self {
        let asia = [
            (-0.13, 51.51),
            (139.69, 35.68),
            (77.21, 28.61),
            (103.82, 1.35),
            (55.27, 25.20),
            (151.21, -33.87),
            (37.62, 55.75),
            (126.98, 37.57),
            (36.82, -1.29),
        ];
        let east = [
            (151.21, -33.87),
            (126.98, 37.57),
            (116.41, 39.90),
            (103.82, 1.35),
            (72.88, 19.08),
            (100.5, 13.76),
            (120.98, 14.6),
            (105.83, 21.03),
            (174.76, -36.85),
        ];
        let (center, mut hubs) = match code {
            "en" => (
                (-81., 26.),
                [
                    (-149.9, 61.22),
                    (-74.01, 40.71),
                    (-99.13, 19.43),
                    (-74.07, 4.71),
                    (-0.13, 51.51),
                    (-46.63, -23.55),
                    (-21.94, 64.15),
                    (-17.45, 14.69),
                    (3.38, 6.52),
                ],
            ),
            "zh-cn" | "zh-tw" | "vi" => ((99., 29.), asia),
            "ja" | "ko" => ((119., 23.), east),
            "pt" => (
                (-44., 0.),
                [
                    (-122.42, 37.77),
                    (-74.01, 40.71),
                    (-99.13, 19.43),
                    (-74.07, 4.71),
                    (-0.13, 51.51),
                    (-70.66, -33.45),
                    (-17.45, 14.69),
                    (3.38, 6.52),
                    (18.42, -33.93),
                ],
            ),
            "ar" | "fa" => (
                (64., 22.),
                [
                    (-0.13, 51.51),
                    (139.69, 35.68),
                    (77.21, 28.61),
                    (103.82, 1.35),
                    (116.4, 39.9),
                    (18.42, -33.93),
                    (37.62, 55.75),
                    (126.98, 37.57),
                    (36.82, -1.29),
                ],
            ),
            _ => (
                (9., 27.),
                [
                    (-73.99, 40.72),
                    (-46.63, -23.55),
                    (-17.45, 14.69),
                    (36.82, -1.29),
                    (55.27, 25.20),
                    (77.21, 28.61),
                    (28.98, 41.01),
                    (24.94, 60.17),
                    (18.42, -33.93),
                ],
            ),
        };
        if code == "ko" {
            hubs[1] = (139.69, 35.68);
        }
        if code == "vi" {
            hubs[2] = (116.41, 39.90);
        }
        if code == "tr" {
            hubs[6] = (-0.13, 51.51);
        }
        Self {
            center,
            origin,
            hubs,
        }
    }

    fn project(self, (lon, lat): Point) -> (Point, f64) {
        let (east, depth) = (lon - self.center.0).to_radians().sin_cos();
        let (north, radius) = lat.to_radians().sin_cos();
        let (sin, cos) = self.center.1.to_radians().sin_cos();
        let z = radius * depth;
        (
            (200. * radius * east, 200. * (sin * z - cos * north)),
            cos * z + sin * north,
        )
    }
    fn curve(self, hub: Point, t: f64) -> Point {
        let ((x, y), _) = self.project(self.origin);
        let ((to_x, to_y), _) = self.project(hub);
        let distance = (to_x - x).hypot(to_y - y);
        let cx = x.midpoint(to_x) + if to_x > x { 0.17 } else { -0.14 } * distance;
        let cy = y.midpoint(to_y) - distance * if to_y > y { 0.28 } else { 0.44 };
        let inverse = 1. - t;
        (
            inverse * inverse * x + 2. * inverse * t * cx + t * t * to_x,
            inverse * inverse * y + 2. * inverse * t * cy + t * t * to_y,
        )
    }
}

fn coasts() -> serde_json::Result<Vec<Vec<i16>>> {
    serde_json::from_str(include_str!("coasts.json"))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::REGIONS;
    #[test]
    fn every_arc_leaves_the_selected_city_and_lands_on_the_visible_hemisphere() {
        for r in REGIONS {
            let (east, north) = r.position.split_once(',').unwrap();
            let map = Projection::new(r.code, (east.parse().unwrap(), north.parse().unwrap()));
            let (origin, depth) = map.project(map.origin);
            assert!(depth > 0.);
            for hub in map.hubs {
                let (target, z) = map.project(hub);
                assert!(z > 0., "{} {hub:?}", r.code);
                assert!(
                    (origin.0 - target.0).hypot(origin.1 - target.1) > 1.,
                    "{} {hub:?}",
                    r.code
                );
                assert_eq!(map.curve(hub, 0.), origin);
                assert_eq!(map.curve(hub, 1.), target);
            }
        }
    }
    #[test]
    fn coastline_rings_are_complete() {
        let rings = coasts().unwrap();
        assert_eq!(rings.len(), 128);
        for ring in rings {
            assert!(ring.len() >= 6 && ring.len() % 2 == 0);
            for point in ring.as_chunks::<2>().0 {
                assert!(point[0].abs() <= 18000 && point[1].abs() <= 9000);
            }
        }
    }
}
