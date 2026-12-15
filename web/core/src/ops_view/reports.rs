//! Typed operator report projections. Never render raw JSON, hold tokens or free-form references.
use super::review::{independent, valid_char, Approval, Movement, Proposal};
use serde::Deserialize;

#[derive(Default)]
pub(super) struct Page {
    pub rows: Vec<String>,
    pub more: bool,
    pub proposals: Vec<Option<Proposal>>,
    pub approvals: Vec<Option<Approval>>,
}

#[derive(Default, Clone, Copy)]
pub(super) enum Topic {
    #[default]
    Stats,
    Users,
    Catalog,
    Prices,
    Holds,
    Orders,
    Waiting,
    Health,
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
            Self::Catalog => "渠道与模型",
            Self::Prices => "每百万令牌价格",
            Self::Holds => "异常单",
            Self::Orders => "审批单",
            Self::Waiting => "待结算",
            Self::Health => "依赖健康",
        }
    }

    pub fn select(self, key: &str) -> Option<Self> {
        let choices = [
            Self::Stats,
            Self::Users,
            Self::Catalog,
            Self::Prices,
            Self::Holds,
            Self::Orders,
            Self::Waiting,
            Self::Health,
        ];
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
            Self::Catalog => "catalog",
            Self::Prices => "prices",
            Self::Holds => return "/ops/v1/holds".into(),
            Self::Orders => "approvals",
            Self::Waiting => "holds/waiting",
            Self::Health => return "/ops/v1/health".into(),
        };
        format!("/ops/v1/{resource}?page={page}")
    }

    pub fn parse(self, raw: &str) -> Option<Page> {
        match self {
            Self::Stats => stats(raw),
            Self::Users => report!(raw, accounts, User, user),
            Self::Catalog => report!(raw, catalog, Listing, listing),
            Self::Prices => report!(raw, prices, Rate, rate),
            Self::Waiting => report!(raw, waiting, Waiting, waiting),
            Self::Orders => orders(raw),
            Self::Holds => holds(raw),
            Self::Health => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Health {
                    wallet: bool,
                    identity: bool,
                    relay: bool,
                    dependencies: Option<
                        std::collections::BTreeMap<
                            String,
                            std::collections::BTreeMap<String, bool>,
                        >,
                    >,
                }
                let r: Health = serde_json::from_str(raw).ok()?;
                let flag = |ok| if ok { "正常" } else { "异常" };
                let mut rows = vec![format!(
                    "钱包 {}   身份 {}   转发 {}",
                    flag(r.wallet),
                    flag(r.identity),
                    flag(r.relay)
                )];
                if let Some(services) = r.dependencies {
                    for (name, key, title) in [
                        ("wallet", "database", "钱包"),
                        ("identity", "database", "身份"),
                        ("ledger", "database", "账本"),
                        ("catalog", "database", "目录"),
                        ("relay", "price_reviews", "网关"),
                    ] {
                        let dep = services.get(name)?;
                        rows.push(format!(
                            "{title}  存活{}  依赖{}",
                            flag(*dep.get("alive")?),
                            flag(*dep.get(key)?)
                        ));
                    }
                }
                Some(Page {
                    rows,
                    ..Page::default()
                })
            }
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
        ..Page::default()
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Listing {
    channel: String,
    model: String,
    status: String,
    max_output_tokens: u64,
    #[serde(rename = "updated_at")]
    _updated: u64,
    priced: bool,
}

fn listing(v: &Listing, rows: &mut Vec<String>) -> Option<()> {
    let status = match v.status.as_str() {
        "listed" => "上架",
        "delisted" => "下架",
        _ => return None,
    };
    if v.max_output_tokens == 0 {
        return None;
    }
    let price = if v.priced {
        "已定价"
    } else {
        "无有效价"
    };
    rows.push(format!(
        "{status}  {price}  {}  {}  输出上限 {}",
        label(&v.channel)?,
        label(&v.model)?,
        v.max_output_tokens
    ));
    Some(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rate {
    id: String,
    channel: String,
    model: String,
    currency: String,
    price_in: String,
    cached: String,
    price_out: String,
    effective_at: u64,
    pending: bool,
}

fn rate(v: &Rate, rows: &mut Vec<String>) -> Option<()> {
    if !matches!(v.currency.as_str(), "USD" | "CNY") || v.id.is_empty() {
        return None;
    }
    let title = if v.pending { "候选" } else { "现行" };
    rows.push(format!(
        "{title}  {}  {}  生效时间 {} ms",
        label(&v.channel)?,
        label(&v.model)?,
        v.effective_at
    ));
    rows.push(format!(
        "  {}  输入 {}  缓存 {}  输出 {}",
        v.currency,
        money(&v.price_in)?,
        if number(&v.cached)? == 0 {
            format!("{}（沿用输入价）", money(&v.price_in)?)
        } else {
            money(&v.cached)?
        },
        money(&v.price_out)?
    ));
    Some(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Waiting {
    owner: Option<String>,
    account: String,
    request_id: String,
    created_at: u64,
    held_nanos: String,
    confirmed_nanos: String,
}

fn waiting(v: &Waiting, rows: &mut Vec<String>) -> Option<()> {
    let owner = match &v.owner {
        Some(name) => label(name)?,
        None => "未分派",
    };
    rows.push(format!(
        "{}  请求 {}  {} ms",
        label(&v.account)?,
        label(&v.request_id)?,
        v.created_at
    ));
    rows.push(format!(
        "  USD  冻结 {}  已确认 {}  责任人 {owner}",
        money(&v.held_nanos)?,
        money(&v.confirmed_nanos)?
    ));
    Some(())
}

fn holds(raw: &str) -> Option<Page> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Incident {
        owner: Option<String>,
        kind: String,
        account: String,
        hold_id: String,
        request_id: String,
        created_at: u64,
        held_nanos: String,
        #[serde(deserialize_with = "Option::deserialize")]
        confirmed_nanos: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Holds {
        holds: Vec<Incident>,
    }
    let data: Holds = serde_json::from_str(raw).ok()?;
    let mut page = Page::default();
    let mut seen = std::collections::HashSet::new();
    for h in data.holds {
        let (kind, confirmed) = match (h.kind.as_str(), &h.confirmed_nanos) {
            ("settle_unfinished", Some(n)) => ("结算中断", money(n)?),
            ("release_unfinished", None) => ("释放中断", "-".into()),
            ("usage_unreadable", None) => ("用量缺失", "未知".into()),
            _ => return None,
        };
        if h.hold_id.is_empty() || !seen.insert((h.account.clone(), h.request_id.clone())) {
            return None;
        }

        let owner = match &h.owner {
            Some(name) => label(name)?,
            None => "未分派",
        };
        let held = money(&h.held_nanos)?;
        let valid = linked(&h.request_id, &h.hold_id);
        let request = if valid { &h.request_id } else { "[已隐藏]" };
        page.rows.push(format!(
            "{kind}  {}  请求 {request}  {} ms",
            label(&h.account)?,
            h.created_at
        ));
        page.rows.push(format!(
            "  USD  冻结 {held}  已确认 {confirmed}  责任人 {owner}"
        ));
        let eligible = h.kind != "usage_unreadable"
            && valid
            && super::hex_id(&h.account, "u_")
            && i64::try_from(h.created_at).is_ok()
            && h.held_nanos.parse::<i64>().is_ok()
            && h.confirmed_nanos
                .as_ref()
                .is_none_or(|s| s.parse::<i64>().is_ok());
        page.proposals.push(eligible.then_some(Proposal {
            account: h.account,
            request: h.request_id,
            hold: h.hold_id,
            held,
            amount: h.confirmed_nanos,
            confirmed,
            created_at: h.created_at,
        }));
    }
    Some(page)
}

#[derive(Deserialize)]
#[serde(tag = "action", deny_unknown_fields)]
enum Request {
    #[serde(rename = "credits")]
    Credit {
        account: String,
        amount: String,
        credit_id: String,
    },
    #[serde(rename = "holds/settle")]
    Settle(Decision<String>),
    #[serde(rename = "holds/release")]
    Release(Decision<()>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision<T> {
    account: String,
    kind: String,
    reference: String,
    request_id: String,
    hold_id: String,
    amount_nanos: T,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Order {
    id: String,
    requester: String,
    #[serde(deserialize_with = "Option::deserialize")]
    reviewer: Option<String>,
    status: String,
    created_at: u64,
    #[serde(deserialize_with = "Option::deserialize")]
    reviewed_at: Option<u64>,
    request: Request,
}

fn order(v: &Order, rows: &mut Vec<String>) -> Option<()> {
    let actor = |s: &str| s == "ops_admin" || super::named(s);
    let state = match v.status.as_str() {
        "pending" => "待审批",
        "applied" => "已执行",
        "rejected" => "已驳回",
        "uncertain" => "待核对",
        "failed" => "失败",
        _ => return None,
    };
    if !actor(&v.requester)
        || v.id.starts_with('0')
        || number(&v.id)? > i64::MAX.unsigned_abs().into()
    {
        return None;
    }
    match (&v.reviewer, v.reviewed_at) {
        (None, None) if v.status == "pending" => {}
        (Some(id), Some(_)) if v.status != "pending" && actor(id) && *id != v.requester => {}
        _ => return None,
    }
    let detail = match &v.request {
        Request::Credit {
            account, amount, ..
        } => {
            let (a, b) = amount.split_once('.').unwrap_or((amount, ""));
            if a.len() > 10
                || b.len() > 9
                || amount.ends_with('.')
                || !(1..=i64::MAX.unsigned_abs().into()).contains(&number(&format!("{a}{b:0<9}"))?)
                || a.is_empty()
            {
                return None;
            }
            format!("入账 {} USD {amount}", label(account)?)
        }
        Request::Settle(d)
            if d.kind == "settle_unfinished"
                || d.kind == "usage_unreadable" && number(&d.amount_nanos)? > 0 =>
        {
            format!(
                "结算 {} USD {}",
                label(&d.account)?,
                money(&d.amount_nanos)?
            )
        }
        Request::Release(d)
            if matches!(d.kind.as_str(), "usage_unreadable" | "release_unfinished") =>
        {
            format!("释放 {}", label(&d.account)?)
        }
        Request::Settle(_) | Request::Release(_) => return None,
    };
    rows.push(format!("#{}  {state}  {detail}  {} ms", v.id, v.created_at));
    Some(())
}

fn linked(request: &str, hold: &str) -> bool {
    (1..=64).contains(&request.len())
        && request.bytes().all(valid_char)
        && !request.to_ascii_lowercase().starts_with("sk-")
        && request != hold
        && (1..=512).contains(&hold.len())
        && hold.trim() == hold
        && !hold.chars().any(char::is_control)
}

fn reviewable(order: Order) -> Option<Approval> {
    if !matches!(order.status.as_str(), "pending" | "uncertain")
        || i64::try_from(order.created_at).is_err()
        || order
            .reviewed_at
            .is_some_and(|ms| i64::try_from(ms).is_err() || ms < order.created_at)
    {
        return None;
    }
    let (account, reference, movement) = match order.request {
        Request::Credit {
            account,
            amount,
            credit_id,
        } => (account, credit_id, Movement::Credit(amount)),
        Request::Settle(d)
            if d.kind == "settle_unfinished"
                && linked(&d.request_id, &d.hold_id)
                && independent(&d.reference, &d.request_id, &d.hold_id)
                && number(&d.amount_nanos)? <= u128::from(i64::MAX.unsigned_abs()) =>
        {
            (
                d.account,
                d.reference,
                Movement::Settle {
                    request: d.request_id,
                    amount: money(&d.amount_nanos)?,
                },
            )
        }
        Request::Release(d)
            if d.kind == "release_unfinished"
                && linked(&d.request_id, &d.hold_id)
                && independent(&d.reference, &d.request_id, &d.hold_id) =>
        {
            (
                d.account,
                d.reference,
                Movement::Release {
                    request: d.request_id,
                },
            )
        }
        Request::Release(_) | Request::Settle(_) => return None,
    };
    if !super::hex_id(&account, "u_")
        || !(1..=96).contains(&reference.len())
        || !reference.bytes().all(valid_char)
    {
        return None;
    }
    Some(Approval {
        id: order.id,
        requester: order.requester,
        reviewer: order.reviewer,
        account,
        reference,
        movement,
        created_at: order.created_at,
    })
}

fn orders(raw: &str) -> Option<Page> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Orders {
        approvals: Vec<Order>,
        more: bool,
    }
    let result: Orders = serde_json::from_str(raw).ok()?;
    if result.approvals.len() > 50 || result.more && result.approvals.len() != 50 {
        return None;
    }
    let mut rows = Vec::new();
    let mut previous = u128::MAX;
    for item in &result.approvals {
        let id = number(&item.id)?;
        if id >= previous {
            return None;
        }
        order(item, &mut rows)?;
        previous = id;
    }
    Some(Page {
        rows,
        more: result.more,
        proposals: Vec::new(),
        approvals: result.approvals.into_iter().map(reviewable).collect(),
    })
}
