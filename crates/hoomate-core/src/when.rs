//! Times: what a person types ("every weekday at 7", "tomorrow at 9", "in 2 hours"), when a
//! schedule runs next, and how both apps say a time ("Today, 7:00 AM", "Weekdays, 7:00 AM").
//!
//! The clock and the time zone are passed in: the host uses the machine's own, the iPhone names
//! the phone's.

use hoomate_protocol::{Millis, Rule};
use jiff::civil::{Date, DateTime, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp, Zoned};

const MINUTE: i64 = 60_000;

/// A time zone to read and say times in.
#[derive(Debug, Clone)]
pub struct Zone(TimeZone);

impl Zone {
    /// This machine's.
    pub fn system() -> Zone {
        Zone(TimeZone::system())
    }

    pub fn utc() -> Zone {
        Zone(TimeZone::UTC)
    }

    /// By its name, such as `Asia/Kolkata`; the machine's own when the name is not known.
    pub fn named(name: &str) -> Zone {
        Zone(TimeZone::get(name).unwrap_or_else(|_| TimeZone::system()))
    }

    fn at(&self, ms: Millis) -> Zoned {
        Timestamp::from_millisecond(ms)
            .unwrap_or(Timestamp::UNIX_EPOCH)
            .to_zoned(self.0.clone())
    }

    fn ms(&self, date: DateTime) -> Option<Millis> {
        Some(
            date.to_zoned(self.0.clone())
                .ok()?
                .timestamp()
                .as_millisecond(),
        )
    }

    /// The hour of the day, 0 to 23.
    pub fn hour(&self, ms: Millis) -> u8 {
        self.at(ms).hour() as u8
    }

    /// The start of the day `ms` is in.
    pub fn midnight(&self, ms: Millis) -> Millis {
        self.ms(self.at(ms).date().at(0, 0, 0, 0)).unwrap_or(ms)
    }

    /// Minutes after midnight.
    pub fn minute(&self, ms: Millis) -> u16 {
        let t = self.at(ms);
        t.hour() as u16 * 60 + t.minute() as u16
    }

    /// The date as `2026-12-23`, for a date field.
    pub fn date(&self, ms: Millis) -> String {
        self.at(ms).date().to_string()
    }

    /// 0 is Sunday.
    pub fn weekday(&self, ms: Millis) -> u8 {
        self.at(ms).weekday().to_sunday_zero_offset() as u8
    }

    /// The time `date` (`2026-12-23`) and minutes after midnight name.
    pub fn moment(&self, date: &str, minute: u16) -> Option<Millis> {
        let d: Date = date.trim().parse().ok()?;
        self.ms(d.to_datetime(clock(minute)))
    }
}

fn clock(minute: u16) -> Time {
    let m = minute.min(24 * 60 - 1);
    Time::constant((m / 60) as i8, (m % 60) as i8, 0, 0)
}

/// The first run of `rule` after `from`; for a one-time rule, its time.
pub fn next_run(rule: Rule, from: Millis, zone: &Zone) -> Millis {
    let (minute, fits): (u16, Box<dyn Fn(Weekday) -> bool>) = match rule {
        Rule::Once { at } => return at,
        Rule::Day { minute } => (minute, Box::new(|_| true)),
        Rule::Weekdays { minute } => (
            minute,
            Box::new(|d| !matches!(d, Weekday::Saturday | Weekday::Sunday)),
        ),
        Rule::Week { day, minute } => (
            minute,
            Box::new(move |d| d.to_sunday_zero_offset() as u8 == day),
        ),
    };
    let mut date = zone.at(from).date();
    for _ in 0..9 {
        if fits(date.weekday())
            && let Some(at) = zone.ms(date.to_datetime(clock(minute)))
            && at > from
        {
            return at;
        }
        date = match date.tomorrow() {
            Ok(d) => d,
            Err(_) => break,
        };
    }
    from + 24 * 60 * MINUTE
}

/// "7:00 AM".
pub fn time_label(at: Millis, zone: &Zone) -> String {
    minute_label(zone.minute(at))
}

