//! 客户控制台的界面状态、按键映射与显示格式。

/// 登录后的页面状态及需要外层执行的操作。
pub mod app;
#[path = "../web/core/src/lib.rs"]
pub mod client;
#[path = "../web/flow/src/lib.rs"]
pub mod flow;
/// 中英文界面文案与按键提示。
pub mod i18n;
/// 各页面的按键、操作和帮助条目。
pub mod keymap;
/// 将纳单位金额转换为显示文本。
pub mod money;
/// 通过本机 HTTPS 读取类型化报表，并在发起调用时核实账户及当前权限。
#[cfg(all(feature = "reports", not(target_arch = "wasm32")))]
pub mod sdk;
#[cfg(not(target_arch = "wasm32"))]
#[path = "../terminal/src/lib.rs"]
pub mod terminal;
/// 按固定的 UTC 偏移计算用量区间并显示明细时间。
pub mod time;
#[cfg(target_arch = "wasm32")]
#[path = "../web/src/lib.rs"]
mod web;

/// 返回两数之和。结果超出 `u64` 范围时返回 `None`。
#[must_use]
pub const fn checked_add(left: u64, right: u64) -> Option<u64> {
    left.checked_add(right)
}

#[cfg(test)]
mod tests {
    use super::checked_add;

    #[test]
    fn adds_two_and_two() {
        assert_eq!(checked_add(2, 2), Some(4));
    }

    #[test]
    fn rejects_overflow() {
        assert_eq!(checked_add(u64::MAX, 1), None);
    }
}
