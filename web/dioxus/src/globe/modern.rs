//! Night and daylight versions share the same graticule, satellite orbits and ribbons.
use super::canvas::{colors, random, Draw, Frame};
use super::Point;
use std::f64::consts::{PI, TAU};

pub fn paint(frame: &Frame) -> Draw {
    let day = frame.palette == "day";
    let ctx = &frame.ctx;
    let (width, height) = frame.size;
    let mut rnd = random(43864);
    for _ in 0..if frame.compact { 256 } else { 840 } {
        let x = width * rnd();
        let y = height * rnd();
        if (!frame.compact && x / width < 0.31)
            || (x - frame.center.0).hypot(y - frame.center.1) < frame.radius
        {
            continue;
        }
        let intensity = rnd().powi(4);
        let fade = if frame.compact {
            1.
        } else {
            ((x / width - 0.31) * 3.8).min(1.)
        };
        ctx.set_global_alpha(
            (0.16 + 0.8 * intensity) * fade.min(y / height * 7.).min((1. - y / height) * 7.),
        );
        frame.dot(
            (x, y),
            0.28 + 0.89 * intensity,
            if day { "#4c71c8" } else { "#a5c3ff" },
        )?;
        if intensity > 0.94 {
            frame.halo((x, y), 5., if day { "#4279ff" } else { "#8fcfff" }, 0.46)?;
        }
    }
    ctx.set_global_alpha(1.);
    frame.begin()?;
    let air = ctx.create_radial_gradient(0., 0., 199., 0., 0., 289.)?;
    colors(
        &air,
        &[
            (0., if day { "#387effad" } else { "#4084ffd9" }),
            (0.07, "#2664fc80"),
            (0.32, "#3460e633"),
            (1., "#4b79ff00"),
        ],
    )?;
    frame.circle((0., 0.), 289.)?;
    ctx.set_fill_style_canvas_gradient(&air);
    ctx.fill();
    frame.halo((-111., -140.), 181., "#399bff", 0.62)?;
    frame.halo((125., 110.), 168., "#6c41ff", 0.44)?;
    orbit(frame, -0.29, 270., 62., false)?;
    orbit(frame, 0.39, 245., 39., false)?;
    planet(frame, &mut rnd)?;
    frame.routes()?;
    orbit(frame, -0.29, 270., 62., true)?;
    for (i, hub) in frame.projection.hubs.into_iter().enumerate() {
        beacon(frame, frame.projection.project(hub).0, i == frame.active)?;
    }
    beacon(
        frame,
        frame.projection.project(frame.projection.origin).0,
        true,
    )?;
    frame.tag()?;
    ctx.restore();
    if !frame.inset {
        waves(frame, day)?;
    }
    Ok(())
}