/// "7:00 AM" for minutes after midnight.
pub fn minute_label(minute: u16) -> String {
    let (h, m) = (minute / 60 % 24, minute % 60);
    let half = if h < 12 { "AM" } else { "PM" };
    let h = match h % 12 {
        0 => 12,
        h => h,
    };
    format!("{h}:{m:02} {half}")
}

/// Minutes after midnight from what the person typed in a time field: "9", "9:30", "7:15 pm",
/// "19:15".
pub fn read_minute(text: &str) -> Option<u16> {
    let t = text.trim().to_lowercase();
    let (t, half) = match (t.strip_suffix("am"), t.strip_suffix("pm")) {
        (Some(t), _) => (t.trim().to_string(), Some(0)),
        (_, Some(t)) => (t.trim().to_string(), Some(12)),
        _ => (t, None),
    };
    let (h, m) = t.split_once([':', '.']).unwrap_or((&t, "0"));
    let (h, m): (u16, u16) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
    let h = match half {
        Some(add) if (1..=12).contains(&h) => h % 12 + add,
        None if h < 24 => h,
        _ => return None,
    };
    (m < 60).then_some(h * 60 + m)
}

/// "Today", "Tomorrow", "Yesterday", "Friday" within the coming week, else "Dec 28".
pub fn day_label(at: Millis, now: Millis, zone: &Zone) -> String {
    let (day, today) = (zone.at(at).date(), zone.at(now).date());
    let days = today
        .until(day)
        .map(|s: Span| s.get_days())
        .unwrap_or_default();
    match days {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        2..=6 => day_name(day.weekday()).into(),
        _ if day.year() != today.year() => day.strftime("%b %-d, %Y").to_string(),
        _ => day.strftime("%b %-d").to_string(),
    }
}

/// "Today, 7:00 AM".
pub fn moment_label(at: Millis, now: Millis, zone: &Zone) -> String {
    format!("{}, {}", day_label(at, now, zone), time_label(at, zone))
}

/// [`moment_label`] inside a sentence: "today, 7:00 AM".
pub fn moment_in_words(at: Millis, now: Millis, zone: &Zone) -> String {
    in_words(&moment_label(at, now, zone))
}

/// A label from here, as it reads inside a sentence.
pub fn in_words(label: &str) -> String {
    for w in ["Today", "Tomorrow", "Yesterday", "Every", "Weekdays"] {
        if let Some(rest) = label.strip_prefix(w) {
            return format!("{}{rest}", w.to_lowercase());
        }
    }
    label.to_string()
}

fn day_name(d: Weekday) -> &'static str {
    DAYS[d.to_sunday_zero_offset() as usize]
}

/// The days as the forms list them; the place is the day's number.
pub const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// How often, without the time: "Weekdays", "Every Friday", "Once".
pub fn rule_days(rule: Rule) -> String {
    match rule {
        Rule::Once { .. } => "Once".into(),
        Rule::Day { .. } => "Every day".into(),
        Rule::Weekdays { .. } => "Weekdays".into(),
        Rule::Week { day, .. } => format!("Every {}", DAYS[usize::from(day % 7)]),
    }
}

/// "Weekdays, 7:00 AM", or "Tomorrow, 9:00 AM" for a one-time rule.
pub fn rule_label(rule: Rule, now: Millis, zone: &Zone) -> String {
    match rule {
        Rule::Once { at } => moment_label(at, now, zone),
        Rule::Day { minute } | Rule::Weekdays { minute } | Rule::Week { minute, .. } => {
            format!("{}, {}", rule_days(rule), minute_label(minute))
        }
    }
}

/// A time found in what the person typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub rule: Rule,
    /// The words without the time, starting with a capital: what should run.
    pub rest: String,
    /// The words start with the time, as when it is what the person asks for ("every morning, …").
    pub leads: bool,
}

