//! Phosphor wordmark, raster relief and terrain.
use super::canvas::{colors, random, Draw, Frame};
use std::f64::consts::PI;
use web_sys::{CanvasRenderingContext2d, Path2d};

pub fn title(ctx: &CanvasRenderingContext2d, frame: &Frame) -> Draw {
    let glyphs = [
        [252_u8, 254, 195, 195, 254, 195, 195, 254, 252],
        [195, 195, 195, 195, 195, 195, 195, 126, 60],
        [252, 254, 195, 195, 254, 252, 206, 199, 195],
        [195, 227, 243, 251, 219, 223, 207, 199, 195],
        [62, 127, 227, 192, 192, 192, 227, 127, 62],
        [192, 192, 192, 192, 192, 192, 192, 255, 255],
        [60, 126, 231, 195, 195, 195, 231, 126, 60],
        [248, 252, 206, 199, 195, 199, 206, 252, 248],
    ];
    let path = Path2d::new()?;
    for (i, glyph) in (0..).zip([0, 1, 2, 3, 4, 5, 6, 1, 7]) {
        for (row, data) in (0..).zip(glyphs[glyph]) {
            for x in 0..8 {
                if data & (128 >> x) != 0 {
                    path.rect(f64::from(9 * i + x) * 18., 21. * f64::from(row), 18.2, 21.2);
                }
            }
        }
    }
    let (_, text, high, _) = frame.ink();
    ctx.clear_rect(0., 0., 1460., 239.);
    ctx.save();
    ctx.translate(3., 10.)?;
    ctx.save();
    ctx.translate(9., 15.)?;
    ctx.set_fill_style_str(&format!("{high}59"));
    ctx.fill_with_path_2d(&path);
    ctx.restore();
    let ink = ctx.create_linear_gradient(0., 0., 0., 190.);
    colors(&ink, &[(0., text), (0.4, high), (1., &format!("{high}dc"))])?;
    ctx.set_fill_style_canvas_gradient(&ink);
    ctx.fill_with_path_2d(&path);
    ctx.clip_with_path_2d(&path);
    ctx.set_fill_style_str("#0110062c");
    for y in (8..189).step_by(11) {
        ctx.fill_rect(0., f64::from(y), 1460., 2.6);
    }
    ctx.restore();
    Ok(())
}
fn stars(frame: &Frame, rnd: &mut impl FnMut() -> f64) {
    let ctx = &frame.ctx;
    let (glow, _, high, _) = frame.ink();
    let (width, height) = frame.size;

    for _ in 0..if frame.compact { 151 } else { 384 } {
        let x = width * rnd();
        let y = height * (0.055 + 0.87 * rnd());
        if (!frame.compact && x < width * 0.39)
            || (x - frame.center.0).hypot(y - frame.center.1) < frame.radius
        {
            continue;
        }
        let brightness = rnd();
        ctx.set_fill_style_str(&format!(
            "{glow}{}",
            if brightness < 0.72 { "5c" } else { "a2" }
        ));
        ctx.fill_rect(x, y, brightness + 0.45, brightness + 0.45);
        if brightness > 0.965 {
            frame.line((x - 2.7, y), (x + 2.7, y), high, 0.72);
            frame.line((x, y - 2.7), (x, y + 2.7), high, 0.72);
        }
    }
}
pub fn paint(frame: &Frame) -> Draw {
    let ctx = &frame.ctx;
    let (glow, ice, high, dark) = frame.ink();
    let mut rnd = random(372);
    stars(frame, &mut rnd);
    frame.begin()?;
    frame.halo((0., 0.), 290., glow, 1.)?;
    let mask = ctx.create_radial_gradient(-32., -66., 6., 0., 0., 205.)?;
    colors(
        &mask,
        &[
            (0., dark),
            (0.81, dark),
            (
                0.98,
                if frame.palette == "amber" {
                    "#492808"
                } else {
                    "#124026"
                },
            ),
            (1., glow),
        ],
    )?;
    frame.circle((0., 0.), 200.)?;
    ctx.set_fill_style_canvas_gradient(&mask);
    ctx.fill();
    ctx.set_stroke_style_str(&format!("{glow}77"));
    ctx.set_line_width(0.91);
    ctx.stroke_with_path(&frame.grid);
    ctx.save();
    ctx.clip_with_path_2d(&frame.coast);
    ctx.set_fill_style_str(&format!("{glow}25"));
    ctx.fill_rect(-201., -201., 402., 402.);
    let bright = format!("{high}eb");
    let dim = format!("{glow}d7");
    for row in 0..107 {
        let y = f64::from(row) * 3.75 - 200.;
        for column in 0..107 {
            let x = f64::from(column) * 3.75 - 200.;
            if x * x + y * y > 39998. {
                continue;
            }
            let intensity = rnd();
            let size = 1.85 + 0.73 * intensity;
            ctx.set_fill_style_str(if intensity > 0.57 { &bright } else { &dim });
            ctx.fill_rect(x - size / 2., y - size / 2., size, size);
        }
    }
    ctx.restore();
    ctx.set_line_width(0.88);
    ctx.set_stroke_style_str(&format!("{high}d5"));
    ctx.stroke_with_path(&frame.coast);
    ctx.save();
    ctx.set_shadow_color(glow);
    ctx.set_shadow_blur(7.);
    frame.ring((0., 0.), 200., ice, 2.)?;
    ctx.restore();
    frame.ring((0., 0.), 207., &format!("{glow}5c"), 0.75)?;
    for j in 0..120 {
        let (sin, cos) = (f64::from(j) * PI / 60.).sin_cos();
        let radius = if j % 5 == 0 { 219. } else { 213. };
        frame.line(
            (cos * 210., sin * 210.),
            (cos * radius, sin * radius),
            &format!("{glow}{}", if j % 5 == 0 { "cd" } else { "68" }),
            1.15,
        );
    }
    ctx.save();
    ctx.rotate(-0.33)?;
    ctx.begin_path();
    ctx.ellipse(0., 0., 274., 65., 0., -0.78, PI + 0.78)?;
    frame.stroke(&format!("{high}9a"), 1.4);
    frame.stroke(&format!("{glow}51"), 9.);
    ctx.restore();
    frame.routes()?;
    let start = frame.projection.project(frame.projection.origin).0;
    frame.halo(start, 18., glow, 1.)?;
    frame.ring(start, 9., ice, 1.64)?;
    frame.dot(start, 4.6, "#e6ffdc")?;
    frame.tag()?;
    for x in [-238., 238.] {
        frame.line((x - 5., 0.), (x + 5., 0.), high, 1.);
        frame.line((x, -5.), (x, 5.), high, 1.);
    }
    ctx.restore();
    terrain(frame)
}

