//! Turning stored sessions into the text a user reads.
//!
//! The history window and the CSV export both render the same rows, so the
//! decisions that can be wrong — how a timestamp becomes a local date, what a
//! value the build cannot know looks like, how a CSV field is quoted — live
//! here rather than in the Windows layer, where no test could reach them.

use crate::store::{Store, StoredSession};

/// What a value the build cannot know is printed as.
///
/// A row written before the training scale or the monitor DPI was recorded has
/// no value for it; inventing a number would make two incomparable sessions look
/// comparable.
pub const MISSING: &str = "-";

/// Rows read back from the store, with the two ways there can be nothing to show.
#[derive(Clone, Debug, PartialEq)]
pub enum StoredRows {
    /// Sessions were read; oldest first, as the store returns them.
    Rows(Vec<StoredSession>),
    /// The store was read successfully and holds nothing.
    Empty,
    /// The store could not be read: absent, unopenable, or the read failed.
    Unavailable(String),
}

impl StoredRows {
    /// The number of sessions there are to show.
    pub fn len(&self) -> usize {
        match self {
            StoredRows::Rows(rows) => rows.len(),
            StoredRows::Empty | StoredRows::Unavailable(_) => 0,
        }
    }

    /// Whether there is no session to show, for any reason.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The rows, or an empty slice when there are none.
    pub fn rows(&self) -> &[StoredSession] {
        match self {
            StoredRows::Rows(rows) => rows,
            StoredRows::Empty | StoredRows::Unavailable(_) => &[],
        }
    }
}

/// Read every stored session, telling "nothing stored" apart from "cannot read".
///
/// Both are empty lists to a caller that only wants rows, but the window has to
/// say different things about them, so the difference is kept here instead of
/// being collapsed into an empty `Vec`.
pub fn rows(store: Option<&Store>) -> StoredRows {
    let Some(store) = store else {
        return StoredRows::Unavailable("no database open".to_string());
    };
    match store.read_all() {
        Ok(rows) if rows.is_empty() => StoredRows::Empty,
        Ok(rows) => StoredRows::Rows(rows),
        Err(error) => StoredRows::Unavailable(error),
    }
}

/// One session as a single line: when it started, what it was, what it scored.
pub fn format_row(session: &StoredSession, offset_minutes: i32) -> String {
    let accuracy = match session.accuracy {
        Some(value) => format!("{:.0}%", value * 100.0),
        None => MISSING.to_string(),
    };
    let mean = match session.mean_reaction_ms {
        Some(ms) => format!("{ms} ms"),
        None => MISSING.to_string(),
    };
    let scale = match session.sensitivity_scale {
        Some(value) => format!("{value:.1} px/deg"),
        None => MISSING.to_string(),
    };
    let dpi = match session.monitor_dpi {
        Some(value) => format!("{value} dpi"),
        None => MISSING.to_string(),
    };
    format!(
        "{}  {}  {}/{}  准确率 {}  反应 {}  {}  {}  {}  {} 次尝试",
        format_local(session.started_at_ms, offset_minutes),
        session.mode,
        session.hits,
        session.misses,
        accuracy,
        mean,
        format_duration(session.duration_ms),
        scale,
        dpi,
        session.hits + session.misses
    )
}

/// A session's capturing duration as minutes and seconds.
pub fn format_duration(duration_ms: u64) -> String {
    format!("{}:{:02}", duration_ms / 60_000, (duration_ms / 1_000) % 60)
}

/// How long the whole history is, and how good its best session was.
///
/// Shown in the window title so the list itself can stay one line per session.
pub fn summary(rows: &[StoredSession]) -> String {
    if rows.is_empty() {
        return "暂无记录".to_string();
    }
    let best =
        rows.iter()
            .filter_map(|session| session.accuracy)
            .fold(None::<f64>, |best, value| match best {
                Some(best) if best >= value => Some(best),
                _ => Some(value),
            });
    let attempts: u64 = rows
        .iter()
        .map(|session| session.hits + session.misses)
        .sum();
    match best {
        Some(best) => format!(
            "共 {} 局 · 最佳准确率 {:.0}% · 合计 {attempts} 次尝试",
            rows.len(),
            best * 100.0
        ),
        None => format!("共 {} 局 · 合计 {attempts} 次尝试", rows.len()),
    }
}

