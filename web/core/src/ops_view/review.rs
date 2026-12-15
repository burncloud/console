use super::{Page, Panel, Pending};
use serde::Deserialize;
use serde_json::json;

pub(super) enum Movement {
    Credit(String),
    Settle { request: String, amount: String },
    Release { request: String },
}

impl Movement {
    fn details(&self) -> String {
        match self {
            Self::Credit(amount) => format!("充值 USD {amount}"),
            Self::Settle { amount, .. } => format!("按已确认金额补结 USD {amount}"),
            Self::Release { .. } => "整笔释放，不计费".into(),
        }
    }

    fn request_line(&self) -> String {
        match self {
            Self::Credit(_) => String::new(),
            Self::Settle { request, .. } | Self::Release { request } => {
                format!("请求号  {request}")
            }
        }
    }
}

pub(super) struct Approval {
    pub id: String,
    pub requester: String,
    pub account: String,
    pub movement: Movement,
    pub reviewer: Option<String>,
    pub reference: String,
    pub created_at: u64,
}

#[derive(Clone, Copy)]
pub(super) enum Decision {
    Confirm,
    Reject,
    Recover,
}

impl Decision {
    fn path(self) -> &'static str {
        match self {
            Self::Confirm => "/ops/v1/approvals/confirm",
            Self::Reject => "/ops/v1/approvals/reject",
            Self::Recover => "/ops/v1/approvals/recover",
        }
    }

    fn title(self, movement: &Movement) -> &'static str {
        match self {
            Self::Confirm => match movement {
                Movement::Credit(_) => "确认入账",
                Movement::Settle { .. } => "确认补结",
                Movement::Release { .. } => "确认释放",
            },
            Self::Reject => "驳回申请",
            Self::Recover => "按原单恢复",
        }
    }
}

pub(super) struct Sent {
    id: Option<String>,
    expected: &'static str,
    message: &'static str,
}

impl Sent {
    fn new(decision: Decision, id: String, movement: &Movement) -> Self {
        let (expected, message) = match decision {
            Decision::Confirm => (
                "applied",
                match movement {
                    Movement::Credit(_) => "已入账，按 R 核对审批记录",
                    Movement::Settle { .. } => "已补结，按 R 核对审批记录",
                    Movement::Release { .. } => "已释放，按 R 核对审批记录",
                },
            ),
            Decision::Reject => ("rejected", "已驳回，按 R 核对审批记录"),
            Decision::Recover => ("applied", "原单已核实，按 R 核对审批记录"),
        };
        Self {
            id: Some(id),
            expected,
            message,
        }
    }

    pub fn receipt(&self, body: &str, submitted: &mut Option<String>) -> &'static str {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Receipt {
            id: String,
            status: String,
        }
        let Ok(reply) = serde_json::from_str::<Receipt>(body) else {
            return super::CHECK_ORDER;
        };
        if reply.status != self.expected {
            return super::CHECK_ORDER;
        }
        if let Some(id) = &self.id {
            if reply.id != *id {
                return super::CHECK_ORDER;
            }
        } else if !reply.id.starts_with('0')
            && reply.id.bytes().all(|c| c.is_ascii_digit())
            && reply.id.parse::<i64>().is_ok()
        {
            *submitted = Some(reply.id);
        } else {
            return super::CHECK_ORDER;
        }
        self.message
    }
}

pub(super) struct Proposal {
    pub account: String,
    pub request: String,
    pub hold: String,
    pub held: String,
    pub confirmed: String,
    pub amount: Option<String>,
    pub created_at: u64,
}

enum Target {
    Existing(Approval, Decision),
    New(Proposal),
}

pub(super) struct Review {
    target: Target,
    reference: String,
    id: String,
    editing_id: bool,
    failed: bool,
}

pub(super) fn independent(reference: &str, request: &str, hold: &str) -> bool {
    !reference.eq_ignore_ascii_case(request)
        && !reference.eq_ignore_ascii_case(hold)
        && !reference.to_ascii_lowercase().starts_with("sk-")
}

pub(super) fn valid_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || b".-_:/".contains(&c)
}

impl Review {
    fn new(target: Target) -> Self {
        Self {
            target,
            reference: String::new(),
            id: String::new(),
            editing_id: false,
            failed: false,
        }
    }

