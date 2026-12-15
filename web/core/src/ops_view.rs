//! Reports and dual review of financial orders for the isolated operator site. Never restore browser cookies on startup.
//! The browser enforces same-origin fetches, timeouts, idle lock and visibility notifications.
mod reports;
mod review;
use review::{Decision, Review};

use reports::{Page, Topic};
use serde::Deserialize;
use serde_json::json;

const SESSION: &str = "/ops/v1/session";
const CHECK_ORDER: &str = "审批结果未确认，按 6 核对原单，勿重复提交";
const BAD_REPLY: &str = "响应不匹配，已丢弃";
const UNCERTAIN: &str = "已锁定，服务端会话未确认关闭";

/// Send once, without logging, caching, following redirects or automatically retrying.
pub struct Call {
    /// Match completion to this exact request.
    pub id: u64,
    /// Writes only change the session or request or decide a financial order.
    pub method: &'static str,
    /// Relative operator API path.
    pub path: String,
    /// Value for X-Console-CSRF, including authenticated reads.
    pub csrf: String,
    /// JSON payload. A review sends only the approval ID.
    pub body: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Login {
    account: String,
    username: String,
    role: String,
    csrf: String,
}

fn operator(username: &str) -> bool {
    username == "admin"
        || username.strip_prefix("ops.").is_some_and(|name| {
            (1..=32).contains(&name.len())
                && name.as_bytes()[0].is_ascii_alphanumeric()
                && name
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"._-".contains(&c))
        })
}

fn named(account: &str) -> bool {
    hex_id(account, "ops_")
}

fn hex_id(account: &str, prefix: &str) -> bool {
    account.strip_prefix(prefix).is_some_and(|id| {
        id.len() == 32
            && id
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    })
}

fn proof(raw: &str, expected: &str) -> Option<Login> {
    let s: Login = serde_json::from_str(raw).ok()?;
    let right_id = if expected == "admin" {
        s.account == "ops_admin"
    } else {
        named(&s.account)
    };
    (s.username == expected
        && s.role == "admin"
        && right_id
        && s.csrf.len() == 43
        && s.csrf
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c)))
    .then_some(s)
}

/// Local lock deadline, measured against the last accepted interaction.
pub const IDLE_MILLIS: f64 = 900_000.;

