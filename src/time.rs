const MILLIS_PER_MINUTE: i64 = 60_000;
const MILLIS_PER_DAY: i64 = 86_400_000;
const MIN_OFFSET_MINUTES: i32 = -12 * 60;
const MAX_OFFSET_MINUTES: i32 = 14 * 60;

/// 自 1970-01-01 00:00:00 UTC 起的毫秒数，与后端的 `UnixMillis` 同一含义。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct UnixMillis(pub u64);

/// 本地时区相对 UTC 的偏移，东为正，单位分钟，范围 -12:00 到 +14:00。
///
/// 浏览器的 `Date.getTimezoneOffset()` 符号相反，调用方取负后再传入。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UtcOffset(i32);

impl UtcOffset {
    /// 超出 -12:00 到 +14:00 时返回 `None`。
    #[must_use]
    pub fn from_minutes(minutes: i32) -> Option<Self> {
        if (MIN_OFFSET_MINUTES..=MAX_OFFSET_MINUTES).contains(&minutes) {
            Some(Self(minutes))
        } else {
            None
        }
    }

    /// 返回相对 UTC 的偏移分钟数。东为正，西为负。
    #[must_use]
    pub fn minutes(self) -> i32 {
        self.0
    }

    /// 标题里的时区写法：`UTC`、`UTC+8`、`UTC-3:30`、`UTC+5:45`。
    #[must_use]
    pub fn label(self) -> String {
        let minutes = self.0;
        if minutes == 0 {
            return String::from("UTC");
        }
        let sign = if minutes.is_negative() { '-' } else { '+' };
        let (hours, rest) = (minutes.abs() / 60, minutes.abs() % 60);
        if rest == 0 {
            format!("UTC{sign}{hours}")
        } else {
            format!("UTC{sign}{hours}:{rest:02}")
        }
    }

    fn millis(self) -> i64 {
        i64::from(self.0) * MILLIS_PER_MINUTE
    }
}

/// 总表上的费用合计区间：今日、近 7 天、近 30 天，都按本地日历日算，并且包含今天。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageWindow {
    /// 当地今天。
    Today,
    /// 从六天前到今天，共七个当地日历日。
    Last7Days,
    /// 从二十九天前到今天，共三十个当地日历日。
    Last30Days,
}

impl UsageWindow {
    fn days(self) -> i64 {
        match self {
            Self::Today => 1,
            Self::Last7Days => 7,
            Self::Last30Days => 30,
        }
    }

    /// 返回半开区间 `[since, until)`：`since` 是起始那天的本地零点，`until` 是明天的本地零点。
    ///
    /// 区间两端共用传入的这一个固定偏移，每天按 86 400 秒算，不查时区表。本地时区在区间内切换夏令时时，起点或终点的本地零点可能差一小时，调用方要精确边界须自己换算。
    ///
    /// `now` 超出 `i64` 毫秒、起点早于 1970 年、或明天零点超出 `i64` 毫秒（约 2.92×10⁸ 年）时返回 `None`。
    #[must_use]
    pub fn range(self, now: UnixMillis, offset: UtcOffset) -> Option<(UnixMillis, UnixMillis)> {
        let today = local_midnight(now, offset)?;
        let since = today.checked_sub((self.days() - 1).checked_mul(MILLIS_PER_DAY)?)?;
        let until = today.checked_add(MILLIS_PER_DAY)?;
        Some((
            UnixMillis(u64::try_from(since).ok()?),
            UnixMillis(u64::try_from(until).ok()?),
        ))
    }
}

/// 当地当天零点对应的 UTC 毫秒数。早于 1970 年或 `now` 超出 `i64` 时返回 `None`。
#[must_use]
pub fn day_start(now: UnixMillis, offset: UtcOffset) -> Option<UnixMillis> {
    let start = local_midnight(now, offset)?;
    u64::try_from(start).ok().map(UnixMillis)
}

fn local_midnight(now: UnixMillis, offset: UtcOffset) -> Option<i64> {
    let local = i64::try_from(now.0).ok()?.checked_add(offset.millis())?;
    local
        .div_euclid(MILLIS_PER_DAY)
        .checked_mul(MILLIS_PER_DAY)?
        .checked_sub(offset.millis())
}

