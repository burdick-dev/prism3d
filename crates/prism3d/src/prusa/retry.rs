//! Keep only a delay, never raw provider headers.

use reqwest::{Response, header::RETRY_AFTER};
use sqlx::types::chrono::{DateTime, Utc};

use super::Failure;

pub(super) fn limited(response: &Response) -> Failure {
    let delay = response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|header| header.to_str().ok())
        .and_then(|s| seconds(s.trim(), Utc::now()))
        .unwrap_or_default();
    Failure::Limited(delay)
}

fn seconds(value: &str, now: DateTime<Utc>) -> Option<i64> {
    if !value.is_empty() && value.bytes().all(|c| c.is_ascii_digit()) {
        // Bound the interval before adding it to a Postgres timestamp.
        return Some(i64::from(value.parse::<u32>().unwrap_or(u32::MAX)));
    }
    let date = DateTime::<Utc>::from(httpdate::parse_http_date(value).ok()?);
    Some((date.timestamp() - now.timestamp()).max(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_accepts_http_dates_and_delay_seconds() {
        let now = "2030-02-03T04:05:00Z".parse().unwrap();
        assert_eq!(seconds("900", now), Some(900));
        assert_eq!(seconds("Sun, 03 Feb 2030 04:20:00 GMT", now), Some(900));
        assert_eq!(seconds("Sunday, 03-Feb-30 04:20:00 GMT", now), Some(900));
        assert_eq!(seconds("Sun Feb  3 04:20:00 2030", now), Some(900));
        assert_eq!(seconds("Sun, 03 Feb 2030 04:00:00 GMT", now), Some(0));
        assert_eq!(seconds(&"9".repeat(100), now), Some(i64::from(u32::MAX)));
        assert_eq!(seconds("-1", now), None);
        assert_eq!(seconds("nonsense", now), None);
    }
}
