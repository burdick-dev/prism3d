use std::num::NonZeroU32;

use prism3d_contracts::observations::measurements_v1::{
    CoverageGap, Finite, GapReason, HistoryPoint, HistorySlice, Observation, Quality, ReadError,
    Reading, Summary, TimeRange,
};

/// Project one authorized series in observation-time and acceptance order.
///
/// # Errors
/// Returns `PointBudget` if the raw samples and outage spans do not all fit.
pub(crate) fn project(
    rows: Vec<Observation>,
    range: TimeRange,
    budget: NonZeroU32,
    starts_unavailable: bool,
) -> Result<HistorySlice, ReadError> {
    let mut gaps = Vec::new();
    let mut record_outage = |start, end| {
        // Recovery at the same instant leaves a marker but no uncovered span.
        if let Some(over) = TimeRange::new(start, end) {
            gaps.push(CoverageGap {
                over,
                reason: GapReason::Outage,
            });
        }
    };
    let mut outage = starts_unavailable.then_some(range.start());
    for row in &rows {
        if row.reading == Reading::Unavailable {
            outage.get_or_insert(row.observed_at);
        } else if let Some(start) = outage.take() {
            record_outage(start, row.observed_at);
        }
    }
    if let Some(start) = outage {
        record_outage(start, range.end());
    }

    if rows.len() + gaps.len() > usize::try_from(budget.get()).unwrap_or(usize::MAX) {
        return Err(ReadError::PointBudget);
    }
    Ok(HistorySlice {
        summary: summary(&rows),
        points: rows.into_iter().map(HistoryPoint::Sample).collect(),
        gaps,
    })
}

