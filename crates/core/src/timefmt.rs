use jiff::{Span, Timestamp};

const ISO_MILLIS: &str = "%Y-%m-%dT%H:%M:%S%.3fZ";

#[must_use]
pub fn iso_millis(ts: Timestamp) -> String {
    ts.strftime(ISO_MILLIS).to_string()
}

#[must_use]
pub fn rfc3339(ts: Timestamp) -> String {
    let mut out = ts.strftime("%Y-%m-%dT%H:%M:%S").to_string();
    let nanos = ts.subsec_nanosecond();
    if nanos != 0 {
        let fraction = if nanos % 1_000 != 0 {
            format!("{nanos:09}")
        } else if nanos % 1_000_000 != 0 {
            format!("{:06}", nanos / 1_000)
        } else {
            format!("{:03}", nanos / 1_000_000)
        };
        out.push('.');
        out.push_str(&fraction);
    }
    out.push_str("+00:00");
    out
}

pub fn parse_rfc3339(raw: &str) -> Option<Timestamp> {
    raw.parse().ok()
}

pub fn from_millisecond(ms: i64) -> Option<Timestamp> {
    Timestamp::from_millisecond(ms).ok()
}

pub fn civil_utc_ms(dt: jiff::civil::DateTime) -> Option<i64> {
    jiff::tz::Offset::UTC
        .to_timestamp(dt)
        .ok()
        .map(|ts| ts.as_millisecond())
}

fn shifted(ts: Timestamp, span: Result<Span, jiff::Error>, forward: bool) -> Timestamp {
    let span = span.unwrap_or_default();
    let moved = if forward {
        ts.checked_add(span)
    } else {
        ts.checked_sub(span)
    };
    moved.unwrap_or(ts)
}

#[must_use]
pub fn days_before(ts: Timestamp, days: i64) -> Timestamp {
    shifted(ts, Span::new().try_hours(days.saturating_mul(24)), false)
}

#[cfg(test)]
#[must_use]
pub fn hours_before(ts: Timestamp, hours: i64) -> Timestamp {
    shifted(ts, Span::new().try_hours(hours), false)
}

#[must_use]
pub fn minutes_before(ts: Timestamp, minutes: i64) -> Timestamp {
    shifted(ts, Span::new().try_minutes(minutes), false)
}

#[must_use]
pub fn seconds_after(ts: Timestamp, seconds: i64) -> Timestamp {
    shifted(ts, Span::new().try_seconds(seconds), true)
}

#[must_use]
pub fn hours_after(ts: Timestamp, hours: i64) -> Timestamp {
    shifted(ts, Span::new().try_hours(hours), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: i64) -> Timestamp {
        Timestamp::from_millisecond(ms).unwrap()
    }

    #[test]
    fn iso_millis_keeps_the_persisted_shape() {
        assert_eq!(iso_millis(at(0)), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_millis(at(1734244800123)), "2024-12-15T06:40:00.123Z");
        assert_eq!(iso_millis(at(1734244800000)), "2024-12-15T06:40:00.000Z");
        assert_eq!(iso_millis(at(-1)), "1969-12-31T23:59:59.999Z");
    }

    #[test]
    fn rfc3339_keeps_the_legacy_fraction_and_offset() {
        assert_eq!(rfc3339(at(1734244800123)), "2024-12-15T06:40:00.123+00:00");
        assert_eq!(rfc3339(at(1734244800000)), "2024-12-15T06:40:00+00:00");
        assert_eq!(
            rfc3339(Timestamp::new(1734244800, 123_456).unwrap()),
            "2024-12-15T06:40:00.000123456+00:00"
        );
        assert_eq!(
            rfc3339(Timestamp::new(1734244800, 123_456_789).unwrap()),
            "2024-12-15T06:40:00.123456789+00:00"
        );
    }

    #[test]
    fn rfc3339_round_trips_through_the_parser() {
        let ts = Timestamp::new(1734244800, 123_456_789).unwrap();
        assert_eq!(parse_rfc3339(&rfc3339(ts)), Some(ts));
        let milli = at(1734244800123);
        assert_eq!(parse_rfc3339(&iso_millis(milli)), Some(milli));
        assert_eq!(parse_rfc3339("not-a-timestamp"), None);
    }

    #[test]
    fn shifts_move_by_the_requested_amount() {
        let base = at(1734244800123);
        assert_eq!(days_before(base, 3), at(1733985600123));
        assert_eq!(hours_before(base, 5), at(1734226800123));
        assert_eq!(minutes_before(base, 90), at(1734239400123));
        assert_eq!(seconds_after(base, 172_800), at(1734417600123));
        assert_eq!(hours_after(base, 72), at(1734504000123));
    }

    #[test]
    fn out_of_range_shifts_leave_the_instant_untouched() {
        let base = at(1734244800123);
        assert_eq!(days_before(base, i64::MAX), base);
        assert_eq!(seconds_after(base, i64::MAX), base);
        assert_eq!(hours_after(base, i64::MAX), base);
    }

    #[test]
    fn civil_utc_ms_reads_naive_stamps_as_utc() {
        let dt = jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M:%S%.f", "2024-12-15 06:40:00.123")
            .unwrap();
        assert_eq!(civil_utc_ms(dt), Some(1734244800123));
        assert_eq!(
            civil_utc_ms(jiff::civil::date(2024, 6, 5).at(0, 0, 0, 0)),
            Some(1717545600000)
        );
    }
}
