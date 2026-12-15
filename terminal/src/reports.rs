//! Whitelisted operator rows. Decisions retain their original server witnesses.
use crate::client::{
    operations::{Approval, Funding, Operator, Ops, Profile, Report, Transport},
    Fault,
};
use serde_json::Value;

/// The active report. The keyboard shortcut and title come from the same table.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    /// Traffic and revenue.
    Stats,
    /// Customer directory.
    Accounts,
    /// Key status and enforcement.
    Keys,
    /// Approved mappings.
    Catalog,
    /// Effective rates and candidates.
    Prices,
    /// Posted USD entries.
    Ledger,
    /// Unfinished orders.
    Holds,
    /// Settlement backlog.
    Waiting,
    /// Two-person decisions.
    Approvals,
    /// Permissions.
    Operators,
    /// Live dependencies.
    Health,
    /// Seven-day checks.
    History,
    /// Management events.
    Audit,
}

/// Stable navigation even when a user lacks permission to read one of the reports.
pub const MENU: [(char, &str, Topic); 13] = [
    ('1', "运营统计", Topic::Stats),
    ('2', "客户管理", Topic::Accounts),
    ('3', "密钥策略", Topic::Keys),
    ('4', "渠道模型", Topic::Catalog),
    ('5', "价格审核", Topic::Prices),
    ('6', "账务流水", Topic::Ledger),
    ('7', "异常订单", Topic::Holds),
    ('8', "等待结算", Topic::Waiting),
    ('9', "资金审批", Topic::Approvals),
    ('0', "人员权限", Topic::Operators),
    ('h', "服务状态", Topic::Health),
    ('i', "健康历史", Topic::History),
    ('a', "操作审计", Topic::Audit),
];

/// Only these properties can become inputs to a write.
pub enum Target {
    /// Never submit.
    ReadOnly,
    /// Registered customer, enabled flag and wallet readiness.
    Customer(String, bool, bool),
    /// Account, key id and current state.
    Key(String, String, String),
    /// Model, channel, revision and listing state.
    Listing(String, String, i64, bool),
    /// Pending candidate.
    Candidate(String),
    /// Account, public request, private hold and confirmed settlement nanos (none means release).
    Hold(String, String, String, Option<String>),
    /// Witnessed by the last directory fetch.
    Role(Operator),
    /// Witnessed by the last page fetch.
    Order(Approval),
}

/// Projected report item.
pub struct Row {
    /// For the directory, preserve typed display values separately from the wrapped details.
    pub account_columns: Option<[String; 4]>,
    /// Full human-readable values. The view scrolls fields without exposing raw JSON.
    pub lines: Vec<String>,
    /// Original fields, never parsed back from display strings.
    pub target: Target,
}

/// Single server page.
#[derive(Default)]
pub struct Page {
    /// Display items.
    pub rows: Vec<Row>,
    /// True only when the server permits a next page.
    pub more: bool,
}

type Checked<T> = Result<T, Fault>;

fn showable(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 512
        && s.trim() == s
        && !s.to_ascii_lowercase().starts_with("sk-")
        && s.chars()
            .all(|c| c.is_alphanumeric() || "._/-:@+ ".contains(c))
}