fn terrain(frame: &Frame) -> Draw {
    let ctx = &frame.ctx;
    let (width, height) = frame.size;
    let small = frame.compact;
    let start = if small {
        frame.center.1 + frame.radius * 0.77
    } else {
        height * 0.85
    };
    let end = height - if small { 4. } else { 6. };
    let altitude = |u: f64, z: f64| {
        let edge = ((u - 0.72).abs() - 0.095).max(0.);
        let intensity = if small { 0.216 } else { 0.151 };
        let ridge = (1. - z).powf(1.42)
            * intensity
            * height
            * (0.21
                + 0.9 * (12. * u + 2.5 * z).sin().powi(2)
                + 0.4 * (41. * u + z * 8.).sin().powi(2)
                + 0.08 * (95. * u + z * 14.).sin());
        start + (end - start) * z
            - ridge
                * if small {
                    ((u - 0.5).abs() * 3.7).min(1.)
                } else {
                    (edge * 5.1).min(1.)
                }
    };
    ctx.save();
    ctx.set_global_alpha(if small { 0.68 } else { 0.84 });
    let light = frame.ink().0;
    let mesh = ctx.create_linear_gradient(0., 0., width, 0.);
    colors(
        &mesh,
        &[
            (0., &format!("{light}10")),
            (
                if small { 0.08 } else { 0.30 },
                &format!("{light}{}", if small { "a6" } else { "22" }),
            ),
            (
                if small { 0.43 } else { 0.55 },
                &format!("{light}{}", if small { "33" } else { "90" }),
            ),
            (1., &format!("{light}eb")),
        ],
    )?;
    ctx.set_stroke_style_canvas_gradient(&mesh);
    ctx.set_line_width(0.65);
    for row in 0..=15 {
        let z = (f64::from(row) / 15.).powf(1.6);
        ctx.begin_path();
        for n in 0..=115 {
            let u = f64::from(n) / 115.;
            ctx.line_to(u * width, altitude(u, z));
        }
        ctx.stroke();
    }
    ctx.set_line_width(0.58);
    for j in -70..56 {
        ctx.begin_path();
        for k in 0..=15 {
            let z = (f64::from(k) / 15.).powf(1.6);
            let u = if small { 0.5 } else { 0.75 } + f64::from(j) * (0.009 + z * 0.022);
            ctx.line_to(u * width, altitude(u, z));
        }
        ctx.stroke();
    }
    ctx.restore();
    Ok(())
}
