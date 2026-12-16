/// 界面语言。启动时按浏览器语言选，之后只在内存里切换。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    /// 中文。
    Zh,
    /// 英文。
    En,
}

impl Lang {
    /// 按浏览器的语言标签（`navigator.language`）选语言：`zh` 开头用中文，其余一律英文。
    ///
    /// 只认 `zh` 单独出现，或后面跟 `-`、`_`（如 `zh-CN`、`zh_TW`）；大小写不敏感。`zhuang` 之类不算。
    #[must_use]
    pub fn from_browser(tag: &str) -> Self {
        let tag = tag.trim();
        let head = tag.get(..2).unwrap_or("");
        let rest = tag.get(2..).unwrap_or("");
        if head.eq_ignore_ascii_case("zh") && (rest.is_empty() || rest.starts_with(['-', '_'])) {
            Self::Zh
        } else {
            Self::En
        }
    }

    /// 在中文和英文之间切换。
    #[must_use]
    pub const fn toggle(self) -> Self {
        match self {
            Self::Zh => Self::En,
            Self::En => Self::Zh,
        }
    }
}

/// 界面文案的键。每加一个键，[`text`] 里中英文两边都必须写，缺哪边都编译不过。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Msg {
    /// 余额与用量页的标题。
    BalanceTitle,
    /// 可用余额标签。
    Available,
    /// 冻结金额标签。
    Held,
    /// 解释进行中请求如何预扣及结算。
    HeldHelp,
    /// 当地今日消费标签。
    SpentToday,
    /// 近七天消费标签。
    Spent7Days,
    /// 近三十天消费标签。
    Spent30Days,
    /// 账本明细的标题。
    LedgerTitle,
    /// 明细所用时区的标签。
    LedgerTimeZone,
    /// 明细的时间列标题。
    ColTime,
    /// 明细的请求号列标题。
    ColRequest,
    /// 明细的交易类型列标题。
    ColKind,
    /// 明细的美元金额列标题。
    ColAmount,
    /// 标识扣费记录。
    KindCharge,
    /// 标识入账记录。
    KindCredit,
    /// 连接已建立的提示。
    Connected,
    /// 正在重试的提示。
    Retrying,
    /// 连接已断开的提示。
    Disconnected,
    /// 登录会话已过期的提示。
    SessionExpired,
    /// 请求过于频繁时的重试提示。
    RateLimited,
    /// 刷新数据的操作名称。
    Refresh,
    /// 查看帮助的操作名称。
    Help,
    /// 退出登录的操作名称。
    Quit,
    /// 两种语言共用的切换标签。
    Language,
    /// 账本没有明细时的提示。
    NoEntries,
}

impl Msg {
    /// 全部键，顺序与定义一致，供测试逐个检查。
    pub const ALL: [Self; 25] = [
        Self::BalanceTitle,
        Self::Available,
        Self::Held,
        Self::HeldHelp,
        Self::SpentToday,
        Self::Spent7Days,
        Self::Spent30Days,
        Self::LedgerTitle,
        Self::LedgerTimeZone,
        Self::ColTime,
        Self::ColRequest,
        Self::ColKind,
        Self::ColAmount,
        Self::KindCharge,
        Self::KindCredit,
        Self::Connected,
        Self::Retrying,
        Self::Disconnected,
        Self::SessionExpired,
        Self::RateLimited,
        Self::Refresh,
        Self::Help,
        Self::Quit,
        Self::Language,
        Self::NoEntries,
    ];
}

