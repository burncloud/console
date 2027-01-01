//! A local selection is a review screen. No deep link can perform an action.
use crate::catalog::{Region, REGIONS};
use crate::download::{text, title};
use crate::live::send;
use burncloud_console_web::client::Request;
use dioxus::prelude::*;
use serde::Deserialize;

#[path = "../../local_plan.rs"]
mod plan;

#[derive(Deserialize, Clone)]
struct Offer {
    intent: String,
    device: String,
    alias: String,
    hardware: String,
    fingerprint: String,
    model: String,
    revision: String,
    files: Vec<(String, i64, String)>,
    cached: i64,
    free: i64,
    required: i64,
    license: String,
    upload: bool,
    paid_jobs: bool,
    price: u64,
    expires: i64,
}
impl Offer {
    fn matches(&self) -> bool {
        self.model == plan::MODEL
            && self.revision == plan::REVISION
            && self.files.len() == plan::FILES.len()
            && self
                .files
                .iter()
                .zip(plan::FILES)
                .all(|(v, (name, size, hash))| v.0 == name && v.1 == size && v.2 == hash)
            && (0..=plan::TOTAL).contains(&self.cached)
            && self.required >= plan::TOTAL - self.cached
            && self.free >= self.required
            && self.required > 0
            && !self.upload
            && !self.paid_jobs
            && self.price == 0
            && self.expires > i64::try_from(crate::ui::now()).unwrap_or(i64::MAX)
    }
}
#[derive(Deserialize, Clone)]
struct List {
    offers: Vec<Offer>,
    tasks: Vec<String>,
}
#[derive(Clone)]
enum View {
    Loading,
    Ready(List),
    Sending,
    Cancelled,
    Failed,
}

fn refresh(mut view: Signal<View>, request: Request) {
    view.set(View::Loading);
    spawn(async move {
        let result = match send(request).await {
            Some((200, body)) => serde_json::from_str::<List>(&body).ok(),
            _ => None,
        };
        view.set(result.map_or(View::Failed, View::Ready));
    });
}

fn confirm(mut view: Signal<View>, mut request: Request, item: &Offer) {
    if !matches!(*view.peek(), View::Ready(_)) {
        return;
    }
    if !item.matches() {
        view.set(View::Failed);
        return;
    }
    view.set(View::Sending);
    let next = Request {
        id: 0,
        path: request.path.clone(),
        method: "GET",
        csrf: request.csrf.clone(),
        body: None,
    };
    request.method = "POST";
    request.path.push_str("/confirm");
    request.body = Some(
        serde_json::json!({"intent":item.intent,"fingerprint":item.fingerprint,"confirmed":true})
            .to_string(),
    );
    spawn(async move {
        if let Some((200, _)) = send(request).await {
            refresh(view, next);
        } else {
            view.set(View::Failed);
        }
    });
}

pub fn name(r: Region) -> &'static str {
    text(r, "My devices", "我的设备")
}

pub fn selection(r: Region) -> Element {
    rsx! {
        article{class:"local-plan",
            h2{{text(r,"Local model · pilot","本机模型 · 试点")}}
            p{dir:"ltr","{plan::MODEL} · Q4_K_M · Windows x64 · CUDA 13.5"}
            p{{text(r,"Reference GPU: RTX 3060 (12 GiB). Check your device for availability. Cloud access does not grant local deployment rights.","参考显卡为 RTX 3060（12 GiB）。请在设备页核对可用性。云端调用权限不包含本机部署授权。")}}
            details{summary{{text(r,"Files and checksums","文件与校验值")}}
                {manifest(r)}
            }
            a{class:"link",href:r.href("console/nodes"),{name(r)}" →"}
        }
    }
}
fn manifest(r: Region) -> Element {
    rsx! {
        p{dir:"ltr","{plan::TOTAL} bytes · HF {plan::REVISION}"}
        for (file,bytes,sha) in plan::FILES {
            p{dir:"ltr",b{"{file}"}" · {bytes} bytes" br{} code{"SHA-256 · {sha}"}}
        }
        small{{text(r,"Extraction and rollback require additional space.","解压与回滚需要额外空间。")}}
    }
}