fn text<'a>(r: &'a Value, k: &str) -> Checked<&'a str> {
    r[k].as_str().filter(|s| showable(s)).ok_or(Fault::Protocol)
}
fn label<'a>(r: &'a Value, k: &str) -> Checked<&'a str> {
    let value = r[k].as_str().ok_or(Fault::Protocol)?;
    Ok(if showable(value) { value } else { "[隐藏]" })
}
fn yes(r: &Value, k: &str) -> Checked<bool> {
    r[k].as_bool().ok_or(Fault::Protocol)
}
fn num(r: &Value, k: &str) -> Checked<u64> {
    r[k].as_u64().ok_or(Fault::Protocol)
}
fn date(r: &Value, k: &str) -> Checked<String> {
    use crate::time::{format_month_day_time, UnixMillis, UtcOffset};
    let at = num(r, k)?;
    let utc = UtcOffset::from_minutes(0).ok_or(Fault::Invalid)?;
    format_month_day_time(UnixMillis(at), utc)
        .map(|s| format!("{s} UTC"))
        .ok_or(Fault::Protocol)
}
fn quantity(n: &str) -> Checked<String> {
    if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Fault::Protocol);
    }
    let n = n.parse::<u128>().map_err(|_| Fault::Protocol)?;
    Ok(format!("{}.{:09}", n / 1_000_000_000, n % 1_000_000_000))
}
fn money(r: &Value, k: &str) -> Checked<String> {
    let n = text(r, k)?;
    if let Some(s) = n.strip_prefix('-').filter(|_| k == "available") {
        return Ok(format!("-{}", quantity(s)?));
    }
    quantity(n)
}
fn account_id(s: &str) -> bool {
    s.strip_prefix("u_").is_some_and(|id| {
        id.len() == 32
            && id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}
fn account(r: &Value) -> Checked<Row> {
    let id = text(r, "account")?;
    let pending = yes(r, "account_pending")?;
    let (name, state, target) = if r["username"].is_null() && r["enabled"].is_null() {
        ("—", "未关联", Target::ReadOnly)
    } else {
        let name = label(r, "username")?;
        let enabled = yes(r, "enabled")?;
        let target = if account_id(id) {
            Target::Customer(id.into(), enabled, !pending)
        } else {
            Target::ReadOnly
        };
        (name, if enabled { "已启用" } else { "已停用" }, target)
    };
    let balance = if pending {
        "钱包开通中".into()
    } else {
        format!(
            "可用 {}   冻结 {}   累计入账 {} USD",
            money(r, "available")?,
            money(r, "held")?,
            money(r, "deposited")?
        )
    };
    Ok(Row {
        account_columns: Some([
            name.to_owned(),
            state.to_owned(),
            if pending {
                "—".into()
            } else {
                money(r, "available")?
            },
            if pending {
                "—".into()
            } else {
                money(r, "held")?
            },
        ]),
        lines: vec![format!("{name}   {state}"), format!("账户 {id}"), balance],
        target,
    })
}
fn key(r: &Value) -> Checked<Row> {
    let (account, id, state) = (text(r, "account")?, text(r, "key_id")?, text(r, "status")?);
    let rpm = if r["rpm"].is_null() {
        "不限".to_owned()
    } else {
        num(r, "rpm")?.to_string()
    };
    let spend = if r["spend"].is_null() && r["period"].is_null() {
        "不限".to_owned()
    } else {
        format!("{} {} USD", text(r, "period")?, money(r, "spend")?)
    };
    if id.len() != 32
        || !id.bytes().all(|b| b.is_ascii_hexdigit())
        || !matches!(state, "active" | "disabled" | "revoked")
    {
        return Err(Fault::Protocol);
    }
    let target = if account_id(account) && state == "active" {
        Target::Key(account.into(), id.into(), state.into())
    } else {
        Target::ReadOnly
    };
    Ok(Row {
        account_columns: None,
        lines: vec![
            format!(
                "{}   {state}   {}",
                text(r, "prefix")?,
                date(r, "created_at")?
            ),
            format!("账户 {account}"),
            format!("标识 {id}"),
            format!("RPM {rpm}   额度 {spend}"),
        ],
        target,
    })
}
fn listing(r: &Value) -> Checked<Row> {
    let (model, channel) = (text(r, "model")?, text(r, "channel")?);
    let listed = match text(r, "status")? {
        "listed" => true,
        "delisted" => false,
        _ => return Err(Fault::Protocol),
    };
    let revision = i64::try_from(num(r, "updated_at")?).map_err(|_| Fault::Protocol)?;
    let priced = if yes(r, "priced")? {
        "已定价"
    } else {
        "缺少有效价"
    };
    Ok(Row {
        account_columns: None,
        lines: vec![
            format!(
                "{}   {channel} / {model}",
                if listed { "上架" } else { "下架" }
            ),
            format!(
                "{priced}   最大输出 {}   版本 {revision}",
                num(r, "max_output_tokens")?
            ),
        ],
        target: Target::Listing(model.into(), channel.into(), revision, listed),
    })
}
fn rate(r: &Value) -> Checked<Row> {
    let pending = yes(r, "pending")?;
    let id = r["id"]
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 512
                && s.trim() == *s
                && s.bytes().all(|b| b.is_ascii_graphic())
                && !s.to_ascii_lowercase().starts_with("sk-")
        })
        .ok_or(Fault::Protocol)?;
    let cached = if text(r, "cached")? == "0" {
        "沿用输入价".into()
    } else {
        money(r, "cached")?
    };
    let currency = text(r, "currency")?;
    if !matches!(currency, "CNY" | "USD") {
        return Err(Fault::Protocol);
    }
    Ok(Row {
        account_columns: None,
        lines: vec![
            format!(
                "{}   {} / {}",
                if pending { "候选" } else { "现行" },
                text(r, "channel")?,
                text(r, "model")?
            ),
            format!(
                "每百万 Token • {currency}   输入 {}   缓存 {cached}",
                money(r, "price_in")?
            ),
            format!(
                "输出 {}   生效 {}",
                money(r, "price_out")?,
                date(r, "effective_at")?
            ),
            format!("版本 {id}"),
        ],
        target: if pending {
            Target::Candidate(id.to_owned())
        } else {
            Target::ReadOnly
        },
    })
}

