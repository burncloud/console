//! Public routes use a reviewed release record, independent of cloud offers and login.
use crate::catalog::{Region, State, PUBLIC_ORIGIN};
use crate::ui::{copy_button, heading};
use dioxus::prelude::*;

pub fn independent(path: &str) -> bool {
    matches!(path, "node" | "docs/node")
}

pub(crate) fn text(r: Region, en: &'static str, zh: &'static str) -> &'static str {
    if r.code == "zh-cn" {
        zh
    } else {
        en
    }
}

pub fn title(r: Region) -> &'static str {
    text(r, "Download Node", "下载 Node")
}
pub fn guide_title(r: Region) -> &'static str {
    text(r, "Node installation guide", "Node 安装指南")
}
pub fn summary(r: Region) -> &'static str {
    text(
        r,
        "Run a model on your own Windows PC. You can use the cloud API without installing Node.",
        "在自己的 Windows 电脑上运行模型。使用云端 API 无需安装 Node。",
    )
}
pub fn cost(r: Region) -> &'static str {
    text(
        r,
        "Downloading Node does not incur token charges.",
        "下载 Node 不产生 Token 费用。",
    )
}
fn language(r: Region) -> &'static str {
    text(r, "en", "zh-CN")
}
fn fallback(r: Region) -> Element {
    rsx! {if !matches!(r.code,"en"|"zh-cn") {
        p{lang:"en","Node information is available in English and Simplified Chinese."}
    }}
}
pub fn page(st: Signal<State>, r: Region) -> Element {
    let path = text(r, "/node/", "/zh-cn/node/");
    let share = format!("{PUBLIC_ORIGIN}{path}");
    let copy = text(r, "Copy page link", "复制页面链接");
    rsx! {
        section{class:"page node-page",lang:language(r),dir:"ltr",
            {heading(title(r),"BURNCLOUD NODE")}
            {fallback(r)}
            p{class:"node-intro",{summary(r)}}
            div{class:"node-main",
                article{class:"node-release",
                    h2{"Windows · x64"}
                    if let Some(file)=crate::node_release::release() {
                        p{"{file.version} · {file.bytes} bytes · {file.publisher}"}
                        code{"SHA-256 · {file.sha256}"}
                        div{class:"node-actions",
                            a{class:"primary node-setup",download:"",href:file.path(),{text(r,"Download for Windows","下载 Windows 安装包")}}
                        }
                    }else{
                        p{id:"node-unavailable",role:"status",{text(r,"A signed installer is not yet available. Check this page again before installing.","签名安装包尚未发布。请在安装前回到本页查看发行信息。")}}
                    }
                    p{class:"node-cost",{cost(r)}}
                    div{class:"node-link",
                        code{title:"{share}",span{"{PUBLIC_ORIGIN}"}span{"{path}"}}
                        {copy_button(st,copy,r.w.copied,share.clone())}
                    }
                    small{{text(r,"On a phone? Open this link on your Windows PC.","手机用户可复制链接，在 Windows 电脑上打开。")}}
                }
                aside{class:"node-guide",
                    h2{{text(r,"Before you install","安装前准备")}}
                    p{{text(r,"Check your GPU, driver and free disk space. Verify the installer signature and SHA-256 before you run it.","检查显卡、驱动和剩余磁盘空间。运行安装包前，请核对签名和 SHA-256。")}}
                    a{class:"outline",href:r.href("docs/node"),{guide_title(r)}}
                }
            }
            {crate::deployment::selection(r)}
            nav{class:"node-actions",
                a{class:"link",href:r.href("docs"),"{r.w.docs}"}
                a{class:"link",href:r.href("models"),"{r.w.models}"}
            }
        }
    }
}
pub fn guide(r: Region) -> Element {
    let steps=[
        (text(r,"Check the installer","核对安装包"),text(r,"Use the Windows x64 download page. Compare the file size, SHA-256 and trusted publisher with the release record. Stop if the signature is missing or Windows reports a mismatch.","从 Windows x64 下载页取包。对照发行记录核对文件大小、SHA-256 和受信任的发布者。缺少签名或系统报告不一致时，请停止安装。")),
        (text(r,"Prepare the PC","准备电脑"),text(r,"Use a standard account. Check the GPU, driver and free space before downloading a model. For offline use, prepare the approved runtime, engine and model for the exact version. Keep the original files for recovery.","使用普通账户。下载模型前检查显卡、驱动和可用空间。离线使用前，请备齐获准版本的运行库、引擎和模型。保留原文件以便恢复。")),
        (text(r,"Verify a local answer","验证本机首答"),text(r,"Choose local execution. Confirm the device, model version and file sizes. Ask a test question and verify the answer and GPU activity on this PC. Use the local address and port shown by Node. The website API uses a separate cloud endpoint.","选择在本机运行。核对设备、模型版本和文件大小。发送测试问题，在本机核对答案与 GPU 活动。本机服务使用 Node 显示的地址和端口，官网 API 使用独立的云端地址。")),
        (text(r,"Recover or uninstall","恢复或卸载"),text(r,"If verification fails, stop and check the release record before retrying. To remove Node, withdraw any sharing permissions, stop local tasks and use Windows Installed apps. Review saved models separately.","校验失败时先停止，核对发行记录后再重试。卸载前撤回已授予的共享权限，停止本机任务，再从 Windows 的“已安装的应用”中卸载。另行检查已保存的模型。")),
    ];
    rsx! {section{class:"page node-page",dir:"ltr",lang:language(r),
        {heading(guide_title(r),"BURNCLOUD NODE")}
        {fallback(r)}
        a{class:"link",href:r.href("node"),{title(r)}}
        ol{class:"node-steps",
            for (label,body) in steps{li{h2{"{label}"}p{"{body}"}}}
        }
        a{class:"link",href:r.href("docs"),"{r.w.docs}"}
    }}
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use crate::catalog::REGIONS;
    use crate::screen::App;
    use dioxus::prelude::*;

    fn render(locale: usize, route: &str) -> String {
        dioxus_ssr::render_element(rsx! { App { locale, route: route.to_string() } })
    }

    #[test]
    fn node_download_and_guide_keep_local_links_and_release_gate() {
        for locale in [0, 1] {
            let r = REGIONS[locale];
            let page = render(locale, "node");
            let guide = render(locale, "docs/node");
            assert!(page.contains(&format!(r#"href="{}""#, r.href("docs/node"))));
            assert!(guide.contains(&format!(r#"href="{}""#, r.href("node"))));
            assert!(page.contains(&format!("{}{}", super::PUBLIC_ORIGIN, r.href("node"))));
            assert!(page.contains(super::cost(r)));
            assert!(guide.contains("SHA-256"));
            if let Some(file) = crate::node_release::release() {
                assert!(page.contains(&file.path()));
                assert!(page.contains(&file.sha256));
                assert!(!page.contains("node-unavailable"));
            } else {
                assert!(page.contains("node-unavailable"));
                assert!(!page.contains("/downloads/node/"));
            }
        }
    }
}
