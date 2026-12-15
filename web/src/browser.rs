//! Window listeners survive DomBackend replacing its complete grid on resize.
use super::{clock, transport::pump, Shared};
use crate::flow::{view::Click, Input};
use crate::keymap::Key;
use ratzilla::event::KeyCode;
use std::rc::Rc;
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::{
    ClipboardEvent, Document, Event, EventTarget, KeyboardEvent, MouseEvent, Node, Window,
};

pub(super) fn listen(
    target: &EventTarget,
    name: &str,
    callback: impl FnMut(Event) + 'static,
) -> Result<(), JsValue> {
    let cb = Closure::<dyn FnMut(Event)>::own_aborting(callback);
    target.add_event_listener_with_callback(name, cb.as_ref().unchecked_ref())?;
    cb.forget();
    Ok(())
}

fn timer(app: &Shared) {
    if let Some(now) = clock() {
        let mut rt = app.borrow_mut();
        rt.ui.set_clock(now);
        rt.ui.tick();
    }
    pump(app);
}

fn copy(app: &Shared) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let clipboard = window.navigator().clipboard();
    if clipboard.is_undefined() || clipboard.is_null() {
        app.borrow_mut().ui.copied(false);
        return;
    }
    let promise = {
        let rt = app.borrow();
        let Some(text) = rt.ui.secret() else { return };
        clipboard.write_text(text)
    };
    let app = Rc::clone(app);
    spawn_local(async move {
        let ok = JsFuture::from(promise).await.is_ok();
        app.borrow_mut().ui.copied(ok);
    });
}

fn dispatch(app: &Shared, action: Click) {
    if let Some(now) = clock() {
        let mut rt = app.borrow_mut();
        rt.ui.set_clock(now);
        rt.ui.tick();
    }
    match action {
        Click::Copy => copy(app),
        Click::Input(input) => app.borrow_mut().ui.press(input),
    }
    pump(app);
}

fn keydown(app: &Shared, event: &KeyboardEvent) {
    if event.ctrl_key() || event.meta_key() || event.alt_key() || event.is_composing() {
        return;
    }
    let key = match KeyCode::from(event.clone()) {
        KeyCode::Char('c') if app.borrow().ui.secret().is_some() => {
            event.prevent_default();
            dispatch(app, Click::Copy);
            return;
        }
        KeyCode::Char(c) => Input::Key(Key::Char(c)),
        KeyCode::Enter if !event.repeat() => Input::Enter,
        KeyCode::Tab => Input::Tab,
        KeyCode::Backspace => Input::Backspace,
        KeyCode::F(2) => Input::Register,
        KeyCode::F(4) => Input::Language,
        KeyCode::Home => Input::Key(Key::Home),
        KeyCode::End => Input::Key(Key::End),
        KeyCode::PageDown => Input::Key(Key::PageDown),
        KeyCode::PageUp => Input::Key(Key::PageUp),
        KeyCode::Up => Input::Key(Key::Up),
        KeyCode::Down => Input::Key(Key::Down),
        KeyCode::Esc => Input::Key(Key::Esc),
        KeyCode::F(_)
        | KeyCode::Left
        | KeyCode::Right
        | KeyCode::Delete
        | KeyCode::Enter
        | KeyCode::Unidentified => return,
    };
    event.prevent_default();
    dispatch(app, Click::Input(key));
}

fn index(node: &Node) -> Option<u16> {
    let mut p = node.previous_sibling();
    let mut i = 0u16;
    while let Some(previous) = p {
        i = i.checked_add(1)?;
        p = previous.previous_sibling();
    }
    Some(i)
}

fn clicked(app: &Shared, e: &MouseEvent) -> Option<Click> {
    if e.button() != 0 {
        return None;
    }
    let cell = e.target()?.dyn_into::<Node>().ok()?;
    let line = cell.parent_node()?;
    if cell.node_name() != "SPAN" || line.node_name() != "PRE" {
        return None;
    }
    let mut rt = app.borrow_mut();
    let area = rt.screen?;
    let x = index(&cell)?.checked_sub(area.x)?;
    let y = index(&line)?.checked_sub(area.y)?;
    rt.ui.scene(area.height).click(x, y)
}

fn conceal(doc: &Document, app: &Shared) {
    if let Some(html) = doc.document_element() {
        let _ = html.set_attribute("data-paused", "");
    }
    app.borrow_mut().ui.hide_secret();
}

pub(super) fn bind(w: &Window, d: &Document, app: &Shared) -> Result<(), JsValue> {
    let a = Rc::clone(app);
    listen(w, "keydown", move |event| {
        if let Some(e) = event.dyn_ref::<KeyboardEvent>() {
            keydown(&a, e);
        }
    })?;
    let a = Rc::clone(app);
    listen(w, "click", move |event| {
        if let Some(action) = event.dyn_ref::<MouseEvent>().and_then(|e| clicked(&a, e)) {
            dispatch(&a, action);
        }
    })?;
    let a = Rc::clone(app);
    listen(w, "paste", move |event| {
        let Some(paste) = event.dyn_ref::<ClipboardEvent>() else {
            return;
        };
        if let Some(text) = paste
            .clipboard_data()
            .and_then(|data| data.get_data("text/plain").ok())
        {
            event.prevent_default();
            timer(&a);
            a.borrow_mut().ui.paste(&text);
        }
    })?;
    let a = Rc::clone(app);
    let doc = d.clone();
    listen(d, "visibilitychange", move |_| {
        if doc.hidden() {
            conceal(&doc, &a);
        }
        timer(&a);
    })?;
    let a = Rc::clone(app);
    listen(w, "pageshow", move |_| timer(&a))?;
    let a = Rc::clone(app);
    let doc = d.clone();
    listen(w, "pagehide", move |_| conceal(&doc, &a))?;
    let a = Rc::clone(app);
    let tick = Closure::<dyn FnMut()>::own_aborting(move || timer(&a));
    w.set_interval_with_callback_and_timeout_and_arguments_0(tick.as_ref().unchecked_ref(), 1000)?;
    tick.forget();
    Ok(())
}
