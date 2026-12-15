//! Operator reports and financial review. All requests stay on the separate operator origin.
use super::{browser::listen, style, transport, Tone};
use crate::client::{
    ops_view::{Input, Panel, IDLE_MILLIS},
    Request,
};
use js_sys::Date;
use ratzilla::{
    ratatui::{
        layout::Rect,
        widgets::{Block, Paragraph},
        Frame, Terminal,
    },
    DomBackend, WebRenderer,
};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_futures::spawn_local;
use web_sys::{AbortController, ClipboardEvent, Document, KeyboardEvent, Window};

struct State {
    panel: Panel,
    active: bool,
    last_input: f64,
    display_ready: bool,
}
type Shared = Rc<RefCell<State>>;

impl State {
    fn input(&mut self, event: Input<'_>) {
        self.panel.input(event, &mut self.last_input, Date::now());
    }
}

fn pump(app: &Shared) {
    let mut state = app.borrow_mut();
    if state.active {
        return;
    }
    let Some(call) = state.panel.take() else {
        return;
    };
    let op = Request {
        id: call.id,
        method: call.method,
        path: call.path,
        body: call.body,
        csrf: Some(call.csrf),
    };
    if op.method != "GET"
        && !(matches!(op.method, "POST" | "DELETE") && op.path == "/ops/v1/session")
        && !(op.method == "POST"
            && matches!(
                op.path.as_str(),
                "/ops/v1/approvals/request"
                    | "/ops/v1/approvals/confirm"
                    | "/ops/v1/approvals/reject"
                    | "/ops/v1/approvals/recover"
            ))
    {
        state.panel.receive(op.id, None);
        return;
    }
    let id = op.id;
    let request = AbortController::new()
        .and_then(|c| transport::prepare(&op, false, true, &c).map(|r| (r, c)));
    let Ok((request, controller)) = request else {
        state.panel.receive(id, None);
        return;
    };
    state.active = true;
    let app = Rc::clone(app);
    spawn_local(async move {
        let reply = transport::fetch(&request, controller).await.ok();
        let mut state = app.borrow_mut();
        state.active = false;
        if web_sys::window()
            .and_then(|w| w.document())
            .is_none_or(|d| d.hidden())
        {
            state.panel.hide();
        }
        state.panel.receive(
            id,
            reply
                .as_ref()
                .map(|(status, body)| (*status, body.as_str())),
        );
        drop(state);
        pump(&app);
    });
}

fn lock(app: &Shared) {
    let mut state = app.borrow_mut();
    state.panel.hide();
    state.last_input = Date::now();
    drop(state);
    pump(app);
}

fn bind(window: &Window, document: &Document, app: &Shared) -> Result<(), JsValue> {
    let a = Rc::clone(app);
    let doc = document.clone();
    listen(window, "keydown", move |event| {
        if doc.hidden() || !event.is_trusted() {
            return;
        }
        let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
            return;
        };
        if key.ctrl_key() || key.meta_key() || key.alt_key() || key.is_composing() {
            return;
        }
        event.prevent_default();
        if !key.repeat() || matches!(key.key().as_str(), "ArrowDown" | "ArrowUp" | "Backspace") {
            let mut state = a.borrow_mut();
            if !state.display_ready && key.key() != "Escape" {
                return;
            }
            state.input(Input::Key(&key.key()));
            drop(state);
            pump(&a);
        }
    })?;
    let a = Rc::clone(app);
    let doc = document.clone();
    listen(window, "paste", move |event| {
        event.prevent_default();
        if !event.is_trusted()
            || doc.hidden()
            || !doc.has_focus().unwrap_or(false)
            || !a.borrow().display_ready
        {
            return;
        }
        let Some(text) = event
            .dyn_ref::<ClipboardEvent>()
            .and_then(ClipboardEvent::clipboard_data)
            .and_then(|d| d.get_data("text/plain").ok())
        else {
            return;
        };
        a.borrow_mut().input(Input::Paste(&text));
        pump(&a);
    })?;
    let doc = document.clone();
    let a = Rc::clone(app);
    listen(document, "visibilitychange", move |_| {
        if doc.hidden() {
            if let Some(html) = doc.document_element() {
                let _ = html.set_attribute("data-paused", "");
            }
            lock(&a);
        }
    })?;
    let a = Rc::clone(app);
    listen(window, "pagehide", move |_| lock(&a))?;
    let a = Rc::clone(app);
    let timer = Closure::<dyn FnMut()>::own_aborting(move || {
        let idle = Date::now() - a.borrow().last_input;
        if !(0.0..IDLE_MILLIS).contains(&idle) {
            lock(&a);
        }
    });
    window.set_interval_with_callback_and_timeout_and_arguments_0(
        timer.as_ref().unchecked_ref(),
        1000,
    )?;
    timer.forget();
    Ok(())
}

fn draw(frame: &mut Frame<'_>, app: &Shared) {
    let area = frame.area();
    app.borrow_mut().display_ready = area.width >= 80 && area.height >= 20;
    if area.width < 80 || area.height < 20 {
        frame.render_widget(Paragraph::new("BurnCloud  /  请放大窗口至 80 × 20"), area);
        return;
    }
    let w = area.width.min(120);
    let h = area.height.min(48);
    let outer = Rect::new((area.width - w) / 2, (area.height - h) / 2, w, h);
    let border = Block::bordered().border_style(style(Tone::Muted));
    let inner = border.inner(outer);
    frame.render_widget(border, outer);
    let lines = app.borrow().panel.lines(inner.width, inner.height);
    for (row, line) in (0..inner.height).zip(lines) {
        let tone = match row {
            0 => Tone::Title,
            1 => Tone::Focus,
            n if n + 1 == inner.height => Tone::Muted,
            _ => Tone::Plain,
        };
        let rect = Rect::new(inner.x, inner.y + row, inner.width, 1);
        frame.render_widget(Paragraph::new(line).style(style(tone)), rect);
    }
}

pub(super) fn start(window: &Window, document: &Document) -> Result<(), JsValue> {
    let app = Rc::new(RefCell::new(State {
        panel: Panel::new(),
        active: false,
        last_input: Date::now(),
        display_ready: false,
    }));
    let backend = DomBackend::new().map_err(|_| JsValue::from_str("Ratzilla DOM unavailable"))?;
    let terminal = Terminal::new(backend).map_err(|_| JsValue::from_str("Terminal unavailable"))?;
    bind(window, document, &app)?;
    pump(&app);
    let doc = document.clone();
    terminal.draw_web(move |frame| {
        draw(frame, &app);
        if !doc.hidden() {
            if let Some(html) = doc.document_element() {
                if html.has_attribute("data-paused") {
                    let _ = html.remove_attribute("data-paused");
                }
            }
        }
    });
    Ok(())
}
