//! Equivalent graph summaries over raw readings and aligned one-minute aggregates.

use std::collections::BTreeMap;
use std::ops::Range;

use crate::workload::{DAY, HOUR, Sample};

pub(crate) const MINUTE: i64 = 60;

#[derive(Clone, Copy)]
pub(crate) enum Layout {
    Samples,
    Buckets,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Summary {
    pub(crate) received: i64,
    pub(crate) valid: i64,
    pub(crate) sum: i64,
    pub(crate) min: Option<i32>,
    pub(crate) max: Option<i32>,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Point {
    pub(crate) series: u32,
    pub(crate) bin: i64,
    pub(crate) summary: Summary,
}

#[derive(Clone, Copy)]
pub(crate) enum Window {
    Hours6,
    Days7,
}

impl Window {
    pub(crate) const ALL: [Self; 2] = [Self::Hours6, Self::Days7];

    pub(crate) fn range(self, end: i64) -> Range<i64> {
        end - self.seconds()..end
    }

    pub(crate) fn seconds(self) -> i64 {
        match self {
            Self::Hours6 => 6 * HOUR,
            Self::Days7 => 7 * DAY,
        }
    }

    pub(crate) fn resolution(self) -> i64 {
        match self {
            Self::Hours6 => 5 * MINUTE,
            Self::Days7 => HOUR,
        }
    }
}

impl Layout {
    pub(crate) const ALL: [Self; 2] = [Self::Samples, Self::Buckets];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Samples => "samples",
            Self::Buckets => "buckets-60s",
        }
    }

    pub(crate) fn columns(self) -> &'static str {
        match self {
            Self::Samples => {
                "series INTEGER NOT NULL, t BIGINT NOT NULL, value INTEGER,
                PRIMARY KEY (series, t)"
            }
            Self::Buckets => {
                "series INTEGER NOT NULL, t BIGINT NOT NULL,
                received INTEGER NOT NULL, valid INTEGER NOT NULL, total BIGINT NOT NULL,
                lo INTEGER, hi INTEGER, PRIMARY KEY (series, t)"
            }
        }
    }

    pub(crate) fn read_sql(self) -> &'static str {
        match self {
            Self::Samples => {
                "WITH RECURSIVE selected(id) AS (
                     SELECT 0 UNION ALL SELECT id + 1 FROM selected WHERE id + 1 < $2
                 )
                 SELECT series, t / $1 AS bin, count(*) AS received, count(value) AS valid,
                        coalesce(sum(value), 0) AS total, min(value) AS lo, max(value) AS hi
                   FROM graph WHERE series IN (SELECT id FROM selected) AND t >= $3 AND t < $4
                  GROUP BY series, t / $1 ORDER BY series, bin"
            }
            Self::Buckets => {
                "WITH RECURSIVE selected(id) AS (
                     SELECT 0 UNION ALL SELECT id + 1 FROM selected WHERE id + 1 < $2
                 )
                 SELECT series, t / $1 AS bin, sum(received) AS received, sum(valid) AS valid,
                        sum(total) AS total, min(lo) AS lo, max(hi) AS hi
                   FROM graph WHERE series IN (SELECT id FROM selected) AND t >= $3 AND t < $4
                  GROUP BY series, t / $1 ORDER BY series, bin"
            }
        }
    }
}

impl Summary {
    pub(crate) fn add(&mut self, value: Option<i32>) {
        self.received += 1;
        if let Some(value) = value {
            self.valid += 1;
            self.sum += i64::from(value);
            self.min = Some(self.min.map_or(value, |v| v.min(value)));
            self.max = Some(self.max.map_or(value, |v| v.max(value)));
        }
    }
}

pub(crate) fn buckets(samples: &[Sample]) -> BTreeMap<(i64, u32), Summary> {
    let mut buckets = BTreeMap::<_, Summary>::new();
    for &Sample {
        second,
        series,
        value,
    } in samples
    {
        buckets
            .entry((second / MINUTE * MINUTE, series))
            .or_default()
            .add(value);
    }
    buckets
}