    pub fn lines(&self, actor: &str) -> Vec<String> {
        let focus = |id| if self.editing_id == id { ">" } else { " " };
        let (mut lines, title, field) = match &self.target {
            Target::Existing(o, decision) => {
                let title = decision.title(&o.movement);
                let lines = vec![
                    format!("运营 / 资金复核  #{}", o.id),
                    format!("{title}   {}", o.movement.details()),
                    o.movement.request_line(),
                    format!("客户    {}", o.account),
                    format!("申请人  {}", o.requester),
                    format!("复核人  {actor}"),
                    format!("申请时间  {} ms", o.created_at),
                    o.reviewer
                        .as_ref()
                        .map_or_else(String::new, |who| format!("原复核人  {who}")),
                    if o.reviewer.is_some() {
                        "恢复会核查原账本，未入账时可能执行原单。"
                    } else {
                        ""
                    }
                    .into(),
                ];
                (lines, title, format!("审批单号    {}", self.id))
            }
            Target::New(p) => {
                let lines = vec![
                    "运营 / 异常单申请".into(),
                    if p.amount.is_some() {
                        format!("按已确认金额补结 USD {}", p.confirmed)
                    } else {
                        "整笔释放，不计费".into()
                    },
                    format!("请求号  {}", p.request),
                    format!("客户    {}", p.account),
                    format!("冻结    USD {}", p.held),
                    format!("申请人  {actor}"),
                    format!("异常时间  {} ms", p.created_at),
                    "仅发起申请，须由另一账号审批。".into(),
                ];
                (
                    lines,
                    "发起申请",
                    format!("原请求号    [{} 字符]", self.id.len()),
                )
            }
        };
        lines.extend([
            "请用独立凭据核对客户、金额和申请人。".into(),
            format!(
                "{} 原凭据编号  [{} 字符]",
                focus(false),
                self.reference.len()
            ),
            format!("{} {field}", focus(true)),
            "Tab 切换输入框  Esc 取消  禁止粘贴".into(),
            format!("在第二栏按 Enter 提交“{title}”"),
            if self.failed {
                "输入不匹配或超限，已清空，请重新核对。"
            } else {
                ""
            }
            .into(),
        ]);
        lines
    }

    fn submission(&self, csrf: &str) -> Option<(Sent, &'static str, String)> {
        if !self.editing_id || self.reference.is_empty() || self.reference.contains(csrf) {
            return None;
        }
        match &self.target {
            Target::Existing(order, decision)
                if self.reference == order.reference && self.id == order.id =>
            {
                Some((
                    Sent::new(*decision, order.id.clone(), &order.movement),
                    decision.path(),
                    json!({"id": order.id}).to_string(),
                ))
            }
            Target::New(p)
                if self.id == p.request && independent(&self.reference, &p.request, &p.hold) =>
            {
                let (action, kind) = if p.amount.is_some() {
                    ("holds/settle", "settle_unfinished")
                } else {
                    ("holds/release", "release_unfinished")
                };
                let payload = json!({"action":action,"kind":kind,"account":p.account,
                    "reference":self.reference,"hold_id":p.hold,"request_id":p.request,"amount_nanos":p.amount});
                Some((
                    Sent {
                        id: None,
                        expected: "pending",
                        message: "请由其他获授权人员复核",
                    },
                    "/ops/v1/approvals/request",
                    payload.to_string(),
                ))
            }
            Target::Existing(..) | Target::New(_) => None,
        }
    }

    fn reset(&mut self) {
        self.reference.clear();
        self.id.clear();
        self.editing_id = false;
        self.failed = true;
    }
}

impl Panel {
    pub(super) fn start_review(&mut self, decision: Decision) {
        let Some(slot) = self.report.approvals.get_mut(self.scroll) else {
            return;
        };
        let Some(order) = slot.as_ref() else {
            self.status = "此申请不可在当前页面复核";
            return;
        };
        if self.actor.is_empty() || self.actor == order.requester {
            self.status = "不可复核本人申请，请由其他获授权人员复核";
            return;
        }
        if order.reviewer.is_some() != matches!(decision, Decision::Recover) {
            self.status = "待核对单只可按 U 核实，待审批单只可确认或驳回";
            return;
        }
        if order.movement.request_line().contains(&self.csrf) {
            self.status = super::BAD_REPLY;
            return;
        }
        let Some(order) = slot.take() else {
            return;
        };
        self.review = Some(Review::new(Target::Existing(order, decision)));
    }

    pub(super) fn start_proposal(&mut self) {
        let Some(slot) = self.report.proposals.get_mut(self.scroll / 2) else {
            return;
        };
        let Some(proposal) = slot.take() else {
            self.status = "此异常单只读，请另行核查";
            return;
        };
        if self.actor.is_empty()
            || proposal.request.contains(&self.csrf)
            || proposal.hold.contains(&self.csrf)
        {
            self.status = super::BAD_REPLY;
            return;
        }
        self.review = Some(Review::new(Target::New(proposal)));
    }

    pub(super) fn review_key(&mut self, key: &str) {
        let Some(review) = &mut self.review else {
            return;
        };
        let existing = matches!(review.target, Target::Existing(..));
        let (input, limit) = if review.editing_id {
            (&mut review.id, if existing { 19 } else { 64 })
        } else {
            (&mut review.reference, 96)
        };
        match key {
            "Escape" => {
                self.review = None;
                self.report = Page::default();
                self.status = "复核已取消，按 R 刷新";
            }
            "Backspace" => {
                input.pop();
            }
            "Tab" => review.editing_id = !review.editing_id,
            "Enter" => {
                let Some((sent, path, payload)) = review.submission(&self.csrf) else {
                    review.reset();
                    return;
                };
                self.review = None;
                self.report = Page::default();
                self.send(
                    Pending::Decide(sent),
                    "POST",
                    path.into(),
                    self.csrf.clone(),
                    Some(payload),
                );
            }
            _ if key.len() == 1 => {
                let c = key.as_bytes()[0];
                if input.len() < limit
                    && valid_char(c)
                    && (!review.editing_id || !existing || c.is_ascii_digit())
                {
                    input.push(char::from(c));
                    review.failed = false;
                } else {
                    review.reset();
                }
            }
            _ if key.chars().count() == 1 => review.reset(),
            _ => {}
        }
    }
}
