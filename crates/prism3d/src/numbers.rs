//! Conversions between floats and integers. `std` has no checked form of them, so each cast is
//! written once here, behind the check that makes it safe.

/// Below 2^127, so a float between this and its negative fits an `i128`.
const LARGEST: f64 = 1.0e38;

/// `value` without its fraction, or nothing when `T` cannot hold that: a NaN, an infinity, or a
/// number outside `T`'s range.
pub(crate) fn truncated<T: TryFrom<i128>>(value: f64) -> Option<T> {
    if !(-LARGEST..=LARGEST).contains(&value) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the range check keeps the value inside an i128, and the caller asked for the fraction to go"
    )]
    let whole = value as i128;
    T::try_from(whole).ok()
}

/// `value` when it is a whole number `T` can hold.
pub(crate) fn whole<T: TryFrom<i128>>(value: f64) -> Option<T> {
    (value.fract() == 0.0).then(|| truncated(value)).flatten()
}

/// A span or a point in time as a float: exact up to 2^53, and the nearest float beyond it.
pub(crate) fn float(value: i64) -> f64 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "the nearest float is what a ratio or a fraction of a second needs"
    )]
    let float = value as f64;
    float
}

/// A count as a float: exact up to 2^53, and the nearest float beyond it.
pub(crate) fn count(value: usize) -> f64 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "the nearest float is what an average or a ratio needs"
    )]
    let float = value as f64;
    float
}

#[cfg(test)]
mod tests {
    use super::count;
    use super::float;
    use super::truncated;
    use super::whole;

    #[test]
    fn a_float_loses_its_fraction_toward_zero() {
        assert_eq!(truncated::<i32>(41.9), Some(41));
        assert_eq!(truncated::<i32>(-41.9), Some(-41));
        assert_eq!(truncated::<u8>(-0.5), Some(0));
    }

    #[test]
    fn a_float_outside_the_integer_type_converts_to_nothing() {
        assert_eq!(truncated::<u8>(256.0), None);
        assert_eq!(truncated::<u32>(-1.0), None);
        assert_eq!(truncated::<i64>(1.0e19), None);
        assert_eq!(truncated::<u64>(1.0e39), None);
    }

    #[test]
    fn a_float_that_is_not_a_number_converts_to_nothing() {
        assert_eq!(truncated::<i64>(f64::NAN), None);
        assert_eq!(truncated::<i64>(f64::INFINITY), None);
        assert_eq!(truncated::<i64>(f64::NEG_INFINITY), None);
    }

    #[test]
    fn a_whole_float_converts_across_the_full_range_of_the_integer_type() {
        assert_eq!(truncated::<u64>(9_223_372_036_854_775_808.0), Some(1 << 63));
        assert_eq!(truncated::<u64>(18_446_744_073_709_551_616.0), None);
    }

    #[test]
    fn only_a_float_without_a_fraction_is_whole() {
        assert_eq!(whole::<u32>(4.0), Some(4));
        assert_eq!(whole::<u32>(4.5), None);
        assert_eq!(whole::<u32>(f64::NAN), None);
    }

    #[test]
    fn an_integer_becomes_the_same_number_as_a_float() {
        assert_eq!(float(-1_700_000_000), -1_700_000_000.0);
        assert_eq!(count(360), 360.0);
    }
}
