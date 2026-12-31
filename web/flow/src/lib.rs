//! Keyboard, navigation and request sequencing for the Ratzilla customer console.
#![forbid(unsafe_code)]
use crate::client::{Action, Client, Fault, Preference, Request};
use crate::{
    app::{Effect, Page, State},
    i18n::Lang,
    keymap::Key,
    time::{UnixMillis, UsageWindow, UtcOffset},
};
use std::collections::VecDeque;

/// User action from a key or a target in the current scene.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// A mapped navigation or character key.
    Key(Key),
    /// Submit or acknowledge a dialog.
    Enter,
    /// Switch the active credential field.
    Tab,
    /// Remove the last input character.
    Backspace,
    /// Toggle sign-in and registration.
    Register,
    /// Change interface language without modifying an input.
    Language,
    /// Focus the username.
    Username,
    /// Focus the password.
    Password,
    /// Select a zero-based item in the loaded page.
    Row(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Notice {
    Ready,
    Credentials,
    Expired,
    Rejected,
    RateLimited,
    Offline,
    LogoutUnconfirmed,
    CheckKeyList,
    InactiveKey,
    ClipboardDenied,
    Copied,
    CheckPreference,
    Saved,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Section {
    #[default]
    Account,
    Models,
    Routing,
}

const POLICIES: [Preference; 3] = [
    Preference::Cheapest,
    Preference::Stable,
    Preference::Quality,
];

#[derive(Default)]
enum Modal {
    #[default]
    None,
    Create,
    Secret(String),
    Entry(usize),
    Routing(Preference),
    Revoke {
        disable: bool,
        key_id: String,
        prefix: String,
        typed: String,
    },
}

/// Browser wall clock and the current offset from UTC.
#[derive(Clone, Copy)]
pub struct Clock {
    /// Current Unix milliseconds.
    pub now: UnixMillis,
    /// Fixed offset shared by the current queries.
    pub offset: UtcOffset,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Restore,
    SignIn,
    SignOut,
    Issue,
    Revoke,
    Update,
    Read,
    Page,
}

#[derive(Default)]
struct Login {
    username: String,
    password: String,
    password_focus: bool,
    register: bool,
    invalid: bool,
}

/// The controller never logs or persists credentials or responses.
pub struct Controller {
    terminal: bool,
    api: Client,
    nav: State,
    section: Section,
    login: Login,
    modal: Modal,
    notice: Notice,
    clock: Clock,
    pending: Option<(u64, Step)>,
    queue: VecDeque<Action>,
    refreshed: u64,
    hold_ledger: bool,
    last_interaction: u64,
    secret_since: u64,
    background: bool,
}

impl Controller {
    /// Start unauthenticated with one session lookup queued.
    #[must_use]
    pub fn new(lang: Lang, clock: Clock) -> Self {
        Self {
            terminal: false,
            api: Client::default(),
            nav: State::new(lang),
            section: Section::Account,
            login: Login::default(),
            modal: Modal::None,
            notice: Notice::Ready,
            clock,
            pending: None,
            queue: VecDeque::from([Action::Session]),
            refreshed: 0,
            hold_ledger: false,
            last_interaction: clock.now.0,
            secret_since: 0,
            background: false,
        }
    }

    /// Use terminal-specific labels without exposing a browser clipboard action.
    #[must_use]
    pub fn terminal(lang: Lang, clock: Clock) -> Self {
        Self {
            terminal: true,
            ..Self::new(lang, clock)
        }
    }

    /// Refresh browser time before input, timers and replies.
    pub fn set_clock(&mut self, clock: Clock) {
        self.clock = clock;
    }

    /// Mark the current automatic GET so the server does not renew idle time.
    #[must_use]
    pub fn background(&self) -> bool {
        self.background
    }

    /// Discard any one-time secret and unfinished password on losing visibility.
    pub fn hide_secret(&mut self) {
        if self.secret().is_some() {
            self.modal = Modal::None;
            self.notice = Notice::Ready;
            self.load();
            self.background = true;
        } else if self.terminal {
            self.modal = Modal::None;
        }
        self.login.password = String::new();
    }

    fn expire(&mut self) -> bool {
        let now = self.clock.now.0;
        if now < self.last_interaction || now - self.last_interaction >= 1_800_000 {
            self.last_interaction = now;
            self.login.password = String::new();
            if self.api.username().is_some() {
                self.cancel_read();
                self.reset();
                self.notice = Notice::Expired;
                self.queue.push_back(Action::Logout);
                return true;
            }
        }
        if self.secret().is_some() && now.saturating_sub(self.secret_since) >= 60_000 {
            self.hide_secret();
            return true;
        }
        false
    }

    /// Expire idle views and schedule eligible automatic balance reads.
    pub fn tick(&mut self) {
        if self.expire() {
            return;
        }
        let elapsed = self.clock.now.0.saturating_sub(self.refreshed);
        if elapsed >= 30_000
            && self.api.username().is_some()
            && self.section == Section::Account
            && self.nav.page() == Page::Balance
            && !self.nav.help_open()
            && matches!(self.modal, Modal::None)
            && !self.busy()
            && !self.api.has_prev()
        {
            self.load();
            self.background = true;
        }
    }

    fn load(&mut self) {
        self.background = false;
        let Clock { now, offset } = self.clock;
        self.refreshed = now.0;
        self.queue.clear();
        if self.section != Section::Account {
            self.queue.push_back(if self.section == Section::Models {
                Action::Prices
            } else {
                Action::Preference
            });
            return;
        }
        if self.nav.page() == Page::Keys {
            self.queue.push_back(Action::Keys(0));
            return;
        }
        self.queue.push_back(Action::Balance);
        for window in [
            UsageWindow::Today,
            UsageWindow::Last7Days,
            UsageWindow::Last30Days,
        ] {
            self.queue.push_back(Action::Usage {
                window,
                now,
                offset,
            });
        }
        self.queue.push_back(Action::Ledger {
            window: self.nav.window(),
            now,
            offset,
        });
    }

    fn reset(&mut self) {
        self.background = false;
        self.nav = State::new(self.nav.lang());
        self.section = Section::Account;
        self.login = Login::default();
        self.modal = Modal::None;
        self.hold_ledger = false;
        self.queue.clear();
    }

    /// Take at most one queued action. Only the browser transport gets request bodies.
    pub fn next_request(&mut self) -> Option<Request> {
        if self.pending.is_some() {
            return None;
        }
        let action = self.queue.pop_front()?;
        let step = match action {
            Action::Session => Step::Restore,
            Action::Login { .. } | Action::Register { .. } => Step::SignIn,
            Action::Logout => Step::SignOut,
            Action::Issue => Step::Issue,
            Action::Revoke { .. } | Action::Disable { .. } => Step::Revoke,
            Action::SetPreference(_) => Step::Update,
            Action::NextLedger | Action::PrevLedger | Action::Keys(_) => Step::Page,
            Action::Prices
            | Action::Preference
            | Action::Balance
            | Action::Usage { .. }
            | Action::FindRequest(_)
            | Action::Ledger { .. } => Step::Read,
        };
        match self.api.request(action) {
            Ok(request) => {
                self.pending = Some((request.id, step));
                Some(request)
            }
            Err(error) => {
                self.fail(step, Some(error));
                None
            }
        }
    }

    fn fail(&mut self, step: Step, fault: Option<Fault>) {
        self.queue.clear();
        if matches!(fault, Some(Fault::Unauthorized | Fault::Forbidden)) {
            if step == Step::SignIn {
                self.notice = Notice::Credentials;
                return;
            }
            self.reset();
            self.notice = if step == Step::Restore && fault == Some(Fault::Unauthorized) {
                Notice::Ready
            } else {
                Notice::Expired
            };
        } else {
            self.notice = match (step, fault) {
                (Step::SignOut, _) => Notice::LogoutUnconfirmed,
                (Step::Update, _) => Notice::CheckPreference,
                (_, Some(Fault::RateLimited)) => Notice::RateLimited,
                (Step::Issue | Step::Revoke, _) => Notice::CheckKeyList,
                (_, None) => Notice::Offline,
                (Step::SignIn, _) => Notice::Credentials,
                _ => Notice::Rejected,
            };
        }
    }

    /// A late issue response in a hidden tab must not reopen the one-time dialog.
    pub fn receive_in_tab(&mut self, id: u64, response: Option<(u16, &str)>, hidden: bool) {
        self.receive(id, response);
        if hidden {
            self.hide_secret();
        }
    }

    /// Stale results cannot modify a later page or resurrect a discarded session.
    pub fn receive(&mut self, id: u64, response: Option<(u16, &str)>) {
        if self.expire() {
            return;
        }
        let Some((current, step)) = self.pending else {
            return;
        };
        if id != current {
            return;
        }
        self.pending = None;
        let Some((status, body)) = response else {
            self.api.abort_for(id);
            self.fail(step, None);
            return;
        };
        if let Err(error) = self.api.receive_for(id, status, body) {
            self.fail(step, Some(error));
            return;
        }
        self.notice = Notice::Ready;
        match step {
            Step::Restore | Step::SignIn => {
                self.reset();
                if step == Step::SignIn {
                    self.queue.push_back(Action::Session);
                } else {
                    self.load();
                }
            }
            Step::SignOut => self.reset(),
            Step::Issue => {
                if let Some(secret) = self.api.take_plaintext() {
                    self.secret_since = self.clock.now.0;
                    self.modal = Modal::Secret(secret);
                }
            }
            Step::Page => {
                self.nav.press(Key::Home);
            }
            Step::Update => self.notice = Notice::Saved,
            Step::Revoke | Step::Read => {}
        }
        if self.queue.is_empty() && matches!(step, Step::Read | Step::Page) {
            self.hold_ledger = false;
        }
        self.nav.set_rows(self.visible_rows());
    }

    fn visible_rows(&self) -> usize {
        match self.section {
            Section::Models => return self.api.prices().len(),
            Section::Routing => {
                return if self.api.preference().is_some() {
                    POLICIES.len()
                } else {
                    0
                }
            }
            Section::Account => {}
        }
        match self.nav.page() {
            Page::Balance if self.hold_ledger => 0,
            Page::Balance => self.api.ledger().len(),
            Page::Keys => self.api.keys().len(),
        }
    }

    /// Whether the current operation still owns the input state.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.pending.is_some() || !self.queue.is_empty()
    }

    /// In-flight ID used to cancel stale browser fetches.
    #[must_use]
    pub fn request_id(&self) -> Option<u64> {
        self.pending.map(|(id, _)| id)
    }

    /// Borrow a newly issued key only while its one-time dialog is open.
    #[must_use]
    pub fn secret(&self) -> Option<&str> {
        if let Modal::Secret(secret) = &self.modal {
            Some(secret)
        } else {
            None
        }
    }

    /// Record clipboard completion without retaining a copy.
    pub fn copied(&mut self, success: bool) {
        if self.secret().is_some() {
            self.notice = if success {
                Notice::Copied
            } else {
                Notice::ClipboardDenied
            };
        }
    }

    /// Insert bounded printable ASCII in the active login field.
    pub fn paste(&mut self, text: &str) {
        if self.expire() {
            return;
        }
        self.last_interaction = self.clock.now.0;
        if self.api.username().is_some() || self.busy() {
            return;
        }
        let (input, max) = if self.login.password_focus {
            (&mut self.login.password, 256)
        } else {
            (&mut self.login.username, 96)
        };
        if text.bytes().all(|b| (32..=126).contains(&b)) && text.len() <= max - input.len() {
            input.push_str(text);
        } else {
            self.notice = Notice::Rejected;
            self.login.invalid = self.terminal;
        }
    }

    fn login_input(&mut self, input: Input) {
        if self.login.invalid && input != Input::Key(Key::Esc) {
            self.notice = Notice::Rejected;
            return;
        }
        match input {
            Input::Key(Key::Char(c)) => self.paste(&c.to_string()),
            Input::Key(Key::Esc) => {
                self.login = Login::default();
                self.notice = Notice::Ready;
            }
            Input::Backspace => {
                if self.login.password_focus {
                    self.login.password.pop();
                } else {
                    self.login.username.pop();
                }
            }
            Input::Tab => self.login.password_focus = !self.login.password_focus,
            Input::Username => self.login.password_focus = false,
            Input::Password => self.login.password_focus = true,
            Input::Register => {
                self.login.register = !self.login.register;
                self.login.password = String::new();
            }
            Input::Enter => {
                let username = self.login.username.clone();
                let password = std::mem::take(&mut self.login.password);
                self.queue.push_back(if self.login.register {
                    Action::Register { username, password }
                } else {
                    Action::Login { username, password }
                });
            }
            Input::Row(_) | Input::Language | Input::Key(_) => {}
        }
    }

    fn modal_input(&mut self, input: Input) {
        match (&mut self.modal, input) {
            (Modal::Secret(_), Input::Enter) => {
                self.modal = Modal::None;
                self.notice = Notice::Ready;
                self.load();
            }
            (Modal::Secret(_), _) => {}
            (_, Input::Key(Key::Esc)) | (Modal::Entry(_), Input::Enter) => self.modal = Modal::None,
            (Modal::Routing(pref), Input::Enter) => {
                self.queue.push_back(Action::SetPreference(*pref));
                self.modal = Modal::None;
            }
            (Modal::Create, Input::Enter) => {
                self.modal = Modal::None;
                self.queue.push_back(Action::Issue);
            }
            (Modal::Revoke { typed, .. }, Input::Key(Key::Char(c)))
                if typed.len() < 8 && c.is_ascii_hexdigit() =>
            {
                typed.push(c);
            }
            (Modal::Revoke { typed, .. }, Input::Backspace) => {
                typed.pop();
            }
            (
                Modal::Revoke {
                    disable,
                    key_id,
                    prefix,
                    typed,
                },
                Input::Enter,
            ) if typed == prefix => {
                self.queue.push_back(if *disable {
                    Action::Disable {
                        key_id: key_id.clone(),
                        prefix: prefix.clone(),
                    }
                } else {
                    Action::Revoke {
                        key_id: key_id.clone(),
                        prefix: prefix.clone(),
                    }
                });
                self.modal = Modal::None;
            }
            _ => {}
        }
    }

    fn page(&mut self, key: Key) -> bool {
        if (key == Key::PageDown && self.nav.selected().saturating_add(1) >= self.nav.rows())
            || (key == Key::PageUp && self.nav.selected() == 0)
        {
            let page = self.api.key_page();
            let action = match (self.nav.page(), key) {
                (Page::Balance, Key::PageDown) if self.api.has_next() => Action::NextLedger,
                (Page::Balance, Key::PageUp) if self.api.has_prev() => Action::PrevLedger,
                (Page::Keys, Key::PageDown) if self.api.more_keys() => {
                    Action::Keys(page.saturating_add(1))
                }
                (Page::Keys, Key::PageUp) if page > 0 => Action::Keys(page - 1),
                _ => return false,
            };
            self.queue.push_back(action);
            return true;
        }
        false
    }

    fn cancel_read(&mut self) {
        if let Some((id, _)) = self.pending.take() {
            self.api.abort_for(id);
        }
        self.queue.clear();
    }

    fn switch(&mut self, c: char) {
        self.section = match c {
            '3' => Section::Models,
            '4' => Section::Routing,
            _ => Section::Account,
        };
        if self.section == Section::Account {
            self.nav.press(Key::Char(c));
        }
        self.nav.set_rows(0);
        self.notice = Notice::Ready;
        self.hold_ledger = false;
        self.load();
    }

    fn additional_input(&mut self, input: Input) -> bool {
        if self.nav.help_open() {
            return false;
        }
        if let Input::Key(Key::Char(c @ ('1'..='4'))) = input {
            if c >= '3' || self.section != Section::Account {
                self.switch(c);
                return true;
            }
        }
        if self.section == Section::Account {
            return false;
        }
        match input {
            Input::Enter if self.section == Section::Routing => {
                if let (Some(current), Some(next)) =
                    (self.api.preference(), POLICIES.get(self.nav.selected()))
                {
                    if current != *next {
                        self.modal = Modal::Routing(*next);
                    }
                }
                true
            }
            Input::Key(Key::Char('d' | 'n' | 'x' | 'b')) => true,
            Input::Key(_)
            | Input::Enter
            | Input::Tab
            | Input::Backspace
            | Input::Register
            | Input::Language
            | Input::Username
            | Input::Password
            | Input::Row(_) => false,
        }
    }

    fn key_change(&mut self, disable: bool) {
        if let Some(k) = self
            .api
            .keys()
            .get(self.nav.selected())
            .filter(|k| k.status == "active")
        {
            self.modal = Modal::Revoke {
                disable,
                key_id: k.key_id.clone(),
                prefix: k.prefix.clone(),
                typed: String::new(),
            };
        } else if !self.api.keys().is_empty() {
            self.notice = Notice::InactiveKey;
        }
    }

    /// Process one user gesture and queue any resulting request.
    pub fn press(&mut self, input: Input) {
        if self.expire() {
            return;
        }
        self.last_interaction = self.clock.now.0;
        if !self.busy() {
            self.background = false;
        }
        if input == Input::Language {
            self.nav.press(Key::Char('L'));
            return;
        }
        if self.busy() {
            if matches!(self.pending, Some((_, Step::Read | Step::Page)))
                && matches!(input, Input::Key(Key::Char('1'..='4' | 'q')))
                && !(self.section == Section::Account
                    && matches!(
                        (input, self.nav.page()),
                        (Input::Key(Key::Char('1')), Page::Balance)
                            | (Input::Key(Key::Char('2')), Page::Keys)
                    ))
                && !self.nav.help_open()
            {
                self.cancel_read();
            } else {
                return;
            }
        }
        if self.api.username().is_none() {
            self.login_input(input);
            return;
        }
        if !matches!(self.modal, Modal::None) {
            self.modal_input(input);
            return;
        }
        if self.additional_input(input) {
            return;
        }
        if self.section == Section::Account
            && self.nav.page() == Page::Balance
            && !self.nav.help_open()
            && input == Input::Enter
            && self.nav.selected() < self.visible_rows()
        {
            self.modal = Modal::Entry(self.nav.selected());
            return;
        }
        if let Input::Row(row) = input {
            if !self.nav.help_open() && row < self.nav.rows() {
                self.nav.press(Key::Home);
                for _ in 0..row {
                    self.nav.press(Key::Down);
                }
            }
            return;
        }
        let Input::Key(key) = input else { return };
        let old = self.nav.page();
        if !self.nav.help_open() && self.section == Section::Account {
            if self.page(key) {
                return;
            }
            if old == Page::Keys {
                if key == Key::Char('n') {
                    self.modal = Modal::Create;
                }
                if matches!(key, Key::Char('x' | 'b')) {
                    self.key_change(key == Key::Char('b'));
                }
            }
        }
        match self.nav.press(key) {
            Some(Effect::SignOut) => {
                self.reset();
                self.queue.push_back(Action::Logout);
            }
            Some(Effect::Refresh) => {
                if key == Key::Char('d') {
                    self.hold_ledger = true;
                }
                self.load();
            }
            None if old != self.nav.page() => self.load(),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests;

/// Ratzilla presentation rows and click targets.
pub mod view;