const DEVICE_STYLE: &str = r"
.device-review{font-size:1rem;line-height:1.55;overflow-wrap:anywhere;min-width:0}
.device-review .device-head,.device-review .device-title,.device-review .device-terms{
  display:flex;align-items:baseline;justify-content:space-between;flex-wrap:wrap;gap:.35rem 1rem
}
.device-review :is(h2,h3,p){margin:0}
.device-review .device-head h2{font-size:1.42rem}
.device-review .device-title h3{font-size:1.18rem;margin:0}
.device-head .link,.device-review .device-refresh,.device-review .actions button{
  display:inline-flex;align-items:center;justify-content:center;min-height:44px;max-width:100%;white-space:normal
}
.device-head h2{margin-inline-end:auto}
.device-review .device-refresh{padding-inline:.9rem}
.device-review .device-state,.device-review .device-card,.device-review .local-task{
  background:var(--control,var(--panel));border:1px solid var(--line);border-radius:12px;
  margin-top:1rem;padding:clamp(1rem,2vw,1.5rem)
}
.device-review .local-task{display:flex;flex-wrap:wrap;justify-content:space-between;gap:.5rem;padding-block:.7rem}
.device-review .local-task bdi,.device-review .device-terms strong{color:var(--hi)}
.device-review .device-state[role=alert]{border-inline-start:4px solid currentColor}
.device-review .device-card :is(small,dt),.device-review .device-title bdi{font-size:.9rem;color:var(--soft)}
.device-review .device-card p{margin-top:.3rem}
.device-review .device-model{display:block;margin:1rem 0;color:var(--text);font-weight:600}
.device-review .device-storage{
  display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:.75rem 1rem;
  padding:1rem 0;margin-block:1rem;border-block:1px solid var(--line)
}
.device-review .device-storage dd{font-variant-numeric:tabular-nums;font-weight:600;margin:0}
.device-review .device-files{margin:.7rem 0 .95rem;border-block:1px solid var(--line)}
.device-review .device-files summary{min-height:44px;color:var(--hi);cursor:pointer}
.device-review .device-files code{font-size:.875rem;display:block;white-space:normal;user-select:all}
.device-review .device-files p{margin:0 0 .85rem}
.device-review .device-files small{display:block;margin-bottom:.85rem}
.device-review .device-terms{align-items:center}
.device-review .actions{margin-top:1rem;flex-wrap:wrap;gap:.6rem}
.device-review~.refresh-view{display:none}
@media(max-width:860px){
  .device-review .device-storage{grid-template-columns:minmax(0,1fr);gap:.45rem}
  .device-storage>div{display:flex;align-items:baseline;flex-wrap:wrap;gap:.15rem .6rem;justify-content:space-between}
  .device-storage dd{margin-inline-start:auto}
}
@media(max-width:520px){
  .device-review .device-head{align-items:center;gap:.25rem .7rem}
  .device-review .device-head h2{flex-basis:100%}
  .device-review .actions button{width:100%}
}
";

fn byte_count(bytes: i64) -> String {
    let digits = bytes.to_string();
    let mut result = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            result.push(',');
        }
        result.push(digit);
    }
    result
}

fn expiry(epoch: i64) -> String {
    use burncloud_console_web::time::{format_month_day_time, UnixMillis, UtcOffset};
    u64::try_from(epoch)
        .ok()
        .and_then(|ms| format_month_day_time(UnixMillis(ms), UtcOffset::from_minutes(0)?))
        .map_or_else(|| "—".into(), |date| format!("{date} UTC"))
}

fn device_summary(r: Region, item: &Offer) -> Element {
    let sizes = [
        (text(r, "Free", "可用空间"), item.free),
        (text(r, "Required", "需要空间"), item.required),
        (text(r, "Verified cache", "已校验缓存"), item.cached),
    ];
    rsx! {
        div{class:"device-title",
            h3{bdi{"{item.alias}"}}
            bdi{dir:"ltr","{item.device}"}
        }
        p{bdi{"{item.hardware}"}}
        code{class:"device-model",dir:"ltr","{item.model} · Q4_K_M"}
        dl{class:"device-storage",
            for (label,bytes) in sizes {
                div{dt{"{label}"}dd{dir:"ltr",{byte_count(bytes)}" B"}}
            }
        }
        p{{text(r,"License","许可")}" · " bdi{"{item.license}"}}
        p{{text(r,"Confirm before","确认截止时间")}" · " bdi{dir:"ltr",{expiry(item.expires)}}}
        details{class:"device-files",
            summary{{text(r,"Files and checksums","文件与校验值")}" · {plan::FILES.len()}"}
            {manifest(r)}
        }
        div{class:"device-terms",
            span{{text(r,"P2P download · Uploads and paid jobs off","P2P 下载 · 上传与接单均关闭")}}
            strong{dir:"ltr","USD 0"}
        }
    }
}