/// 取一条文案。`USD`、`API key`、`token` 这类技术名词两种语言都保持原样。
#[must_use]
pub const fn text(lang: Lang, msg: Msg) -> &'static str {
    match (lang, msg) {
        (Lang::Zh, Msg::BalanceTitle) => "余额与用量",
        (Lang::En, Msg::BalanceTitle) => "Balance & usage",
        (Lang::Zh, Msg::Available) => "可用余额",
        (Lang::En, Msg::Available) => "Available",
        (Lang::Zh, Msg::Held) => "冻结中",
        (Lang::En, Msg::Held) => "On hold",
        (Lang::Zh, Msg::HeldHelp) => "冻结中是进行中请求的预扣，请求结束后按实际用量结算，不是欠费。",
        (Lang::En, Msg::HeldHelp) => {
            "On hold is reserved for requests in flight and is settled to the actual usage when they finish. It is not a debt."
        }
        (Lang::Zh, Msg::SpentToday) => "今日",
        (Lang::En, Msg::SpentToday) => "Today",
        (Lang::Zh, Msg::Spent7Days) => "近 7 天",
        (Lang::En, Msg::Spent7Days) => "Last 7 days",
        (Lang::Zh, Msg::Spent30Days) => "近 30 天",
        (Lang::En, Msg::Spent30Days) => "Last 30 days",
        (Lang::Zh, Msg::LedgerTitle) => "明细",
        (Lang::En, Msg::LedgerTitle) => "Ledger",
        (Lang::Zh, Msg::LedgerTimeZone) => "时区",
        (Lang::En, Msg::LedgerTimeZone) => "Time zone",
        (Lang::Zh, Msg::ColTime) => "时间",
        (Lang::En, Msg::ColTime) => "Time",
        (Lang::Zh, Msg::ColRequest) => "请求号",
        (Lang::En, Msg::ColRequest) => "Request",
        (Lang::Zh, Msg::ColKind) => "类型",
        (Lang::En, Msg::ColKind) => "Type",
        (Lang::Zh, Msg::ColAmount) => "金额(USD)",
        (Lang::En, Msg::ColAmount) => "Amount (USD)",
        (Lang::Zh, Msg::KindCharge) => "扣费",
        (Lang::En, Msg::KindCharge) => "Charge",
        (Lang::Zh, Msg::KindCredit) => "入账",
        (Lang::En, Msg::KindCredit) => "Credit",
        (Lang::Zh, Msg::Connected) => "已连接",
        (Lang::En, Msg::Connected) => "Connected",
        (Lang::Zh, Msg::Retrying) => "重试中",
        (Lang::En, Msg::Retrying) => "Retrying",
        (Lang::Zh, Msg::Disconnected) => "断开",
        (Lang::En, Msg::Disconnected) => "Disconnected",
        (Lang::Zh, Msg::SessionExpired) => "登录已过期",
        (Lang::En, Msg::SessionExpired) => "Your session has expired",
        (Lang::Zh, Msg::RateLimited) => "请求太频繁，请稍后再试",
        (Lang::En, Msg::RateLimited) => "Too many requests, please try again later",
        (Lang::Zh, Msg::Refresh) => "刷新",
        (Lang::En, Msg::Refresh) => "Refresh",
        (Lang::Zh, Msg::Help) => "帮助",
        (Lang::En, Msg::Help) => "Help",
        (Lang::Zh, Msg::Quit) => "退出登录",
        (Lang::En, Msg::Quit) => "Sign out",
        (Lang::Zh | Lang::En, Msg::Language) => "中/EN",
        (Lang::Zh, Msg::NoEntries) => "还没有明细",
        (Lang::En, Msg::NoEntries) => "No entries yet",
    }
}

/// 键位提示的文案键，供底栏和帮助浮层用。和 [`Msg`] 一样，每加一个键，[`hint_text`] 里中英文两边都必须写。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hint {
    /// 提示如何移动选中行。
    Select,
    /// 提示如何在列表中翻页。
    Page,
    /// 提示如何跳到首行或末行。
    Ends,
    /// 提示如何切换用量统计时段。
    Window,
    /// 提示如何刷新当前页。
    Refresh,
    /// 提示如何查看帮助。
    Help,
    /// 提示如何退出登录。
    SignOut,
    /// 提示如何在余额页和密钥页之间切换。
    Tabs,
    /// 提示如何切换界面语言。
    Language,
    /// 提示如何关闭浮层。
    Close,
}

