use crate::app::Page;
use crate::i18n::Hint;

/// 键盘上的一个键。大小写敏感：`L` 是 Shift 加 l，和 `l` 不同。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// 字符键，保留输入字符的大小写。
    Char(char),
    /// 向上方向键。
    Up,
    /// 向下方向键。
    Down,
    /// 向上翻页键。
    PageUp,
    /// 向下翻页键。
    PageDown,
    /// `Home` 键。
    Home,
    /// `End` 键。
    End,
    /// `Esc` 键。
    Esc,
}

/// 一个键触发的动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// 显示指定页面。
    ShowPage(Page),
    /// 打开或关闭帮助浮层。
    ToggleHelp,
    /// 关闭浮层。
    CloseOverlay,
    /// 请求刷新当前页的数据。
    Refresh,
    /// 请求退出登录。
    SignOut,
    /// 在中文和英文之间切换。
    ToggleLanguage,
    /// 选中上一行，最远到首行。
    MoveUp,
    /// 选中下一行，最远到末行。
    MoveDown,
    /// 将选中行向上移动一屏，最远到首行。
    PageUp,
    /// 将选中行向下移动一屏，最远到末行。
    PageDown,
    /// 选中首行。
    First,
    /// 选中末行。
    Last,
    /// 循环切换统计时段并请求刷新。
    ChangeWindow,
}

/// 一组同类键位：同一条提示文案。
///
/// 底栏、帮助浮层和测试都读这些表，不再各写一份。`footer` 为假的键位只出现在帮助浮层里。
#[derive(Debug, Clone, Copy)]
pub struct Binding {
    /// 同一提示下的按键及各自触发的操作。
    pub keys: &'static [(Key, Action)],
    /// 显示给用户的按键名称。
    pub label: &'static str,
    /// 是否也在底栏中显示这组按键。
    pub footer: bool,
    /// 说明这组按键用途的文案键。
    pub hint: Hint,
}

type Keys = &'static [(Key, Action)];

const fn shown(keys: Keys, label: &'static str, hint: Hint) -> Binding {
    Binding {
        keys,
        label,
        footer: true,
        hint,
    }
}

const fn hidden(keys: Keys, label: &'static str, hint: Hint) -> Binding {
    Binding {
        keys,
        label,
        footer: false,
        hint,
    }
}

const LIST: [Binding; 4] = [
    shown(
        &[(Key::Up, Action::MoveUp), (Key::Down, Action::MoveDown)],
        "↑↓",
        Hint::Select,
    ),
    hidden(
        &[
            (Key::Char('k'), Action::MoveUp),
            (Key::Char('j'), Action::MoveDown),
        ],
        "j k",
        Hint::Select,
    ),
    shown(
        &[
            (Key::PageUp, Action::PageUp),
            (Key::PageDown, Action::PageDown),
        ],
        "PgUp/PgDn",
        Hint::Page,
    ),
    hidden(
        &[(Key::Home, Action::First), (Key::End, Action::Last)],
        "Home/End",
        Hint::Ends,
    ),
];

const BALANCE: [Binding; 1] = [shown(
    &[(Key::Char('d'), Action::ChangeWindow)],
    "d",
    Hint::Window,
)];

const COMMON: [Binding; 6] = [
    shown(&[(Key::Char('r'), Action::Refresh)], "r", Hint::Refresh),
    shown(&[(Key::Char('?'), Action::ToggleHelp)], "?", Hint::Help),
    shown(&[(Key::Char('q'), Action::SignOut)], "q", Hint::SignOut),
    hidden(
        &[
            (Key::Char('1'), Action::ShowPage(Page::Balance)),
            (Key::Char('2'), Action::ShowPage(Page::Keys)),
        ],
        "1-2",
        Hint::Tabs,
    ),
    hidden(
        &[(Key::Char('L'), Action::ToggleLanguage)],
        "L",
        Hint::Language,
    ),
    hidden(&[(Key::Esc, Action::CloseOverlay)], "Esc", Hint::Close),
];