/// Verify an external receipt is distinct from the request and private hold.
#[must_use]
pub fn independent(s: &str, request: &str, hold: &str) -> bool {
    (1..=96).contains(&s.len())
        && !s.eq_ignore_ascii_case(request)
        && !s.eq_ignore_ascii_case(hold)
        && !s.to_ascii_lowercase().starts_with("sk-")
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-_:/".contains(&c))
}
fn linked(request: &str, hold: &str) -> bool {
    request.len() <= 64
        && independent(request, "", hold)
        && !hold.is_empty()
        && hold.len() <= 512
        && !hold.chars().any(char::is_control)
}
fn incident(r: &Value, waiting: bool) -> Checked<Row> {
    let account = text(r, "account")?;
    let request = r["request_id"].as_str().ok_or(Fault::Protocol)?;
    let confirmed = r.get("confirmed_nanos").ok_or(Fault::Protocol)?;
    let hold = if waiting {
        ""
    } else {
        r["hold_id"].as_str().ok_or(Fault::Protocol)?
    };
    let kind = if waiting { "waiting" } else { text(r, "kind")? };
    let (class, amount) = match (kind, confirmed) {
        ("waiting", Value::String(s)) => ("待结算", Some(s.clone())),
        ("settle_unfinished", Value::String(s)) => ("中断补结", Some(s.clone())),
        ("release_unfinished", Value::Null) => ("中断释放", None),
        ("usage_unreadable", Value::Null) => ("缺少计量 • 暂停处理", None),
        _ => return Err(Fault::Protocol),
    };
    let shown = if (waiting && showable(request)) || linked(request, hold) {
        request
    } else {
        "[隐藏]"
    };
    let display = if let Some(n) = &amount {
        quantity(n)?
    } else {
        "—".into()
    };
    let target = if !waiting
        && kind != "usage_unreadable"
        && linked(request, hold)
        && account_id(account)
        && amount.as_ref().is_none_or(|n| n.parse::<i64>().is_ok())
    {
        Target::Hold(account.into(), request.into(), hold.into(), amount)
    } else {
        Target::ReadOnly
    };
    Ok(Row {
        account_columns: None,
        lines: vec![
            format!("{class}   {shown}"),
            format!("账户 {account}   {}", date(r, "created_at")?),
            format!("冻结 {}   已确认 {display} USD", money(r, "held_nanos")?),
            format!(
                "责任人 {}",
                if r["owner"].is_null() {
                    "未分派"
                } else {
                    label(r, "owner")?
                }
            ),
        ],
        target,
    })
}

