//! Rust renderer for the Dioxus canvas. Cache the base map between animation frames.
use super::{modern, phosphor, Point, Projection};
use crate::catalog::REGIONS;
use std::{cell::RefCell, f64::consts::TAU};
use wasm_bindgen::{prelude::*, JsCast};
use web_sys::{
    CanvasGradient, CanvasRenderingContext2d as Context, HtmlCanvasElement as Canvas, Path2d,
};
pub type Draw<T = ()> = Result<T, JsValue>;

thread_local!(static FRAME:RefCell<Option<Frame>>=const {RefCell::new(None)});
pub struct Frame {
    pub ctx: Context,
    pub center: Point,
    pub radius: f64,
    pub size: Point,
    pub projection: Projection,
    pub coast: Path2d,
    pub grid: Path2d,
    pub active: usize,
    pub compact: bool,
    pub inset: bool,
    pub palette: String,
    pub city: &'static str,
    plate: Canvas,
}
fn context(canvas: &Canvas) -> Draw<Context> {
    Ok(canvas
        .get_context("2d")?
        .ok_or(JsValue::NULL)?
        .dyn_into::<Context>()?)
}

fn paths(projection: Projection) -> Draw<(Path2d, Path2d)> {
    let coast = Path2d::new()?;
    for ring in super::coasts().map_err(|_| JsValue::NULL)? {
        let mut last = None;
        for cell in ring.as_chunks::<2>().0 {
            let ((mut x, mut y), depth) =
                projection.project((f64::from(cell[0]) / 100., f64::from(cell[1]) / 100.));
            let angle = y.atan2(x);
            if depth < 0. {
                x = angle.cos() * 200.;
                y = angle.sin() * 200.;
            }
            match last {
                None => coast.move_to(x, y),
                Some((true, prev)) if depth < 0. => coast.arc_with_anticlockwise(
                    0.,
                    0.,
                    200.,
                    prev,
                    angle,
                    (angle - prev).sin() < 0.,
                )?,
                _ => coast.line_to(x, y),
            }
            last = Some((depth < 0., angle));
        }
        coast.close_path();
    }
    let grid = Path2d::new()?;
    for vertical in [false, true] {
        let (start, end, extent) = if vertical {
            (-180, 160, 90)
        } else {
            (-80, 80, 180)
        };
        for index in (start..=end).step_by(20) {
            let mut disconnected = true;
            for tick in (-extent..=extent).step_by(2) {
                let (lon, lat) = if vertical {
                    (index, tick)
                } else {
                    (tick, index)
                };
                let ((x, y), z) = projection.project((f64::from(lon), f64::from(lat)));
                if z >= 0. {
                    if disconnected {
                        grid.move_to(x, y);
                    } else {
                        grid.line_to(x, y);
                    }
                }
                disconnected = z < 0.;
            }
        }
    }
    Ok((coast, grid))
}

#[wasm_bindgen]
pub fn paint_world(active: usize) -> Draw {
    let window = web_sys::window().ok_or(JsValue::NULL)?;
    let doc = window.document().ok_or(JsValue::NULL)?;
    let Some(element) = doc.get_element_by_id("world") else {
        return Ok(());
    };
    let canvas = element.dyn_into::<Canvas>()?;
    let root = doc.document_element().ok_or(JsValue::NULL)?;
    let code = root.get_attribute("data-code").unwrap_or_default();
    let palette = root.get_attribute("data-color").unwrap_or_default();
    let region = REGIONS
        .iter()
        .find(|r| r.code == code)
        .ok_or(JsValue::NULL)?;
    let (lon, lat) = region.position.split_once(',').ok_or(JsValue::NULL)?;
    let origin = (
        lon.parse().map_err(|_| JsValue::NULL)?,
        lat.parse().map_err(|_| JsValue::NULL)?,
    );
    let w = f64::from(canvas.client_width());
    let h = f64::from(canvas.client_height());
    if w < 1. || h < 1. {
        return Ok(());
    }
    let inset = canvas.has_attribute("data-inset");
    let compact = inset || root.client_width() <= 1020;
    let stale = FRAME.with_borrow(|cached| {
        cached.as_ref().is_none_or(|frame| {
            frame.size != (w, h)
                || frame.active != active
                || frame.palette != palette
                || frame.compact != compact
                || frame.ctx.canvas().as_ref() != Some(&canvas)
        })
    });
    if !stale {
        return Ok(());
    }
    let dpi = window.device_pixel_ratio().clamp(1., 2.);
    let plate = doc.create_element("canvas")?.dyn_into::<Canvas>()?;
    for surface in [&canvas, &plate] {
        surface.set_attribute("width", &format!("{:.0}", w * dpi))?;
        surface.set_attribute("height", &format!("{:.0}", h * dpi))?;
    }
    let ctx = context(&canvas)?;
    ctx.scale(dpi, dpi)?;
    ctx.set_image_smoothing_enabled(false);
    let projection = Projection::new(&code, origin);
    let (coast, grid) = paths(projection)?;
    let (center, radius) = if compact {
        ((w * 0.5, h * 0.468), (h * 0.395).min(w * 0.342))
    } else {
        ((w * 0.742, h * 0.485), (w * 0.18).min(h * 0.408))
    };
    let frame = Frame {
        ctx,
        center,
        radius,
        size: (w, h),
        projection,
        coast,
        grid,
        active: active % 9,
        compact,
        inset,
        palette,
        city: region.city,
        plate,
    };
    if frame.classic() {
        if let Some(word) = doc.get_element_by_id("word") {
            phosphor::title(&context(&word.dyn_into::<Canvas>()?)?, &frame)?;
        }
        phosphor::paint(&frame)?;
    } else {
        modern::paint(&frame)?;
    }
    context(&frame.plate)?.draw_image_with_html_canvas_element(&canvas, 0., 0.)?;
    FRAME.set(Some(frame));
    let _ = root.set_attribute("data-globe", "ready");
    Ok(())
}

