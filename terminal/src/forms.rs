//! Explicit, single-use management forms. Nothing here provides a direct funding route.
use crate::client::{
    operations::{Decision, Funding, KeyChange, Ops, Period, Profile, Transport},
    Fault,
};
use crate::flow::Input;
use crate::keymap::Key;
use crate::terminal::reports::{independent, Target};

/// Operations offered on the selected validated server row.
#[must_use]
pub fn actions(row: &Target) -> &'static str {
    match row {
        Target::ReadOnly => "只读",
        Target::Customer(_, _, ready) => {
            if *ready {
                "t 启停客户   c 申请充值"
            } else {
                "t 启停客户"
            }
        }
        Target::Key(_, _, s) => {
            if s == "active" {
                "l 限额   b 停用   x 吊销"
            } else {
                "只读"
            }
        }
        Target::Listing(..) => "t 上架或下架",
        Target::Candidate(_) => "y 批准定价   n 驳回",
        Target::Role(_) => "p 变更权限",
        Target::Hold(..) => "s 发起补结或释放申请",
        Target::Order(a) => {
            if a.status() == "uncertain" {
                "u 核查并恢复原单"
            } else {
                "y 执行   n 驳回"
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Intent {
    Toggle,
    Credit,
    Limits,
    Disable,
    Revoke,
    Listing,
    ApproveRate,
    RejectRate,
    Grant,
    Hold,
    Confirm,
    Reject,
    Recover,
}

/// Form bound to a selected row. Changing page or selection must dismiss it.
pub struct Form {
    intent: Intent,
    /// Action names always specify the direction of the change.
    pub title: &'static str,
    fields: &'static [&'static str],
    index: usize,
    inputs: Vec<String>,
    invalid: bool,
}

fn amount(input: &str) -> Result<u64, Fault> {
    let (n, tail) = match input.split_once('.') {
        Some((_, "")) => return Err(Fault::Invalid),
        Some(pair) => pair,
        None => (input, ""),
    };
    if n.is_empty()
        || n.len() > 10
        || tail.len() > 9
        || !n.bytes().chain(tail.bytes()).all(|b| b.is_ascii_digit())
    {
        return Err(Fault::Invalid);
    }
    format!("{n}{tail:0<9}")
        .parse::<i64>()
        .map(i64::unsigned_abs)
        .map_err(|_| Fault::Invalid)
}

fn limits(period: &str, usd: &str) -> Result<Option<(Period, u64)>, Fault> {
    if period == "-" && usd == "-" {
        return Ok(None);
    }
    let duration = match period {
        "daily" => Period::Daily,
        "monthly" => Period::Monthly,
        "lifetime" => Period::Lifetime,
        _ => return Err(Fault::Invalid),
    };
    Ok(Some((duration, amount(usd)?)))
}
fn profile(name: &str) -> Result<Profile, Fault> {
    match name {
        "support" => Ok(Profile::Support),
        "catalog" => Ok(Profile::Catalog),
        "finance" => Ok(Profile::Finance),
        "auditor" => Ok(Profile::Auditor),
        "disabled" => Ok(Profile::Disabled),
        _ => Err(Fault::Invalid),
    }
}

impl Form {
    /// Only show available actions for this target. Confirmations require typed YES.
    #[must_use]
    pub fn start(target: &Target, key: char) -> Option<Self> {
        use Intent::{
            ApproveRate, Confirm, Credit, Disable, Grant, Hold, Limits, Listing, Recover, Reject,
            RejectRate, Revoke, Toggle,
        };
        let review = &["原凭据号", "审批单号"][..];
        let (intent, title, fields): (Intent, &str, &[&str]) = match (target, key) {
            (Target::Customer(_, on, _), 't') => {
                (Toggle, if *on { "停用客户" } else { "启用客户" }, &[])
            }
            (Target::Customer(_, _, true), 'c') => (
                Credit,
                "申请充值 • 需另一人复核",
                &["独立入账凭据号", "金额 USD"],
            ),
            (Target::Key(_, _, s), 'l') if s == "active" => (
                Limits,
                "覆盖限额 • 用 - 表示不限，0 表示零额度",
                &[
                    "每分钟请求数",
                    "周期 daily / monthly / lifetime",
                    "金额 USD",
                ],
            ),
            (Target::Key(_, _, s), 'b') if s == "active" => (Disable, "停用密钥", &[]),
            (Target::Key(_, _, s), 'x') if s == "active" => (Revoke, "永久吊销密钥", &[]),
            (Target::Listing(_, _, _, on), 't') => {
                (Listing, if *on { "下架映射" } else { "上架映射" }, &[])
            }
            (Target::Candidate(_), 'y') => (ApproveRate, "批准候选价格", &[]),
            (Target::Candidate(_), 'n') => (RejectRate, "驳回候选价格", &[]),
            (Target::Role(_), 'p') => (
                Grant,
                "更改权限 • 将使旧会话失效",
                &["support / auditor / catalog / finance / disabled"],
            ),
            (Target::Hold(_, _, _, n), 's') => (
                Hold,
                if n.is_some() {
                    "按已确认金额申请补结"
                } else {
                    "申请整笔释放，不扣费"
                },
                &["独立凭据号", "原请求号"],
            ),
            (Target::Order(a), 'y') if a.status() == "pending" => {
                (Confirm, "复核后执行原单", review)
            }
            (Target::Order(a), 'n') if a.status() == "pending" => {
                (Reject, "驳回原单，不执行", review)
            }
            (Target::Order(a), 'u') if a.status() == "uncertain" => {
                (Recover, "核账并恢复 • 未入账时将执行原单", review)
            }
            _ => return None,
        };
        Some(Self {
            intent,
            title,
            fields,
            index: 0,
            inputs: vec![String::new(); fields.len() + 1],
            invalid: false,
        })
    }
    fn hidden(&self, i: usize) -> bool {
        matches!(
            self.intent,
            Intent::Hold | Intent::Confirm | Intent::Recover | Intent::Reject | Intent::Credit
        ) && (i == 0 || i == 1 && self.intent == Intent::Hold)
    }

    /// Form contents and focus, without independent references.
    pub fn visible(&self) -> impl Iterator<Item = (String, bool)> + '_ {
        self.inputs.iter().enumerate().map(|(i, s)| {
            let label = self.fields.get(i).copied().unwrap_or("输入 YES 确认");
            let value = if self.hidden(i) {
                format!("[{} 字符]", s.len())
            } else {
                s.clone()
            };
            (
                format!(
                    "{label}   {value}{}",
                    if i == self.index { "_" } else { "" }
                ),
                i == self.index,
            )
        })
    }
    /// A form accepts manual keystrokes only. No paste or global shortcuts.
    pub fn edit(&mut self, input: Input) -> bool {
        let value = &mut self.inputs[self.index];
        match input {
            Input::Key(Key::Char(c)) if c.is_ascii_graphic() => {
                let limit = if self.index == self.fields.len() {
                    3
                } else if self.hidden(self.index) {
                    96
                } else {
                    20
                };
                if self.inputs[self.index].len() >= limit {
                    self.invalid = true;
                } else {
                    self.inputs[self.index].push(c);
                }
            }
            Input::Key(Key::Char(_)) => self.invalid = true,
            Input::Backspace => {
                value.pop();
            }
            Input::Tab => self.index = (self.index + 1) % self.inputs.len(),
            Input::Enter if self.index < self.fields.len() => self.index += 1,
            Input::Enter => return true,
            Input::Key(_)
            | Input::Register
            | Input::Language
            | Input::Username
            | Input::Password
            | Input::Row(_) => {}
        }
        false
    }
    /// A blocked overlong input can never be silently truncated and sent.
    #[must_use]
    pub const fn invalid(&self) -> bool {
        self.invalid
    }

    /// Consume the form before dispatch. Receipts never trigger automatic retries.
    ///
    /// # Errors
    /// Invalid or mismatched fields, denied operations or uncertain results.
    pub fn submit<T: Transport>(self, ops: &mut Ops<T>, target: &Target) -> Result<String, Fault> {
        if self.invalid || self.index != self.fields.len() || self.inputs[self.index] != "YES" {
            return Err(Fault::Invalid);
        }
        let data = &self.inputs[..self.index];
        match (self.intent, target, data) {
            (Intent::Toggle, Target::Customer(account, enabled, _), []) => {
                ops.set_enabled(account, !enabled)?;
            }
            (Intent::Credit, Target::Customer(account, _, true), [reference, usd])
                if independent(reference, account, "") && amount(usd)? > 0 =>
            {
                return pending(
                    ops,
                    &Funding::Credit {
                        account: account.clone(),
                        credit_id: reference.clone(),
                        amount: usd.clone(),
                    },
                );
            }
            (Intent::Limits, Target::Key(account, id, _), [rpm, period, usd]) => {
                let rate = if rpm == "-" {
                    None
                } else {
                    if !rpm.bytes().all(|c| c.is_ascii_digit()) {
                        return Err(Fault::Invalid);
                    }
                    Some(rpm.parse().map_err(|_| Fault::Invalid)?)
                };
                ops.limits(account, id, rate, limits(period, usd)?)?;
            }
            (Intent::Disable | Intent::Revoke, Target::Key(account, id, _), []) => {
                let action = if self.intent == Intent::Disable {
                    KeyChange::Disable
                } else {
                    KeyChange::Revoke
                };
                ops.change_key(account, id, action)?;
            }
            (Intent::Listing, Target::Listing(model, channel, version, on), []) => {
                ops.set_listed(model, channel, *version, !on)?;
            }
            (Intent::ApproveRate | Intent::RejectRate, Target::Candidate(id), []) => {
                ops.review_price(id, self.intent == Intent::ApproveRate)?;
            }
            (Intent::Grant, Target::Role(operator), [name]) => {
                ops.grant(operator, profile(name)?)?;
            }
            (Intent::Hold, Target::Hold(account, request, hold, amount), [reference, id])
                if id == request && independent(reference, request, hold) =>
            {
                let payload = if let Some(n) = amount {
                    Funding::Settlement {
                        account: account.clone(),
                        request_id: id.clone(),
                        hold_id: hold.clone(),
                        kind: "settle_unfinished".into(),
                        amount_nanos: n.clone(),
                        reference: reference.clone(),
                    }
                } else {
                    Funding::Release {
                        account: account.clone(),
                        request_id: id.clone(),
                        hold_id: hold.clone(),
                        kind: "release_unfinished".into(),
                        amount_nanos: (),
                        reference: reference.clone(),
                    }
                };
                return pending(ops, &payload);
            }
            (intent, Target::Order(a), [reference, id]) if id == a.id() => {
                let expected = match a.request() {
                    Funding::Credit { credit_id, .. } => credit_id,
                    Funding::Release { reference, .. } | Funding::Settlement { reference, .. } => {
                        reference
                    }
                };
                if reference != expected {
                    return Err(Fault::Invalid);
                }
                let decision = review_intent(intent)?;
                ops.decide(a, decision)?;
                let done = if decision == Decision::Reject {
                    "已驳回"
                } else {
                    "已入账或完成释放"
                };
                return Ok(format!("审批 #{id} {done}"));
            }
            _ => return Err(Fault::Invalid),
        }
        Ok("已提交，回执核验通过".into())
    }
}

fn review_intent(intent: Intent) -> Result<Decision, Fault> {
    Ok(match intent {
        Intent::Confirm => Decision::Confirm,
        Intent::Reject => Decision::Reject,
        Intent::Recover => Decision::Recover,
        Intent::Toggle
        | Intent::Credit
        | Intent::Limits
        | Intent::Disable
        | Intent::Revoke
        | Intent::Listing
        | Intent::ApproveRate
        | Intent::RejectRate
        | Intent::Grant
        | Intent::Hold => return Err(Fault::Invalid),
    })
}

fn pending<T: Transport>(ops: &mut Ops<T>, request: &Funding) -> Result<String, Fault> {
    let id = ops.submit(request)?;
    Ok(format!("已申请 #{id}，请由另一人按 9 复核"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_limit_and_boundary() {
        assert_eq!(amount("9223372036.854775807"), Ok(i64::MAX.unsigned_abs()));
        assert_eq!(amount("0.000000001"), Ok(1));
        for bad in [
            "1.",
            "-.1",
            "9223372036.854775808",
            "1.0000000001",
            "1e5",
            "-1",
        ] {
            assert!(amount(bad).is_err());
        }
        assert!(limits("-", "-").unwrap().is_none());
        assert!(matches!(limits("daily", "0"), Ok(Some((Period::Daily, 0)))));
        assert!(limits("-", "0").is_err());
        assert!(profile("owner").is_err());
    }
    #[test]
    fn no_automatic_write_or_credential_echo() {
        let mut form = Form::start(&Target::Customer("a".into(), true, true), 'c').unwrap();
        for c in "receipt-abcdef".chars() {
            assert!(!form.edit(Input::Key(Key::Char(c))));
        }
        assert!(form.visible().all(|(label, _)| !label.contains("receipt")));
        assert!(!form.edit(Input::Tab));
        for _ in 0..21 {
            form.edit(Input::Key(Key::Char('1')));
        }
        assert!(form.invalid());
    }
    #[test]
    fn embedded_space_never_concatenates_digits() {
        let mut form = Form::start(&Target::Customer("a".into(), true, true), 'c').unwrap();
        form.edit(Input::Tab);
        for c in "1 25".chars() {
            form.edit(Input::Key(Key::Char(c)));
        }
        assert!(form.invalid());
    }
    #[test]
    fn no_action_for_an_unavailable_target() {
        assert!(Form::start(&Target::ReadOnly, 's').is_none());
        assert!(Form::start(&Target::Customer("a".into(), true, false), 'c').is_none());
        assert!(
            Form::start(&Target::Key("a".into(), "b".into(), "disabled".into()), 'l').is_none()
        );
    }
}
