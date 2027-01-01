//! The selected interval, totals and exported records must describe the same server response.
use super::{
    bridge, dollars, load, start_direct, Entry, Region, Session, UnixMillis, UsageWindow, UtcOffset,
};
use burncloud_console_web::time::format_month_day_time;
use dioxus::prelude::*;

pub(super) fn zone() -> Option<UtcOffset> {
    UtcOffset::from_minutes(bridge("offset", "").parse().ok()?)
}
pub(super) fn timestamp(epoch: u64) -> String {
    zone()
        .and_then(|offset| format_month_day_time(UnixMillis(epoch), offset))
        .unwrap_or_else(|| epoch.to_string())
}

fn cell(text: &str) -> String {
    let prefix = if text
        .trim_start()
        .starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
        || text.starts_with(['\t', '\n', '\r'])
    {
        "'"
    } else {
        ""
    };
    format!("\"{prefix}{}\"", text.replace('"', "\"\""))
}
fn count(v: Option<u64>) -> String {
    v.map_or_else(String::new, |n| n.to_string())
}
fn csv(rows: &[Entry]) -> String {
    let mut out=String::from("unix_ms,kind,reference,model,amount_usd,input_tokens,cached_input_tokens,output_tokens,estimated,price_version,input_usd_per_million,cached_usd_per_million,output_usd_per_million\r\n");
    for row in rows {
        let amount = dollars(row.amount);
        let basis = row.basis.as_ref();
        let price = |nanos| dollars(nanos).trim_start_matches('$').to_owned();
        let cols = [
            row.at.to_string(),
            cell(&row.kind),
            cell(&row.reference),
            cell(row.model.as_deref().unwrap_or_default()),
            amount.trim_start_matches('$').to_owned(),
            count(row.input_tokens),
            count(row.cached_input_tokens),
            count(row.output_tokens),
            row.estimated.map_or_else(String::new, |v| v.to_string()),
            basis.map_or_else(String::new, |p| cell(&p.version)),
            basis.map_or_else(String::new, |p| price(p.input)),
            basis.map_or_else(String::new, |p| price(p.cached_input)),
            basis.map_or_else(String::new, |p| price(p.output)),
        ];
        out.push_str(&cols.join(","));
        out.push_str("\r\n");
    }
    out
}

pub(super) fn controls(
    mut session: Signal<Session>,
    r: Region,
    s: &Session,
    overview: bool,
) -> Element {
    let w = r.w;
    let name = if overview { "console" } else { "console/usage" };
    let ranges = [
        (UsageWindow::Today, "1D"),
        (UsageWindow::Last7Days, "7D"),
        (UsageWindow::Last30Days, "30D"),
    ];
    let zone = zone().map_or_else(String::new, UtcOffset::label);
    let zh = r.code.starts_with("zh");
    rsx! {
        div{class:"table-head usage-head",h2{if overview{"{w.overview}"}else{"{w.usage}"}}small{dir:"ltr","{zone}"}}
        div{class:"tabs ranges",dir:"ltr",
            for (window,text) in ranges{
                button{disabled:s.waiting,"data-range":text,"aria-pressed":(s.request_filter.is_none() && s.window()==window).to_string(),
                    onclick:move|_|{
                        if session.peek().waiting{return;}
                        session.write().range=Some(window);
                        load(session,r,name);
                    },"{text}"}
            }
        }
        if !overview {
            div{class:"actions",style:"flex-wrap:wrap;margin-bottom:1em",
                label{style:"min-width:0;flex:1 1 14rem",r#for:"request-id",
                    if zh{"请求号（全部日期）"}else{"Request ID (all dates)"}
                    input{id:"request-id",dir:"ltr",autocomplete:"off",spellcheck:"false",
                        style:"display:block;width:100%;min-width:0",required:true,maxlength:255,
                        value:"{s.request_draft}",disabled:s.waiting,
                        oninput:move|ev|session.write().request_draft=ev.value(),
                        onkeydown:move |ev|if ev.key()==Key::Enter{lookup(session);}
                    }
                }
                button{r#type:"button",class:"primary",disabled:s.waiting||s.request_draft.trim().is_empty(),
                    onclick:move|_|lookup(session),
                    if zh{"查询"}else{"Find request"}
                }
                if s.request_filter.is_some(){
                    button{r#type:"button",class:"outline",disabled:s.waiting,
                        onclick:move|_|load(session,r,name),
                        if zh{"清除"}else{"Clear"}
                    }
                }
            }
        }
    }
}

