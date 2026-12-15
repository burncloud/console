use crate::i18n::Lang;
use crate::keymap::{lookup, Action, Key};
use crate::time::UsageWindow;

/// 登录之后的两个页面：余额与用量、API key。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// 余额与用量页。
    Balance,
    /// API 密钥页。
    Keys,
}

/// 状态机要外层去做的事：取数、退出。状态机自己不碰网络。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// 获取当前页面的最新数据。
    Refresh,
    /// 结束当前登录会话。
    SignOut,
}

/// 登录之后的界面状态：当前页、语言、帮助浮层、明细的时间段、列表里的选中行。
///
/// 列表有多少行、一屏能显示几行由外层在取数或改变窗口大小后告诉它。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    lang: Lang,
    page: Page,
    help: bool,
    window: UsageWindow,
    rows: usize,
    page_size: usize,
    selected: usize,
}

impl State {
    /// 进入余额与用量页，选中第一行，明细时间段为今日，一屏按 1 行算。
    #[must_use]
    pub const fn new(lang: Lang) -> Self {
        Self {
            lang,
            page: Page::Balance,
            help: false,
            window: UsageWindow::Today,
            rows: 0,
            page_size: 1,
            selected: 0,
        }
    }

    /// 返回当前界面语言。
    #[must_use]
    pub const fn lang(&self) -> Lang {
        self.lang
    }

    /// 返回当前页面。
    #[must_use]
    pub const fn page(&self) -> Page {
        self.page
    }

    /// 返回帮助浮层是否已打开。
    #[must_use]
    pub const fn help_open(&self) -> bool {
        self.help
    }

    /// 返回当前选择的用量统计时段。
    #[must_use]
    pub const fn window(&self) -> UsageWindow {
        self.window
    }

    /// 返回当前列表的总行数。
    #[must_use]
    pub const fn rows(&self) -> usize {
        self.rows
    }

    /// 返回从零开始的选中行索引。列表为空时也返回零。
    #[must_use]
    pub const fn selected(&self) -> usize {
        self.selected
    }

    /// 告诉状态机当前列表有几行；选中行超出时落到最后一行，没有行时为 0。
    pub fn set_rows(&mut self, rows: usize) {
        self.rows = rows;
        self.selected = self.selected.min(rows.saturating_sub(1));
    }

    /// 告诉状态机一屏能显示几行，`PgUp` / `PgDn` 按它翻；0 按 1 算。
    pub fn set_page_size(&mut self, size: usize) {
        self.page_size = size.max(1);
    }

    /// 处理一次按键，返回要外层去做的事。
    ///
    /// 帮助浮层打开时只响应 `?`、`Esc` 和 `L`，其余键一律忽略，包括 `q`。切到另一页时选中行回到第一行，行数归零，外层取到数据后再调 [`Self::set_rows`]。改明细时间段也回到第一行并要求刷新。
    pub fn press(&mut self, key: Key) -> Option<Effect> {
        let action = lookup(self.page, key)?;
        if self.help
            && !matches!(
                action,
                Action::ToggleHelp | Action::CloseOverlay | Action::ToggleLanguage
            )
        {
            return None;
        }
        let last = self.rows.saturating_sub(1);
        match action {
            Action::ShowPage(page) => {
                if page != self.page {
                    self.page = page;
                    self.selected = 0;
                    self.rows = 0;
                }
                None
            }
            Action::ToggleHelp => {
                self.help = !self.help;
                None
            }
            Action::CloseOverlay => {
                self.help = false;
                None
            }
            Action::ToggleLanguage => {
                self.lang = self.lang.toggle();
                None
            }
            Action::MoveUp => self.select(self.selected.saturating_sub(1)),
            Action::MoveDown => self.select((self.selected + 1).min(last)),
            Action::PageUp => self.select(self.selected.saturating_sub(self.page_size)),
            Action::PageDown => self.select(self.selected.saturating_add(self.page_size).min(last)),
            Action::First => self.select(0),
            Action::Last => self.select(last),
            Action::ChangeWindow => {
                self.window = next_window(self.window);
                self.selected = 0;
                Some(Effect::Refresh)
            }
            Action::Refresh => Some(Effect::Refresh),
            Action::SignOut => Some(Effect::SignOut),
        }
    }

    fn select(&mut self, row: usize) -> Option<Effect> {
        self.selected = row;
        None
    }
}

const fn next_window(window: UsageWindow) -> UsageWindow {
    match window {
        UsageWindow::Today => UsageWindow::Last7Days,
        UsageWindow::Last7Days => UsageWindow::Last30Days,
        UsageWindow::Last30Days => UsageWindow::Today,
    }
}

#[cfg(test)]
mod tests {
    use super::{Effect, Page, State};
    use crate::i18n::Lang;
    use crate::keymap::Key;
    use crate::time::UsageWindow;

    fn key(code: char) -> Key {
        match code {
            '^' => Key::Up,
            'v' => Key::Down,
            '<' => Key::PageUp,
            '>' => Key::PageDown,
            '[' => Key::Home,
            ']' => Key::End,
            '!' => Key::Esc,
            other => Key::Char(other),
        }
    }

    fn run(state: &mut State, codes: &str) -> Option<Effect> {
        codes.chars().fold(None, |_, code| state.press(key(code)))
    }

