//! Browser adapter for the Ratzilla customer and operations consoles.
#![forbid(unsafe_code)]

mod browser;
mod ops;
mod transport;

use crate::flow::{view::Tone, Clock, Controller};
use crate::{
    i18n::Lang,
    time::{UnixMillis, UtcOffset},
};
use js_sys::Date;
use ratzilla::{
    ratatui::{
        layout::{Alignment, Rect},
        style::{Color, Style},
        widgets::{Block, Paragraph},
        Frame, Terminal,
    },
    DomBackend, WebRenderer,
};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::prelude::*;
use web_sys::{AbortController, Document, Window};

struct Runtime {
    ui: Controller,
    screen: Option<Rect>,
    active: Option<(u64, AbortController)>,
}
type Shared = Rc<RefCell<Runtime>>;

fn clock() -> Option<Clock> {
    let date = Date::new_0();
    let now = UnixMillis(date.get_time().to_string().parse().ok()?);
    let offset = UtcOffset::from_minutes((-date.get_timezone_offset()).to_string().parse().ok()?)?;
    Some(Clock { now, offset })
}

fn style(t: Tone) -> Style {
    let plain = Style::default();
    match t {
        Tone::Title => plain.fg(Color::Rgb(124, 199, 255)),
        Tone::Focus => plain
            .fg(Color::Rgb(6, 28, 46))
            .bg(Color::Rgb(130, 220, 247)),
        Tone::Alert => plain.fg(Color::Rgb(255, 156, 141)),
        Tone::Good => plain.fg(Color::Rgb(121, 220, 179)),
        Tone::Plain => plain.fg(Color::Rgb(223, 238, 247)),
        Tone::Muted => plain.fg(Color::Rgb(154, 181, 203)),
    }
}

fn draw(frame: &mut Frame<'_>, rt: &mut Runtime) {
    let area = frame.area();
    if area.width < 80 || area.height < 20 {
        rt.screen = None;
        frame.render_widget(
            Paragraph::new("BurnCloud  /  80 × 20\n请放大窗口  /  Enlarge the desktop window"),
            area,
        );
        return;
    }
    let h = area.height.min(44);
    let outer = Rect::new((area.width - 80) / 2, (area.height - h) / 2, 80, h);
    let block = Block::bordered().border_style(style(Tone::Muted));
    let inside = block.inner(outer);
    rt.screen = Some(inside);
    frame.render_widget(block, outer);
    for label in rt.ui.scene(inside.height).labels {
        let rect = Rect::new(inside.x + label.col, inside.y + label.row, label.width, 1);
        let alignment = if label.right {
            Alignment::Right
        } else {
            Alignment::Left
        };
        frame.render_widget(
            Paragraph::new(label.content)
                .style(style(label.tone))
                .alignment(alignment),
            rect,
        );
    }
}

fn browser() -> Result<(Window, Document), JsValue> {
    let window = web_sys::window().ok_or(JsValue::NULL)?;
    let document = window.document().ok_or(JsValue::NULL)?;
    Ok((window, document))
}

/// Initialize only in an HTTPS browser with a supported local offset.
///
/// # Errors
/// Returns a static error if the browser, terminal or event source is unavailable.
#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    let (window, document) = browser()?;
    if window.location().protocol()? != "https:" {
        return Err(JsValue::from_str("HTTPS required"));
    }
    match window.location().pathname()?.as_str() {
        "/ops/" | "/ops/index.html" => return ops::start(&window, &document),
        "/console/" | "/console/index.html" => (),
        _ => return Err(JsValue::from_str("Unexpected console path")),
    }
    let tag = window.navigator().language().unwrap_or_default();
    let language = Lang::from_browser(&tag);
    let now = clock().ok_or_else(|| JsValue::from_str("Unsupported local time"))?;
    let shared = Rc::new(RefCell::new(Runtime {
        ui: Controller::new(language, now),
        screen: None,
        active: None,
    }));
    let backend = DomBackend::new().map_err(|_| JsValue::from_str("Ratzilla DOM unavailable"))?;
    let terminal = Terminal::new(backend).map_err(|_| JsValue::from_str("Terminal unavailable"))?;
    browser::bind(&window, &document, &shared)?;
    transport::pump(&shared);
    terminal.draw_web(move |frame| {
        if let Ok(mut rt) = shared.try_borrow_mut() {
            draw(frame, &mut rt);
            if !document.hidden() {
                if let Some(html) = document.document_element() {
                    if html.has_attribute("data-paused") {
                        let _ = html.remove_attribute("data-paused");
                    }
                }
            }
        }
    });
    Ok(())
}
