//! Keyboard-driven operator desk. A selection is valid only in its own report page.
use crate::client::{operations::Ops, Fault};
use crate::flow::{view::Tone, Input};
use crate::keymap::Key;
use crate::terminal::{
    display::style,
    forms::{actions, Form},
    reports::{Page, Topic, MENU},
    skin::{
        at, center, end, fg, paint, rect, row, shell, size, strong, viewport, SignIn, BLUE, DIM,
        GREEN, INK, LIFT, ORANGE, PANEL, PICK, RED, SOFT,
    },
    transport::{Local, Session, Site},
};
use ratatui::{backend::Backend, layout::Rect, Frame};
use unicode_width::UnicodeWidthChar;
#[cfg(test)]
use unicode_width::UnicodeWidthStr;

#[derive(Default)]
struct Login {
    username: String,
    secret: String,
    password: bool,
    invalid: bool,
}

impl Login {
    fn add(&mut self, s: &str) -> bool {
        let (field, max) = if self.password {
            (&mut self.secret, 256)
        } else {
            (&mut self.username, 36)
        };
        if field.len() + s.len() > max || !s.bytes().all(|c| (32..=126).contains(&c)) {
            return false;
        }
        field.push_str(s);
        true
    }
}

#[derive(Default)]
struct Status {
    text: String,
    alert: bool,
}
impl Status {
    fn error(s: &str) -> Self {
        Self {
            text: s.into(),
            alert: true,
        }
    }
    fn ok(text: String) -> Self {
        Self { text, alert: false }
    }
    fn failed(error: Fault, write: bool) -> Self {
        Self::error(match error {
            Fault::Invalid => "输入不匹配或不可操作，请核对所选记录",
            Fault::Forbidden => "权限不足，请选择获授权的功能",
            Fault::Unauthorized => "会话已过期，请重新登录",
            Fault::Http(409) => "记录冲突，请刷新核对原单",
            Fault::Http(422) => "数据不符合要求，操作被拒绝",
            Fault::RateLimited => "请求过于频繁，请稍后刷新",
            _ if write => "结果未确认，请核对原单与账本，勿重复提交",
            Fault::Busy | Fault::Http(_) | Fault::Protocol => "读取失败，请按 r 重试",
        })
    }
}

/// Operator state. Always starts without a retained session.
pub struct Desk<'a> {
    local: &'a Local,
    login: Login,
    ops: Option<Ops<Session<'a>>>,
    topic: Topic,
    days: u8,
    scope: [String; 3],
    editing: Option<String>,
    page: u32,
    report: Page,
    selected: usize,
    form: Option<Form>,
    status: Status,
    scroll: usize,
    fits: bool,
}

impl<'a> Desk<'a> {
    /// No secrets are read from the process environment.
    #[must_use]
    pub fn new(local: &'a Local) -> Self {
        Self {
            local,
            login: Login::default(),
            ops: None,
            topic: Topic::Accounts,
            days: 1,
            scope: Default::default(),
            editing: None,
            page: 0,
            report: Page::default(),
            selected: 0,
            form: None,
            status: Status::default(),
            scroll: 0,
            fits: false,
        }
    }

    /// Discard local state before waiting for the sign-out acknowledgement.
    ///
    /// # Errors
    /// A lost acknowledgement leaves the session's remote state unconfirmed.
    pub fn close(&mut self) -> Result<(), Fault> {
        let ops = self.ops.take();
        *self = Self::new(self.local);
        if let Some(ops) = ops {
            ops.logout()?;
        }
        Ok(())
    }
    /// Local lock on inactivity or focus loss.
    pub fn lock(&mut self) {
        if self.ops.is_none() {
            self.login.secret = String::new();
            return;
        }
        self.status = if self.close().is_ok() {
            Status::error("已锁定，请重新登录")
        } else {
            Status::error("已锁定，服务端退出未确认")
        };
    }

    /// Only a credential field can accept a single-line paste.
    pub fn paste(&mut self, value: &str) {
        if self.form.is_some() {
            self.form = None;
            self.status = Status::error("确认表单禁止粘贴，已取消");
            return;
        }
        if self.ops.is_some() || !self.login.add(value) {
            self.login.invalid = self.ops.is_none();
            self.status = Status::error("此处禁止粘贴或输入超限");
        }
    }

