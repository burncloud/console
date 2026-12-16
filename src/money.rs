/// 1 个货币单位等于多少纳单位（`Money` 的最小单位，10^-9）。
pub const NANOS_PER_UNIT: u64 = 1_000_000_000;

const DISPLAY_DECIMALS: u64 = 1_000;

/// 明细金额前面的符号：扣费是减号，入账是加号。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    /// 在扣费金额前显示减号。
    Minus,
    /// 在入账金额前显示加号。
    Plus,
}

/// 把纳单位整数格式化成固定六位小数，如 `123.456789`。
///
/// 全程整数运算，不经过浮点。第七位起的小数直接舍去（向零取整），不四舍五入；没有千分位分隔符。
/// 接口返回的纳单位整数才是精确值，页面上的六位只是显示。
#[must_use]
pub fn format_amount(nanos: u64) -> String {
    let units = nanos / NANOS_PER_UNIT;
    let micros = nanos % NANOS_PER_UNIT / DISPLAY_DECIMALS;
    format!("{units}.{micros:06}")
}

/// 带符号的 [`format_amount`]，如 `-0.004210`、`+50.000000`。金额为 0 时符号照写。
#[must_use]
pub fn format_signed(nanos: u64, sign: Sign) -> String {
    let mark = match sign {
        Sign::Minus => '-',
        Sign::Plus => '+',
    };
    format!("{mark}{}", format_amount(nanos))
}

#[cfg(test)]
mod tests {
    use super::{format_amount, format_signed, Sign, NANOS_PER_UNIT};

    #[test]
    fn formats_six_decimals_from_integers() {
        assert_eq!(format_amount(0), "0.000000");
        assert_eq!(format_amount(1), "0.000000");
        assert_eq!(format_amount(999), "0.000000");
        assert_eq!(format_amount(1_000), "0.000001");
        assert_eq!(format_amount(4_210_000), "0.004210");
        assert_eq!(format_amount(NANOS_PER_UNIT), "1.000000");
        assert_eq!(format_amount(123_456_789_000), "123.456789");
        assert_eq!(format_amount(123_456_789_999), "123.456789");
        assert_eq!(format_amount(50 * NANOS_PER_UNIT), "50.000000");
    }

    #[test]
    fn formats_the_largest_amount_without_overflow() {
        assert_eq!(format_amount(u64::MAX), "18446744073.709551");
    }

    #[test]
    fn signed_amounts_carry_their_mark() {
        assert_eq!(format_signed(4_210_000, Sign::Minus), "-0.004210");
        assert_eq!(format_signed(50 * NANOS_PER_UNIT, Sign::Plus), "+50.000000");
        assert_eq!(format_signed(0, Sign::Minus), "-0.000000");
        assert_eq!(format_signed(0, Sign::Plus), "+0.000000");
    }
}
