//! Single same-origin transport, with a bounded deadline and no automatic write retries.
use crate::client::Request as Operation;
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortController, Request, RequestCache, RequestCredentials, RequestInit, RequestMode,
    RequestRedirect, Response,
};

pub(crate) fn prepare(
    op: &Operation,
    background: bool,
    operator: bool,
    controller: &AbortController,
) -> Result<Request, JsValue> {
    let root = if operator { "/ops/v1/" } else { "/console/v1/" };
    let path = op.path.split('?').next().ok_or(JsValue::NULL)?;
    let identity = !operator
        && op.method == "POST"
        && op.path == path
        && matches!(
            path,
            "/console/v2/register" | "/console/v2/keys" | "/console/v2/keys/receipt"
        );
    if (!path.starts_with(root) && !identity)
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

pub(crate) async fn fetch(
    request: &Request,
    controller: AbortController,
) -> Result<(u16, String), JsValue> {
    let window = web_sys::window().ok_or(JsValue::NULL)?;
    let deadline = Closure::<dyn FnMut()>::own_aborting(move || controller.abort());
    let handle = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        deadline.as_ref().unchecked_ref(),
        if request.url().ends_with("/console/v1/play") {
            90_000
        } else {
            20_000
        },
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
