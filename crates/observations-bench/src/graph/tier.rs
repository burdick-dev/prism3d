//! Age dense minutes out of the raw graph, never out of ordered recovery inputs.

use rusqlite::{Connection, Transaction};

use crate::layout::{Layout, MINUTE};
use crate::workload::HOUR;

pub(super) fn create(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(&format!(
        "CREATE TABLE minutes ({}) WITHOUT ROWID;
         CREATE INDEX minutes_time ON minutes(t);",
        Layout::Buckets.columns()
    ))
}

/// Fold one sealed hour. Keep singletons and minutes with an outage at full resolution.
pub(super) fn compact(tx: &Transaction<'_>, start: i64) -> rusqlite::Result<(usize, usize)> {
    let bounds = [start, start + HOUR, MINUTE];
    let minutes = tx.execute(
        "INSERT INTO minutes
         SELECT series, t / ?3 * ?3, count(*), count(value), sum(value), min(value), max(value)
           FROM graph WHERE t >= ?1 AND t < ?2
          GROUP BY series, t / ?3
         HAVING count(*) > 1 AND count(*) = count(value)",
        bounds,
    )?;
    if minutes == 0 {
        return Ok((0, 0));
    }
    let samples = tx.execute(
        "DELETE FROM graph WHERE t >= ?1 AND t < ?2 AND EXISTS (
             SELECT 1 FROM minutes
              WHERE minutes.series = graph.series AND minutes.t = graph.t / ?3 * ?3
         )",
        bounds,
    )?;
    Ok((samples, minutes))
}

// One statement pins one snapshot on both sides of the transition. Only whole
// minutes contribute: a partial bucket cannot supply even an authorized count.
pub(super) const READ: &str = "
    WITH RECURSIVE selected(id) AS (
        SELECT 0 UNION ALL SELECT id + 1 FROM selected WHERE id + 1 < $2
    ), covered(series, t, received, valid, total, lo, hi) AS (
        SELECT series, t, 1, value IS NOT NULL, coalesce(value, 0), value, value
          FROM graph WHERE series IN (SELECT id FROM selected) AND t >= $3 AND t < $4
        UNION ALL
        SELECT series, t, received, valid, total, lo, hi
          FROM minutes WHERE series IN (SELECT id FROM selected) AND t >= $3 AND t <= $4 - 60
    )
    SELECT series, t / $1 AS bin, sum(received), sum(valid), sum(total), min(lo), max(hi)
      FROM covered GROUP BY series, t / $1 ORDER BY series, bin";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Plan, prune};
    use crate::layout::{Point, Summary, Window};
    use crate::sqlite;
    use crate::workload::{Sample, Workload};

    fn sample(series: u32, second: i64, value: Option<i32>) -> Sample {
        Sample {
            series,
            second,
            value,
        }
    }

    #[test]
    fn compaction_commits_both_sides_together_and_prunes_each_row_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = sqlite::create(&dir.path().join("graph.db"), Layout::Samples).unwrap();
        create(&db).unwrap();
        let rows = [
            sample(0, 0, Some(0)),
            sample(0, 30, Some(10)),
            sample(1, 0, Some(5)),
            sample(1, 30, None),
            sample(0, 60, Some(80)),
            sample(0, 3600, Some(4)),
            sample(0, 3630, Some(8)),
        ];
        let tx = db.transaction().unwrap();
        sqlite::insert(&tx, Layout::Samples, &rows).unwrap();
        tx.commit().unwrap();

        let tx = db.transaction().unwrap();
        assert_eq!(compact(&tx, 0).unwrap(), (2, 1));
        tx.rollback().unwrap();
        let tx = db.transaction().unwrap();
        assert_eq!(compact(&tx, 0).unwrap(), (2, 1));
        tx.commit().unwrap();

        let chart =
            |end| sqlite::read_chart(&db, READ, Workload::Dryer, Window::Hours6, end).unwrap();
        let all = chart(21_600);
        assert_eq!(all.len(), 3);
        assert_eq!(
            all[0],
            Point {
                series: 0,
                bin: 0,
                summary: Summary {
                    received: 3,
                    valid: 3,
                    sum: 90,
                    min: Some(0),
                    max: Some(80)
                },
            }
        );
        assert_eq!(
            all[2].summary,
            Summary {
                received: 2,
                valid: 1,
                sum: 5,
                min: Some(5),
                max: Some(5)
            }
        );
        // Start inside the compacted minute. Only the later singleton is covered in bin 0.
        let partial = chart(21_610);
        assert_eq!(partial[0].summary.received, 1);
        assert_eq!(partial[0].summary.sum, 80);
        assert_eq!(
            partial[2].summary,
            Summary {
                received: 1,
                ..Summary::default()
            }
        );
        let early = chart(30);
        assert_eq!(early.len(), 1);
        assert_eq!((early[0].series, early[0].summary.sum), (1, 5));
        assert_eq!(prune(&mut db, Plan::Tiered).unwrap().0, 6);
        assert!(
            sqlite::read_chart(&db, READ, Workload::Dryer, Window::Hours6, 21_600)
                .unwrap()
                .is_empty()
        );
    }
}
