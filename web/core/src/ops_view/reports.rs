//! Typed operator report projections. Never render raw JSON, hold tokens or free-form references.
use serde::Deserialize;

#[derive(Default)]
pub(super) struct Page {
    pub rows: Vec<String>,
    pub more: bool,
}

#[derive(Default, Clone, Copy)]
pub(super) enum Topic {
    #[default]
    Stats,
    Users,
}

macro_rules! report {
    ($raw:ident, $field:ident, $type:ty, $format:ident) => {{
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct ResultSet {
            $field: Vec<$type>,
            more: bool,
        }
        let result: ResultSet = serde_json::from_str($raw).ok()?;
        if result.$field.len() > 50 || result.more && result.$field.len() != 50 {
            return None;
        }
        let mut page = Page {
            more: result.more,
            ..Page::default()
        };
        for row in result.$field {
            $format(&row, &mut page.rows)?;
        }
        Some(page)
    }};
}

impl Topic {
    pub fn title(self) -> &'static str {
        match self {
            Self::Stats => "近 24 小时",
            Self::Users => "用户",
        }
    }

    pub fn select(self, key: &str) -> Option<Self> {
        let choices = [Self::Stats, Self::Users];
        let pos = self as usize;
        let target = match key {
            "Tab" | "ArrowRight" => (pos + 1) % choices.len(),
            "ArrowLeft" => (pos + choices.len() - 1) % choices.len(),
            _ if key.len() == 1 => key.parse::<usize>().ok()?.checked_sub(1)?,
            _ => return None,
        };
        choices.get(target).copied()
    }

    pub fn path(self, page: u32) -> String {
        let resource = match self {
            Self::Stats => return format!("/ops/v1/stats?days=1&page={page}"),
            Self::Users => "accounts",
        };
        format!("/ops/v1/{resource}?page={page}")
    }

    pub fn parse(self, raw: &str) -> Option<Page> {
        match self {
            Self::Stats => stats(raw),
            Self::Users => report!(raw, accounts, User, user),
        }
    }
}

fn label(s: &str) -> Option<&str> {
    if s.is_empty() || s.len() > 512 || s.trim() != s || s.chars().any(char::is_control) {
        return None;
    }
    if s.starts_with("sk-")
        || !s
            .chars()
            .all(|c| c.is_alphanumeric() || "._/-:@+ ".contains(c))
    {
        return Some("[已隐藏]");
    }
    Some(s)
}

fn number(s: &str) -> Option<u128> {
    s.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| s.parse().ok())?
}

fn money(s: &str) -> Option<String> {
    let n = number(s)?;
    Some(format!("{}.{:09}", n / 1_000_000_000, n % 1_000_000_000))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Traffic {
    channel: String,
    model: String,
    attempts: u64,
    succeeded: u64,
    excluded: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revenue {
    account: String,
    model: Option<String>,
    channel: Option<String>,
    charges: u64,
    charged: String,
    metered: u64,
    uncached: Option<String>,
    cached: Option<String>,
    output: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Totals {
    charged: String,
    uncached: String,
    cached: String,
    output: String,
    missing: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stats {
    successes: Option<u64>,
    unobserved: Option<u64>,
    success_bps: Option<u64>,
    totals: Option<Totals>,
    since: u64,
    until: u64,
    traffic: Vec<Traffic>,
    requests: Option<u64>,
    settled: Option<u64>,
    revenue: Vec<Revenue>,
    more: bool,
}

fn stats(raw: &str) -> Option<Page> {
    let data: Stats = serde_json::from_str(raw).ok()?;
    let longest = data.traffic.len().max(data.revenue.len());
    if data.until.checked_sub(data.since) != Some(86_400_000)
        || longest > 50
        || data.more && longest != 50
    {
        return None;
    }
    let mut rows = vec![format!("渠道流量  本页 {}  成功/尝试", data.traffic.len())];
    match (data.requests, data.settled) {
        (Some(total), Some(done)) if done <= total => {
            rows.push(format!("去重请求 {total}  已结算 {done}"));
            if let Some(t) = data.totals {
                let known = data.successes?;
                let missing = data.unobserved?;
                if known.checked_add(missing)? > total {
                    return None;
                }
                let ratio = match data.success_bps {
                    Some(bp)
                        if total > 0
                            && missing == 0
                            && u128::from(bp)
                                == (u128::from(known) * 10000 + u128::from(total) / 2)
                                    / u128::from(total) =>
                    {
                        format!("{}.{:02}%", bp / 100, bp % 100)
                    }
                    None if total == 0 || missing > 0 => "—".into(),
                    _ => return None,
                };
                rows.push(format!("成功 {known}  成功率 {ratio}  未观测 {missing}"));
                rows.push(format!(
                    "合计 {} USD  输入 {}  缓存 {}  输出 {}  缺计量 {}",
                    money(&t.charged)?,
                    number(&t.uncached)?,
                    number(&t.cached)?,
                    number(&t.output)?,
                    t.missing
                ));
            }
        }
        (None, None) => {}
        _ => return None,
    }
    for v in data.traffic {
        if v.succeeded > v.attempts {
            return None;
        }
        rows.push(format!(
            "  {}  {}  {}/{}  排除 {}",
            label(&v.channel)?,
            label(&v.model)?,
            v.succeeded,
            v.attempts,
            v.excluded
        ));
    }
    rows.push(format!("结算收入  本页 {}  单位 USD", data.revenue.len()));
    for v in data.revenue {
        if v.metered > v.charges {
            return None;
        }
        let qty = |n: Option<String>| match n {
            Some(s) if v.metered > 0 => Some(number(&s)?.to_string()),
            None if v.metered == 0 => Some("未知".into()),
            Some(_) | None => None,
        };
        rows.push(format!(
            "  {}  {}  {}",
            label(&v.account)?,
            label(v.channel.as_deref().unwrap_or("未知"))?,
            label(v.model.as_deref().unwrap_or("未知"))?
        ));
        rows.push(format!(
            "  {}  计量 {}/{} 笔",
            money(&v.charged)?,
            v.metered,
            v.charges
        ));
        rows.push(format!(
            "  输入 {}  缓存 {}  输出 {}",
            qty(v.uncached)?,
            qty(v.cached)?,
            qty(v.output)?
        ));
    }
    Some(Page {
        rows,
        more: data.more,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct User {
    account: String,
    username: Option<String>,
    enabled: Option<bool>,
    created_at: Option<u64>,
    available: Option<String>,
    held: Option<String>,
    deposited: Option<String>,
    account_pending: bool,
}

fn user(v: &User, rows: &mut Vec<String>) -> Option<()> {
    let state = match (&v.username, v.enabled, v.created_at) {
        (Some(name), Some(enabled), Some(_)) if crate::client::model::valid_username(name) => {
            if enabled {
                "已启用"
            } else {
                "已停用"
            }
        }
        (None, None, None) => "未关联",
        _ => return None,
    };
    rows.push(format!(
        "{}  {}  {}",
        label(&v.account)?,
        label(v.username.as_deref().unwrap_or("-"))?,
        state
    ));
    match (&v.available, &v.held, &v.deposited, v.account_pending) {
        (Some(a), Some(h), Some(d), false) => {
            let balance = a
                .strip_prefix('-')
                .map_or_else(|| money(a), |n| Some(format!("-{}", money(n)?)))?;
            rows.push(format!(
                "  USD  可用 {balance}  冻结 {}  累计入账 {}",
                money(h)?,
                money(d)?
            ));
        }
        (None, None, None, true) => rows.push("  账户开通中".into()),
        _ => return None,
    }
    Some(())
}