    fn sign_in(&mut self, input: Input) {
        if self.login.invalid && input != Input::Key(Key::Esc) {
            self.status = Status::error("输入无效，请按 Esc 清空后重试");
            return;
        }
        match input {
            Input::Key(Key::Char(c)) => self.paste(&c.to_string()),
            Input::Key(Key::Esc) => {
                self.login = Login::default();
                self.status = Status::default();
            }
            Input::Tab => self.login.password = !self.login.password,
            Input::Backspace => {
                if self.login.password {
                    self.login.secret.pop();
                } else {
                    self.login.username.pop();
                }
            }
            Input::Enter => {
                let password = std::mem::take(&mut self.login.secret);
                if self.login.username.is_empty() || password.is_empty() {
                    self.status = Status::error("请填写运营账号和密码");
                    return;
                }
                match Ops::login(
                    self.local.open(Site::Operator),
                    &self.login.username,
                    &password,
                ) {
                    Ok(ops) => {
                        self.ops = Some(ops);
                        self.load();
                    }
                    Err(Fault::Unauthorized | Fault::Forbidden) => {
                        self.status = Status::error("账号或密码无效");
                    }
                    Err(Fault::RateLimited) => {
                        self.status = Status::error("请求过于频繁，请稍后登录");
                    }
                    Err(_) => self.status = Status::error("登录响应未确认，请检查本地服务"),
                }
            }
            Input::Key(_)
            | Input::Register
            | Input::Language
            | Input::Username
            | Input::Password
            | Input::Row(_) => {}
        }
    }
    fn failed(&mut self, e: Fault, write: bool) {
        if e == Fault::Unauthorized {
            *self = Self::new(self.local);
        }
        self.status = Status::failed(e, write);
    }

    fn load(&mut self) {
        self.form = None;
        self.report = Page::default();
        self.scroll = 0;
        self.status = Status::default();
        let Some(ops) = self.ops.as_mut() else { return };
        match self.topic.load(
            ops,
            self.page,
            self.days,
            self.scope.each_ref().map(String::as_str),
        ) {
            Ok(report) => {
                self.selected = self.selected.min(report.rows.len().saturating_sub(1));
                self.report = report;
            }
            Err(e) => self.failed(e, false),
        }
    }

    fn change(&mut self, form: Form) {
        let Some(row) = self.report.rows.get(self.selected) else {
            return;
        };
        let Some(ops) = self.ops.as_mut() else { return };
        let result = form.submit(ops, &row.target);
        self.report = Page::default();
        self.selected = 0;
        self.scroll = 0;
        match result {
            Ok(message) => {
                self.load();
                if self.status.alert {
                    self.status.text = format!("{message} • 刷新失败");
                } else {
                    self.status = Status::ok(message);
                }
            }
            Err(e) => self.failed(e, true),
        }
    }

    fn choose(&mut self, topic: Topic, page: u32) {
        self.page = page;
        self.topic = topic;
        self.selected = 0;
        self.load();
    }

    fn edit_scope(&mut self, mut draft: String, input: Input) {
        match input {
            Input::Key(Key::Esc) => {
                self.status = Status::default();
                return;
            }
            Input::Key(Key::Char(c))
                if draft.len() < 770 && (c.is_ascii_alphanumeric() || "._-/: *".contains(c)) =>
            {
                draft.push(c);
            }
            Input::Backspace => {
                draft.pop();
            }
            Input::Enter => {
                let parts: Vec<_> = draft.split_ascii_whitespace().collect();
                if parts.is_empty() {
                    self.scope = Default::default();
                } else if let [a, c, m] = parts[..] {
                    if [a, c, m].iter().any(|s| {
                        s.len() > 256
                            || (s.contains('*') && *s != "*")
                            || s.to_ascii_lowercase().starts_with("sk-")
                    }) {
                        self.editing = Some(draft);
                        self.status = Status::error("标识无效，使用 * 表示全部");
                        return;
                    }
                    self.scope = [a, c, m].map(|s| {
                        if s == "*" {
                            String::new()
                        } else {
                            s.to_string()
                        }
                    });
                } else {
                    self.editing = Some(draft);
                    self.status = Status::error("输入三项，用空格分隔，* 表示全部");
                    return;
                }
                self.choose(Topic::Stats, 0);
                return;
            }
            Input::Key(_)
            | Input::Tab
            | Input::Register
            | Input::Language
            | Input::Username
            | Input::Password
            | Input::Row(_) => {}
        }
        let tail = &draft[draft.len().saturating_sub(46)..];
        self.status = Status::ok(format!("账户 渠道 模型  (* 全部)  › {tail}▏"));
        self.editing = Some(draft);
    }

