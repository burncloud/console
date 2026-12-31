//! Website presentation data only. Model identifiers are passed through unchanged.
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy)]
pub struct Region {
    pub code: &'static str,
    pub tag: &'static str,
    pub name: &'static str,
    pub country: &'static str,
    pub city: &'static str,
    pub position: &'static str,
    pub w: &'static Words,
}
include!(concat!(env!("OUT_DIR"), "/translations.rs"));
impl Region {
    pub fn href(self, slug: &str) -> String {
        self.with_query(slug, "")
    }
    pub fn with_query(self, slug: &str, query: &str) -> String {
        self.destination(slug, query, crate::ui::amber())
    }
    fn destination(self, slug: &str, query: &str, amber: bool) -> String {
        let prefix = if self.code == "en" {
            String::from("/")
        } else {
            format!("/{}/", self.code)
        };
        let clean = slug.trim_matches('/');
        let mut url = if clean.is_empty() {
            prefix
        } else {
            format!("{prefix}{clean}/")
        };
        if !query.is_empty() {
            url.push('?');
            url.push_str(query);
        }
        if amber {
            url.push_str(if query.is_empty() {
                "?theme=amber"
            } else {
                "&theme=amber"
            });
        }
        url
    }
    pub fn direction(self) -> &'static str {
        if matches!(self.code, "ar" | "fa") {
            "rtl"
        } else {
            "ltr"
        }
    }
    pub fn origin(self) -> String {
        format!("{} · {} · {}", self.w.origin, self.city, self.country)
    }
    pub fn plan(self, n: usize) -> &'static str {
        [self.w.cost, self.w.stable, self.w.quality][n % 3]
    }
    pub fn tag_name(self, n: usize) -> &'static str {
        [
            self.w.all,
            self.w.general,
            self.w.reason,
            self.w.code,
            self.w.fast,
            self.w.saved,
        ][n]
    }
    pub fn description(self, n: usize) -> &'static str {
        let l = self.w;
        [
            l.flash, l.pro, l.sonnet, l.gpt, l.gemini, l.qwen, l.glm, l.kimi, l.step, l.opus,
        ][n]
    }
    pub fn policies(self) -> [(&'static str, &'static str, &'static str); 3] {
        let w = self.w;
        [
            ("terms", w.terms, w.terms_text),
            ("privacy", w.privacy, w.privacy_text),
            ("contact", w.contact, w.payment_text),
        ]
    }
    pub fn topics(self) -> [(&'static str, &'static str); 5] {
        let l = self.w;
        [
            ("docs", l.quick),
            ("docs/auth", l.auth),
            ("docs/models", l.list),
            ("docs/chat", l.chat),
            ("docs/errors", l.errors),
        ]
    }
    pub fn sections(self) -> [(&'static str, &'static str); 6] {
        let l = self.w;
        [
            ("console", l.overview),
            ("console/play", l.play),
            ("console/usage", l.usage),
            ("console/keys", l.keys),
            ("console/profile", l.settings),
            ("console/nodes", crate::deployment::name(self)),
        ]
    }
    pub fn navigation(self) -> [(&'static str, &'static str); 4] {
        let l = self.w;
        [
            ("", l.home),
            ("models", l.models),
            ("pricing", l.pricing),
            ("docs", l.docs),
        ]
    }
}
pub const PUBLIC_ORIGIN: &str = "https://www.burncloud.com";
pub const PLANS: [&str; 3] = ["cheapest", "stable", "quality"];
#[derive(Clone, Copy)]
pub struct Model {
    pub name: &'static str,
    pub id: &'static str,
    pub provider: &'static str,
    pub category: usize,
    pub input: u64,
    pub output: u64,
    pub art: &'static str,
}
impl Model {
    pub fn fee(self, input: u64, output: u64) -> u64 {
        input
            .saturating_mul(self.input)
            .saturating_add(output.saturating_mul(self.output))
    }
    pub fn slug(self) -> String {
        format!("models/{}", self.id)
    }
}
pub const MODELS: [Model; 10] = [
    Model {
        name: "DeepSeek V4 Flash",
        id: "deepseek-v4-flash",
        provider: "DeepSeek",
        category: 4,
        input: 140,
        output: 280,
        art: "wave",
    },
    Model {
        name: "DeepSeek V4 Pro",
        id: "deepseek-v4-pro",
        provider: "DeepSeek",
        category: 2,
        input: 435,
        output: 870,
        art: "wave",
    },
    Model {
        name: "Claude Sonnet 4.6",
        id: "claude-sonnet-4.6",
        provider: "Anthropic",
        category: 3,
        input: 3000,
        output: 15000,
        art: "star",
    },
    Model {
        name: "GPT-5.4",
        id: "gpt-5.4",
        provider: "OpenAI",
        category: 1,
        input: 2500,
        output: 15000,
        art: "knot",
    },
    Model {
        name: "Gemini 3.1 Pro",
        id: "gemini-3-1-pro",
        provider: "Google",
        category: 2,
        input: 2000,
        output: 12000,
        art: "spark",
    },
    Model {
        name: "Qwen 3.5",
        id: "qwen-3.5",
        provider: "Qwen",
        category: 1,
        input: 380,
        output: 1520,
        art: "cube",
    },
    Model {
        name: "GLM-5.1",
        id: "glm-5.1",
        provider: "Zhipu",
        category: 3,
        input: 450,
        output: 1800,
        art: "ribbon",
    },
    Model {
        name: "Kimi K2.6",
        id: "kimi-k2.6",
        provider: "Moonshot AI",
        category: 1,
        input: 500,
        output: 2000,
        art: "moon",
    },
    Model {
        name: "Step 3.5 Flash",
        id: "step-3.5-flash",
        provider: "StepFun",
        category: 4,
        input: 100,
        output: 400,
        art: "step",
    },
    Model {
        name: "Claude Opus 4.7",
        id: "claude-opus-4-7",
        provider: "Anthropic",
        category: 2,
        input: 5000,
        output: 25000,
        art: "star",
    },
];
pub fn model_page(p: &str) -> Option<usize> {
    p.strip_prefix("models/")
        .and_then(|s| MODELS.iter().position(|m| m.id == s))
}
pub fn dollars(nanos: u64) -> String {
    let mut frac = format!("{:09}", nanos % 1_000_000_000);
    while frac.ends_with('0') && frac.len() > 2 {
        frac.pop();
    }
    format!("${}.{frac}", nanos / 1_000_000_000)
}
pub fn unit(rate: u64) -> String {
    dollars(rate * 1_000_000)
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Call {
    pub day: String,
    pub model: usize,
    pub x: u64,
    pub y: u64,
    pub plan: usize,
}
impl Call {
    pub fn amount(&self) -> u64 {
        MODELS[self.model].fee(self.x, self.y)
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Key {
    pub name: String,
    pub value: String,
}
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub model: usize,
    pub plan: Option<usize>,
    pub stars: [bool; 10],
    pub logs: Vec<Call>,
    pub keys: Vec<Key>,
}
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub active: String,
    pub accounts: std::collections::BTreeMap<String, Account>,
}
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Popup {
    #[default]
    None,
    Locale,
    Picker,
    Menu,
    Help,
    Gpu,
    Receipt,
    NewKey,
    Clear,
    Revoke(usize),
    ManualCopy,
}
#[derive(Clone, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent presentation switches for palette, contrast, preview result and validation"
)]
pub struct State {
    pub market: crate::market::Market,
    pub cached: String,
    pub db: Store,
    pub account: Account,
    pub modal: Popup,
    pub term: String,
    pub filter: usize,
    pub counts: [String; 2],
    pub language: usize,
    pub command: String,
    pub status: String,
    pub copy: String,
    pub email: String,
    pub pin: String,
    pub otp: Option<(String, String, u64)>,
    pub auth_error: bool,
    pub exercise: usize,
    pub played: bool,
    pub gpu: [String; 2],
    pub day: String,
    pub by_model: String,
    pub key_name: String,
    pub classic: bool,
    pub light: bool,
    pub green: bool,
    pub receipt: Call,
    pub start_swipe: Option<f64>,
}
impl State {
    pub fn plan(&self) -> usize {
        self.account.plan.unwrap_or(1) % 3
    }
    pub fn model(&self) -> Model {
        MODELS[self.account.model]
    }
    pub fn open(&mut self, modal: Popup) {
        self.modal = modal;
        self.status.clear();
    }
    pub fn command(&mut self) {
        let id = if cfg!(feature = "preview") {
            self.model().id
        } else {
            self.market.current().map_or("", |m| &m.id)
        };
        self.command = if id.is_empty() {
            String::new()
        } else {
            format!("route {id}")
        };
    }
    pub fn model_choice(&mut self, i: usize) {
        self.account.model = i % MODELS.len();
        self.played = false;
        self.open(Popup::None);
        self.command();
        self.save();
    }
    pub fn choose_plan(&mut self, i: usize) {
        self.account.plan = Some(i % 3);
        self.command();
        self.save();
    }
    pub fn save(&mut self) {
        self.db
            .accounts
            .insert(self.db.active.clone(), self.account.clone());
        if !cfg!(feature = "preview") {
            return;
        }
        if let Ok(json) = serde_json::to_string(&self.db) {
            super::ui::bridge("store", &json);
        }
    }
    pub fn simulate(&mut self, x: u64, y: u64) {
        let call = Call {
            day: super::ui::bridge("day", "0"),
            model: self.account.model,
            x,
            y,
            plan: self.plan(),
        };
        self.receipt = call.clone();
        self.account.logs.insert(0, call);
        self.account.logs.truncate(500);
        self.save();
        self.played = true;
    }
    pub fn theme(&mut self, mode: &str) {
        if self.classic {
            self.green = match mode {
                "green" => true,
                "amber" => false,
                _ => !self.green,
            };
        } else {
            self.light = !self.light;
        }
        super::ui::palette(self);
    }
    pub fn recollect(&mut self) {
        self.account = self
            .db
            .accounts
            .get(&self.db.active)
            .cloned()
            .unwrap_or_default();
        self.account.model %= MODELS.len();
        self.account.logs.retain(|c| {
            c.model < MODELS.len() && c.plan < 3 && c.x <= 1_000_000_000 && c.y <= 1_000_000_000
        });
        self.account.logs.truncate(500);
        self.command();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routes_and_models() {
        assert_eq!(REGIONS.len(), 18);
        assert_eq!(REGIONS[0].href("register"), "/register/");
        assert_eq!(REGIONS[1].href("register"), "/zh-cn/register/");
        assert_eq!(REGIONS[0].city, "San Francisco");
        for r in &REGIONS[1..=2] {
            assert_eq!(r.city, "北京");
        }
        for (i, m) in MODELS.iter().enumerate() {
            assert_eq!(model_page(&m.slug()), Some(i));
        }
        for region in REGIONS {
            assert!(region.w.slogan.trim().chars().count() > 2);
            assert!(region.href("docs/models").ends_with("/docs/models/"));
        }
    }
    #[test]
    fn exact_estimates() {
        assert_eq!(dollars(MODELS[0].fee(1_000_000, 250_000)), "$0.21");
        assert_eq!(dollars(MODELS[0].fee(1, 0)), "$0.00000014");
        assert_eq!(unit(435), "$0.435");
    }
    #[test]
    fn saved_account_isolation() {
        let mut state = State::default();
        state.model_choice(3);
        state.choose_plan(2);
        state.db.active = "demo".into();
        state.recollect();
        assert_eq!(state.account.model, 0);
        state.db.active.clear();
        state.recollect();
        assert_eq!(state.account.model, 3);
        assert_eq!(state.plan(), 2);
    }
}

#[cfg(test)]
mod route_tests {
    use super::REGIONS;
    #[test]
    fn theme_is_a_route_option_only() {
        for r in REGIONS {
            let public = r.href("models");
            assert!(!public.contains('?'));
            assert_eq!(
                r.destination("models", "", true),
                format!("{public}?theme=amber")
            );
            let play = r.href("console/play");
            assert_eq!(
                r.destination("console/play", "model=a%2Fb", true),
                format!("{play}?model=a%2Fb&theme=amber")
            );
            assert_eq!(
                r.destination("console/play", "model=a", false),
                format!("{play}?model=a")
            );
        }
    }
}