#[wasm_bindgen]
pub fn paint_signal(progress: f64, fan: bool) -> Draw {
    FRAME.with_borrow(|slot| {
        let Some(frame) = slot else { return Ok(()) };
        let (w, h) = frame.size;
        let ctx = &frame.ctx;
        ctx.clear_rect(0., 0., w, h);
        ctx.draw_image_with_html_canvas_element_and_dw_and_dh(&frame.plate, 0., 0., w, h)?;
        if progress >= 1. {
            return Ok(());
        }
        frame.begin()?;
        if !frame.classic() {
            ctx.set_global_composite_operation("lighter")?;
        }
        if fan {
            ctx.set_global_alpha((progress * 9.).min((1. - progress) * 10.).min(1.));
        }
        for (i, hub) in frame.projection.hubs.into_iter().enumerate() {
            if !fan && i != frame.active {
                continue;
            }
            let phase = if fan {
                progress
            } else {
                1. - (1. - 2. * progress).abs()
            };
            let dir = if !fan && progress > 0.5 { 1. } else { -1. };
            let light = if frame.classic() {
                frame.ink().0
            } else {
                "#40b9ff"
            };
            for n in 1..=if fan { 6 } else { 17 } {
                let distance = f64::from(n);
                let t = phase + dir * distance * 0.01;
                if (0.0..=1.).contains(&t) {
                    frame.dot(
                        frame.projection.curve(hub, t),
                        3. - distance * 0.15,
                        &format!("{light}ba"),
                    )?;
                }
            }
            let point = frame.projection.curve(hub, phase);
            frame.halo(point, if fan { 14. } else { 24. }, light, 1.)?;
            frame.dot(point, if fan { 2.8 } else { 4. }, "#fff")?;
            if !fan {
                frame.ring(point, 8. + 4. * (progress * TAU * 3.).sin(), light, 1.2)?;
            }
        }
        if frame.classic() && !fan {
            let y = progress * 404. - 202.;
            let half = (40000. - y * y).max(0.).sqrt();
            frame.line((-half, y), (half, y), frame.ink().1, 1.8);
        }
        ctx.restore();
        Ok(())
    })
}

pub fn random(seed: u64) -> impl FnMut() -> f64 {
    let mut value = seed;
    move || {
        value = value * 16807 % 2_147_483_647;
        f64::from(u32::try_from(value).unwrap_or_default()) / 2_147_483_647.
    }
}