/// Trusted desktop event from a visible operator panel.
#[derive(Clone, Copy)]
pub enum Input<'a> {
    /// Browser key name.
    Key(&'a str),
    /// Plain text paste on the login form.
    Paste(&'a str),
}

enum Pending {
    Login(String),
    CancelLogin(String),
    Read,
    Logout(bool),
    Decide(review::Sent),
}

/// Single flight state machine. Only one validated page is retained.
#[derive(Default)]
pub struct Panel {
    serial: u64,
    queued: Option<Call>,
    pending: Option<Pending>,
    username: String,
    password: String,
    editing_password: bool,
    csrf: String,
    actor: String,
    review: Option<Review>,
    submitted: Option<String>,
    topic: Topic,
    page: u32,
    scroll: usize,
    report: Page,
    status: &'static str,
}

impl Panel {
    /// Start at the sign-in form without sending any request.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn send(
        &mut self,
        action: Pending,
        method: &'static str,
        path: String,
        csrf: String,
        body: Option<String>,
    ) {
        let Some(id) = self.serial.checked_add(1) else {
            self.clear("请求序号已用尽，请重新加载");
            return;
        };
        self.serial = id;
        self.queued = Some(Call {
            id,
            method,
            path,
            csrf,
            body,
        });
        self.pending = Some(action);
        self.status = "请求中…";
    }

    /// Pop a request exactly once. Continue pumping after receive or hide.
    pub fn take(&mut self) -> Option<Call> {
        self.queued.take()
    }

    fn clear(&mut self, status: &'static str) {
        *self = Self {
            serial: self.serial,
            status,
            ..Self::default()
        };
    }

    /// Lock immediately. A late successful login can only lead to a logout.
    pub fn hide(&mut self) {
        match self.pending.take() {
            Some(op @ (Pending::Logout(_) | Pending::CancelLogin(_))) => self.pending = Some(op),
            Some(Pending::Login(name)) if self.queued.is_none() => {
                self.clear("正在关闭会话…");
                self.pending = Some(Pending::CancelLogin(name));
            }
            action @ (Some(Pending::Login(_) | Pending::Read | Pending::Decide(_)) | None) => {
                let recheck = matches!(action, Some(Pending::Decide(_))) && self.queued.is_none();
                let csrf = std::mem::take(&mut self.csrf);
                self.clear("已清除本地内容");
                if !csrf.is_empty() {
                    self.send(
                        Pending::Logout(recheck),
                        "DELETE",
                        SESSION.into(),
                        csrf,
                        Some("{}".into()),
                    );
                }
            }
        }
    }

    /// Paste one field atomically. Never interpret pasted text as keys.
    pub fn paste(&mut self, text: &str) {
        if self.pending.is_some() || !self.csrf.is_empty() {
            return;
        }
        let text = if self.editing_password {
            text.strip_suffix("\r\n")
                .or_else(|| text.strip_suffix('\n'))
                .unwrap_or(text)
        } else {
            text
        };
        let (field, max) = if self.editing_password {
            (&mut self.password, 256)
        } else {
            (&mut self.username, 36)
        };
        if text.is_empty()
            || text.len() > max - field.len()
            || text.chars().any(char::is_control)
            || (!self.editing_password
                && !text
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)))
        {
            self.status = "输入无效或过长";
            return;
        }
        field.push_str(text);
        self.status = "";
    }

    fn login_key(&mut self, key: &str) {
        match key {
            "Tab" | "ArrowDown" | "ArrowUp" => self.editing_password = !self.editing_password,
            "Backspace" => {
                let field = if self.editing_password {
                    &mut self.password
                } else {
                    &mut self.username
                };
                field.pop();
            }
            "Enter" if !self.editing_password => self.editing_password = true,
            "Enter" => {
                self.username.make_ascii_lowercase();
                if !operator(&self.username) || self.password.len() < 10 {
                    self.status = "检查运营用户名及口令长度";
                    return;
                }
                let body = json!({"username":self.username, "password":self.password}).to_string();
                let name = std::mem::take(&mut self.username);
                self.password = String::new();
                self.editing_password = false;
                self.send(
                    Pending::Login(name),
                    "POST",
                    SESSION.into(),
                    "login".into(),
                    Some(body),
                );
            }
            _ if key.len() == 1 && !key.as_bytes()[0].is_ascii_control() => self.paste(key),
            _ => {}
        }
    }

    fn load(&mut self, topic: Topic, page: u32) {
        self.topic = topic;
        self.submitted = None;
        self.page = page;
        self.report = Page::default();
        self.scroll = 0;
        self.send(
            Pending::Read,
            "GET",
            topic.path(page),
            self.csrf.clone(),
            None,
        );
    }

    /// Process an event using the browser clock in milliseconds.
    pub fn input(&mut self, event: Input<'_>, last: &mut f64, now: f64) {
        if !(0.0..IDLE_MILLIS).contains(&(now - *last)) {
            self.hide();
            *last = now;
            return;
        }
        match event {
            Input::Key(key) => self.key(key),
            Input::Paste(text) => {
                if !self.csrf.is_empty() || self.pending.is_some() {
                    return;
                }
                let len = self.password.len() + self.username.len();
                self.paste(text);
                if len == self.password.len() + self.username.len() {
                    return;
                }
            }
        }
        *last = now;
    }

    /// Handle a browser key name or one printable ASCII character.
    pub fn key(&mut self, key: &str) {
        if self.review.is_some() {
            self.review_key(key);
            return;
        }
        if key == "Escape" || (!self.csrf.is_empty() && matches!(key, "q" | "Q")) {
            self.hide();
            return;
        }
        if self.pending.is_some() {
            return;
        }
        if self.csrf.is_empty() {
            self.login_key(key);
        } else if let Some(next) = self.topic.select(key) {
            self.load(next, 0);
        } else {
            let step = if matches!(self.topic, Topic::Holds) {
                2
            } else {
                1
            };
            match key {
                "n" | "N" if matches!(self.topic, Topic::Holds) => self.start_proposal(),
                "a" | "A" if matches!(self.topic, Topic::Orders) => {
                    self.start_review(Decision::Confirm);
                }
                "u" | "U" if matches!(self.topic, Topic::Orders) => {
                    self.start_review(Decision::Recover);
                }
                "d" | "D" if matches!(self.topic, Topic::Orders) => {
                    self.start_review(Decision::Reject);
                }
                "ArrowDown" if self.scroll + step < self.report.rows.len() => self.scroll += step,
                "ArrowUp" => self.scroll = self.scroll.saturating_sub(step),
                "Home" => self.scroll = 0,
                "PageDown" if self.report.more && self.page < u32::MAX => {
                    self.load(self.topic, self.page + 1);
                }
                "PageUp" if self.page > 0 => self.load(self.topic, self.page - 1),
                "r" | "R" | "Enter" => self.load(self.topic, self.page),
                _ => {}
            }
        }
    }

    fn success(&mut self, action: Pending, body: &str) {
        match action {
            Pending::Login(name) => {
                if let Some(token) = proof(body, &name) {
                    self.actor = token.account;
                    self.csrf = token.csrf;
                    self.load(Topic::Stats, 0);
                } else {
                    self.clear("登录响应不匹配，会话状态未知");
                }
            }
            Pending::CancelLogin(name) => {
                if let Some(token) = proof(body, &name) {
                    self.csrf = token.csrf;
                    self.hide();
                } else {
                    self.clear(UNCERTAIN);
                }
            }
            Pending::Decide(sent) => self.status = sent.receipt(body, &mut self.submitted),
            Pending::Logout(recheck) => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Closed {
                    ok: bool,
                }
                self.clear(
                    if serde_json::from_str::<Closed>(body).is_ok_and(|r| r.ok) {
                        if recheck {
                            "已退出，请重新登录核对原审批单"
                        } else {
                            "已退出"
                        }
                    } else if recheck {
                        "服务端会话未确认关闭，请重新登录核对原审批单"
                    } else {
                        UNCERTAIN
                    },
                );
            }
            Pending::Read => {
                if let Some(report) = self
                    .topic
                    .parse(body)
                    .filter(|data| !data.rows.iter().any(|row| row.contains(&self.csrf)))
                {
                    self.status = if report.rows.is_empty() {
                        "暂无记录"
                    } else {
                        ""
                    };
                    self.report = report;
                } else {
                    self.status = BAD_REPLY;
                }
            }
        }
    }

    /// Complete the dispatched request. Pass None on transport failure or timeout.
    /// Ignore duplicates, stale identifiers and responses for calls not yet dispatched.
    pub fn receive(&mut self, id: u64, reply: Option<(u16, &str)>) {
        if self.serial != id || self.queued.is_some() {
            return;
        }
        let Some(action) = self.pending.take() else {
            return;
        };
        match reply {
            Some((200, body)) if body.len() <= 1_048_576 => self.success(action, body),
            _ if matches!(action, Pending::Logout(true)) => {
                self.clear("服务端会话未确认关闭，请重新登录核对原审批单");
            }
            _ if matches!(action, Pending::Decide(_)) => {
                if matches!(reply, Some((401 | 403, _))) {
                    self.clear("登录或授权已失效，请重新登录核对原审批单");
                } else {
                    self.status = CHECK_ORDER;
                }
            }
            _ if matches!(action, Pending::Logout(false) | Pending::CancelLogin(_)) => {
                self.clear(UNCERTAIN);
            }
            Some((401, _)) => self.clear("登录失败或会话过期"),
            Some((403, body))
                if matches!(action, Pending::Read)
                    && body.len() < 256
                    && serde_json::from_str::<serde_json::Value>(body)
                        .is_ok_and(|v| v == json!({"error":"forbidden"})) =>
            {
                self.status = "没有此页权限，可切换栏目";
            }
            Some((403, _)) => self.clear("会话校验失败，请重新登录"),
            Some((429, _)) => self.status = "请求过于频繁，请稍后重试",
            _ if matches!(action, Pending::Login(_)) => self.clear("登录未确认，请重新登录"),
            None => self.status = "请求超时或网络中断，按 R 刷新",
            Some((200, _)) => self.status = BAD_REPLY,
            Some(_) => self.status = "查询失败，按 R 刷新",
        }
    }

    /// Return terminal lines fitted to the available cells. Credentials are never echoed.
    #[must_use]
    pub fn lines(&self, width: u16, height: u16) -> Vec<String> {
        if width < 2 || height == 0 {
            return Vec::new();
        }
        let mut lines = Vec::new();
        let mut add = |s: &str| {
            let mut line = String::new();
            let mut columns = 0;
            for ch in s.chars() {
                let cells = if ch.is_ascii() { 1 } else { 2 };
                if columns + cells > u32::from(width) {
                    lines.push(std::mem::take(&mut line));
                    columns = 0;
                }
                line.push(ch);
                columns += cells;
                if lines.len() >= usize::from(height) {
                    return;
                }
            }
            lines.push(line);
        };
        if self.csrf.is_empty() {
            add("运营登录  /  报表与资金复核");
            let marker = |focus| {
                if self.editing_password == focus {
                    ">"
                } else {
                    " "
                }
            };
            let masked = |text: &str| if text.is_empty() { "[空]" } else { "******" };
            add(&format!(
                "{} 用户名  {}",
                marker(false),
                masked(&self.username)
            ));
            add(&format!(
                "{} 口令    {}",
                marker(true),
                masked(&self.password)
            ));
            add(self.status);
            add("Tab 切换输入框  Enter 继续  Esc 清空");
            add("仅限运营账号。隐藏页面时自动锁定。");
        } else if let Some(review) = &self.review {
            for line in review.lines(&self.actor) {
                add(&line);
            }
        } else {
            let more = if self.report.more { "  有下页" } else { "" };
            let can_request = self.report.proposals.iter().any(Option::is_some);
            let access = if can_request {
                "申请"
            } else if matches!(self.topic, Topic::Orders) {
                "复核"
            } else {
                "只读"
            };
            add(&format!(
                "运营 / {}  第 {} 页{more}  {access}",
                self.topic.title(),
                u64::from(self.page) + 1
            ));
            add("1 概览  2 用户  3 渠道模型  4 价格");
            add("5 异常  6 审批  7 待结算    8 健康");
            add("上下滚动  PgUp/PgDn 翻页  R 刷新  Esc 退出");
            if can_request {
                add("选择首行  N 申请释放或按已确认金额补结  用量缺失只读");
            }
            if let Some(id) = &self.submitted {
                add(&format!("申请 #{id}  待审批，按 6 核对"));
            }
            if !self.report.approvals.is_empty() {
                add("选择首行  A 确认  D 驳回  U 按原单恢复");
            }
            if !self.status.is_empty() {
                add(self.status);
            }
            for row in self
                .report
                .rows
                .iter()
                .skip(self.scroll)
                .take(usize::from(height))
            {
                add(row);
            }
        }
        lines.truncate(usize::from(height));
        lines
    }
}

#[cfg(test)]
mod tests;
