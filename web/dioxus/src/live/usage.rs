//! The selected interval, totals and exported records must describe the same server response.
use super::{bridge, dollars, load, Entry, Region, Session, UnixMillis, UsageWindow, UtcOffset};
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
    let mut out=String::from("unix_ms,kind,reference,model,amount_usd,input_tokens,cached_input_tokens,output_tokens,estimated\r\n");
    for row in rows {
        let amount = dollars(row.amount);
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
    rsx! {
        div{class:"table-head",h2{"{w.usage}"}small{dir:"ltr","{zone}"}}
        div{class:"tabs",dir:"ltr",
            for (window,text) in ranges{
                button{disabled:s.waiting,"data-range":text,"aria-pressed":(s.window()==window).to_string(),
                    onclick:move|_|{
                        if session.peek().waiting{return;}
                        session.write().range=Some(window);
                        load(session,r,name);
                    },"{text}"}
            }
        }
    }
}

pub(super) fn export(session: Signal<Session>, r: Region, s: &Session) -> Element {
    let w = r.w;
    let partial = s.api.has_prev() || s.api.has_next();
    let page = if r.code.starts_with("zh") {
        "仅本页"
    } else {
        "current page"
    };
    rsx! {
        button{id:"export-ledger",class:"outline",disabled:s.waiting||s.api.ledger().is_empty(),
            onclick:move|_|{bridge("csv",&csv(session.read().api.ledger()));},
            "{w.csv}" if partial{" · {page}"}
        }
    }
}
pub(super) fn accuracy(r: Region, estimated: Option<u64>, unknown: u64) -> Element {
    let (e, u) = if r.code.starts_with("zh") {
        ("估算请求", "缺少计量")
    } else {
        ("Estimated requests", "Unmetered requests")
    };
    rsx! {
        if let Some(n)=estimated{div{span{"{e}"}b{"{n}"}}}
        div{span{"{u}"}b{"{unknown}"}}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn csv_keeps_fractional_charges_and_distinguishes_zero_from_missing() {
        let row=serde_json::from_str::<Entry>(r#"{"at":1000,"reference":" =1+2","kind":"charge","status":"settled","model":"a,\"b","amount":"4900","input_tokens":"0","output_tokens":null,"cached_input_tokens":"3","estimated":false}"#).unwrap();
        let data = csv(&[row]);
        assert!(data.ends_with("\"' =1+2\",\"a,\"\"b\",0.0000049,0,3,,false\r\n"));
        assert_eq!(cell("@account"), "\"'@account\"");
        assert_eq!(cell("foo\nbar"), "\"foo\nbar\"");
    }
}