/// Every session as CSV, header first, oldest first.
///
/// The columns match the list: what a row is, when it happened, and what it
/// scored. Values the build cannot know are written as an empty field so a
/// spreadsheet treats them as blank rather than as text.
pub fn csv(rows: &[StoredSession], offset_minutes: i32) -> String {
    let mut text = String::from(
        "started_at,mode,hits,misses,accuracy,mean_reaction_ms,duration_ms,sensitivity_scale,monitor_dpi\n",
    );
    for session in rows {
        let fields = [
            format_local(session.started_at_ms, offset_minutes),
            session.mode.clone(),
            session.hits.to_string(),
            session.misses.to_string(),
            session
                .accuracy
                .map(|value| format!("{value:.3}"))
                .unwrap_or_default(),
            session
                .mean_reaction_ms
                .map(|ms| ms.to_string())
                .unwrap_or_default(),
            session.duration_ms.to_string(),
            session
                .sensitivity_scale
                .map(|value| format!("{value:.2}"))
                .unwrap_or_default(),
            session
                .monitor_dpi
                .map(|dpi| dpi.to_string())
                .unwrap_or_default(),
        ];
        let line = fields
            .iter()
            .map(|field| quote(field))
            .collect::<Vec<_>>()
            .join(",");
        text.push_str(&line);
        text.push('\n');
    }
    text
}

/// A CSV field, quoted only when it has to be.
fn quote(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

/// A unix timestamp as `YYYY-MM-DD HH:MM` at a fixed offset from UTC.
///
/// The offset is supplied by the caller rather than read here, so the
/// conversion is testable with any time zone. Minutes are truncated: the list
/// is a record of sessions, not a timer.
pub fn format_local(started_at_ms: u64, offset_minutes: i32) -> String {
    let shifted = started_at_ms as i64 + i64::from(offset_minutes) * 60_000;
    // Floor division, so a negative offset does not move the day forward.
    let days = shifted.div_euclid(86_400_000);
    let millis_of_day = shifted.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let minutes_of_day = millis_of_day / 60_000;
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        minutes_of_day / 60,
        minutes_of_day % 60
    )
}

/// A reading of a wall clock, as the platform reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WallClock {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// How far local time is ahead of UTC, in minutes, from two readings taken at
/// the same moment.
///
/// The offset is resolved once per view instead of being stored with each
/// session, so a history reviewed in a different time zone still renders in the
/// time zone it is read in. Readings that straddle midnight are handled by
/// converting both to whole seconds first.
pub fn offset_minutes(local: WallClock, utc: WallClock) -> i32 {
    let delta = seconds_since_epoch(local) - seconds_since_epoch(utc);
    // Round to the nearest minute: a time zone is never off by seconds, but the
    // two conversions can be a fraction apart in principle.
    let minutes = if delta >= 0 {
        (delta + 30) / 60
    } else {
        (delta - 30) / 60
    };
    minutes as i32
}

/// A wall-clock reading as whole seconds since 1970-01-01 in that reading's frame.
fn seconds_since_epoch(clock: WallClock) -> i64 {
    let days = days_from_civil(clock.year, clock.month, clock.day);
    days * 86_400
        + i64::from(clock.hour) * 3_600
        + i64::from(clock.minute) * 60
        + i64::from(clock.second)
}