    /// Execute one decoded input. Report rows cannot change during an active confirmation.
    pub fn press(&mut self, input: Input) {
        if self.ops.is_none() {
            self.sign_in(input);
            return;
        }
        if let Some(draft) = self.editing.take() {
            self.edit_scope(draft, input);
            return;
        }
        if let Some(mut form) = self.form.take() {
            if input == Input::Key(Key::Esc) {
                self.status = Status::default();
                return;
            }
            if !self.fits {
                self.form = Some(form);
                return;
            }
            if form.edit(input) {
                self.change(form);
            } else {
                self.form = Some(form);
            }
            return;
        }
        if input == Input::Tab {
            if let Some(i) = MENU.iter().position(|t| t.2 == self.topic) {
                self.choose(MENU[(i + 1) % MENU.len()].2, 0);
            }
            return;
        }
        let Input::Key(key) = input else { return };
        let last = self.report.rows.len().saturating_sub(1);
        match key {
            Key::Up => self.selected = self.selected.saturating_sub(1),
            Key::Down => self.selected = (self.selected + 1).min(last),
            Key::Home => self.selected = 0,
            Key::End => self.selected = last,
            Key::PageUp if self.page > 0 => self.choose(self.topic, self.page - 1),
            Key::PageDown if self.report.more && self.page < u32::MAX => {
                self.choose(self.topic, self.page + 1);
            }
            Key::Char('q') => {
                if self.close().is_err() {
                    self.status = Status::error("服务端退出未确认");
                }
            }
            Key::Char('f') if self.topic == Topic::Stats => {
                self.edit_scope(String::new(), Input::Tab);
            }
            Key::Char('d') if self.topic == Topic::Stats => {
                self.days = match self.days {
                    1 => 7,
                    7 => 30,
                    _ => 1,
                };
                self.choose(self.topic, 0);
            }
            Key::Char('r') => self.load(),
            Key::Char(']') => {
                self.scroll = self.scroll.saturating_add(1);
                return;
            }
            Key::Char('[') => {
                self.scroll = self.scroll.saturating_sub(1);
                return;
            }
            Key::Char(c) => {
                if let Some((_, _, topic)) = MENU.iter().find(|t| t.0 == c) {
                    self.choose(*topic, 0);
                } else if let Some(row) = self.report.rows.get(self.selected) {
                    self.form = Form::start(&row.target, c);
                    if self.form.is_some() {
                        self.status = Status::default();
                        self.fits = false;
                    }
                }
            }
            Key::PageUp | Key::PageDown | Key::Esc => {}
        }
        self.scroll = 0;
    }
}

fn line<B: Backend>(f: &mut Frame<'_, B>, area: Rect, x: u16, y: u16, tone: Tone, text: &str) {
    at(f, area, x, y, text, style(tone));
}

fn wrap(s: &str, width: usize) -> Vec<String> {
    let mut rows = Vec::new();
    let mut line = String::new();
    let mut count = 0;
    for c in s.chars() {
        let n = c.width().unwrap_or(1);
        if count + n > width {
            rows.push(std::mem::take(&mut line));
            count = 0;
        }
        count += n;
        line.push(c);
    }
    rows.push(line);
    rows
}
fn focus(on: bool) -> Tone {
    if on {
        Tone::Focus
    } else {
        Tone::Plain
    }
}

