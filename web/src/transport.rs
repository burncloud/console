//! Single same-origin transport, with a bounded deadline and no automatic write retries.
use super::{clock, Shared};
use crate::client::Request as Operation;
use std::rc::Rc;
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::{
    AbortController, Request, RequestCache, RequestCredentials, RequestInit, RequestMode,
    RequestRedirect, Response,
};

pub(super) fn prepare(
    op: &Operation,
    background: bool,
    operator: bool,
    controller: &AbortController,
) -> Result<Request, JsValue> {
    let root = if operator { "/ops/v1/" } else { "/console/v1/" };
    let path = op.path.split('?').next().ok_or(JsValue::NULL)?;
    if !path.starts_with(root)
        || path.contains("..")
        || path.contains('\\')
        || op.path.contains('#')
    {
        return Err(JsValue::NULL);
    }
    let options = RequestInit::new();
    options.set_method(op.method);
    options.set_credentials(RequestCredentials::SameOrigin);
    options.set_mode(RequestMode::SameOrigin);
    options.set_cache(RequestCache::NoStore);
    options.set_redirect(RequestRedirect::Error);
    options.set_signal(Some(&controller.signal()));
    if let Some(body) = &op.body {
        options.set_body_opt_str(Some(body));
    }
    let req = Request::new_with_str_and_init(&op.path, &options)?;
    if let Some(csrf) = &op.csrf {
        req.headers().set("X-Console-CSRF", csrf)?;
    }
    if op.body.is_some() {
        req.headers().set("Content-Type", "application/json")?;
    }
    if background && op.method == "GET" {
        req.headers().set("X-Console-Background", "1")?;
    }
    Ok(req)
}

pub(super) async fn fetch(
    request: &Request,
    controller: AbortController,
) -> Result<(u16, String), JsValue> {
    let window = web_sys::window().ok_or(JsValue::NULL)?;
    let deadline = Closure::<dyn FnMut()>::own_aborting(move || controller.abort());
    let handle = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        deadline.as_ref().unchecked_ref(),
        20_000,
    )?;
    let response = async {
        let reply = JsFuture::from(window.fetch_with_request(request))
            .await?
            .dyn_into::<Response>()?;
        let body = JsFuture::from(reply.text()?)
            .await?
            .as_string()
            .ok_or(JsValue::NULL)?;
        Ok((reply.status(), body))
    }
    .await;
    window.clear_timeout_with_handle(handle);
    response
}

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