fn planet(frame: &Frame, rnd: &mut impl FnMut() -> f64) -> Draw {
    let ctx = &frame.ctx;
    let sea = ctx.create_radial_gradient(58., 80., 0., 11., 8., 213.)?;
    colors(
        &sea,
        &[
            (0., "#030c28"),
            (0.48, "#061a4a"),
            (0.79, "#0a2c68"),
            (0.94, "#0b4da4"),
            (1., "#61beff"),
        ],
    )?;
    frame.circle((0., 0.), 200.)?;
    ctx.set_fill_style_canvas_gradient(&sea);
    ctx.fill();
    ctx.save();
    ctx.clip();
    frame.halo((-96., -154.), 292., "#45adff", 0.62)?;
    frame.halo((162., 112.), 196., "#6732f6", 0.73)?;
    frame.halo((24., 179.), 192., "#2446f3", 0.43)?;
    ctx.set_line_width(0.68);
    ctx.set_stroke_style_str("#6ebcff42");
    ctx.stroke_with_path(&frame.grid);
    ctx.save();
    ctx.clip_with_path_2d(&frame.coast);
    ctx.set_fill_style_str("#58a5ff23");
    ctx.fill_rect(-200., -200., 400., 400.);
    let dots = ctx.create_linear_gradient(-94., -186., 65., 185.);
    colors(
        &dots,
        &[
            (0., "#e9fbff"),
            (0.29, "#9ce3ff"),
            (0.66, "#518aff"),
            (0.87, "#919cff"),
            (1., "#c4d9ff"),
        ],
    )?;
    let mut lat = -1.56_f64;
    while lat < 1.57 {
        let v = 200. * lat.sin();
        let k = lat.cos();
        let mut lon = -1.56_f64;
        while lon < 1.57 {
            let u = 200. * k * lon.sin();
            let depth = lon.cos() * k;
            let brightness = rnd();
            ctx.set_global_alpha(0.67 + 0.33 * brightness);
            frame.circle((u, v), (0.87 + 0.51 * brightness) * (0.64 + 0.36 * depth))?;
            if brightness > 0.95 {
                ctx.set_fill_style_str("#d3f3ff");
            } else {
                ctx.set_fill_style_canvas_gradient(&dots);
            }
            ctx.fill();
            lon += 0.0176 / k.max(0.01);
        }
        lat += 0.0176;
    }
    ctx.restore();
    ctx.set_line_width(0.7);
    ctx.set_stroke_style_str("#99d6ff8c");
    ctx.stroke_with_path(&frame.coast);
    let haze = ctx.create_radial_gradient(0., 0., 143., 0., 0., 200.)?;
    colors(
        &haze,
        &[
            (0., "#5d92ff00"),
            (0.85, "#729fff33"),
            (0.96, "#85caff8f"),
            (1., "#bdedffde"),
        ],
    )?;
    frame.circle((0., 0.), 200.)?;
    ctx.set_fill_style_canvas_gradient(&haze);
    ctx.fill();
    ctx.restore();
    let rim = ctx.create_linear_gradient(-93., -176., 104., 162.);
    colors(
        &rim,
        &[
            (0., "#dcfaff"),
            (0.36, "#62bcff"),
            (0.73, "#516ffc"),
            (1., "#acaeff"),
        ],
    )?;
    ctx.set_stroke_style_canvas_gradient(&rim);
    ctx.set_line_width(1.65);
    ctx.stroke();
    ctx.save();
    ctx.set_global_composite_operation("lighter")?;
    frame.halo((-105., -170.), 68., "#59cbff", 0.82)?;
    frame.halo((-105., -170.), 13., "#f1fcff", 0.9)?;
    frame.halo((131., 150.), 41., "#634aff", 0.73)?;
    ctx.restore();
    Ok(())
}
fn orbit(frame: &Frame, tilt: f64, radius: f64, height: f64, front: bool) -> Draw {
    let ctx = &frame.ctx;
    ctx.save();
    ctx.rotate(tilt)?;
    let light = ctx.create_linear_gradient(-radius, 0., radius, 0.);
    colors(
        &light,
        &[
            (0., "#4e81ff"),
            (0.20, "#95cdfc"),
            (0.38, "#76afff8c"),
            (0.59, "#919dff83"),
            (0.82, "#bdcaff"),
            (1., "#7e69ff"),
        ],
    )?;
    ctx.set_global_alpha(if front { 0.83 } else { 0.36 });
    let angle = ((40000. - height * height) / (radius * radius - height * height))
        .sqrt()
        .acos();
    let (start, end) = if front {
        (-angle, PI + angle)
    } else {
        (0., TAU)
    };
    ctx.begin_path();
    ctx.ellipse(0., 0., radius, height, 0., start, end)?;
    ctx.set_stroke_style_canvas_gradient(&light);
    ctx.set_line_width(if front { 1.22 } else { 0.88 });
    ctx.stroke();
    if front {
        frame.stroke("#6da6ff28", 5.8);
        for (phase, size) in [(2.91_f64, 2.9), (0.86, 1.7), (0.16, 2.6)] {
            let point = (radius * phase.cos(), height * phase.sin());
            frame.halo(point, 16., "#468aff", 1.)?;
            frame.halo(point, 8., "#99d9ff", 1.)?;
            frame.dot(point, size, "#fff")?;
        }
    }
    ctx.restore();
    Ok(())
}
fn beacon(frame: &Frame, point: Point, major: bool) -> Draw {
    let ctx = &frame.ctx;
    ctx.save();
    ctx.set_global_composite_operation("lighter")?;
    frame.halo(point, if major { 30. } else { 16. }, "#2287ff", 0.98)?;
    if major {
        frame.ring(point, 10., "#e1f4ffad", 1.13)?;
        frame.ring(point, 16., "#9fcaff4d", 0.93)?;
        ctx.save();
        ctx.translate(point.0, point.1)?;
        ctx.scale(1., 0.09)?;
        frame.halo((0., 0.), 28., "#8edaff", 0.9)?;
        ctx.restore();
    }
    frame.halo(point, if major { 11. } else { 6. }, "#69caff", 0.7)?;
    frame.dot(point, if major { 4.1 } else { 2.6 }, "#f4ffff")?;
    ctx.restore();
    Ok(())
}
fn waves(frame: &Frame, day: bool) -> Draw {
    let ctx = &frame.ctx;
    let (width, height) = frame.size;
    let glow = ctx.create_linear_gradient(0., 0., width, 0.);
    if frame.compact {
        colors(
            &glow,
            &[
                (0., "#468cff91"),
                (0.46, "#597cff12"),
                (0.72, "#557eff55"),
                (1., "#947affbc"),
            ],
        )?;
    } else {
        colors(
            &glow,
            &[
                (0., "#427cff00"),
                (0.28, "#427cff00"),
                (0.5, "#318afe98"),
                (0.65, "#5998ff4d"),
                (0.83, "#607fff35"),
                (1., "#9677ffbf"),
            ],
        )?;
    }
    ctx.save();
    ctx.set_stroke_style_canvas_gradient(&glow);
    ctx.set_line_width(if frame.compact { 0.55 } else { 0.74 });
    for j in 0..38 {
        let p = f64::from(j) / 37.;
        ctx.set_global_alpha((0.32 + 0.49 * (1. - p)) * if day { 0.89 } else { 1. });
        ctx.begin_path();
        for n in 0..=200 {
            let u = f64::from(n) / 200.;
            let t = if frame.compact { 0.47 + 0.53 * u } else { u };
            let dip = ((t - 0.74).abs() * 6.).min(1.);
            let base = if frame.compact {
                frame.center.1 + frame.radius * 0.97
            } else {
                height * 0.933
            };
            let y = base
                + height
                    * ((p - 0.5) * 0.1
                        + dip
                            * (0.1 * (t * 16.5 + p * 2.8 - 1.28).sin() - 0.102
                                + 0.048 * (t * 24. - p * 2.3 + 0.8).sin()));
            ctx.line_to(u * width, y);
        }
        ctx.stroke();
    }
    ctx.restore();
    Ok(())
}
