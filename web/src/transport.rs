//! Pump for the terminal frontend. The same HTTP transport serves both frontends.
#[path = "network.rs"]
mod network;
use super::{clock, Shared};
pub(super) use network::{fetch, prepare};
use std::rc::Rc;
use wasm_bindgen_futures::spawn_local;
use web_sys::AbortController;

fn finish(app: &Shared, id: u64, reply: Option<(u16, &str)>) {
    let mut rt = app.borrow_mut();
    if rt.ui.request_id() != Some(id) {
        return;
    }
    rt.active = None;
    if let Some(now) = clock() {
        rt.ui.set_clock(now);
    }
    let hidden = web_sys::window()
        .and_then(|w| w.document())
        .is_none_or(|d| d.hidden());
    rt.ui.receive_in_tab(id, reply, hidden);
    drop(rt);
    pump(app);
}

pub(super) fn pump(app: &Shared) {
    let mut rt = app.borrow_mut();
    if let Some((id, controller)) = rt.active.take() {
        if rt.ui.request_id() == Some(id) {
            rt.active = Some((id, controller));
            return;
        }
        controller.abort();
    }
    let Some(op) = rt.ui.next_request() else {
        return;
    };
    let id = op.id;
    let transport = AbortController::new()
        .and_then(|c| prepare(&op, rt.ui.background(), false, &c).map(|req| (c, req)));
    drop(op);
    let Ok((controller, request)) = transport else {
        rt.ui.receive(id, None);
        return;
    };
    rt.active = Some((id, controller.clone()));
    let app = Rc::clone(app);
    spawn_local(async move {
        let result = fetch(&request, controller).await.ok();
        finish(
            &app,
            id,
            result.as_ref().map(|(status, s)| (*status, s.as_str())),
        );
    });
}