/// Reads a time out of `text`. `None` for a question, or when it names no time.
pub fn scan(text: &str, now: Millis, zone: &Zone) -> Option<Found> {
    if text.trim_end().ends_with('?') {
        return None;
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let plain: Vec<String> = words.iter().map(|w| bare(w)).collect();
    let at = |i: usize| plain.get(i).map(String::as_str).unwrap_or("");
    let mut used = vec![false; words.len()];

    let every = find_every(&at, words.len());
    let once = if every.is_none() {
        find_once(&at, words.len())
    } else {
        None
    };
    for (from, n) in [
        every.as_ref().map(|e| (e.from, e.len)),
        once.as_ref().map(|o| (o.from, o.len)),
    ]
    .into_iter()
    .flatten()
    {
        used[from..from + n].fill(true);
    }
    let day_known = every.is_some() || once.is_some();
    let clock = find_clock(&at, &used, day_known);
    if let Some(c) = &clock {
        used[c.from..c.from + c.len].fill(true);
    }
    if !day_known && clock.is_none() {
        return None;
    }

    let part = every
        .as_ref()
        .map(|e| e.part)
        .or(once.as_ref().map(|o| o.part))
        .unwrap_or(Part::None);
    let minute = match &clock {
        Some(c) => c.minute(part)?,
        None => part.usual() * 60,
    };
    let rule = match (every, once) {
        (Some(e), _) => match e.how {
            Every::Day => Rule::Day { minute },
            Every::Weekday => Rule::Weekdays { minute },
            Every::On(day) => Rule::Week { day, minute },
        },
        (None, once) => {
            let today = zone.at(now).date();
            let on = |days: i64| {
                let d = today.checked_add(Span::new().days(days)).ok()?;
                zone.ms(d.to_datetime(self::clock(minute)))
            };
            let at = match once.map(|o| o.day) {
                Some(Day::In(ms)) => now + ms,
                Some(Day::InDays(n)) => on(n)?,
                Some(Day::Tomorrow) => on(1)?,
                Some(Day::Next(day)) => {
                    let ahead = (i64::from(day) - i64::from(zone.weekday(now))).rem_euclid(7);
                    on(if ahead == 0 { 7 } else { ahead })?
                }
                Some(Day::Today) | None => {
                    let t = on(0)?;
                    if t > now { t } else { on(1)? }
                }
            };
            Rule::Once { at }
        }
    };
    let rest: Vec<&str> = words
        .iter()
        .zip(&used)
        .filter(|(_, used)| !**used)
        .map(|(w, _)| *w)
        .collect();
    Some(Found {
        rule,
        rest: tidy(&rest.join(" "), text),
        leads: used.first() == Some(&true),
    })
}

/// The words left once the time is out, or all of them when almost nothing is left.
fn tidy(rest: &str, whole: &str) -> String {
    let mut s = rest
        .trim_matches(|c: char| c.is_whitespace() || ",.;:".contains(c))
        .to_string();
    for lead in ["please ", "then ", "and "] {
        if s.len() > lead.len() && s.is_char_boundary(lead.len()) {
            let (head, tail) = s.split_at(lead.len());
            if head.eq_ignore_ascii_case(lead) {
                s = tail.trim_start().to_string();
            }
        }
    }
    if s.chars().count() < 3 {
        s = whole.trim().to_string();
    }
    let mut c = s.chars();
    match c.next() {
        Some(first) => first.to_uppercase().chain(c).collect(),
        None => s,
    }
}

fn bare(w: &str) -> String {
    w.trim_matches(|c: char| ",.;:!()\"“”".contains(c))
        .to_lowercase()
}

/// A part of the day named with the day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    None,
    Morning,
    Afternoon,
    Evening,
    Night,
}

impl Part {
    fn of(w: &str) -> Part {
        match w {
            "morning" => Part::Morning,
            "afternoon" => Part::Afternoon,
            "evening" => Part::Evening,
            "night" => Part::Night,
            _ => Part::None,
        }
    }

