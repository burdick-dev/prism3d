//! Conversions between floats and whole numbers that cannot silently wrap or truncate.

use std::time::Duration;

use rust_decimal::Decimal;

/// `value` rounded to the nearest whole number, halves away from zero. None when it is not a
/// number or does not fit `T`.
pub(crate) fn whole<T: TryFrom<Decimal>>(value: f64) -> Option<T> {
    let rounded = Decimal::try_from(value.round()).ok()?;
    T::try_from(rounded).ok()
}

/// A count of whole seconds as a span of time, which can be read as a float. A span never runs
/// backwards, so a count below zero is no time at all.
pub(crate) fn seconds(count: i64) -> Duration {
    Duration::from_secs(u64::try_from(count).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::seconds;
    use super::whole;

    #[test]
    fn a_float_rounds_to_the_nearest_whole_number_with_halves_away_from_zero() {
        assert_eq!(whole::<i64>(5399.4), Some(5399));
        assert_eq!(whole::<i64>(2.5), Some(3));
        assert_eq!(whole::<i32>(-2.5), Some(-3));
        assert_eq!(whole::<i32>(-0.2), Some(0));
    }

    #[test]
    fn a_float_that_is_not_a_number_or_does_not_fit_has_no_whole_number() {
        assert_eq!(whole::<i64>(f64::NAN), None);
        assert_eq!(whole::<i64>(f64::INFINITY), None);
        assert_eq!(whole::<i32>(3_000_000_000.0), None);
        assert_eq!(whole::<i64>(1e40), None);
    }

    #[test]
    fn whole_seconds_become_a_span_and_a_negative_count_is_no_time() {
        assert_eq!(seconds(5400), Duration::from_secs(5400));
        assert_eq!(seconds(5400).as_secs_f64() / 3600.0, 1.5);
        assert_eq!(seconds(-1), Duration::ZERO);
    }
}
