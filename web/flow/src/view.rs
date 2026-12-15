//! Bilingual presentation rows shared by Ratzilla rendering and native assertions.
use super::{Controller, Input, Modal, Notice, Section, POLICIES};
use crate::client::Preference;
use crate::{
    app::Page,
    i18n::{hint_text, text, Lang, Msg},
    keymap::{bindings, Key},
    money::{format_amount, format_signed, Sign},
    time::{format_month_day_time, UnixMillis, UsageWindow},
};

/// Semantic color used by the terminal renderer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Navigation or section title.
    Title,
    /// Ordinary content.
    Plain,
    /// Secondary context.
    Muted,
    /// Current selection or edit target.
    Focus,
    /// An error or destructive action.
    Alert,
    /// Available credit or completed action.
    Good,
}

/// A bounded line of text, relative to the inside of the frame.
pub struct Label {
    /// First column.
    pub col: u16,
    /// Zero-based line.
    pub row: u16,
    /// Width in terminal cells.
    pub width: u16,
    /// Semantic palette entry.
    pub tone: Tone,
    /// Display text for this frame only, which may include a one-time key.
    pub content: String,
    /// Align amounts to the right.
    pub right: bool,
}

/// The operation attached to a clickable cell.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Click {
    /// Forward to the same controller as keyboard input.
    Input(Input),
    /// Copy the key only within a user gesture.
    Copy,
}

/// Single ephemeral screen and its pointer hit boxes.
#[derive(Default)]
pub struct Scene {
    /// Content for the current frame.
    pub labels: Vec<Label>,
    targets: Vec<(u16, u16, u16, Click)>,
}

impl Scene {
    fn put(&mut self, col: u16, row: u16, width: u16, tone: Tone, content: impl Into<String>) {
        self.labels.push(Label {
            col,
            row,
            width,
            tone,
            content: content.into(),
            right: false,
        });
    }
    fn amount(&mut self, col: u16, row: u16, tone: Tone, amount: String) {
        self.labels.push(Label {
            col,
            row,
            width: 22,
            tone,
            content: amount,
            right: true,
        });
    }
    fn button(&mut self, col: u16, row: u16, width: u16, content: &str, action: Input) {
        self.put(col, row, width, Tone::Title, content);
        self.targets.push((col, row, width, Click::Input(action)));
    }

    /// Look up a click relative to the frame interior.
    #[must_use]
    pub fn click(&self, col: u16, row: u16) -> Option<Click> {
        self.targets
            .iter()
            .find(|(x, y, w, _)| row == *y && col >= *x && col < x + w)
            .map(|(_, _, _, action)| *action)
    }
}

fn key(c: char) -> Input {
    Input::Key(Key::Char(c))
}