    /// The hour it means when no clock time is given.
    fn usual(self) -> u16 {
        match self {
            Part::None => 9,
            Part::Morning => 8,
            Part::Afternoon => 14,
            Part::Evening => 18,
            Part::Night => 21,
        }
    }
}

enum Every {
    Day,
    Weekday,
    On(u8),
}

struct FoundEvery {
    from: usize,
    len: usize,
    how: Every,
    part: Part,
}

fn weekday(w: &str) -> Option<u8> {
    let w = w.strip_suffix('s').unwrap_or(w);
    DAYS.iter()
        .position(|d| d.eq_ignore_ascii_case(w))
        .map(|i| i as u8)
}

fn find_every<'a>(at: &impl Fn(usize) -> &'a str, n: usize) -> Option<FoundEvery> {
    for i in 0..n {
        let found = |len, how, part| {
            // "on weekdays", "on Mondays": the little word goes too.
            let on = i > 0 && at(i - 1) == "on";
            Some(FoundEvery {
                from: i - usize::from(on),
                len: len + usize::from(on),
                how,
                part,
            })
        };
        if matches!(at(i), "every" | "each") {
            let w = at(i + 1);
            let (len, how, part) = match w {
                "day" | "days" => (2, Every::Day, Part::None),
                "weekday" | "weekdays" => (2, Every::Weekday, Part::of(at(i + 2))),
                "week" => (2, Every::On(1), Part::None),
                w if Part::of(w) != Part::None => (2, Every::Day, Part::of(w)),
                w => match weekday(w) {
                    Some(d) => (2, Every::On(d), Part::of(at(i + 2))),
                    None => continue,
                },
            };
            let more = usize::from(part != Part::None && Part::of(w) == Part::None);
            return found(len + more, how, part);
        }
        // "daily at 7", "weekdays at 7": only with a time after it, or it is just a word.
        if at(i + 1) == "at" {
            match at(i) {
                "daily" => return found(1, Every::Day, Part::None),
                "weekdays" => return found(1, Every::Weekday, Part::None),
                "weekly" => return found(1, Every::On(1), Part::None),
                _ => {}
            }
        }
    }
    None
}

enum Day {
    /// Milliseconds from now.
    In(i64),
    InDays(i64),
    Today,
    Tomorrow,
    /// The next one of this weekday.
    Next(u8),
}

struct FoundOnce {
    from: usize,
    len: usize,
    day: Day,
    part: Part,
}

fn find_once<'a>(at: &impl Fn(usize) -> &'a str, n: usize) -> Option<FoundOnce> {
    for i in 0..n {
        let (len, day, part) = match (at(i), at(i + 1)) {
            ("tomorrow", next) => match Part::of(next) {
                Part::None => (1, Day::Tomorrow, Part::None),
                part => (2, Day::Tomorrow, part),
            },
            ("tonight", _) => (1, Day::Today, Part::Night),
            ("this", "evening") => (2, Day::Today, Part::Evening),
            ("later", "today") => (2, Day::Today, Part::Evening),
            ("on" | "next" | "this", w) if weekday(w).is_some() => {
                let day = Day::Next(weekday(w).unwrap_or_default());
                match Part::of(at(i + 2)) {
                    Part::None => (2, day, Part::None),
                    part => (3, day, part),
                }
            }
            ("in", count) => {
                let count: i64 = match count {
                    "a" | "an" | "one" => 1,
                    c => match c.parse() {
                        Ok(c) if (1..=999).contains(&c) => c,
                        _ => continue,
                    },
                };
                let day = match at(i + 2) {
                    "minute" | "minutes" | "min" | "mins" => Day::In(count * MINUTE),
                    "hour" | "hours" => Day::In(count * 60 * MINUTE),
                    "day" | "days" => Day::InDays(count),
                    _ => continue,
                };
                (3, day, Part::None)
            }
            _ => continue,
        };
        return Some(FoundOnce {
            from: i,
            len,
            day,
            part,
        });
    }
    None
}

struct Clock {
    from: usize,
    len: usize,
    hour: u16,
    minute: u16,
    half: Option<bool>,
}