/// 明细里的时间，`MM-DD HH:MM:SS`，按给定时区。时间超出 `i64` 毫秒时返回 `None`。
#[must_use]
pub fn format_month_day_time(at: UnixMillis, offset: UtcOffset) -> Option<String> {
    let local = i64::try_from(at.0).ok()?.checked_add(offset.millis())?;
    let days = local.div_euclid(MILLIS_PER_DAY);
    let seconds = local.rem_euclid(MILLIS_PER_DAY) / 1_000;
    let (_, month, day) = civil_from_days(days);
    Some(format!(
        "{month:02}-{day:02} {:02}:{:02}:{:02}",
        seconds / 3_600,
        seconds % 3_600 / 60,
        seconds % 60
    ))
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::{
        civil_from_days, day_start, format_month_day_time, UnixMillis, UsageWindow, UtcOffset,
    };

    fn offset(minutes: i32) -> UtcOffset {
        match UtcOffset::from_minutes(minutes) {
            Some(value) => value,
            None => panic!("{minutes}"),
        }
    }

    fn text(at: u64, minutes: i32) -> String {
        match format_month_day_time(UnixMillis(at), offset(minutes)) {
            Some(value) => value,
            None => panic!("{at}"),
        }
    }

    #[test]
    fn offsets_are_limited_and_labelled() {
        assert_eq!(UtcOffset::from_minutes(-721), None);
        assert_eq!(UtcOffset::from_minutes(841), None);
        assert_eq!(
            UtcOffset::from_minutes(-720).map(UtcOffset::minutes),
            Some(-720)
        );
        assert_eq!(
            UtcOffset::from_minutes(840).map(UtcOffset::minutes),
            Some(840)
        );
        assert_eq!(offset(0).label(), "UTC");
        assert_eq!(offset(480).label(), "UTC+8");
        assert_eq!(offset(-180).label(), "UTC-3");
        assert_eq!(offset(-210).label(), "UTC-3:30");
        assert_eq!(offset(345).label(), "UTC+5:45");
        assert_eq!(offset(30).label(), "UTC+0:30");
    }

    #[test]
    fn civil_dates_match_known_days() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        assert_eq!(civil_from_days(19_783), (2024, 3, 1));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(-25_508), (1900, 3, 1));
    }

    #[test]
    fn every_day_over_two_centuries_steps_by_one() {
        let mut previous = civil_from_days(-1);
        for days in 0..73_050 {
            let current = civil_from_days(days);
            let next_day = current.2 == previous.2 + 1 && current.1 == previous.1;
            let next_month = current.2 == 1 && current.1 == previous.1 % 12 + 1;
            assert!(
                next_day || next_month,
                "{days}: {previous:?} -> {current:?}"
            );
            if next_month && previous.1 == 12 {
                assert_eq!(current.0, previous.0 + 1);
            }
            previous = current;
        }
    }

    #[test]
    fn formats_in_the_given_zone() {
        assert_eq!(text(0, 0), "01-01 00:00:00");
        assert_eq!(text(0, 480), "01-01 08:00:00");
        assert_eq!(text(0, -300), "12-31 19:00:00");
        assert_eq!(text(1_796_508_667_000, 480), "12-06 06:11:07");
        assert_eq!(text(1_835_481_599_000, 0), "02-29 23:59:59");
        assert_eq!(text(1_835_481_599_000, 60), "03-01 00:59:59");
        assert_eq!(text(999, 0), "01-01 00:00:00");
        assert_eq!(text(1_000, 0), "01-01 00:00:01");
    }

    #[test]
    fn rejects_times_beyond_the_signed_range() {
        assert_eq!(format_month_day_time(UnixMillis(u64::MAX), offset(0)), None);
        assert_eq!(day_start(UnixMillis(u64::MAX), offset(0)), None);
        assert_eq!(
            UsageWindow::Today.range(UnixMillis(u64::MAX), offset(0)),
            None
        );
    }

    #[test]
    fn usage_window_ends_at_the_last_midnight_that_fits_i64() {
        let last = i64::MAX / super::MILLIS_PER_DAY * super::MILLIS_PER_DAY;
        let at = |millis: i64| UnixMillis(u64::try_from(millis).unwrap_or(0));
        let fits = at(last - super::MILLIS_PER_DAY);
        assert_eq!(
            UsageWindow::Today.range(fits, offset(0)),
            Some((fits, at(last)))
        );
        assert_eq!(UsageWindow::Today.range(at(last), offset(0)), None);
        assert_eq!(UsageWindow::Today.range(at(i64::MAX), offset(0)), None);
    }

    #[test]
    fn day_start_is_local_midnight() {
        let now = UnixMillis(1_796_507_880_000);
        assert_eq!(
            day_start(now, offset(480)),
            Some(UnixMillis(1_796_486_400_000))
        );
        assert_eq!(
            day_start(now, offset(0)),
            Some(UnixMillis(1_796_428_800_000))
        );
        assert_eq!(
            day_start(UnixMillis(1_796_486_400_000), offset(480)),
            Some(UnixMillis(1_796_486_400_000))
        );
        assert_eq!(
            day_start(UnixMillis(1_796_486_399_999), offset(480)),
            Some(UnixMillis(1_796_400_000_000))
        );
        assert_eq!(day_start(UnixMillis(0), offset(-300)), None);
        assert_eq!(day_start(UnixMillis(0), offset(0)), Some(UnixMillis(0)));
    }

    #[test]
    fn usage_windows_are_whole_local_days_including_today() {
        let now = UnixMillis(1_796_507_880_000);
        let zone = offset(480);
        assert_eq!(
            UsageWindow::Today.range(now, zone),
            Some((UnixMillis(1_796_486_400_000), UnixMillis(1_796_572_800_000)))
        );
        assert_eq!(
            UsageWindow::Last7Days.range(now, zone),
            Some((UnixMillis(1_795_968_000_000), UnixMillis(1_796_572_800_000)))
        );
        assert_eq!(
            UsageWindow::Last30Days.range(now, zone),
            Some((UnixMillis(1_793_980_800_000), UnixMillis(1_796_572_800_000)))
        );
        assert_eq!(
            UsageWindow::Last30Days.range(UnixMillis(0), offset(0)),
            None
        );
    }
}