/// A civil date as days since 1970-01-01, the inverse of [`civil_from_days`].
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = i64::from(month);
    let day_of_year =
        (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Days since 1970-01-01 as a civil date.
///
/// Howard Hinnant's `civil_from_days`, which is exact for the whole proleptic
/// Gregorian calendar and needs no dependency.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(started_at_ms: u64, mode: &str, hits: u64, misses: u64) -> StoredSession {
        StoredSession {
            schema_version: 3,
            mode: mode.to_string(),
            started_at_ms,
            duration_ms: 65_000,
            hits,
            misses,
            accuracy: Some(0.8),
            mean_reaction_ms: Some(420),
            sensitivity_scale: Some(70.0),
            monitor_dpi: Some(96),
        }
    }

    #[test]
    fn the_epoch_and_offsets_render_exactly() {
        assert_eq!(format_local(0, 0), "1970-01-01 00:00");
        assert_eq!(format_local(0, 60), "1970-01-01 01:00");
        assert_eq!(format_local(0, -60), "1969-12-31 23:00");
        assert_eq!(format_local(0, 480), "1970-01-01 08:00");
        assert_eq!(format_local(0, -330), "1969-12-31 18:30");
    }

    #[test]
    fn a_leap_day_and_a_year_boundary_are_not_rounded() {
        // 2024-02-29 12:34 UTC.
        assert_eq!(format_local(1_709_210_040_000, 0), "2024-02-29 12:34");
        // One minute before 2025 begins, at UTC+9 that is already next year.
        assert_eq!(format_local(1_735_689_540_000, 0), "2024-12-31 23:59");
        assert_eq!(format_local(1_735_689_540_000, 540), "2025-01-01 08:59");
        // And at UTC-5 it is still the day before.
        assert_eq!(format_local(1_735_689_540_000, -300), "2024-12-31 18:59");
    }

    #[test]
    fn a_complete_row_names_every_measured_value() {
        let line = format_row(&session(1_735_689_540_000, "classic", 12, 3), 0);
        assert!(
            line.starts_with("2024-12-31 23:59  classic  12/3  准确率 80%"),
            "{line}"
        );
        assert!(line.contains("反应 420 ms"), "{line}");
        assert!(line.contains("1:05"), "{line}");
        assert!(line.contains("70.0 px/deg"), "{line}");
        assert!(line.contains("96 dpi"), "{line}");
        assert!(line.contains("15 次尝试"), "{line}");
    }

    #[test]
    fn a_value_the_build_cannot_know_prints_as_a_placeholder() {
        let mut row = session(1_735_689_540_000, "classic", 1, 0);
        row.accuracy = None;
        row.mean_reaction_ms = None;
        row.sensitivity_scale = None;
        row.monitor_dpi = None;
        let line = format_row(&row, 0);
        assert!(line.contains(&format!("准确率 {MISSING}")), "{line}");
        assert!(line.contains(&format!("反应 {MISSING}")), "{line}");
        assert!(line.contains(&format!("{MISSING}  {MISSING}")), "{line}");
        // No invented figure survives anywhere in the line.
        assert!(!line.contains("0.0 px/deg"), "{line}");
        assert!(!line.contains("0 dpi"), "{line}");
    }

    #[test]
    fn a_row_with_no_attempts_still_renders() {
        let mut row = session(0, "classic", 0, 0);
        row.accuracy = None;
        row.mean_reaction_ms = None;
        let line = format_row(&row, 0);
        assert!(line.contains("0 次尝试"), "{line}");
        assert!(line.contains("准确率 -"), "{line}");
    }

    #[test]
    fn the_summary_counts_sessions_and_names_the_best_accuracy() {
        assert_eq!(summary(&[]), "暂无记录");
        let rows = [session(0, "classic", 3, 1), session(1, "classic", 1, 0)];
        let text = summary(&rows);
        assert!(text.contains("共 2 局"), "{text}");
        assert!(text.contains("最佳准确率 80%"), "{text}");
        assert!(text.contains("5 次尝试"), "{text}");
        let mut unknown = session(0, "classic", 1, 0);
        unknown.accuracy = None;
        assert_eq!(summary(&[unknown]), "共 1 局 · 合计 1 次尝试");
    }

    #[test]
    fn the_csv_names_every_column_and_one_line_per_session() {
        let rows = [
            session(0, "classic", 3, 1),
            session(86_400_000, "classic", 1, 0),
        ];
        let text = csv(&rows, 0);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(
            lines[0],
            "started_at,mode,hits,misses,accuracy,mean_reaction_ms,duration_ms,sensitivity_scale,monitor_dpi"
        );
        assert_eq!(
            lines[1],
            "1970-01-01 00:00,classic,3,1,0.800,420,65000,70.00,96"
        );
        assert_eq!(
            lines[2],
            "1970-01-02 00:00,classic,1,0,0.800,420,65000,70.00,96"
        );
    }

    #[test]
    fn an_empty_history_exports_only_the_header() {
        assert_eq!(csv(&[], 0).lines().count(), 1);
    }

    #[test]
    fn unknown_values_are_empty_csv_fields_rather_than_text() {
        let mut row = session(0, "classic", 1, 0);
        row.accuracy = None;
        row.sensitivity_scale = None;
        row.monitor_dpi = None;
        let text = csv(&[row], 0);
        assert_eq!(
            text.lines().nth(1),
            Some("1970-01-01 00:00,classic,1,0,,420,65000,,")
        );
    }

    #[test]
    fn a_field_needing_quotes_is_quoted() {
        let mut row = session(0, "classic", 1, 0);
        row.mode = "grid,shot".to_string();
        let text = csv(&[row.clone()], 0);
        assert!(text.contains("\"grid,shot\""), "{text}");
        row.mode = "tracking \"wide\"".to_string();
        let text = csv(&[row], 0);
        assert!(text.contains("\"tracking \"\"wide\"\"\""), "{text}");
    }

    #[test]
    fn the_offset_is_the_difference_between_the_two_readings() {
        let local = WallClock {
            year: 2024,
            month: 12,
            day: 4,
            hour: 18,
            minute: 20,
            second: 0,
        };
        let utc = WallClock {
            year: 2024,
            month: 12,
            day: 4,
            hour: 10,
            minute: 20,
            second: 0,
        };
        assert_eq!(offset_minutes(local, utc), 480);
        // Behind UTC, still on the previous day locally.
        let local = WallClock {
            year: 2024,
            month: 12,
            day: 3,
            hour: 23,
            minute: 20,
            second: 0,
        };
        let utc = WallClock {
            year: 2024,
            month: 12,
            day: 4,
            hour: 4,
            minute: 20,
            second: 0,
        };
        assert_eq!(offset_minutes(local, utc), -300);
        // Ahead of UTC across a year boundary: Kathmandu, +5:45.
        let local = WallClock {
            year: 2025,
            month: 1,
            day: 1,
            hour: 0,
            minute: 20,
            second: 0,
        };
        let utc = WallClock {
            year: 2024,
            month: 12,
            day: 31,
            hour: 18,
            minute: 35,
            second: 0,
        };
        assert_eq!(offset_minutes(local, utc), 345);
        // The same reading twice is no offset at all.
        assert_eq!(offset_minutes(utc, utc), 0);
    }

    #[test]
    fn nothing_stored_and_cannot_read_stay_distinguishable() {
        let store = Store::in_memory().expect("open in-memory store");
        assert_eq!(rows(Some(&store)), StoredRows::Empty);
        assert!(rows(None).is_empty());
        assert!(matches!(rows(None), StoredRows::Unavailable(_)));
        assert_eq!(rows(Some(&store)).len(), 0);
    }

    #[test]
    fn rows_come_back_in_the_order_they_were_stored() {
        let store = Store::in_memory().expect("open in-memory store");
        for (started, hits) in [(2_000u64, 1u64), (1_000, 2)] {
            let record = crate::store::SessionRecord {
                result: crate::session::SessionResult {
                    mode: "classic",
                    hits,
                    misses: 0,
                    accuracy: Some(1.0),
                    mean_reaction_ms: Some(300),
                    duration_ms: 1_000,
                    pixels_per_degree: 70.0,
                    scale_limited: false,
                },
                started_at_ms: started,
                monitor_dpi: Some(96),
            };
            store.record(&record).expect("record");
        }
        let read = rows(Some(&store));
        let listed = read.rows();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].hits, 1, "the first recorded session comes first");
        assert_eq!(listed[1].hits, 2);
        assert_eq!(read.len(), 2);
    }
}