    fn listed(rows: usize, page_size: usize) -> State {
        let mut state = State::new(Lang::En);
        state.set_rows(rows);
        state.set_page_size(page_size);
        state
    }

    fn at(state: &mut State, codes: &str) -> usize {
        run(state, codes);
        state.selected()
    }

    #[test]
    fn starts_on_the_balance_page_with_nothing_open() {
        let state = State::new(Lang::Zh);
        let start = (
            state.lang(),
            state.page(),
            state.help_open(),
            state.window(),
        );
        assert_eq!(start, (Lang::Zh, Page::Balance, false, UsageWindow::Today));
        assert_eq!((state.rows(), state.selected()), (0, 0));
    }

    #[test]
    fn switching_pages_resets_the_list_only_when_the_page_changes() {
        let mut state = listed(5, 2);
        assert_eq!(at(&mut state, "vvv1"), 3);
        assert_eq!((state.page(), state.rows()), (Page::Balance, 5));
        assert_eq!(run(&mut state, "2"), None);
        assert_eq!(
            (state.page(), state.rows(), state.selected()),
            (Page::Keys, 0, 0)
        );
        state.set_rows(4);
        assert_eq!(at(&mut state, "]2"), 3);
        assert_eq!(at(&mut state, "1"), 0);
        assert_eq!((state.page(), state.rows()), (Page::Balance, 0));
    }

    #[test]
    fn help_opens_and_closes() {
        let mut state = State::new(Lang::En);
        for (codes, open) in [("!", false), ("?", true), ("?", false), ("?!", false)] {
            run(&mut state, codes);
            assert_eq!(state.help_open(), open, "{codes}");
        }
    }

    #[test]
    fn help_swallows_everything_except_help_close_and_language() {
        let mut state = listed(5, 2);
        run(&mut state, "?");
        for code in "qr2dv>]".chars() {
            assert_eq!(state.press(key(code)), None, "{code}");
        }
        let seen = (state.page(), state.selected(), state.window());
        assert_eq!(seen, (Page::Balance, 0, UsageWindow::Today));
        run(&mut state, "L");
        assert_eq!((state.lang(), state.help_open()), (Lang::Zh, true));
        assert_eq!(run(&mut state, "!q"), Some(Effect::SignOut));
        run(&mut state, "L");
        assert_eq!(state.lang(), Lang::En);
    }

    #[test]
    fn arrows_and_letters_move_one_row_and_stop_at_the_ends() {
        let mut state = listed(3, 2);
        for (codes, row) in [("^k", 0), ("v", 1), ("j", 2), ("vj", 2), ("^", 1), ("k", 0)] {
            assert_eq!(at(&mut state, codes), row, "{codes}");
        }
    }

    #[test]
    fn paging_and_ends_clamp_to_the_list() {
        let mut state = listed(10, 4);
        for (codes, row) in [
            (">", 4),
            (">", 8),
            (">", 9),
            ("<", 5),
            ("<", 1),
            ("<", 0),
            ("]", 9),
            ("[", 0),
        ] {
            assert_eq!(at(&mut state, codes), row, "{codes}");
        }
        state.set_page_size(usize::MAX);
        assert_eq!((at(&mut state, ">"), at(&mut state, "<")), (9, 0));
    }

    #[test]
    fn an_empty_or_single_list_keeps_the_selection_at_zero() {
        let mut empty = listed(0, 3);
        assert_eq!(at(&mut empty, "v>]^<["), 0);
        let mut single = listed(1, 3);
        assert_eq!(at(&mut single, "v>]"), 0);
    }

    #[test]
    fn shrinking_the_list_pulls_the_selection_back() {
        let mut state = listed(10, 4);
        run(&mut state, "]");
        for (rows, row) in [(3, 2), (8, 2), (0, 0)] {
            state.set_rows(rows);
            assert_eq!((state.rows(), state.selected()), (rows, row));
        }
        let mut one = listed(5, 0);
        assert_eq!(at(&mut one, ">"), 1);
    }

    #[test]
    fn changing_the_window_cycles_resets_the_row_and_asks_for_a_refresh() {
        let mut state = listed(6, 2);
        for next in [
            UsageWindow::Last7Days,
            UsageWindow::Last30Days,
            UsageWindow::Today,
            UsageWindow::Last7Days,
        ] {
            run(&mut state, "]");
            assert_eq!(run(&mut state, "d"), Some(Effect::Refresh));
            assert_eq!((state.window(), state.selected()), (next, 0));
        }
        assert_eq!(run(&mut state, "2d"), None);
        assert_eq!(state.window(), UsageWindow::Last7Days);
    }

    #[test]
    fn refresh_and_sign_out_are_left_to_the_caller() {
        let mut state = listed(2, 2);
        assert_eq!(run(&mut state, "r"), Some(Effect::Refresh));
        assert_eq!(run(&mut state, "q"), Some(Effect::SignOut));
        run(&mut state, "2");
        assert_eq!(run(&mut state, "r"), Some(Effect::Refresh));
        assert_eq!(run(&mut state, "q"), Some(Effect::SignOut));
        assert_eq!((state.page(), state.rows()), (Page::Keys, 0));
    }

    #[test]
    fn unbound_keys_change_nothing() {
        let mut state = listed(4, 2);
        run(&mut state, "v");
        let before = state.clone();
        assert_eq!(run(&mut state, "zlD "), None);
        assert_eq!(state, before);
    }
}