fn read(lines: Vec<String>) -> Row {
    Row {
        account_columns: None,
        lines,
        target: Target::ReadOnly,
    }
}
fn health(r: &Value, history: bool) -> Checked<Row> {
    let light = |k| yes(r, k).map(|ok| if ok { "正常" } else { "异常" });
    let when = if history {
        date(r, "at")?
    } else {
        "当前".into()
    };
    let mut lines = vec![format!(
        "{when}   钱包 {}   身份 {}   网关 {}",
        light("wallet")?,
        light("identity")?,
        light("relay")?
    )];
    let deps = &r["dependencies"];
    if deps.is_null() {
        lines.push("旧样本 • 未记录依赖明细".to_owned());
    } else {
        for (service, dep, name) in [
            ("wallet", "database", "钱包 / 数据库"),
            ("identity", "database", "身份 / 数据库"),
            ("ledger", "database", "账本 / 数据库"),
            ("catalog", "database", "目录 / 数据库"),
            ("relay", "price_reviews", "网关 / 价格审核接口"),
        ] {
            let status = match deps[service][dep].as_bool() {
                Some(true) => "正常",
                Some(false) => "异常",
                None => "未知",
            };
            let alive = match deps[service]["alive"].as_bool() {
                Some(true) => "在线",
                Some(false) => "失联",
                None => "未知",
            };
            lines.push(format!("{name}   {alive}   依赖{status}"));
        }
    }
    Ok(read(lines))
}
fn evidence(s: &str) -> &str {
    let valid = |item: &str| {
        let Some((field, v)) = item.split_once('=') else {
            return false;
        };
        if let Some(name) = field.strip_suffix("#sha256") {
            return matches!(
                name,
                "account"
                    | "credit_id"
                    | "request_id"
                    | "reference"
                    | "id"
                    | "amount"
                    | "amount_nanos"
                    | "hold_id"
                    | "model"
                    | "channel"
                    | "key_id"
                    | "action"
                    | "profile"
                    | "revision"
                    | "status"
                    | "enabled"
                    | "customer_type"
            ) && v.len() == 43
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b));
        }
        let hex = |id: &str| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit());
        match field {
            "key_id" => hex(v),
            "account" => account_id(v) || v.strip_prefix("ops_").is_some_and(hex),
            "enabled" => matches!(v, "true" | "false"),
            "status" => matches!(v, "listed" | "delisted"),
            "revision" => v.parse::<i64>().is_ok(),
            "profile" => matches!(
                v,
                "finance" | "support" | "auditor" | "catalog" | "disabled"
            ),
            "action" => matches!(v, "credits" | "holds/settle" | "holds/release"),
            "customer_type" => matches!(v, "stable" | "quality" | "cheapest"),
            _ => false,
        }
    };
    if s.len() <= 1024 && s.split(' ').all(valid) {
        s
    } else {
        "—"
    }
}
fn audit(r: &Value) -> Checked<Row> {
    let label = |k| r[k].as_str().filter(|s| showable(s)).unwrap_or("—");
    Ok(read(vec![
        format!(
            "{}   {}   HTTP {}",
            date(r, "at")?,
            text(r, "action")?,
            num(r, "status")?
        ),
        format!(
            "{}   {}   目标 {}",
            label("role"),
            label("account"),
            r["target"].as_str().map_or("—", evidence)
        ),
    ]))
}
fn ledger(r: &Value) -> Checked<Row> {
    let direction = match text(r, "direction")? {
        "credit" => "贷记",
        "debit" => "借记",
        _ => return Err(Fault::Protocol),
    };
    Ok(read(vec![
        format!(
            "{direction}   {} USD   {}",
            money(r, "amount")?,
            date(r, "at")?
        ),
        format!(
            "{}   {}   {}",
            text(r, "account")?,
            text(r, "account_kind")?,
            text(r, "reference_kind")?
        ),
    ]))
}
fn stats(r: &Value) -> Checked<Vec<Row>> {
    let mut rows = vec![read(vec![format!(
        "统计区间   {} → {}",
        date(r, "since")?,
        date(r, "until")?
    )])];
    if r.get("requests").is_some() || r.get("settled").is_some() {
        let (total, done) = (num(r, "requests")?, num(r, "settled")?);
        if done > total {
            return Err(Fault::Protocol);
        }
        let mut lines = vec![format!("去重请求 {total}   已结算 {done}")];
        if r.get("successes").is_some() {
            let successes = num(r, "successes")?;
            let unknown = num(r, "unobserved")?;
            if successes > total || unknown > total - successes {
                return Err(Fault::Protocol);
            }
            let ratio = if total == 0 || unknown != 0 {
                if !r["success_bps"].is_null() {
                    return Err(Fault::Protocol);
                }
                "—".to_owned()
            } else {
                let bp = num(r, "success_bps")?;
                let expected =
                    (u128::from(successes) * 10000 + u128::from(total) / 2) / u128::from(total);
                if u128::from(bp) != expected {
                    return Err(Fault::Protocol);
                }
                format!("{}.{:02}%", bp / 100, bp % 100)
            };
            lines.push(format!(
                "请求成功 {successes}   成功率 {ratio}   未观测 {unknown}"
            ));
            let t = &r["totals"];
            lines.push(format!(
                "入账 {} USD   缺计量 {} 笔",
                money(t, "charged")?,
                num(t, "missing")?
            ));
            lines.push(format!(
                "输入 {}   缓存 {}   输出 {}",
                text(t, "uncached")?,
                text(t, "cached")?,
                text(t, "output")?
            ));
        }
        rows.push(read(lines));
    }
    for v in r["traffic"].as_array().ok_or(Fault::Protocol)? {
        rows.push(read(vec![
            format!("流量   {} / {}", text(v, "channel")?, text(v, "model")?),
            format!(
                "渠道尝试 {}   成功 {}   已排除 {}",
                num(v, "attempts")?,
                num(v, "succeeded")?,
                num(v, "excluded")?
            ),
        ]));
    }
    for v in r["revenue"].as_array().ok_or(Fault::Protocol)? {
        let nullable = |k| {
            if v[k].is_null() {
                Ok("未知")
            } else {
                label(v, k)
            }
        };
        rows.push(read(vec![
            format!(
                "收入   {} USD   {}",
                money(v, "charged")?,
                label(v, "account")?
            ),
            format!(
                "{} / {}   已计量 {} / {} 笔",
                nullable("channel")?,
                nullable("model")?,
                num(v, "metered")?,
                num(v, "charges")?
            ),
            format!(
                "输入 {}   缓存 {}   输出 {}",
                nullable("uncached")?,
                nullable("cached")?,
                nullable("output")?
            ),
        ]));
    }
    Ok(rows)
}

