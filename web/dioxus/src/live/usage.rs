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

const USAGE: &str = r"
.dash[data-view='console/usage']{
  container-type:inline-size;
  font-variant-numeric:tabular-nums;
  line-height:1.5;
  overflow-wrap:anywhere
}
.dash[data-view='console/usage'] .usage-head{margin-top:0}
.page .dash[data-view='console/usage'] .ranges{margin:0;gap:.4rem}
.page .dash[data-view='console/usage'] .ranges button{min-width:60px;min-height:44px}
.dash .ledger-search{
  display:flex;align-items:flex-end;gap:.6rem;flex-wrap:wrap;
  margin:1rem 0 1.2rem;line-height:1.55
}
.dash .ledger-search label{min-width:0;flex:1 1 16rem;font-size:.94rem;color:var(--body,var(--text))}
.dash .ledger-search #request-id{
  display:block;width:100%;min-width:0;margin-block-start:.4rem;
  font:1rem/1.4 var(--mono);scroll-margin:20px;min-height:46px
}
.dash .ledger-search button,.dash[data-view='console/usage'] :is(#export-ledger,.ledger-pages button){
  min-height:46px;min-width:44px;max-width:100%;font-size:.95rem;white-space:normal;justify-content:center
}
.dash[data-view='console/usage'] .stats{margin-bottom:0}
.dash[data-view='console/usage'] .facts{
  display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:0 1.25rem;
  font-size:.925rem;margin-block:.35rem .6rem
}
.dash[data-view='console/usage'] .facts>div{
  display:grid;gap:.25rem;padding:.75rem .2rem;border-bottom:1px solid var(--line)
}
.dash[data-view='console/usage'] .facts b:last-child{font-size:1.04rem;text-align:start;align-self:end}
.dash .ledger-help,.dash .ledger-empty{
  font-size:.92rem;color:var(--soft);line-height:1.6;margin:1rem 0;max-width:70ch
}
.dash .ledger-empty{background:var(--control,var(--panel));padding:1rem;color:var(--text);border-inline-start:3px solid var(--hi)}
.dash .ledger-empty bdi{display:block;margin-top:.35rem;user-select:all;font-family:var(--mono)}
.dash .table-head.ledger-title{margin-block:1.1rem .6rem;gap:.55rem 1rem}
.dash .ledger-title h2{font-size:1.15rem;line-height:1.35}
.dash .records.ledger-list{margin-block:.5rem 1rem;font-size:1rem}
.dash .ledger-list details{padding:0;border:0;border-bottom:1px solid var(--line)}
.dash .ledger-list summary{
  display:grid;grid-template-columns:auto minmax(0,1fr) minmax(0,2fr) minmax(0,1.25fr);
  gap:.4rem .8rem;align-items:center;min-height:56px;padding:.6rem .25rem
}
.dash .ledger-list .ledger-kind{display:grid;gap:.12rem}
.dash .ledger-list .ledger-kind small{font-size:.84rem;line-height:1.45}
.dash .ledger-list .ledger-amount{font-weight:650;text-align:end}
.dash .ledger-list .ledger-copy{min-width:0;line-height:1.5;padding:.65rem .25rem}
.dash .ledger-list .ledger-copy span{font-size:.875rem;color:var(--soft)}
.dash .ledger-list .ledger-copy .receipt-id{
  display:block;padding:.3rem 0;margin:0;font: .94rem/1.6 var(--mono);user-select:all;
  color:var(--text);white-space:normal;overflow-wrap:anywhere
}
.dash .ledger-list .receipt-prices{
  padding:.9rem 1rem;border:1px solid var(--line);border-radius:10px;background:var(--control,var(--panel))
}
.dash .ledger-list .receipt-prices p{margin:0 0 .45rem;font-size:.9rem;color:var(--soft)}
.dash .ledger-list .receipt-prices .version{color:var(--text);font-family:var(--mono)}
.dash .ledger-list .receipt-rates{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:1rem}
.dash .ledger-list .receipt-rates>div{display:grid;align-content:start;gap:.25rem;min-width:0}
.dash .ledger-list .receipt-rates span{font-size:.875rem;color:var(--soft)}
.dash .ledger-list .receipt-rates bdi{font-size:1rem;overflow-wrap:anywhere}
@container (max-width:42rem) {
  .dash[data-view='console/usage'] .facts{grid-template-columns:repeat(2,minmax(0,1fr));column-gap:.8rem}
  .dash .ledger-search label{flex-basis:100%}
  .dash .ledger-search button{flex:1 1 7rem}
  .dash .ledger-list summary{grid-template-columns:auto minmax(0,1fr) minmax(0,1fr)}
  .dash .ledger-list .ledger-kind{display:flex;align-items:baseline;flex-wrap:wrap;gap:.5rem;grid-column:2/-1}
  .dash .ledger-list .ledger-model{grid-column:2/3}
  .dash .ledger-list .receipt-rates{grid-template-columns:minmax(0,1fr);gap:.7rem}
  .dash .ledger-list .receipt-rates>div{border-top:1px solid var(--line);padding-block-start:.55rem;gap:.2rem}
  .dash .ledger-list .receipt-rates>div bdi{display:flex;justify-content:space-between;gap:.3rem;flex-wrap:wrap}
}
@container (max-width:27rem) {
  .dash .ledger-list .ledger-model,.dash .ledger-list .ledger-amount{grid-column:2/-1;text-align:start}
  .dash .ledger-list .receipt-prices{padding:.7rem}
  .dash .ledger-title #export-ledger{font-size:.875rem;padding-inline:.65rem}
}
";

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
            style { dangerous_inner_html: USAGE }
            div{class:"ledger-search",
                label{r#for:"request-id",
                    if zh{"请求号（全部日期）"}else{"Request ID (all dates)"}
                    input{id:"request-id",dir:"ltr",autocomplete:"off",spellcheck:"false",
                        required:true,maxlength:255,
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
                        if zh{"清除查询"}else{"Clear"}
                    }
                }
            }
            if s.waiting && !s.complete {
                p { role:"status", class:"ledger-help", if zh { "正在查询…" } else { "Loading records…" } }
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

pub(super) fn records(r: Region, s: &Session) -> Element {
    let zh = r.code.starts_with("zh");
    let rows = s.api.ledger();
    let filtered = s.request_filter.is_some();
    let empty = match (zh, filtered) {
        (true, true) => "未找到此请求的已结算扣费记录。若请求中断或仍在处理中，请稍后用原请求号复查，避免重复调用。",
        (false, true) => "No settled charge found for this request. If interrupted or still in progress, check the same ID again before resending.",
        (true, false) => "本时段暂无入账或已结算扣费记录。可以切换时段，或用请求号查询全部日期。",
        (false, false) => "No credits or settled charges in this period. Choose another range or look up a request across all dates.",
    };
    rsx! {
        if rows.is_empty() {
            p { class:"ledger-empty", role:"status",
                "{empty}"
                if let Some(id)=&s.request_filter { bdi { dir:"ltr", "{id}" } }
            }
        } else {
            div { class:"records ledger-list",
                for item in rows {
                    {receipt(r,item,filtered)}
                }
            }
        }
    }
}

fn receipt(r: Region, item: &Entry, filtered: bool) -> Element {
    let zh = r.code.starts_with("zh");
    let charge = item.kind == "charge";
    let (kind, reference) = match (zh, charge) {
        (true, true) => ("已扣费", "请求号"),
        (false, true) => ("Settled charge", "Request ID"),
        (true, false) => ("已入账", "入账号"),
        (false, false) => ("Posted credit", "Reference"),
    };
    rsx! {
        details { open:filtered,
            summary {
                span { class:"ledger-kind", "{kind}"
                    small { dir:"ltr", {timestamp(item.at)} }
                }
                bdi { class:"ledger-model", dir:"ltr", {item.model.as_deref().unwrap_or("—")} }
                bdi { class:"ledger-amount", dir:"ltr", {dollars(item.amount)} " USD" }
            }
            div { class:"ledger-copy",
                span { "{reference}" }
                code { class:"receipt-id", dir:"ltr", "{item.reference}" }
            }
            {breakdown(r,item)}
        }
    }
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
            div { class:"receipt-prices",
                if let Some(price)=rates {
                    p {
                        if zh { "成交价版本 " } else { "Price version " }
                        bdi { dir:"ltr", class:"version", "{price.version}" }
                        " · {label.price_unit}"
                    }
                } else {
                    p { if zh { "缺少成交价记录。" } else { "Price snapshot unavailable." } }
                }
                if item.estimated==Some(true) {
                    p { if zh { "用量为估算值。" } else { "Estimated usage." } }
                }
                div { class:"receipt-rates",
                    for (name,tokens,rate) in parts {
                        div {
                            span { "{name}" }
                            bdi { dir:"ltr",
                                if let Some(n)=tokens { "{n}" } else { "—" }
                                " Token"
                            }
                            if let Some(value)=rate {
                                bdi { dir:"ltr", {dollars(value)} }
                            }
                        }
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
    fn a_receipt_keeps_exact_nanos_distinct_from_a_credit() {
        let row = |kind: &str, status: &str| {
            serde_json::from_value::<Entry>(serde_json::json!({
                "at":1000, "reference":"test-reference", "kind":kind, "status":status, "amount":"1",
                "input_tokens":null, "cached_input_tokens":null, "output_tokens":null
            }))
            .unwrap()
        };
        for (locale, debit, credit) in [
            (0, "Settled charge", "Posted credit"),
            (1, "已扣费", "已入账"),
        ] {
            let region = crate::catalog::REGIONS[locale];
            let debit_html =
                dioxus_ssr::render_element(receipt(region, &row("charge", "settled"), true));
            let credit_html =
                dioxus_ssr::render_element(receipt(region, &row("credit", "posted"), false));
            assert!(debit_html.contains(debit) && credit_html.contains(credit));
            assert!(debit_html.contains("receipt-rates") && !credit_html.contains("receipt-rates"));
            for html in [debit_html, credit_html] {
                assert!(html.contains("$0.000000001") && html.contains("USD"));
                assert!(html.contains("test-reference"));
            }
        }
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