pub fn colors(gradient: &CanvasGradient, stops: &[(f32, &str)]) -> Draw {
    for &(offset, value) in stops {
        gradient.add_color_stop(offset, value)?;
    }
    Ok(())
}
impl Frame {
    pub fn begin(&self) -> Draw {
        self.ctx.save();
        self.ctx.translate(self.center.0, self.center.1)?;
        self.ctx.scale(self.radius / 200., self.radius / 200.)
    }
    pub fn classic(&self) -> bool {
        matches!(self.palette.as_str(), "amber" | "green")
    }
    pub fn ink(&self) -> (&'static str, &'static str, &'static str, &'static str) {
        if self.palette == "amber" {
            ("#ff9a26", "#ffdf9d", "#ffc264", "#170e04")
        } else {
            ("#4af987", "#bdffcb", "#8dffab", "#050f0b")
        }
    }
    pub fn stroke(&self, color: &str, width: f64) {
        self.ctx.set_line_width(width);
        self.ctx.set_stroke_style_str(color);
        self.ctx.stroke();
    }
    pub fn line(&self, (x, y): Point, (u, v): Point, color: &str, width: f64) {
        self.ctx.begin_path();
        self.ctx.move_to(x, y);
        self.ctx.line_to(u, v);
        self.stroke(color, width);
    }
    pub fn circle(&self, (x, y): Point, radius: f64) -> Draw {
        self.ctx.begin_path();
        self.ctx.arc(x, y, radius, 0., TAU)
    }
    pub fn ring(&self, point: Point, radius: f64, color: &str, width: f64) -> Draw {
        self.circle(point, radius)?;
        self.stroke(color, width);
        Ok(())
    }
    pub fn dot(&self, point: Point, radius: f64, color: &str) -> Draw {
        self.circle(point, radius)?;
        self.ctx.set_fill_style_str(color);
        self.ctx.fill();
        Ok(())
    }
    pub fn halo(&self, (x, y): Point, radius: f64, color: &str, opacity: f64) -> Draw {
        let ctx = &self.ctx;
        let glow = ctx.create_radial_gradient(x, y, 0., x, y, radius)?;
        colors(
            &glow,
            &[
                (0., &format!("{color}ef")),
                (0.17, &format!("{color}94")),
                (0.48, &format!("{color}34")),
                (1., &format!("{color}00")),
            ],
        )?;
        self.circle((x, y), radius)?;
        ctx.save();
        ctx.set_global_alpha(ctx.global_alpha() * opacity);
        ctx.set_fill_style_canvas_gradient(&glow);
        ctx.fill();
        ctx.restore();
        Ok(())
    }
    pub fn routes(&self) -> Draw {
        let ctx = &self.ctx;
        let (light, ice, hi, _) = self.ink();
        for (i, hub) in self.projection.hubs.into_iter().enumerate() {
            let active = self.active == i;
            ctx.begin_path();
            for k in 0..=60 {
                let (x, y) = self.projection.curve(hub, f64::from(k) / 60.);
                ctx.line_to(x, y);
            }
            if self.classic() {
                let end = self.projection.project(hub).0;
                if active {
                    self.stroke(ice, 3.8);
                    self.halo(end, 30., light, 1.)?;
                    self.ring(end, 12., ice, 1.4)?;
                } else {
                    self.stroke(&format!("{hi}94"), 1.1);
                }
                self.ring(end, 6., ice, 1.3)?;
                self.dot(end, 2.8, ice)?;
            } else if active {
                self.stroke("#3f7bff45", 9.);
                self.stroke("#40beffb0", 4.2);
                self.stroke("#f5ffff", 1.9);
            } else {
                self.stroke("#c1f6ffb5", 1.02);
            }
        }
        Ok(())
    }
    pub fn tag(&self) -> Draw {
        let ctx = &self.ctx;
        let (x, y) = self.projection.project(self.projection.origin).0;
        let scale = self.radius / 200.;
        let (ink, fill) = match self.palette.as_str() {
            "amber" => ("#ffcf84", "#1e1102"),
            "green" => ("#a8ffba", "#06170c"),
            _ => ("#bfe8ff", "#081734ed"),
        };
        ctx.save();
        ctx.translate(x, y)?;
        ctx.scale(1. / scale, 1. / scale)?;
        let size: f64 = if scale > 0.76 { 13. } else { 11. };
        let family = if self.classic() {
            "monospace,BCWorld"
        } else {
            "system-ui,BCWorld,sans-serif"
        };
        ctx.set_font(&format!("bold {size}px {family}"));
        let width = ctx.measure_text(self.city)?.width().ceil() + 14.;
        let height = size + 9.;
        let dir = if x > 0. { -1. } else { 1. };
        let dx = dir * ((scale * 14.).min(18.) + width / 2.);
        let dy = if self.city == "San Francisco" {
            -height * 1.12
        } else {
            height * 0.96
        };
        self.line((4. * dir, 4. * dy.signum()), (dx * 0.7, dy), ink, 1.);
        ctx.begin_path();
        if self.classic() {
            ctx.rect(dx - width / 2., dy - height / 2., width, height);
        } else {
            ctx.round_rect_with_f64(dx - width / 2., dy - height / 2., width, height, 5.)?;
        }
        ctx.set_fill_style_str(fill);
        ctx.fill();
        self.stroke(&format!("{ink}9f"), 1.);
        ctx.set_fill_style_str(ink);
        ctx.set_text_align("center");
        ctx.set_text_baseline("middle");
        ctx.fill_text(self.city, dx, dy + 0.5)?;
        ctx.restore();
        Ok(())
    }
}