fn order(a: Approval) -> Checked<Row> {
    let mut lines = vec![
        format!("审批 #{}   {}", a.id(), a.status()),
        format!("发起人 {}", a.requester()),
    ];
    if let Some(person) = a.reviewer() {
        lines.push(format!("复核人 {person}"));
    }
    let (account, action, eligible) = match a.request() {
        Funding::Credit {
            account,
            amount,
            credit_id,
        } => (
            account,
            format!("充值 {amount} USD"),
            independent(credit_id, "", ""),
        ),
        Funding::Settlement {
            account,
            request_id,
            hold_id,
            kind,
            reference,
            amount_nanos,
        } => {
            let valid = linked(request_id, hold_id)
                && independent(reference, request_id, hold_id)
                && kind == "settle_unfinished";
            (
                account,
                if valid {
                    format!("补结 {} USD   请求 {request_id}", quantity(amount_nanos)?)
                } else {
                    "补结依据待核实".into()
                },
                valid,
            )
        }
        Funding::Release {
            account,
            request_id,
            hold_id,
            kind,
            reference,
            ..
        } => {
            let valid = linked(request_id, hold_id)
                && independent(reference, request_id, hold_id)
                && kind == "release_unfinished";
            (
                account,
                if valid {
                    format!("释放   请求 {request_id}")
                } else {
                    "释放依据待核实".into()
                },
                valid,
            )
        }
    };
    lines.push(format!(
        "账户 {}",
        if account_id(account) {
            account
        } else {
            "[隐藏]"
        }
    ));
    lines.push(action);
    let target = if eligible && account_id(account) && matches!(a.status(), "pending" | "uncertain")
    {
        Target::Order(a)
    } else {
        Target::ReadOnly
    };
    Ok(Row {
        account_columns: None,
        lines,
        target,
    })
}

/// Current access group, using the API's stable profile names.
#[must_use]
pub const fn role(p: Profile) -> &'static str {
    match p {
        Profile::Owner => "owner",
        Profile::Finance => "finance",
        Profile::Disabled => "disabled",
        Profile::Support => "support",
        Profile::Catalog => "catalog",
        Profile::Auditor => "auditor",
    }
}
fn operator(o: Operator) -> Row {
    let lines = vec![
        format!(
            "{}   {}   版本 {}",
            o.username(),
            role(o.profile()),
            o.revision()
        ),
        o.account().to_owned(),
    ];
    Row {
        account_columns: None,
        lines,
        target: if o.profile() == Profile::Owner {
            Target::ReadOnly
        } else {
            Target::Role(o)
        },
    }
}

fn rows(v: &Value, key: &str, parse: fn(&Value) -> Checked<Row>) -> Checked<Vec<Row>> {
    Ok(v[key]
        .as_array()
        .ok_or(Fault::Protocol)?
        .iter()
        .map(|item| {
            parse(item).unwrap_or_else(|_| read(vec!["记录格式异常 • 已隔离，禁止操作".into()]))
        })
        .collect())
}