fn summary(rows: &[Observation]) -> Option<Summary> {
    let measured = rows.iter().filter_map(|row| match row.reading {
        Reading::Available {
            quality: Quality::Measured,
            value,
            ..
        } => Some(value),
        Reading::Available {
            quality: Quality::Estimated,
            ..
        }
        | Reading::Unavailable => None,
    });
    let mut values = measured.clone();
    let mut min = values.next()?;
    let mut max = min;
    let mut count = NonZeroU32::MIN;
    for value in values {
        count = count
            .checked_add(1)
            .expect("every sample fits the u32 budget");
        if value.get() < min.get() {
            min = value;
        }
        if value.get() > max.get() {
            max = value;
        }
    }

    // Reserve headroom for the whole batch, not for the largest value's
    // exponent. A power of two keeps the scaling exact for normal results.
    let n = f64::from(count.get());
    let scale = 2.0 * f64::from(count.get().next_power_of_two());
    let mut sum: f64 = 0.0;
    let mut correction = 0.0;
    for value in measured {
        let term = value.get() / scale;
        let next = sum + term;
        let lost = if sum.abs() >= term.abs() {
            (sum - next) + term
        } else {
            (term - next) + sum
        };
        // Keep compensation in the original units, including any low bits
        // lost when a tiny term rounded to a subnormal or zero.
        correction += lost * scale + (value.get() - term * scale);
        sum = next;
    }
    let mean = (sum / (n / scale) + correction / n).clamp(min.get(), max.get());
    Some(Summary {
        count: count.into(),
        mean: Finite::new(mean).expect("the bounded mean lies between finite extrema"),
        min,
        max,
    })
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Utc};
    use prism3d_contracts::observations::measurements_v1::{Capability, Series};
    use uuid::Uuid;

    use super::*;

    fn at(second: i64) -> DateTime<Utc> {
        DateTime::from_timestamp_secs(second).unwrap()
    }

    fn range(start: i64, end: i64) -> TimeRange {
        TimeRange::new(at(start), at(end)).unwrap()
    }

    fn row(id: u128, second: i64, reading: Reading) -> Observation {
        Observation {
            series: Series {
                source: Uuid::from_u128(10).into(),
                generation: Uuid::from_u128(11).into(),
                device: Uuid::from_u128(12).into(),
                capability: Capability::Power,
                channel: Uuid::from_u128(13).into(),
            },
            id: Uuid::from_u128(id).into(),
            observed_at: at(second),
            reading,
        }
    }

    fn measured(watts: f64) -> Reading {
        Reading::Available {
            value: Finite::new(watts).unwrap(),
            target: None,
            quality: Quality::Measured,
        }
    }

    fn estimate() -> Reading {
        Reading::Available {
            value: Finite::new(80.0).unwrap(),
            target: Finite::new(100.0),
            quality: Quality::Estimated,
        }
    }

    #[test]
    fn zero_counts_but_estimates_and_targets_are_display_only() {
        let rows = [
            row(3, 0, measured(0.0)),
            row(2, 0, estimate()),
            row(1, 4, measured(12.0)),
        ];
        let slice = project(rows.to_vec(), range(0, 5), NonZeroU32::MAX, false).unwrap();
        assert_eq!(slice.points, rows.map(HistoryPoint::Sample));
        assert_eq!(
            slice.summary,
            Some(Summary {
                count: 2_u64.try_into().unwrap(),
                mean: Finite::new(6.0).unwrap(),
                min: Finite::new(0.0).unwrap(),
                max: Finite::new(12.0).unwrap(),
            })
        );
        assert!(slice.gaps.is_empty());
    }

    #[test]
    fn repeated_outages_end_at_an_estimate_or_the_exclusive_end() {
        let rows = vec![
            row(1, 1, Reading::Unavailable),
            row(2, 2, Reading::Unavailable),
            row(3, 3, estimate()),
            row(4, 4, Reading::Unavailable),
        ];
        let slice = project(rows, range(0, 7), NonZeroU32::new(6).unwrap(), false).unwrap();
        assert_eq!(
            slice.gaps,
            [
                CoverageGap {
                    over: range(1, 3),
                    reason: GapReason::Outage,
                },
                CoverageGap {
                    over: range(4, 7),
                    reason: GapReason::Outage,
                },
            ]
        );
        assert_eq!(slice.summary, None);
    }

    #[test]
    fn acceptance_order_decides_whether_an_outage_is_still_open() {
        let down = row(1, 2, Reading::Unavailable);
        let up = row(2, 2, measured(0.0));
        let budget = NonZeroU32::new(2).unwrap();
        let recovered = project(vec![down, up], range(0, 3), budget, false).unwrap();
        assert_eq!(
            recovered.points,
            [HistoryPoint::Sample(down), HistoryPoint::Sample(up)]
        );
        assert!(recovered.gaps.is_empty());
        assert_eq!(
            project(vec![up, down], range(0, 3), budget, false),
            Err(ReadError::PointBudget)
        );
        assert_eq!(
            project(vec![down, up], range(0, 3), NonZeroU32::MIN, false),
            Err(ReadError::PointBudget)
        );
    }

    #[test]
    fn silence_is_neither_an_outage_nor_a_measurement() {
        assert_eq!(
            project(vec![], range(0, 1), NonZeroU32::MIN, false),
            Ok(HistorySlice {
                points: vec![],
                gaps: vec![],
                summary: None,
            })
        );
    }

    #[test]
    fn repeated_and_opposite_extremes_keep_a_finite_mean() {
        let high = row(1, 0, measured(f64::MAX));
        let another = row(2, 1, measured(f64::MAX));
        let low = row(3, 2, measured(f64::MIN));
        let small = row(4, 1, measured(3.0));
        let mean = |rows| {
            project(rows, range(0, 3), NonZeroU32::MAX, false)
                .unwrap()
                .summary
                .unwrap()
                .mean
                .get()
        };
        assert_eq!(mean(vec![high, another]), f64::MAX);
        assert_eq!(mean(vec![high, low]), 0.0);
        assert!((mean(vec![high, small, low]) - 1.0).abs() <= f64::EPSILON);
        let tiny = row(5, 1, measured(1e-20));
        let expected = 1e-20 / 3.0;
        assert!((mean(vec![high, tiny, low]) - expected).abs() <= expected * f64::EPSILON);
        let subnormal = row(6, 0, measured(f64::from_bits(1)));
        assert_eq!(
            mean(vec![high, subnormal, subnormal, subnormal, low]),
            f64::from_bits(1)
        );
    }
}
