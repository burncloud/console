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
        section{class:"local-plan",
            h2{{name(r)}}
            a{class:"link",href:r.href("node"),{title(r)}}
            match data {
                View::Loading|View::Sending=>rsx!{p{role:"status","…"}},
                View::Failed=>rsx!{p{role:"alert",{text(r,"The offer expired, changed or could not be verified. Refresh and check your task numbers before retrying.","授权已过期、已变更或暂时无法核实。请先刷新并核对任务号，避免重复提交。")}}},
                View::Cancelled=>rsx!{p{role:"status",{text(r,"Cancelled. No task submitted.","已取消，未提交任务。")}}},
                View::Ready(list)=>rsx!{
                    for task in list.tasks {p{class:"local-task",{text(r,"Recorded task","已记录任务")}" #{task}"}}
                    if list.offers.iter().all(|item|!item.matches()){
                        p{{text(r,"No approved device is ready. Install Node and sign in with this account, then check again.","暂无已授权且就绪的设备。请先安装 Node，使用本账户登录后再检查。")}}
                    }
                    for item in list.offers.into_iter().filter(Offer::matches){
                        article{class:"node-release",
                            h3{"{item.alias} · {item.device}"}
                            p{"{item.hardware}"}
                            p{dir:"ltr","{item.model} · Q4_K_M"}
                            {manifest(r)}
                            p{{text(r,"Verified cache","已校验缓存")}" {item.cached} bytes · "{text(r,"Required","需要空间")}" {item.required} bytes · "{text(r,"Free","剩余空间")}" {item.free} bytes"}
                            p{{text(r,"License","许可")}" · {item.license}"}
                            p{{text(r,"Approved P2P download · USD 0 · Uploads and paid jobs off","授权 P2P 下载 · 费用 USD 0 · 上传与接单均关闭")}}
                            div{class:"actions",
                                button{class:"primary",onclick:move |_|if let Some(req)=op(){confirm(view,req,&item);},{text(r,"Confirm this device","确认在此设备部署")}}
                                button{class:"outline",onclick:move |_|view.set(View::Cancelled),{text(r,"Cancel","取消")}}
                            }
                        }
                    }
                }
            }
            button{class:"link",disabled:matches!(*view.read(),View::Sending|View::Loading),onclick:move |_|if let Some(req)=op(){refresh(view,req);},"{r.w.refresh}"}
        }
    }
}