fn safe(value: &str, limit: usize) -> String {
    value
        .chars()
        .take(limit)
        .map(|c| {
            if c.is_ascii_graphic() && !matches!(c, '<' | '>' | '&') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn exact(n: u64) -> String {
    format!("{}.{:09} USD", n / 1_000_000_000, n % 1_000_000_000)
}

fn tab(active: bool) -> Tone {
    if active {
        Tone::Focus
    } else {
        Tone::Plain
    }
}

impl Controller {
    fn word(&self, zh: &'static str, en: &'static str) -> &'static str {
        match self.nav.lang() {
            Lang::Zh => zh,
            Lang::En => en,
        }
    }
    fn msg(&self, m: Msg) -> &'static str {
        text(self.nav.lang(), m)
    }

    fn notice_label(&self) -> &'static str {
        match self.notice {
            Notice::Credentials => self.word(
                "账号或密码无效，请重新输入",
                "Check the username and password and try again",
            ),
            Notice::Expired => self.msg(Msg::SessionExpired),
            Notice::RateLimited => self.msg(Msg::RateLimited),
            Notice::Rejected => self.word(
                "数据不符合要求，请核对后重试",
                "Invalid data. Check the input or refresh.",
            ),
            Notice::Offline => self.word(
                "请求中断，数据可能过时",
                "Network unavailable. Displayed values may be stale.",
            ),
            Notice::LogoutUnconfirmed => self.word(
                "未确认退出，请重新登录并退出",
                "Sign-out unconfirmed. Sign in and sign out again.",
            ),
            Notice::InactiveKey => self.word(
                "仅启用中的密钥可禁用或吊销",
                "Only active keys can be disabled or revoked.",
            ),
            Notice::CheckKeyList => self.word(
                "密钥操作结果未确认，请刷新列表核对",
                "Key change unconfirmed. Refresh the list before retrying.",
            ),
            Notice::ClipboardDenied => self.word(
                "无法写入剪贴板，请手动保存",
                "Clipboard unavailable. Save the key manually.",
            ),
            Notice::Copied => self.word("已复制，请安全保存", "Copied. Store the key securely."),
            Notice::Saved => self.word("偏好已保存", "Routing preference saved"),
            Notice::CheckPreference => self.word(
                "未确认修改，请按 r 重新读取",
                "Update not confirmed. Press r before trying again.",
            ),
            Notice::Ready => "",
        }
    }

    /// Render into the fixed 78-column inner area. A smaller browser must show a resize prompt.
    pub fn scene(&mut self, height: u16) -> Scene {
        let mut s = Scene::default();
        let h = height.clamp(18, 42);
        let title = if self.api.username().is_some() {
            "BurnCloud"
        } else {
            "BurnCloud Console"
        };
        s.put(
            1,
            0,
            if self.api.username().is_some() {
                10
            } else {
                19
            },
            Tone::Title,
            title,
        );
        s.button(
            66,
            0,
            11,
            self.word("[中 / EN]", "[EN / 中]"),
            Input::Language,
        );
        if self.busy() {
            s.put(53, 0, 12, Tone::Muted, self.word("同步中", "Loading"));
        } else if self.api.username().is_some() {
            let status = if self.notice == Notice::Offline {
                Msg::Disconnected
            } else {
                Msg::Connected
            };
            s.put(53, 0, 12, Tone::Good, self.msg(status));
        }
        let notice = if matches!(self.notice, Notice::Copied | Notice::Saved) {
            Tone::Good
        } else {
            Tone::Alert
        };
        s.put(1, h - 1, 76, notice, self.notice_label());
        if let Some(username) = self.api.username() {
            s.put(12, 0, 20, Tone::Muted, safe(username, 20));
            if self.nav.help_open() {
                self.help(&mut s);
            } else if matches!(self.modal, Modal::None) {
                self.dashboard(&mut s, h);
            } else {
                self.dialog(&mut s);
            }
        } else {
            self.credentials(&mut s);
        }
        s
    }

    fn credentials(&self, s: &mut Scene) {
        let login = &self.login;
        let (action, other) = if login.register {
            (
                self.word("注册", "Sign up"),
                self.word("F2 已有账号，登录", "F2 Use an existing account"),
            )
        } else {
            (
                self.word("登录", "Sign in"),
                self.word("F2 去注册", "F2 Create an account"),
            )
        };
        s.put(5, 3, 60, Tone::Title, action);
        s.put(5, 5, 14, Tone::Plain, self.word("账号", "Username"));
        s.put(5, 7, 14, Tone::Plain, self.word("密码", "Password"));
        let start = login.username.len().saturating_sub(50);
        s.put(
            20,
            5,
            52,
            tab(!login.password_focus),
            format!("{}_", safe(&login.username[start..], 50)),
        );
        s.put(
            20,
            7,
            52,
            tab(login.password_focus),
            format!("{}_", "*".repeat(login.password.len().min(50))),
        );
        s.targets.push((5, 5, 67, Click::Input(Input::Username)));
        s.targets.push((5, 7, 67, Click::Input(Input::Password)));
        s.put(
            5,
            9,
            70,
            Tone::Muted,
            self.word(
                "账号 3–96 位，密码 10–256 位。仅支持 ASCII。",
                "ASCII only. Username 3–96 characters. Password 10–256.",
            ),
        );
        s.put(
            5,
            10,
            70,
            Tone::Muted,
            self.word(
                "密码仅用于本次提交，不会在本地保存。",
                "Passwords are submitted in memory only.",
            ),
        );
        s.put(
            5,
            14,
            70,
            Tone::Muted,
            if self.terminal {
                self.word(
                    "Ctrl+O 切换到运营入口。切换后原会话退出。",
                    "Ctrl+O signs out and switches to operations.",
                )
            } else {
                self.word("仅支持桌面浏览器", "Desktop browsers only")
            },
        );
        s.button(5, 12, 23, &format!("Enter  {action}"), Input::Enter);
        s.button(30, 12, 40, other, Input::Register);
        s.put(
            5,
            15,
            70,
            Tone::Muted,
            if self.terminal {
                self.word(
                    "Tab 切换字段   F4 中/EN   Ctrl+C 退出",
                    "Tab Next field   F4 Language   Ctrl+C Quit",
                )
            } else {
                self.word(
                    "Tab 切换   Ctrl+V 粘贴   F4 中/EN",
                    "Tab Next field   Ctrl+V Paste   F4 Language",
                )
            },
        );
    }

    fn help(&self, s: &mut Scene) {
        if self.section != Section::Account {
            s.put(
                3,
                3,
                72,
                Tone::Title,
                self.word("客户控制台", "Customer console"),
            );
            s.put(
                3,
                5,
                72,
                Tone::Plain,
                self.word(
                    "1 余额   2 密钥   3 模型与价格   4 路由偏好",
                    "1 Funds   2 Keys   3 Models and prices   4 Routing",
                ),
            );
            s.put(
                3,
                7,
                72,
                Tone::Plain,
                self.word(
                    "↑↓ 选择   PgUp/PgDn 翻页   Enter 确认偏好",
                    "↑↓ Select   PgUp/PgDn Page   Enter Review preference",
                ),
            );
            s.put(
                3,
                9,
                72,
                Tone::Plain,
                self.word(
                    "r 刷新   L 中/EN   q 退出",
                    "r Refresh   L Language   q Sign out",
                ),
            );
            s.button(3, 16, 22, "Esc", Input::Key(Key::Esc));
            return;
        }
        for (i, b) in (2u16..).zip(bindings(self.nav.page())) {
            s.put(3, i, 22, Tone::Title, b.label);
            s.put(26, i, 48, Tone::Plain, hint_text(self.nav.lang(), b.hint));
        }
        if self.nav.page() == Page::Balance {
            s.put(
                3,
                15,
                71,
                Tone::Muted,
                self.word(
                    "Enter 查看精确金额与用量",
                    "Enter View exact amounts and usage",
                ),
            );
            let help = self.msg(Msg::HeldHelp);
            if let Some((a, b)) = help.split_once("settled") {
                s.put(3, 13, 72, Tone::Muted, a);
                s.put(3, 14, 72, Tone::Muted, format!("settled{b}"));
            } else {
                s.put(3, 13, 72, Tone::Muted, help);
            }
        } else {
            s.put(
                3,
                13,
                72,
                Tone::Muted,
                self.word(
                    "n 新建   b 禁用   x 输入前缀吊销",
                    "n Create   b Disable   x Revoke with prefix confirmation",
                ),
            );
        }
        s.button(3, 16, 22, "Esc", Input::Key(Key::Esc));
    }

    fn detail(&self, s: &mut Scene, index: usize) {
        if let Some(entry) = self.api.ledger().get(index) {
            let title = self.word("账单明细", "Statement details");
            s.put(
                4,
                2,
                69,
                Tone::Title,
                format!("{title}   {}   {}", entry.kind, exact(entry.amount)),
            );
            s.put(4, 4, 69, Tone::Plain, safe(&entry.reference, 69));
            s.put(
                4,
                5,
                69,
                Tone::Plain,
                entry
                    .model
                    .as_deref()
                    .map_or_else(|| "—".to_owned(), |m| safe(m, 69)),
            );
            if let Some(estimated) = entry.estimated {
                let source = if estimated {
                    self.word("本地估算", "Local estimate")
                } else {
                    self.word("上游计量", "Reported usage")
                };
                s.put(4, 6, 69, Tone::Muted, source);
            }
            for (row, title, n) in [
                (7, self.word("输入", "Input"), entry.input_tokens),
                (8, self.word("缓存", "Cached"), entry.cached_input_tokens),
                (9, self.word("输出", "Output"), entry.output_tokens),
            ] {
                s.put(4, row, 20, Tone::Muted, title);
                s.amount(
                    26,
                    row,
                    Tone::Plain,
                    n.map_or_else(|| "—".to_owned(), |v| v.to_string()),
                );
            }
        }
        s.button(
            4,
            13,
            30,
            self.word("Enter 返回", "Enter Back"),
            Input::Enter,
        );
    }
    fn secret_dialog(&self, s: &mut Scene, secret: &str) {
        s.put(
            4,
            3,
            69,
            Tone::Alert,
            if self.terminal {
                self.word(
                    "仅显示一次，60 秒后或终端失焦时隐藏。",
                    "Shown once. Clears after 60 s or on focus loss.",
                )
            } else {
                self.word(
                    "仅显示一次。60 秒后或离开标签页即隐藏。",
                    "Shown once. Clears after 60 s or when you leave this tab.",
                )
            },
        );
        for (line, part) in (6u16..).zip(secret.as_bytes().chunks(58)) {
            if let Ok(part) = std::str::from_utf8(part) {
                s.put(4, line, 65, Tone::Plain, part);
            }
        }
        if self.terminal {
            s.put(
                4,
                11,
                23,
                Tone::Muted,
                self.word("手动复制并保管", "Save manually"),
            );
        } else {
            s.put(4, 11, 21, Tone::Title, self.word("c 复制", "c Copy"));
            s.targets.push((4, 11, 21, Click::Copy));
        }
        s.button(
            28,
            11,
            42,
            self.word("Enter 我已保存", "Enter I saved the key"),
            Input::Enter,
        );
    }
    fn dialog(&self, s: &mut Scene) {
        match &self.modal {
            Modal::Create => {
                s.put(
                    4,
                    4,
                    69,
                    Tone::Title,
                    self.word("新建 API key", "Create API key"),
                );
                s.put(
                    4,
                    6,
                    69,
                    Tone::Plain,
                    self.word(
                        "完整密钥只显示一次。请准备好安全的保存位置。",
                        "The full key is shown once. Prepare a secure place to store it.",
                    ),
                );
            }
            Modal::Secret(secret) => return self.secret_dialog(s, secret),
            Modal::Entry(index) => return self.detail(s, *index),
            Modal::Routing(next) => {
                s.put(
                    4,
                    3,
                    69,
                    Tone::Title,
                    self.word("确认修改路由偏好", "Confirm routing change"),
                );
                s.put(4, 5, 69, Tone::Plain, self.policy_name(*next));
                s.put(
                    4,
                    7,
                    69,
                    Tone::Muted,
                    self.word(
                        "这会改变后续请求的渠道排序。",
                        "This changes channel ranking for future requests.",
                    ),
                );
            }
            Modal::Revoke {
                disable,
                prefix,
                typed,
                ..
            } => {
                s.put(
                    4,
                    3,
                    69,
                    Tone::Alert,
                    if *disable {
                        self.word("禁用后密钥将不可用", "Disable this API key")
                    } else {
                        self.word("吊销后无法恢复", "Revocation is permanent")
                    },
                );
                let label = self.word("输入 8 位前缀", "Type all 8 prefix characters");
                s.put(4, 5, 69, Tone::Plain, format!("{label}   {prefix}"));
                s.put(4, 7, 14, Tone::Focus, format!("{typed}_"));
            }
            Modal::None => return,
        }
        s.button(
            4,
            11,
            20,
            self.word("Esc 取消", "Esc Cancel"),
            Input::Key(Key::Esc),
        );
        s.button(
            28,
            11,
            30,
            self.word("Enter 确认", "Enter Confirm"),
            Input::Enter,
        );
    }

    fn dashboard(&mut self, s: &mut Scene, h: u16) {
        let page = self.nav.page();
        s.put(
            33,
            0,
            10,
            tab(self.section == Section::Account && page == Page::Balance),
            self.word("1 余额", "1 Funds"),
        );
        s.put(
            43,
            0,
            9,
            tab(self.section == Section::Account && page == Page::Keys),
            "2 Keys",
        );
        s.targets.push((33, 0, 10, Click::Input(key('1'))));
        s.targets.push((43, 0, 9, Click::Input(key('2'))));
        for (col, section, label, shortcut) in [
            (
                1,
                Section::Models,
                self.word("3 模型与价格", "3 Models and prices"),
                '3',
            ),
            (
                26,
                Section::Routing,
                self.word("4 路由偏好", "4 Routing"),
                '4',
            ),
        ] {
            s.put(col, 1, 24, tab(self.section == section), label);
            s.targets.push((col, 1, 24, Click::Input(key(shortcut))));
        }
        if self.section != Section::Account {
            self.additional(s, h);
            return;
        }
        self.account(s, h, page);
    }

    fn account(&mut self, s: &mut Scene, h: u16, page: Page) {
        let top = if page == Page::Balance {
            self.funds(s);
            11
        } else {
            self.keys(s);
            5
        };
        let count = h - top - 4;
        self.nav.set_page_size(usize::from(count));
        let first = self.nav.selected().saturating_sub(usize::from(count) - 1);
        for i in 0..count {
            let idx = first + usize::from(i);
            if idx >= self.visible_rows() {
                break;
            }
            let row = top + i;
            let active = idx == self.nav.selected();
            let tone = tab(active);
            s.put(1, row, 1, tone, if active { ">" } else { " " });
            s.targets.push((1, row, 76, Click::Input(Input::Row(idx))));
            let date =
                |at| format_month_day_time(UnixMillis(at), self.clock.offset).unwrap_or_default();
            match page {
                Page::Balance => {
                    let entry = &self.api.ledger()[idx];
                    let (msg, sign) = if entry.kind == "credit" {
                        (Msg::KindCredit, Sign::Plus)
                    } else {
                        (Msg::KindCharge, Sign::Minus)
                    };
                    s.put(3, row, 16, tone, date(entry.at));
                    s.put(20, row, 23, tone, safe(&entry.reference, 23));
                    s.put(45, row, 9, tone, self.msg(msg));
                    s.amount(55, row, tone, format_signed(entry.amount, sign));
                }
                Page::Keys => {
                    let k = &self.api.keys()[idx];
                    s.put(3, row, 16, tone, &k.prefix);
                    let status = match k.status.as_str() {
                        "active" => self.word("启用", "Active"),
                        "disabled" => self.word("禁用", "Disabled"),
                        _ => self.word("已吊销", "Revoked"),
                    };
                    s.put(20, row, 18, tone, status);
                    s.put(40, row, 27, tone, date(k.created_at));
                }
            }
        }
        if self.visible_rows() == 0 && !self.busy() && self.notice == Notice::Ready {
            s.put(4, top, 70, Tone::Muted, self.msg(Msg::NoEntries));
        }
        let (prev, next) = match page {
            Page::Balance => (self.api.has_prev(), self.api.has_next()),
            Page::Keys => (self.api.key_page() > 0, self.api.more_keys()),
        };
        if prev {
            s.button(
                1,
                h - 4,
                22,
                self.word("PgUp 上一页", "PgUp Previous"),
                Input::Key(Key::PageUp),
            );
        }
        if next {
            s.button(
                53,
                h - 4,
                24,
                self.word("PgDn 下一页", "PgDn Next"),
                Input::Key(Key::PageDown),
            );
        }
        let mut col = 1;
        for b in bindings(page).filter(|b| b.footer) {
            if let Some((k, _)) = b.keys.first() {
                let title = format!("{} {}", b.label, hint_text(self.nav.lang(), b.hint));
                let width = match b.label {
                    "PgUp/PgDn" => 18,
                    "d" => 14,
                    _ => 11,
                };
                s.button(col, h - 2, width, &title, Input::Key(*k));
                col += width;
            }
        }
    }

    fn usage_breakdown(&self, s: &mut Scene) {
        if let Some(u) = self.api.usage(self.nav.window()) {
            if let Some(count) = u.estimated_requests {
                s.put(
                    1,
                    8,
                    76,
                    Tone::Muted,
                    format!("{}   {count}", self.word("估算请求", "Estimated requests")),
                );
            }
            let input = self.word("输入", "Input");
            let output = self.word("输出", "Output");
            let cached = self.word("缓存", "Cache");
            s.put(
                1,
                6,
                76,
                Tone::Muted,
                format!(
                    "Token   {input} {}   {cached} {}",
                    u.input_tokens, u.cached_input_tokens
                ),
            );
            s.put(
                1,
                7,
                76,
                Tone::Muted,
                format!(
                    "        {output} {}   {} {}",
                    u.output_tokens,
                    self.word("未知请求", "Unknown requests"),
                    u.unknown_requests
                ),
            );
        }
    }

    fn funds(&self, s: &mut Scene) {
        let available = self.api.available().map_or_else(
            || "--".to_owned(),
            |n| {
                if n < 0 {
                    format_signed(n.unsigned_abs(), Sign::Minus)
                } else {
                    format_amount(n.unsigned_abs())
                }
            },
        );
        let held = self
            .api
            .held()
            .map_or_else(|| "--".to_owned(), format_amount);
        s.put(
            1,
            2,
            15,
            Tone::Plain,
            format!("{} USD", self.msg(Msg::Available)),
        );
        s.amount(16, 2, Tone::Good, available);
        s.put(
            40,
            2,
            14,
            Tone::Plain,
            format!("{} USD", self.msg(Msg::Held)),
        );
        s.amount(55, 2, Tone::Plain, held);
        for (x, w, label) in [
            (1, UsageWindow::Today, Msg::SpentToday),
            (27, UsageWindow::Last7Days, Msg::Spent7Days),
            (53, UsageWindow::Last30Days, Msg::Spent30Days),
        ] {
            let chosen = self.nav.window() == w;
            let name = self.msg(label);
            if self.terminal && chosen {
                s.put(x, 4, 22, tab(chosen), format!("[ {name} ]"));
            } else {
                s.put(x, 4, 22, tab(chosen), name);
            }
            let amount = self
                .api
                .usage(w)
                .map_or_else(|| "--".to_owned(), |u| format_amount(u.amount));
            s.amount(x, 5, tab(chosen), amount);
        }
        self.usage_breakdown(s);
        s.put(
            1,
            9,
            72,
            Tone::Title,
            format!(
                "{}    {}",
                self.msg(Msg::LedgerTitle),
                self.clock.offset.label()
            ),
        );
        for (x, w, label) in [
            (3, 16, Msg::ColTime),
            (20, 23, Msg::ColRequest),
            (45, 9, Msg::ColKind),
        ] {
            s.put(x, 10, w, Tone::Muted, self.msg(label));
        }
        s.amount(55, 10, Tone::Muted, self.msg(Msg::ColAmount).into());
    }

    fn keys(&self, s: &mut Scene) {
        s.button(1, 2, 15, self.word("n 新建", "n Create"), key('n'));
        s.button(17, 2, 15, self.word("b 禁用", "b Disable"), key('b'));
        s.button(33, 2, 16, self.word("x 吊销", "x Revoke"), key('x'));
        s.put(50, 2, 26, Tone::Muted, self.clock.offset.label());
        s.put(3, 4, 16, Tone::Muted, self.word("密钥前缀", "Prefix"));
        s.put(20, 4, 16, Tone::Muted, self.word("状态", "Status"));
        s.put(40, 4, 26, Tone::Muted, self.word("创建时间", "Created"));
    }
}

