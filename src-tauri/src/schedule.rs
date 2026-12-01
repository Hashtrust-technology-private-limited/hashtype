//! Due dates, repeat rules and when to remind. Everything here is plain date arithmetic
//! on local time with no clock or files, so it can be tested on its own.
//!
//! A due value is "YYYY-MM-DD" or "YYYY-MM-DDTHH:MM". A repeat rule is "daily",
//! "weekdays", "weekly:mon", "monthly:15" or "every:3" (days).

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Weekday};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Due {
    pub date: NaiveDate,
    pub time: Option<NaiveTime>,
}

impl Due {
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        if let Ok(date) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
            return Some(Self { date, time: None });
        }
        ["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M"]
            .iter()
            .find_map(|f| NaiveDateTime::parse_from_str(s, f).ok())
            .map(|dt| Self {
                date: dt.date(),
                time: Some(dt.time()),
            })
    }

    pub fn format(&self) -> String {
        match self.time {
            Some(t) => format!("{}T{}", self.date.format("%Y-%m-%d"), t.format("%H:%M")),
            None => self.date.format("%Y-%m-%d").to_string(),
        }
    }

    fn on(&self, date: NaiveDate) -> Self {
        Self { date, time: self.time }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Repeat {
    Daily,
    Weekdays,
    Weekly(Weekday),
    /// Day of the month, 1 to 31. Short months use their last day.
    Monthly(u32),
    /// Every N days, counted from the day it was last done.
    Every(u32),
}

const DAYS: [(&str, Weekday); 7] = [
    ("mon", Weekday::Mon),
    ("tue", Weekday::Tue),
    ("wed", Weekday::Wed),
    ("thu", Weekday::Thu),
    ("fri", Weekday::Fri),
    ("sat", Weekday::Sat),
    ("sun", Weekday::Sun),
];

const DAY_NAMES: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];

