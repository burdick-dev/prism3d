use super::*;

#[test]
fn a_mean_keeps_tied_measurements_together_but_not_a_tied_recovery() {
    let rows = vec![
        row(1, 0, measured(0.0)),
        row(2, 1, measured(3.0)),
        row(3, 1, measured(6.0)),
        row(4, 2, measured(12.0)),
        row(5, 3, Reading::Unavailable),
        row(6, 3, measured(15.0)),
        row(7, 4, measured(18.0)),
    ];
    let budget = NonZeroU32::new(5).unwrap();
    let graph = project(rows.clone(), range(0, 5), budget, false, None).unwrap();
    assert!(graph.gaps.is_empty());
    assert_eq!(
        graph.points[0],
        HistoryPoint::Mean {
            over: TimeRange::new(at(0), at(1) + TimeDelta::nanoseconds(1)).unwrap(),
            value: Finite::new(3.0).unwrap(),
            last_target: None,
        }
    );
    assert_eq!(
        graph.points[1..],
        [rows[3], rows[4], rows[5], rows[6]].map(HistoryPoint::Sample)
    );
    assert_eq!(
        project(rows, range(0, 5), NonZeroU32::new(3).unwrap(), false, None),
        Err(ReadError::PointBudget)
    );
}

#[test]
fn tied_readings_do_not_waste_slots_before_or_after_a_dense_run() {
    for (tied, start) in [(0, 1000), (1000, 0)] {
        let mut rows: Vec<_> = (1..=4).map(|id| row(id, tied, measured(20.0))).collect();
        for n in 0..6 {
            rows.push(row(
                n + 5,
                start + i64::try_from(n).unwrap(),
                measured(80.0),
            ));
        }
        rows.sort_by_key(|row| row.observed_at);
        let budget = NonZeroU32::new(6).unwrap();
        let graph = project(rows, range(0, 1006), budget, false, None).unwrap();
        assert_eq!(graph.points.len(), 6);
        let index = if tied == 0 { 0 } else { 5 };
        assert_eq!(
            graph.points[index],
            HistoryPoint::Mean {
                over: TimeRange::new(at(tied), at(tied) + TimeDelta::nanoseconds(1)).unwrap(),
                value: Finite::new(20.0).unwrap(),
                last_target: None,
            }
        );
        assert_eq!(graph.summary.unwrap().mean.get(), 56.0);
    }
}