impl Desk<'_> {
    fn credentials<B: Backend>(&self, f: &mut Frame<'_, B>, area: Rect) {
        let dir = self.local.hint.as_ref().map_or_else(
            || "随机口令文件见启动输出。".into(),
            |d| format!("口令目录  {d}"),
        );
        let password = "*".repeat(self.login.secret.len().min(45));
        SignIn {
            title: "运营登录   /   隔离会话",
            user: &self.login.username,
            password: &password,
            password_focus: self.login.password,
            submit: "Enter  登录",
            alternate: "Esc 清空",
            note: [
                "本地管理员 admin     资金复核 ops.finance",
                &dir,
                "对应文件  operator-password  /  ops.finance-password",
            ],
            notice: &self.status.text,
            zh: true,
        }
        .draw(f, area);
    }

    fn modal<B: Backend>(&mut self, f: &mut Frame<'_, B>, area: Rect, form: &Form) {
        let Some(row) = self.report.rows.get(self.selected) else {
            return;
        };
        let mut lines = vec![
            (Tone::Alert, form.title.to_owned()),
            (Tone::Muted, format!("当前人员   {}", self.login.username)),
        ];
        let width = usize::from(area.width - 4);
        for content in &row.lines {
            lines.extend(wrap(content, width).into_iter().map(|s| (Tone::Plain, s)));
        }
        lines.push((
            Tone::Muted,
            "逐项核对后手动输入。Tab 换栏，Enter 确认，Esc 取消。".into(),
        ));
        for (s, active) in form.visible() {
            lines.extend(wrap(&s, width).into_iter().map(|s| (focus(active), s)));
        }
        if form.invalid() {
            lines.push((
                Tone::Alert,
                "输入无效或过长，本次禁止提交。请按 Esc 取消。".into(),
            ));
        }
        self.fits = lines.len() <= usize::from(area.height - 2);
        let height = u16::try_from(lines.len())
            .unwrap_or(u16::MAX)
            .saturating_add(2)
            .min(area.height);
        let area = center(area, area.width, height);
        paint(f, area, PANEL);
        at(f, area, 0, 1, "▌", fg(ORANGE));
        if self.fits {
            for (i, (tone, s)) in (1..).zip(lines) {
                line(f, area, 2, i, tone, &s);
            }
        } else {
            line(
                f,
                area,
                2,
                3,
                Tone::Alert,
                "无法显示完整确认信息。请放大终端或按 Esc 取消。",
            );
        }
    }

    fn navigation<B: Backend>(&self, f: &mut Frame<'_, B>, nav: Rect) {
        paint(f, nav, PANEL);
        let expanded = nav.height >= 23;
        let mut y = u16::from(nav.height > 16);
        for (code, name, kind) in MENU {
            if expanded {
                if let Some(title) = match code {
                    '1' => Some("业务"),
                    '6' => Some("结算"),
                    '0' => Some("系统"),
                    _ => None,
                } {
                    if y > 1 {
                        y += 1;
                    }
                    at(f, nav, 2, y, title, fg(DIM));
                    y += 1;
                }
            }
            let active = kind == self.topic;
            if active {
                paint(f, row(nav, y), PICK);
                at(f, nav, 0, y, "▌", fg(ORANGE));
            }
            at(
                f,
                nav,
                2,
                y,
                &code.to_string(),
                fg(if active { ORANGE } else { DIM }),
            );
            at(
                f,
                nav,
                5,
                y,
                name,
                if active { strong(ORANGE) } else { fg(INK) },
            );
            y += 1;
        }
    }

    fn heading<B: Backend>(&self, f: &mut Frame<'_, B>, main: Rect, n: usize) {
        let topic = MENU.iter().find(|m| m.2 == self.topic).map_or("", |m| m.1);
        let prefix = if self.topic == Topic::Stats {
            format!(
                "近 {} 天   d 周期   f {}筛选",
                self.days,
                if self.scope.iter().all(String::is_empty) {
                    ""
                } else {
                    "已"
                }
            )
        } else {
            format!(
                "第 {} 页{}",
                self.page.saturating_add(1),
                if self.report.more { "  ›" } else { "" }
            )
        };
        let header = format!(
            "{prefix}   {}/{n}",
            if n == 0 { 0 } else { self.selected + 1 }
        );
        at(f, main, 0, 0, topic, strong(INK));
        end(f, main, 0, &header, fg(SOFT));
    }

    fn account_header<B: Backend>(
        &self,
        f: &mut Frame<'_, B>,
        main: Rect,
    ) -> (u16, u16, u16, bool) {
        let accounts = self.topic == Topic::Accounts;
        let columns = main.width - 4;
        let show_held = columns >= 78;
        let status_x = if show_held {
            columns - 56
        } else {
            columns - 33
        };
        let amount_end = if show_held { columns - 23 } else { columns };
        let list_top = if accounts {
            let y = if main.height >= 21 { 2 } else { 1 };
            paint(f, row(main, y), LIFT);
            let head = rect(main, 2, y, columns, 1);
            at(f, head, 0, 0, "客户账号", fg(SOFT));
            at(f, head, status_x, 0, "状态", fg(SOFT));
            end(
                f,
                rect(head, 0, 0, amount_end, 1),
                0,
                "可用余额 (USD)",
                fg(SOFT),
            );
            if show_held {
                end(f, head, 0, "冻结 (USD)", fg(SOFT));
            }
            y + 1
        } else {
            2
        };
        (list_top, status_x, amount_end, show_held)
    }

    fn report_rows<B: Backend>(
        &self,
        f: &mut Frame<'_, B>,
        main: Rect,
        detail_len: usize,
    ) -> (u16, usize, usize) {
        let n = self.report.rows.len();
        let (list_top, status_x, amount_end, show_held) = self.account_header(f, main);
        let available = usize::from(main.height - list_top - 4);
        let bottom = detail_len.min(available - 2);
        let slots = available - bottom;
        let start = self
            .selected
            .saturating_sub(slots / 2)
            .min(n.saturating_sub(slots));
        for (y, (idx, entry)) in
            (list_top..).zip(self.report.rows.iter().enumerate().skip(start).take(slots))
        {
            let Some(first) = entry.lines.first() else {
                continue;
            };
            let band = row(main, y);
            let selected = idx == self.selected;
            if selected {
                paint(f, band, PICK);
                at(f, band, 0, 0, "▌", fg(ORANGE));
            } else if idx % 2 == 1 {
                paint(f, band, PANEL);
            }
            let label = if selected { strong(ORANGE) } else { fg(INK) };
            let inner = rect(band, 2, 0, band.width - 4, 1);
            let text = |v: &str, space: u16| {
                if size(v) > space {
                    format!("{}…", wrap(v, usize::from(space - 1))[0])
                } else {
                    v.to_owned()
                }
            };
            if let Some([name, state, free, held]) = &entry.account_columns {
                at(f, inner, 0, 0, &text(name, status_x - 1), label);
                at(
                    f,
                    inner,
                    status_x,
                    0,
                    state,
                    fg(match state.as_str() {
                        "已启用" => GREEN,
                        "已停用" => RED,
                        _ => SOFT,
                    }),
                );
                end(
                    f,
                    rect(inner, 0, 0, amount_end, 1),
                    0,
                    free,
                    if free.starts_with('-') {
                        fg(RED)
                    } else {
                        label
                    },
                );
                if show_held {
                    end(f, inner, 0, held, fg(SOFT));
                }
                continue;
            }
            let split = match self.topic {
                Topic::Ledger => Some(10),
                Topic::Audit => Some(20),
                Topic::Keys => Some(16),
                Topic::Operators => Some(inner.width / 2),
                Topic::Stats
                | Topic::Accounts
                | Topic::Catalog
                | Topic::Prices
                | Topic::Holds
                | Topic::Waiting
                | Topic::Approvals
                | Topic::Health
                | Topic::History => None,
            };
            if let (Some(cut), Some((name, rest))) = (split, first.split_once("   ")) {
                at(f, inner, 0, 0, &text(name, cut - 1), label);
                let status = if matches!(rest, "已启用" | "active") {
                    fg(GREEN)
                } else {
                    fg(SOFT)
                };
                if self.topic == Topic::Ledger {
                    if let Some((amount, time)) = rest.split_once("   ") {
                        end(f, rect(inner, cut, 0, 24, 1), 0, amount, label);
                        end(f, inner, 0, time, status);
                        continue;
                    }
                }
                at(f, inner, cut, 0, &text(rest, inner.width - cut), status);
                continue;
            }
            at(f, inner, 0, 0, &text(first, inner.width), label);
        }
        (list_top, slots, bottom)
    }

    fn overview<B: Backend>(&mut self, f: &mut Frame<'_, B>, area: Rect) {
        let side = if area.width >= 104 { 20 } else { 15 };
        let gap = if area.width >= 95 { 2 } else { 1 };
        self.navigation(f, rect(area, 0, 0, side, area.height));
        let main = rect(area, side + gap, 0, area.width, area.height);
        let n = self.report.rows.len();
        self.heading(f, main, n);
        let item = self.report.rows.get(self.selected);
        let mut detail = Vec::new();
        let width = usize::from(main.width - 4);
        if let Some(row) = item {
            for value in &row.lines {
                detail.extend(wrap(value, width));
            }
        } else if !self.status.alert {
            at(f, main, 2, 4, "暂无记录", fg(SOFT));
        }
        let (list_top, slots, bottom) = self.report_rows(f, main, detail.len());
        self.scroll = self.scroll.min(detail.len() - bottom);
        if let Some(entry) = item {
            let visible = u16::try_from(slots.min(n)).unwrap_or(main.height);
            let height = u16::try_from(bottom).unwrap_or(main.height);
            let card_y = (list_top + visible + 2).min(main.height - height - 3);
            let card = rect(main, 0, card_y, main.width, height + 2);
            paint(f, card, PANEL);
            let label = if detail.len() == bottom {
                "选中记录".into()
            } else {
                format!(
                    "选中记录   [ ] 滚动   {}/{}",
                    self.scroll + 1,
                    detail.len() - bottom + 1
                )
            };
            at(f, card, 2, 0, &label, fg(BLUE));
            for (y, text) in (1..).zip(detail.iter().skip(self.scroll).take(bottom)) {
                at(f, card, 2, y, text, fg(INK));
            }
            at(
                f,
                main,
                0,
                card_y + card.height,
                actions(&entry.target),
                strong(ORANGE),
            );
        }
    }

    /// Draw only validated report fields. Keep the action confirmation isolated.
    pub fn draw<B: Backend>(&mut self, f: &mut Frame<'_, B>) {
        let Some(r) = viewport(f) else {
            self.fits = false;
            return;
        };
        let login = self.ops.is_none();
        let hints = if login {
            "Tab 切换字段   Enter 登录   Esc 清空   Ctrl+C 退出"
        } else if self.form.is_some() {
            "Tab 换栏   Enter 确认   Esc 取消"
        } else {
            "Tab 切页   ↑↓ 选择   PgUp/PgDn 翻页   r 刷新   q 注销   Ctrl+C 退出"
        };
        let right = if login {
            "Ctrl+O 客户入口".into()
        } else if size(&self.login.username) + 50 > r.width {
            format!("{}    Ctrl+O", self.login.username)
        } else {
            format!("{}    Ctrl+O 客户入口", self.login.username)
        };
        let area = shell(f, r, "运营控制台", &right, hints);
        if login {
            self.credentials(f, area);
            return;
        }
        let gap = u16::from(area.height >= 24);
        let inner = rect(area, 0, gap, area.width, area.height - gap - 1);
        if let Some(form) = self.form.take() {
            self.modal(f, center(inner, 106, inner.height), &form);
            self.form = Some(form);
        } else {
            self.overview(f, inner);
        }
        if !self.status.text.is_empty() {
            at(
                f,
                area,
                0,
                area.height - 1,
                &self.status.text,
                fg(if self.status.alert { RED } else { GREEN }),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn width_wrap_does_not_hide_identifiers() {
        let parts = wrap("账户 abc123", 5);
        assert_eq!(parts.concat(), "账户 abc123");
        assert!(parts.iter().all(|s| s.width() <= 5));
    }
    #[test]
    fn credential_paste_is_atomic() {
        let mut login = Login::default();
        assert!(login.add("ops.finance"));
        assert!(!login.add("\nadmin"));
        assert_eq!(login.username, "ops.finance");
    }
}