impl Hint {
    /// 全部键，顺序与定义一致，供测试逐个检查。
    pub const ALL: [Self; 10] = [
        Self::Select,
        Self::Page,
        Self::Ends,
        Self::Window,
        Self::Refresh,
        Self::Help,
        Self::SignOut,
        Self::Tabs,
        Self::Language,
        Self::Close,
    ];
}

/// 取一条键位提示。刷新、帮助、退出登录与 [`text`] 里的同名文案一致。
#[must_use]
pub const fn hint_text(lang: Lang, hint: Hint) -> &'static str {
    match (lang, hint) {
        (Lang::Zh, Hint::Select) => "选择",
        (Lang::En, Hint::Select) => "Select",
        (Lang::Zh, Hint::Page) => "翻页",
        (Lang::En, Hint::Page) => "Page",
        (Lang::Zh, Hint::Ends) => "首行 / 末行",
        (Lang::En, Hint::Ends) => "First / last",
        (Lang::Zh, Hint::Window) => "改时间段",
        (Lang::En, Hint::Window) => "Time range",
        (_, Hint::Refresh) => text(lang, Msg::Refresh),
        (_, Hint::Help) => text(lang, Msg::Help),
        (_, Hint::SignOut) => text(lang, Msg::Quit),
        (Lang::Zh, Hint::Tabs) => "切页",
        (Lang::En, Hint::Tabs) => "Switch page",
        (Lang::Zh, Hint::Language) => "切换语言",
        (Lang::En, Hint::Language) => "Switch language",
        (Lang::Zh, Hint::Close) => "关闭浮层",
        (Lang::En, Hint::Close) => "Close",
    }
}

#[cfg(test)]
mod tests {
    use super::{hint_text, text, Hint, Lang, Msg};

    #[test]
    fn browser_tags_starting_with_zh_pick_chinese() {
        for tag in ["zh", "zh-CN", "zh-TW", "zh_HK", "ZH-cn", " zh-Hans "] {
            assert_eq!(Lang::from_browser(tag), Lang::Zh, "{tag}");
        }
        for tag in ["en", "en-US", "ja", "zhuang", "z", "", "x-zh", "中文", "é"] {
            assert_eq!(Lang::from_browser(tag), Lang::En, "{tag}");
        }
    }

    #[test]
    fn toggle_swaps_and_returns() {
        assert_eq!(Lang::Zh.toggle(), Lang::En);
        assert_eq!(Lang::En.toggle(), Lang::Zh);
        assert_eq!(Lang::Zh.toggle().toggle(), Lang::Zh);
    }

    #[test]
    fn all_lists_every_key_once_in_order() {
        for (index, msg) in Msg::ALL.iter().enumerate() {
            assert_eq!(*msg as usize, index);
        }
        assert_eq!(Msg::NoEntries as usize + 1, Msg::ALL.len());
    }

    #[test]
    fn every_key_has_text_in_both_languages() {
        for msg in Msg::ALL {
            let (zh, en) = (text(Lang::Zh, msg), text(Lang::En, msg));
            assert!(!zh.trim().is_empty() && !en.trim().is_empty(), "{msg:?}");
            if msg != Msg::Language {
                assert_ne!(zh, en, "{msg:?}");
                assert!(en.is_ascii(), "{msg:?}");
            }
        }
    }

    #[test]
    fn every_hint_has_text_in_both_languages() {
        for (index, hint) in Hint::ALL.iter().enumerate() {
            assert_eq!(*hint as usize, index);
            let (zh, en) = (hint_text(Lang::Zh, *hint), hint_text(Lang::En, *hint));
            assert!(
                !zh.trim().is_empty() && zh != en && en.is_ascii(),
                "{hint:?}"
            );
        }
        assert_eq!(Hint::Close as usize + 1, Hint::ALL.len());
        assert_eq!(
            hint_text(Lang::Zh, Hint::SignOut),
            text(Lang::Zh, Msg::Quit)
        );
        assert_eq!(
            hint_text(Lang::En, Hint::Refresh),
            text(Lang::En, Msg::Refresh)
        );
        assert_eq!(hint_text(Lang::En, Hint::Help), text(Lang::En, Msg::Help));
    }
}