impl Clock {
    /// Minutes after midnight. Without AM or PM an hour below 7 means the afternoon, and any
    /// hour does when the words say afternoon, evening or night.
    fn minute(&self, part: Part) -> Option<u16> {
        let mut h = self.hour;
        match self.half {
            Some(true) if h < 12 => h += 12,
            Some(false) if h == 12 => h = 0,
            Some(_) => {}
            None => {
                let late = matches!(part, Part::Afternoon | Part::Evening | Part::Night);
                let small = h > 0 && h < 7 && part != Part::Morning;
                if h < 12 && (late || small) {
                    h += 12;
                }
            }
        }
        (h < 24 && self.minute < 60).then_some(h * 60 + self.minute)
    }
}

/// `7`, `7:30`, `7am`, `7:30pm`: the hour, the minutes, and PM (true) or AM.
fn clock_word(w: &str) -> Option<(u16, Option<u16>, Option<bool>)> {
    let (digits, half) = match w {
        w if w.ends_with("am") => (&w[..w.len() - 2], Some(false)),
        w if w.ends_with("pm") => (&w[..w.len() - 2], Some(true)),
        w => (w, None),
    };
    let short = |s: &str| !s.is_empty() && s.len() <= 2 && s.bytes().all(|b| b.is_ascii_digit());
    match digits.split_once(':') {
        Some((h, m)) if short(h) && m.len() == 2 && short(m) => {
            Some((h.parse().ok()?, Some(m.parse().ok()?), half))
        }
        None if short(digits) => Some((digits.parse().ok()?, None, half)),
        _ => None,
    }
}