fn lookup(mut session: Signal<Session>) {
    let id = session.peek().request_draft.trim().to_owned();
    if session.peek().waiting || id.is_empty() {
        return;
    }
    session.write().request_filter = Some(id.clone());
    session.write().complete = false;
    start_direct(session, true, move |api| api.find_request(id));
}

pub(super) fn breakdown(r: Region, item: &Entry) -> Element {
    let label = r.w;
    let zh = r.code.starts_with("zh");
    let rates = item.basis.as_ref();
    let parts = [
        (label.uncached, item.input_tokens, rates.map(|p| p.input)),
        (
            label.cached,
            item.cached_input_tokens,
            rates.map(|p| p.cached_input),
        ),
        (label.output, item.output_tokens, rates.map(|p| p.output)),
    ];
    rsx! {
        if item.kind=="charge" {
            if let Some(price)=rates {
                p{style:"overflow-wrap:anywhere",
                    if zh {"成交价版本 "} else {"Price version "}
                    bdi{dir:"ltr","{price.version}"}" · {label.price_unit}"
                }
            } else {
                p{if zh{"缺少成交价记录。"}else{"Price snapshot unavailable."}}
            }
            if item.estimated==Some(true) {
                small{if zh{"用量为估算值。"}else{"Estimated usage."}}
            }
            for (name,tokens,rate) in parts {
                p{"{name} · "
                    bdi{dir:"ltr",
                        if let Some(n)=tokens {"{n}"}else{"—"}
                        " Token"
                        if let Some(value)=rate {" · "{dollars(value)}}
                    }
                }
            }
        }
    }
}

pub(super) fn export(session: Signal<Session>, r: Region, s: &Session) -> Element {
    let w = r.w;
    let partial = s.api.has_prev() || s.api.has_next();
    let page = super::labels::labels(r).page;
    rsx! {
        button{id:"export-ledger",class:"outline",disabled:s.waiting||s.api.ledger().is_empty(),
            onclick:move|_|{bridge("csv",&csv(session.read().api.ledger()));},
            "{w.csv}" if partial{" · {page}"}
        }
    }
}
pub(super) fn accuracy(r: Region, estimated: Option<u64>, unknown: u64) -> Element {
    let lang = super::labels::labels(r);
    let (e, u) = (lang.estimated, lang.unknown);
    rsx! {
        if let Some(n)=estimated{div{span{"{e}"}b{"{n}"}}}
        div{span{"{u}"}b{"{unknown}"}}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn receipt_uses_the_settled_price_version_and_units_in_both_locales() {
        let row = serde_json::from_value::<Entry>(serde_json::json!({
            "at":1000, "reference":"r", "kind":"charge", "status":"settled", "model":"m",
            "amount":"200000", "input_tokens":"1000", "output_tokens":"500",
            "cached_input_tokens":"0", "estimated":false,
            "basis":{"version":"=frozen","input":"100000000","cached_input":"10000000","output":"200000000"}
        })).unwrap();
        for (locale, label, unit) in [
            ("en", "Price version", "USD per million tokens"),
            ("zh-cn", "成交价版本", "美元 / 百万 Token"),
        ] {
            let r = crate::catalog::REGIONS
                .iter()
                .find(|r| r.code == locale)
                .unwrap();
            let html = dioxus_ssr::render_element(breakdown(*r, &row));
            for field in [
                label, unit, "=frozen", "1000", "500", "$0.10", "$0.01", "$0.20",
            ] {
                assert!(html.contains(field), "{html}");
            }
        }
        assert!(csv(&[row]).ends_with(",false,\"'=frozen\",0.10,0.01,0.20\r\n"));
    }

    #[test]
    fn csv_keeps_fractional_charges_and_distinguishes_zero_from_missing() {
        let row=serde_json::from_str::<Entry>(r#"{"at":1000,"reference":" =1+2","kind":"charge","status":"settled","model":"a,\"b","amount":"4900","input_tokens":"0","output_tokens":null,"cached_input_tokens":"3","estimated":false}"#).unwrap();
        let data = csv(&[row]);
        assert!(data.ends_with("\"' =1+2\",\"a,\"\"b\",0.0000049,0,3,,false,,,,\r\n"));
        assert_eq!(cell("@account"), "\"'@account\"");
        assert_eq!(cell("foo\nbar"), "\"foo\nbar\"");
    }
}