#[component]
pub fn Devices(locale: usize, session: Signal<crate::live::Session>) -> Element {
    let r = REGIONS[locale];
    let mut view = use_signal(|| View::Loading);
    let op = move || session.peek().api.deployment_list().ok();
    use_effect(move || {
        if let Some(req) = op() {
            refresh(view, req);
        } else {
            view.set(View::Failed);
        }
    });
    let data = view.read().clone();
    rsx! {
        section{class:"device-review",
            style{dangerous_inner_html:DEVICE_STYLE}
            div{class:"device-head",
                h2{{name(r)}}
                a{class:"link",href:r.href("node"),{title(r)}}
                button{class:"outline device-refresh",disabled:matches!(*view.read(),View::Sending|View::Loading),onclick:move |_|if let Some(req)=op(){refresh(view,req);},"{r.w.refresh}"}
            }
            match data {
                View::Loading=>rsx!{p{class:"device-state",role:"status",{text(r,"Checking authorized devices…","正在检查已授权的设备…")}}},
                View::Sending=>rsx!{p{class:"device-state",role:"status",{text(r,"Submitting your selection. Wait for a task number.","正在提交，请等待任务号。")}}},
                View::Failed=>rsx!{p{class:"device-state",role:"alert",{text(r,"The offer expired, changed or could not be verified. Refresh and check your task numbers before retrying.","授权已过期、已变更或暂时无法核实。请先刷新并核对任务号，避免重复提交。")}}},
                View::Cancelled=>rsx!{p{class:"device-state",role:"status",{text(r,"Cancelled. No task submitted. Refresh to review devices again.","已取消，未提交任务。刷新后可重新查看设备。")}}},
                View::Ready(list)=>rsx!{
                    for task in list.tasks {
                        p{class:"local-task",{text(r,"Recorded task","已记录任务")} bdi{dir:"ltr","#{task}"}}
                    }
                    if list.offers.iter().all(|item|!item.matches()){
                        p{class:"device-state",role:"status",{text(r,"No new deployment is available. Sign in to Node with this account, check authorization and free space, then refresh.","暂无可确认的部署。请在 Node 上登录同一账户，核对设备授权和可用空间后刷新。")}}
                    }
                    for item in list.offers.into_iter().filter(Offer::matches){
                        article{class:"device-card",
                            {device_summary(r,&item)}
                            div{class:"actions",
                                button{class:"primary device-confirm",onclick:move |_|if let Some(req)=op(){confirm(view,req,&item);},{text(r,"Confirm this device","确认在此设备部署")}}
                                button{class:"outline device-cancel",onclick:move |_|view.set(View::Cancelled),{text(r,"Cancel","取消")}}
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    fn fixture() -> Offer {
        Offer {
            intent: "internal-intent".into(),
            device: "node-5".into(),
            alias: "Desktop".into(),
            hardware: "RTX 3060".into(),
            fingerprint: "internal-fingerprint".into(),
            model: plan::MODEL.into(),
            revision: plan::REVISION.into(),
            files: plan::FILES
                .into_iter()
                .map(|(name, size, hash)| (name.into(), size, hash.into()))
                .collect(),
            cached: 0,
            free: 6_000_000_000,
            required: 5_000_000_000,
            license: "Test".into(),
            upload: false,
            paid_jobs: false,
            price: 0,
            expires: 1_820_000_000_000,
        }
    }

    #[test]
    fn summary_keeps_device_storage_and_manifest_without_internal_ids() {
        let item = fixture();
        for region in &REGIONS[..2] {
            let html = dioxus_ssr::render_element(device_summary(*region, &item));
            for word in ["node-5", "USD 0", "5,000,000,000 B", "UTC", plan::MODEL] {
                assert!(html.contains(word));
            }
            for (_, _, hash) in plan::FILES {
                assert!(html.contains(hash));
            }
            assert!(!html.contains(&item.intent));
            assert!(!html.contains(&item.fingerprint));
        }
    }

    #[test]
    fn rejected_offers_stay_out_of_the_review() {
        let mut item = fixture();
        assert!(item.matches());
        item.free = item.required - 1;
        assert!(!item.matches());
        item.free = item.required;
        item.expires = 0;
        assert!(!item.matches());
        item.expires = 1_820_000_000_000;
        item.files[0].2.clear();
        assert!(!item.matches());
    }
}