impl Topic {
    /// Fetch, validate and project a single fresh page.
    ///
    /// # Errors
    /// Access denial, transport failure or an invalid report prevents further action.
    pub fn load<T: Transport>(
        self,
        ops: &mut Ops<T>,
        page: u32,
        days: u8,
        scope: [&str; 3],
    ) -> Checked<Page> {
        type Projection = (Report, &'static str, fn(&Value) -> Checked<Row>);
        let (report, key, parse): Projection = match self {
            Self::Operators => {
                return Ok(Page {
                    rows: ops.operators()?.into_iter().map(operator).collect(),
                    more: false,
                })
            }
            Self::Approvals => {
                let response = ops.orders(page)?;
                return Ok(Page {
                    rows: response
                        .approvals
                        .into_iter()
                        .map(order)
                        .collect::<Checked<_>>()?,
                    more: response.more,
                });
            }
            Self::Stats => {
                let v = ops.statistics(days, page, scope)?;
                let mut results = stats(&v)?;
                let current = results.first_mut().ok_or(Fault::Protocol)?;
                for (name, value) in ["账户", "渠道", "模型"].into_iter().zip(scope) {
                    if !value.is_empty() {
                        if !showable(value) {
                            return Err(Fault::Invalid);
                        }
                        current.lines.push(format!("{name} {value}"));
                    }
                }
                return Ok(Page {
                    rows: results,
                    more: yes(&v, "more")?,
                });
            }
            Self::Health => {
                return Ok(Page {
                    rows: vec![health(&ops.report(Report::Health)?, false)?],
                    more: false,
                })
            }
            Self::Accounts => (Report::Accounts(page), "accounts", account),
            Self::Keys => (Report::Keys(page), "keys", key),
            Self::Catalog => (Report::Catalog(page), "catalog", listing),
            Self::Prices => (Report::Prices(page), "prices", rate),
            Self::Ledger => (Report::Ledger(page), "ledger", ledger),
            Self::Holds => (Report::Holds, "holds", |v| incident(v, false)),
            Self::Waiting => (Report::Waiting(page), "waiting", |v| incident(v, true)),
            Self::History => (Report::History(page), "history", |v| health(v, true)),
            Self::Audit => (Report::Audit(page), "audit", audit),
        };
        let v = ops.report(report)?;
        Ok(Page {
            rows: rows(&v, key, parse)?,
            more: self != Self::Holds && yes(&v, "more")?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn mixed_rows_isolate_display_errors_without_discarding_valid_witnesses() {
        let id = format!("u_{}", "a".repeat(32));
        let mut row =
            json!({"account":id,"username":"sk-example","enabled":true,"account_pending":true});
        let mut data = json!({"accounts":[row,{}],"more":true});
        row["username"] = json!("customer");
        data["accounts"].as_array_mut().unwrap().push(row);
        let list = rows(&data, "accounts", account).unwrap();
        assert!(list[0].lines[0].contains("[隐藏]"));
        assert!(matches!(&list[0].target,Target::Customer(a,true,false) if a==&id));
        assert!(matches!(list[1].target, Target::ReadOnly));
        assert!(list[2].lines[0].contains("customer"));
        assert!(yes(&data, "more").unwrap());
    }
    #[test]
    fn only_audited_fields_and_fixed_length_hashes_can_be_rendered() {
        let v = format!("action=credits credit_id#sha256={}", "A".repeat(43));
        assert_eq!(evidence(&v), v);
        assert_eq!(evidence("credit_id=secret"), "—");
        assert_eq!(evidence("action=credits\n"), "—");
    }
    #[test]
    fn no_float_round_trip() {
        assert_eq!(quantity("1").unwrap(), "0.000000001");
        assert_eq!(
            quantity("9223372036854775807").unwrap(),
            "9223372036.854775807"
        );
        for n in ["", " 1", "-1", "1.2", "+2"] {
            assert!(quantity(n).is_err());
        }
    }
    #[test]
    fn unknown_usage_is_not_an_instruction() {
        let mut v = json!({"account":format!("u_{}","1".repeat(32)),"request_id":"request-1","hold_id":"private-hold",
            "kind":"usage_unreadable","held_nanos":"20","confirmed_nanos":null,"created_at":1_700_000_000_000_u64});
        let row = incident(&v, false).unwrap();
        assert!(matches!(row.target, Target::ReadOnly));
        assert!(!row.lines.join("").contains("private-hold"));
        v["kind"] = json!("settle_unfinished");
        assert!(incident(&v, false).is_err());
        v["confirmed_nanos"] = json!("0");
        assert!(matches!(
            incident(&v, false).unwrap().target,
            Target::Hold(_, _, _, Some(_))
        ));
    }
    #[test]
    fn explicit_receipts() {
        for bad in ["", "request", "HOLD", "Sk-abc", "a\nb"] {
            assert!(!independent(bad, "request", "hold"));
        }
        assert!(independent("receipt-0001", "request", "hold"));
    }
}