impl Controller {
    fn policy_name(&self, p: Preference) -> &'static str {
        match p {
            Preference::Cheapest => self.word("价格优先", "Lowest cost"),
            Preference::Stable => self.word("稳定优先", "Stability"),
            Preference::Quality => self.word("质量优先", "Quality"),
        }
    }

    fn additional(&mut self, s: &mut Scene, h: u16) {
        if self.section == Section::Routing {
            s.put(
                1,
                3,
                74,
                Tone::Title,
                self.word("路由偏好", "Channel preference"),
            );
            self.nav.set_page_size(POLICIES.len());
            if let Some(saved) = self.api.preference() {
                for ((idx, policy), row) in POLICIES.into_iter().enumerate().zip([5, 7, 9]) {
                    s.put(
                        3,
                        row,
                        25,
                        tab(idx == self.nav.selected()),
                        self.policy_name(policy),
                    );
                    s.targets.push((3, row, 25, Click::Input(Input::Row(idx))));
                    if policy == saved {
                        s.put(30, row, 24, Tone::Good, self.word("当前设置", "Current"));
                    }
                }
                s.button(
                    3,
                    12,
                    40,
                    self.word("Enter 修改所选偏好", "Enter Change selection"),
                    Input::Enter,
                );
            }
        } else {
            self.prices(s, h);
        }
        for (col, label, ch) in [
            (1, self.word("r 刷新", "r Refresh"), 'r'),
            (19, self.word("? 帮助", "? Help"), '?'),
            (37, self.word("q 退出", "q Sign out"), 'q'),
        ] {
            s.button(col, h - 2, 17, label, key(ch));
        }
    }

    fn prices(&mut self, s: &mut Scene, h: u16) {
        s.put(1, 3, 36, Tone::Title, self.word("模型", "Model"));
        s.put(39, 3, 37, Tone::Title, self.word("渠道", "Channel"));
        let count = h - 12;
        self.nav.set_page_size(usize::from(count));
        let first = self.nav.selected().saturating_sub(usize::from(count) - 1);
        for (offset, p) in (0..count).zip(self.api.prices().iter().skip(first)) {
            let index = first + usize::from(offset);
            let row = 4 + offset;
            let tone = tab(index == self.nav.selected());
            s.put(1, row, 36, tone, safe(&p.model, 36));
            s.put(39, row, 37, tone, safe(&p.channel, 37));
            s.targets
                .push((1, row, 75, Click::Input(Input::Row(index))));
        }
        if let Some(p) = self.api.prices().get(self.nav.selected()) {
            let effective = format_month_day_time(UnixMillis(p.effective_at), self.clock.offset)
                .unwrap_or_else(|| p.effective_at.to_string());
            let label = self.word("每百万 Token 售价", "Price per million tokens");
            s.put(
                1,
                h - 8,
                74,
                Tone::Title,
                format!("{label}   {effective}  {}", self.clock.offset.label()),
            );
            for (row, field, n) in [
                (h - 7, self.word("输入", "Input"), p.input),
                (h - 6, self.word("缓存输入", "Cached input"), p.cached_input),
                (h - 5, self.word("输出", "Output"), p.output),
            ] {
                s.put(1, row, 16, Tone::Plain, field);
                s.put(18, row, 28, Tone::Good, exact(n));
            }
            if p.cached_fallback {
                s.put(
                    47,
                    h - 6,
                    29,
                    Tone::Muted,
                    self.word("按普通输入价", "Standard input rate"),
                );
            }
        } else if !self.busy() && self.notice == Notice::Ready {
            s.put(1, 5, 70, Tone::Muted, self.msg(Msg::NoEntries));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_never_supply_markup_or_control_characters() {
        assert_eq!(safe("<a>\n&你😀", 10), "_a_____");
    }
}