/// 当前页面生效的全部键位，顺序就是底栏和帮助浮层里的顺序：列表键、本页专有键、通用键。
pub fn bindings(page: Page) -> impl Iterator<Item = Binding> {
    let own: &'static [Binding] = match page {
        Page::Balance => &BALANCE,
        Page::Keys => &[],
    };
    LIST.into_iter().chain(own.iter().copied()).chain(COMMON)
}

/// 在当前页面上，这个键对应的动作；没有绑定返回 `None`。
#[must_use]
pub fn lookup(page: Page, key: Key) -> Option<Action> {
    bindings(page)
        .flat_map(|binding| binding.keys.iter().copied())
        .find(|(bound, _)| *bound == key)
        .map(|(_, action)| action)
}

/// 当前页面底栏要显示的提示：键的写法与文案键，按 [`bindings`] 的顺序。
#[must_use]
pub fn footer_hints(page: Page) -> Vec<(&'static str, Hint)> {
    bindings(page)
        .filter_map(|binding| binding.footer.then_some((binding.label, binding.hint)))
        .collect()
}

/// 当前页面帮助浮层要列出的全部键位：键的写法与文案键，按 [`bindings`] 的顺序。
#[must_use]
pub fn help_entries(page: Page) -> Vec<(&'static str, Hint)> {
    bindings(page)
        .map(|binding| (binding.label, binding.hint))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{bindings, footer_hints, help_entries, lookup, Action, Key};
    use crate::app::Page;
    use crate::i18n::Hint;

    const PAGES: [Page; 2] = [Page::Balance, Page::Keys];

    fn shown(entries: &[(&str, Hint)]) -> String {
        entries
            .iter()
            .map(|(keys, hint)| format!("{keys}:{hint:?}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn no_key_is_bound_twice_on_any_page() {
        for page in PAGES {
            let keys: Vec<Key> = bindings(page)
                .flat_map(|b| b.keys.iter().map(|(key, _)| *key))
                .collect();
            for (index, key) in keys.iter().enumerate() {
                assert!(!keys[index + 1..].contains(key), "{page:?} {key:?}");
            }
            assert!(bindings(page).all(|b| !b.keys.is_empty() && !b.label.is_empty()));
        }
    }

    #[test]
    fn the_window_key_stays_on_the_balance_page_and_unbound_keys_do_nothing() {
        assert_eq!(
            lookup(Page::Balance, Key::Char('d')),
            Some(Action::ChangeWindow)
        );
        assert_eq!(lookup(Page::Keys, Key::Char('d')), None);
        for page in PAGES {
            let unbound = [
                Key::Char('l'),
                Key::Char('D'),
                Key::Char('z'),
                Key::Char(' '),
            ];
            assert!(
                unbound.iter().all(|key| lookup(page, *key).is_none()),
                "{page:?}"
            );
            assert_eq!(
                lookup(page, Key::Char('2')),
                Some(Action::ShowPage(Page::Keys))
            );
        }
    }

    #[test]
    fn footer_and_help_follow_the_design_order() {
        assert_eq!(
            shown(&footer_hints(Page::Balance)),
            "↑↓:Select PgUp/PgDn:Page d:Window r:Refresh ?:Help q:SignOut"
        );
        assert_eq!(
            shown(&footer_hints(Page::Keys)),
            "↑↓:Select PgUp/PgDn:Page r:Refresh ?:Help q:SignOut"
        );
        let common = "r:Refresh ?:Help q:SignOut 1-2:Tabs L:Language Esc:Close";
        let list = "↑↓:Select j k:Select PgUp/PgDn:Page Home/End:Ends";
        assert_eq!(
            shown(&help_entries(Page::Balance)),
            format!("{list} d:Window {common}")
        );
        assert_eq!(shown(&help_entries(Page::Keys)), format!("{list} {common}"));
    }
}