impl Repeat {
    /// `on` fills in the day for a bare "weekly" or "monthly".
    pub fn parse(s: &str, on: NaiveDate) -> Option<Self> {
        let s = s.trim().to_lowercase();
        let (kind, arg) = match s.split_once(':') {
            Some((k, a)) => (k, Some(a.trim())),
            None => (s.as_str(), None),
        };
        match (kind, arg) {
            ("daily", None) => Some(Self::Daily),
            ("weekdays", None) => Some(Self::Weekdays),
            ("weekly", None) => Some(Self::Weekly(on.weekday())),
            ("weekly", Some(day)) => DAYS
                .iter()
                .zip(DAY_NAMES)
                .find(|((short, _), long)| day == *short || day == *long)
                .map(|((_, d), _)| Self::Weekly(*d)),
            ("monthly", None) => Some(Self::Monthly(on.day())),
            ("monthly", Some(day)) => day.parse().ok().filter(|d| (1..=31).contains(d)).map(Self::Monthly),
            ("every", Some(n)) => match n.parse().ok()? {
                0 => None,
                1 => Some(Self::Daily),
                n if n <= 3650 => Some(Self::Every(n)),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn format(&self) -> String {
        match self {
            Self::Daily => "daily".into(),
            Self::Weekdays => "weekdays".into(),
            Self::Weekly(day) => {
                let name = DAYS.iter().find(|(_, d)| d == day).map(|(n, _)| *n).unwrap_or("mon");
                format!("weekly:{name}")
            }
            Self::Monthly(day) => format!("monthly:{day}"),
            Self::Every(n) => format!("every:{n}"),
        }
    }

    /// The first date this rule lands on strictly after `after`.
    pub fn next_after(&self, after: NaiveDate) -> NaiveDate {
        let tomorrow = after + Duration::days(1);
        match *self {
            Self::Daily => tomorrow,
            Self::Every(n) => after + Duration::days(n as i64),
            Self::Weekdays => first_from(tomorrow, |d| !matches!(d.weekday(), Weekday::Sat | Weekday::Sun)),
            Self::Weekly(day) => first_from(tomorrow, |d| d.weekday() == day),
            Self::Monthly(day) => {
                let this_month = month_day(after.year(), after.month(), day);
                if this_month > after {
                    this_month
                } else if after.month() == 12 {
                    month_day(after.year() + 1, 1, day)
                } else {
                    month_day(after.year(), after.month() + 1, day)
                }
            }
        }
    }

    /// The first date this rule lands on, today included.
    pub fn first_from(&self, today: NaiveDate) -> NaiveDate {
        match self {
            Self::Every(_) => today,
            _ => self.next_after(today - Duration::days(1)),
        }
    }
}

fn first_from(start: NaiveDate, fits: impl Fn(NaiveDate) -> bool) -> NaiveDate {
    (0..7).map(|i| start + Duration::days(i)).find(|d| fits(*d)).unwrap_or(start)
}

/// The given day of a month, or the month's last day when it is shorter.
fn month_day(year: i32, month: u32, day: u32) -> NaiveDate {
    (1..=day)
        .rev()
        .find_map(|d| NaiveDate::from_ymd_opt(year, month, d))
        .unwrap_or_default()
}

/// Checks a due value and a repeat rule that came from the UI or from the AI, and
/// returns them in their standard form. Anything not understood is dropped. A repeat
/// rule with no date gets its first date.
pub fn normalise(due: Option<&str>, repeat: Option<&str>, today: NaiveDate) -> (Option<String>, Option<String>) {
    let due = due.and_then(Due::parse);
    let repeat = repeat.and_then(|r| Repeat::parse(r, due.map(|d| d.date).unwrap_or(today)));
    let due = match (due, repeat) {
        (None, Some(rule)) => Some(Due {
            date: rule.first_from(today),
            time: None,
        }),
        (due, _) => due,
    };
    (due.map(|d| d.format()), repeat.map(|r| r.format()))
}

/// The due value of the next round of a repeating todo that was ticked off or skipped
/// today. A late one does not pile up missed rounds: the next is always in the future.
pub fn next_due(due: Option<&str>, repeat: &str, today: NaiveDate) -> Option<String> {
    let due = due.and_then(Due::parse).unwrap_or(Due { date: today, time: None });
    let rule = Repeat::parse(repeat, due.date)?;
    // "Every N days" counts from the day it was done, even when that was early. The
    // calendar rules count from the round that was due, so doing Monday's early does
    // not bring Monday back.
    let after = match rule {
        Repeat::Every(_) => today,
        _ => due.date.max(today),
    };
    Some(due.on(rule.next_after(after)).format())
}

pub fn parse_time(s: &str) -> NaiveTime {
    NaiveTime::parse_from_str(s.trim(), "%H:%M").unwrap_or_else(|_| NaiveTime::from_hms_opt(9, 0, 0).unwrap())
}

#[derive(Debug, PartialEq)]
pub enum Remind {
    /// Its time has not come.
    NotYet,
    /// Send the notification now.
    Notify,
    /// Its time passed on an earlier day. Say nothing, and do not ask again.
    Skip,
}

/// What to do about one open todo's reminder. A todo with a time is reminded then. A
/// todo with only a date is reminded at `day_time`, unless today's morning summary is
/// still to come (`summary_pending`): the summary lists it and marks it as reminded. A
/// reminder missed while the computer was off still arrives later the same day, but not
/// on a later day: by then the todo shows as overdue.
pub fn remind(due: &Due, day_time: NaiveTime, summary_pending: bool, now: NaiveDateTime) -> Remind {
    if due.time.is_none() && summary_pending {
        return Remind::NotYet;
    }
    let at = due.date.and_time(due.time.unwrap_or(day_time));
    if now < at {
        Remind::NotYet
    } else if at.date() == now.date() {
        Remind::Notify
    } else {
        Remind::Skip
    }
}

/// Whether a todo with a date but no time has had its reminder moment already.
pub fn reminder_passed(due: &Due, day_time: NaiveTime, now: NaiveDateTime) -> bool {
    due.time.is_none() && now >= due.date.and_time(day_time)
}

/// Snooze "later today": three hours on, rounded up to the half hour, but never past
/// 11:30 pm so it stays today. Late in the evening that is at least a minute from now.
pub fn later_today(now: NaiveDateTime) -> String {
    use chrono::Timelike;
    let target = now + Duration::hours(3);
    let rounded = match target.minute() {
        0 => target,
        1..=30 => target.with_minute(30).unwrap_or(target),
        _ => (target + Duration::hours(1)).with_minute(0).unwrap_or(target),
    };
    let last = now.date().and_hms_opt(23, 30, 0).unwrap_or(now);
    let at = rounded.min(last).max(now + Duration::minutes(1));
    Due { date: at.date(), time: Some(at.time()) }.format()
}

/// Snooze by whole days from today, keeping the time the todo already has.
pub fn days_from(today: NaiveDate, days: i64, due: Option<&str>) -> String {
    let time = due.and_then(Due::parse).and_then(|d| d.time);
    Due { date: today + Duration::days(days), time }.format()
}

/// How many open todos are due today and how many are overdue from earlier days.
pub fn summary_counts<'a>(dues: impl Iterator<Item = &'a str>, today: NaiveDate) -> (usize, usize) {
    let mut counts = (0, 0);
    for due in dues.filter_map(Due::parse) {
        if due.date == today {
            counts.0 += 1;
        } else if due.date < today {
            counts.1 += 1;
        }
    }
    counts
}

/// "3 to do today, 1 overdue". None when there is nothing to say.
pub fn summary_text(today: usize, overdue: usize) -> Option<String> {
    match (today, overdue) {
        (0, 0) => None,
        (t, 0) => Some(format!("{t} to do today")),
        (0, o) => Some(format!("{o} overdue")),
        (t, o) => Some(format!("{t} to do today, {o} overdue")),
    }
}

/// "Due today at 4 pm" or "Due today", for the notification.
pub fn due_phrase(due: &Due) -> String {
    match due.time {
        Some(t) => {
            let clock = t.format("%-I:%M %P").to_string().replace(":00", "");
            format!("Due today at {clock}")
        }
        None => "Due today".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }
    fn dt(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M").unwrap()
    }
    // 1 December 2026 is a Tuesday.
    const TODAY: &str = "2026-12-01";

    #[test]
    fn due_values_parse_and_print_the_same() {
        for s in ["2026-12-04", "2026-12-04T16:00"] {
            assert_eq!(Due::parse(s).unwrap().format(), s);
        }
        assert_eq!(Due::parse("2026-12-04T16:00:00").unwrap().format(), "2026-12-04T16:00");
        assert!(Due::parse("next Friday").is_none());
        assert!(Due::parse("2026-13-40").is_none());
    }

    #[test]
    fn repeat_rules_parse_and_print_the_same() {
        for s in ["daily", "weekdays", "weekly:mon", "monthly:15", "every:3"] {
            assert_eq!(Repeat::parse(s, d(TODAY)).unwrap().format(), s);
        }
        assert_eq!(Repeat::parse("weekly", d(TODAY)).unwrap().format(), "weekly:tue");
        assert_eq!(Repeat::parse("Weekly:Monday", d(TODAY)).unwrap().format(), "weekly:mon");
        assert_eq!(Repeat::parse("monthly", d(TODAY)).unwrap().format(), "monthly:1");
        assert_eq!(Repeat::parse("every:1", d(TODAY)).unwrap().format(), "daily");
        for bad in ["yearly", "weekly:someday", "weekly:monkey", "weekly:mo", "monthly:0", "monthly:32", "every:0", "every:x", ""] {
            assert!(Repeat::parse(bad, d(TODAY)).is_none(), "{bad}");
        }
    }

    #[test]
    fn the_next_round_follows_the_rule() {
        let next = |rule: &str, after: &str| Repeat::parse(rule, d(after)).unwrap().next_after(d(after)).to_string();
        assert_eq!(next("daily", "2026-12-01"), "2026-12-02");
        assert_eq!(next("every:3", "2026-12-01"), "2026-12-04");
        // Friday to Monday
        assert_eq!(next("weekdays", "2026-12-04"), "2026-12-07");
        assert_eq!(next("weekdays", "2026-12-01"), "2026-12-02");
        // A Monday rule asked on a Monday gives the Monday after.
        assert_eq!(next("weekly:mon", "2026-12-07"), "2026-12-14");
        assert_eq!(next("weekly:mon", "2026-12-01"), "2026-12-07");
        assert_eq!(next("monthly:15", "2026-12-01"), "2026-12-15");
        assert_eq!(next("monthly:15", "2026-12-15"), "2027-01-15");
        // The 31st in short months is their last day.
        assert_eq!(next("monthly:31", "2027-01-31"), "2027-02-28");
        assert_eq!(next("monthly:31", "2027-02-28"), "2027-03-31");
        assert_eq!(next("monthly:31", "2028-01-31"), "2028-02-29");
    }

    #[test]
    fn ticking_a_repeating_todo_gives_the_next_date_and_keeps_the_time() {
        let today = d(TODAY);
        assert_eq!(next_due(Some("2026-12-01T16:00"), "daily", today).unwrap(), "2026-12-02T16:00");
        // Done early: the round after the one that was due.
        assert_eq!(next_due(Some("2026-12-07"), "weekly:mon", today).unwrap(), "2026-12-14");
        // Done late: the next one in the future, not the rounds that were missed.
        assert_eq!(next_due(Some("2026-11-02"), "weekly:mon", today).unwrap(), "2026-12-07");
        assert_eq!(next_due(Some("2026-11-20"), "every:3", today).unwrap(), "2026-12-04");
        // "Every 3 days" done early counts from the day it was done.
        assert_eq!(next_due(Some("2026-12-05"), "every:3", today).unwrap(), "2026-12-04");
        assert_eq!(next_due(None, "daily", today).unwrap(), "2026-12-02");
        assert!(next_due(Some("2026-12-01"), "sometimes", today).is_none());
    }

    #[test]
    fn values_from_outside_are_checked() {
        let today = d(TODAY);
        let n = |due: Option<&str>, repeat: Option<&str>| normalise(due, repeat, today);
        assert_eq!(n(Some("2026-12-04"), None), (Some("2026-12-04".into()), None));
        assert_eq!(n(Some("soon"), Some("always")), (None, None));
        // A repeat with no date starts on its first day, today included.
        assert_eq!(n(None, Some("weekly:mon")), (Some("2026-12-07".into()), Some("weekly:mon".into())));
        assert_eq!(n(None, Some("daily")), (Some("2026-12-01".into()), Some("daily".into())));
        assert_eq!(n(None, Some("weekly:tue")), (Some("2026-12-01".into()), Some("weekly:tue".into())));
        // A bare "weekly" takes its day from the date.
        assert_eq!(
            n(Some("2026-12-04T09:30"), Some("weekly")),
            (Some("2026-12-04T09:30".into()), Some("weekly:fri".into()))
        );
    }

    #[test]
    fn reminders_fire_once_their_time_comes_on_the_same_day() {
        let nine = parse_time("09:00");
        let timed = Due::parse("2026-12-01T16:00").unwrap();
        assert_eq!(remind(&timed, nine, true, dt("2026-12-01T15:59")), Remind::NotYet);
        assert_eq!(remind(&timed, nine, true, dt("2026-12-01T16:00")), Remind::Notify);
        // The computer was asleep at four: still worth saying that evening.
        assert_eq!(remind(&timed, nine, true, dt("2026-12-01T21:30")), Remind::Notify);
        // But not the next morning.
        assert_eq!(remind(&timed, nine, true, dt("2026-12-02T08:00")), Remind::Skip);

        let dated = Due::parse("2026-12-01").unwrap();
        assert_eq!(remind(&dated, nine, false, dt("2026-12-01T08:59")), Remind::NotYet);
        assert_eq!(remind(&dated, nine, false, dt("2026-12-01T09:00")), Remind::Notify);
        // While the morning summary is still to come, it will cover this one.
        assert_eq!(remind(&dated, nine, true, dt("2026-12-01T09:00")), Remind::NotYet);
        assert!(reminder_passed(&dated, nine, dt("2026-12-01T09:00")));
        assert!(!reminder_passed(&dated, nine, dt("2026-12-01T08:59")));
        assert!(!reminder_passed(&timed, nine, dt("2026-12-01T21:00")));
    }

    #[test]
    fn snoozing_until_later_today_stays_today() {
        assert_eq!(later_today(dt("2026-12-01T14:58")), "2026-12-01T18:00");
        assert_eq!(later_today(dt("2026-12-01T09:00")), "2026-12-01T12:00");
        assert_eq!(later_today(dt("2026-12-01T09:10")), "2026-12-01T12:30");
        assert_eq!(later_today(dt("2026-12-01T21:40")), "2026-12-01T23:30");
        assert_eq!(later_today(dt("2026-12-01T23:45")), "2026-12-01T23:46");
        let today = d(TODAY);
        assert_eq!(days_from(today, 1, Some("2026-12-01T16:00")), "2026-12-02T16:00");
        assert_eq!(days_from(today, 7, Some("2026-11-20")), "2026-12-08");
        assert_eq!(days_from(today, 1, None), "2026-12-02");
    }

    #[test]
    fn the_morning_summary_counts_today_and_overdue() {
        let dues = ["2026-12-01", "2026-12-01T16:00", "2026-11-28", "2026-12-05", "nonsense"];
        assert_eq!(summary_counts(dues.into_iter(), d(TODAY)), (2, 1));
        assert_eq!(summary_text(3, 1).unwrap(), "3 to do today, 1 overdue");
        assert_eq!(summary_text(1, 0).unwrap(), "1 to do today");
        assert_eq!(summary_text(0, 2).unwrap(), "2 overdue");
        assert!(summary_text(0, 0).is_none());
    }

    #[test]
    fn the_notification_says_when_it_is_due() {
        assert_eq!(due_phrase(&Due::parse("2026-12-01T16:00").unwrap()), "Due today at 4 pm");
        assert_eq!(due_phrase(&Due::parse("2026-12-01T09:30").unwrap()), "Due today at 9:30 am");
        assert_eq!(due_phrase(&Due::parse("2026-12-01").unwrap()), "Due today");
    }

    #[test]
    fn a_bad_reminder_time_falls_back_to_nine() {
        assert_eq!(parse_time("07:30").format("%H:%M").to_string(), "07:30");
        assert_eq!(parse_time("whenever").format("%H:%M").to_string(), "09:00");
    }
}