fn find_clock<'a>(at: &impl Fn(usize) -> &'a str, used: &[bool], day_known: bool) -> Option<Clock> {
    let n = used.len();
    let read = |i: usize, lead: usize| {
        let free = |i: usize| i < n && !used[i];
        if !free(i) {
            return None;
        }
        let (hour, minute, mut half) = clock_word(at(i))?;
        let mut len = lead + 1;
        if half.is_none() && free(i + 1) {
            half = match at(i + 1) {
                "am" | "a.m" => Some(false),
                "pm" | "p.m" => Some(true),
                _ => None,
            };
            len += usize::from(half.is_some());
        }
        Some((
            Clock {
                from: i - lead,
                len,
                hour,
                minute: minute.unwrap_or(0),
                half,
            },
            minute.is_some() || half.is_some(),
        ))
    };
    for (i, taken) in used.iter().enumerate().take(n) {
        if matches!(at(i), "at" | "by")
            && !taken
            && let Some((c, sure)) = read(i + 1, 1)
            && (sure || (day_known && at(i) == "at"))
        {
            return Some(c);
        }
    }
    if day_known {
        for i in 0..n {
            if let Some((c, _)) = read(i, 0)
                && c.half.is_some()
            {
                return Some(c);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_typed_time_is_read() {
        let read = super::read_minute;
        assert_eq!(read("9"), Some(540));
        assert_eq!(read("7:15 PM"), Some(19 * 60 + 15));
        assert_eq!(read("12:00 am"), Some(0));
        assert_eq!(read("19.15"), Some(19 * 60 + 15));
        assert_eq!(
            (read("25:00"), read("13 pm"), read("soon")),
            (None, None, None)
        );
    }

    use super::*;

    /// Wednesday, December 23, 2026, 10:00 in Kolkata.
    fn now() -> (Millis, Zone) {
        let zone = Zone::named("Asia/Kolkata");
        let at = zone.moment("2026-12-23", 600).unwrap();
        (at, zone)
    }

    fn read(text: &str) -> Option<(String, String)> {
        let (at, zone) = now();
        scan(text, at, &zone).map(|f| (rule_label(f.rule, at, &zone), f.rest))
    }

    fn is(text: &str, when: &str, rest: &str) {
        assert_eq!(
            read(text),
            Some((when.to_string(), rest.to_string())),
            "{text}"
        );
    }

    #[test]
    fn reads_the_times_people_type() {
        is(
            "every weekday at 7, make a tech digest",
            "Weekdays, 7:00 AM",
            "Make a tech digest",
        );
        is(
            "Send me the plan tomorrow at 9",
            "Tomorrow, 9:00 AM",
            "Send me the plan",
        );
        is(
            "tomorrow morning water the beds",
            "Tomorrow, 8:00 AM",
            "Water the beds",
        );
        is(
            "check the oven in 2 hours",
            "Today, 12:00 PM",
            "Check the oven",
        );
        is("Check it in an hour", "Today, 11:00 AM", "Check it");
        is(
            "review notes on Friday at 5pm",
            "Friday, 5:00 PM",
            "Review notes",
        );
        is(
            "review notes on Wednesday",
            "Dec 30, 9:00 AM",
            "Review notes",
        );
        is(
            "every Monday at 8:30 am plan the week",
            "Every Monday, 8:30 AM",
            "Plan the week",
        );
        is("daily at 6 pm sum up", "Every day, 6:00 PM", "Sum up");
        is(
            "Every evening at 8 read the log",
            "Every day, 8:00 PM",
            "Read the log",
        );
        is(
            "Call the bank by 4:30 pm",
            "Today, 4:30 PM",
            "Call the bank",
        );
        is(
            "tonight list what is open",
            "Today, 9:00 PM",
            "List what is open",
        );
        is(
            "Back up the photos at 9:15 am",
            "Tomorrow, 9:15 AM",
            "Back up the photos",
        );
        is(
            "on weekdays at 7 wake the bot",
            "Weekdays, 7:00 AM",
            "Wake the bot",
        );
        is("in 3 days pay a look", "Saturday, 9:00 AM", "Pay a look");
    }

    #[test]
    fn leaves_other_words_alone() {
        for text in [
            "What runs every weekday at 7?",
            "Plan the garden",
            "Look at 7 pages",
            "a daily digest layout",
            "Meet in Pune",
            "Set the limit to 4:3",
            "Every file in the folder",
            "",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn the_next_run_follows_the_rule() {
        let (at, zone) = now();
        let say = |r: Rule, from| moment_label(next_run(r, from, &zone), at, &zone);
        assert_eq!(say(Rule::Day { minute: 420 }, at), "Tomorrow, 7:00 AM");
        assert_eq!(say(Rule::Day { minute: 660 }, at), "Today, 11:00 AM");
        // From Friday morning a weekday rule goes over the weekend.
        let friday = zone.moment("2026-12-25", 600).unwrap();
        assert_eq!(
            say(Rule::Weekdays { minute: 420 }, friday),
            "Monday, 7:00 AM"
        );
        assert_eq!(
            say(
                Rule::Week {
                    day: 3,
                    minute: 600
                },
                at
            ),
            "Dec 30, 10:00 AM",
            "the run that is now is not the next one"
        );
        assert_eq!(next_run(Rule::Once { at: 5 }, at, &zone), 5);
    }

    #[test]
    fn a_run_keeps_its_clock_time_when_the_clocks_change() {
        let zone = Zone::named("Europe/London");
        let from = zone.moment("2027-03-27", 480).unwrap();
        let next = next_run(Rule::Day { minute: 420 }, from, &zone);
        assert_eq!(zone.minute(next), 420);
        assert_eq!(next - from, 22 * 60 * MINUTE, "the short night");
    }

    #[test]
    fn labels_read_well() {
        let (at, zone) = now();
        assert_eq!(minute_label(0), "12:00 AM");
        assert_eq!(minute_label(12 * 60 + 5), "12:05 PM");
        assert_eq!(moment_in_words(at, at, &zone), "today, 10:00 AM");
        let old = zone.moment("2025-01-02", 60).unwrap();
        assert_eq!(day_label(old, at, &zone), "Jan 2, 2025");
        assert_eq!(rule_days(Rule::Week { day: 5, minute: 0 }), "Every Friday");
        assert_eq!(zone.date(at), "2026-12-23");
    }
}
