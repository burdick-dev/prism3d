//! A fixed grid bounds the work independent of the camera resolution. Only cell
//! centres inside the clockwise, convex plate outline contribute to a verdict.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::Reference;
use crate::error::{ApiError, ApiResult};
use crate::numbers;

const COLUMNS: u16 = 160;
const ROWS: u16 = 100;
// `From` cannot be called in a constant, and a `u16` always fits a `usize`.
const WIDTH: usize = COLUMNS as usize;
const HEIGHT: usize = ROWS as usize;
type Point = [f64; 2];

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) struct Area([Point; 4]);

fn cross([x, y]: Point, [a, b]: Point, [c, d]: Point) -> f64 {
    (a - x) * (d - y) - (b - y) * (c - x)
}

impl Area {
    pub(super) fn validate(self) -> ApiResult<Self> {
        let p = self.0;
        if p.iter().flatten().all(|v| (0.0..=1.0).contains(v))
            && (0..4).all(|i| cross(p[i], p[(i + 1) % 4], p[(i + 2) % 4]) >= 0.01)
        {
            Ok(self)
        } else {
            Err(ApiError::Refused("area"))
        }
    }

    fn cells(self) -> Vec<usize> {
        centres()
            .enumerate()
            .filter(|&(_, point)| (0..4).all(|j| cross(self.0[j], self.0[(j + 1) % 4], point) > 0.))
            .map(|(i, _)| i)
            .collect()
    }
}

/// Each cell's centre as a fraction of the grid, in the order cells are numbered: along a row,
/// then down.
fn centres() -> impl Iterator<Item = Point> {
    (0..ROWS).flat_map(|row| {
        (0..COLUMNS).map(move |column| {
            [
                (f64::from(column) + 0.5) / f64::from(COLUMNS),
                (f64::from(row) + 0.5) / f64::from(ROWS),
            ]
        })
    })
}

/// Evidence about a single image, never authority to clear or start a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum PlateAdvisory {
    Match,
    Change,
    Lighting,
    Proportions,
    Alignment,
    Unavailable,
}

#[derive(Serialize)]
pub(super) struct ResultView {
    pub(super) verdict: PlateAdvisory,
    reference_id: Option<Uuid>,
    ratio: Option<f64>,
    marks: Vec<usize>,
}

impl ResultView {
    fn unable(verdict: PlateAdvisory) -> Self {
        Self {
            verdict,
            reference_id: None,
            ratio: None,
            marks: Vec::new(),
        }
    }
}

struct Grid {
    aspect: f64,
    /// Each cell's colour, in the order cells are numbered.
    pixels: Vec<[i16; 3]>,
}

impl Grid {
    fn read(bytes: &[u8]) -> Option<Self> {
        let image = crate::jpeg::decode(bytes)?;
        Some(Self {
            aspect: f64::from(image.width()) / f64::from(image.height()),
            pixels: image
                .thumbnail_exact(u32::from(COLUMNS), u32::from(ROWS))
                .into_rgb8()
                .pixels()
                .map(|pixel| pixel.0.map(i16::from))
                .collect(),
        })
    }

    fn rgb(&self, i: usize) -> [i16; 3] {
        self.pixels[i]
    }

    fn light(&self, i: usize) -> i16 {
        let [r, g, b] = self.rgb(i);
        (5 * r + 12 * g + 3 * b) / 20
    }

    /// Mark local brightness and colour shifts after accounting for the
    /// overall exposure. Keep the unadjusted distance to break close ties.
    fn difference(&self, empty: &Self, i: usize, delta: i16) -> (bool, usize) {
        let [r, g, b] = self.rgb(i);
        let [red, green, blue] = empty.rgb(i);
        let [dr, dg, db] = [r - red, g - green, b - blue];
        let distance = usize::from(dr.unsigned_abs() + dg.unsigned_abs() + db.unsigned_abs());
        let hi = dr.max(dg).max(db);
        let lo = dr.min(dg).min(db);
        let changed = (self.light(i) - empty.light(i) - delta).abs() > 16
            || hi - delta > 33
            || lo - delta < -33
            || hi - lo > 39;
        (changed, distance)
    }

    fn usable(&self, cells: &[usize]) -> bool {
        let mut clipped = 0;
        let (mut low, mut high) = (255, 0);
        for &i in cells {
            let l = self.light(i);
            low = low.min(l);
            high = high.max(l);
            if !(24..=242).contains(&l) {
                clipped += 1;
            }
        }
        high - low >= 13 && clipped * 100 <= cells.len() * 45
    }
}

pub(super) fn reference(image: Vec<u8>, area: Area) -> ApiResult<Vec<u8>> {
    if Grid::read(&image).is_some_and(|grid| grid.usable(&area.cells())) {
        Ok(image)
    } else {
        Err(ApiError::Refused("reference_lighting"))
    }
}

struct Difference {
    marks: Vec<usize>,
    residual: usize,
}

impl Difference {
    fn score(&self) -> (usize, usize) {
        (self.marks.len(), self.residual)
    }
}

pub(super) fn assess(bytes: &[u8], references: &[Reference], area: Area) -> ResultView {
    let cells = area.cells();
    let Some(frame) = Grid::read(bytes).filter(|g| g.usable(&cells)) else {
        return ResultView::unable(PlateAdvisory::Lighting);
    };
    let mut reason = PlateAdvisory::Proportions;
    let mut best: Option<(Uuid, Difference)> = None;
    for reference in references {
        let Some(empty) = Grid::read(&reference.image) else {
            continue;
        };
        if (frame.aspect / empty.aspect - 1.).abs() >= 0.025 {
            continue;
        }
        reason = PlateAdvisory::Lighting;
        if let Some(diff) = compare(&frame, &empty, &cells)
            && best
                .as_ref()
                .is_none_or(|(_, prev)| diff.score() < prev.score())
        {
            best = Some((reference.id, diff));
        }
    }
    let Some((id, Difference { marks, .. })) = best else {
        return ResultView::unable(reason);
    };
    let ratio = numbers::count(marks.len()) / numbers::count(cells.len());
    let verdict = if ratio > 0.24 {
        PlateAdvisory::Alignment
    } else if !marks.is_empty() {
        PlateAdvisory::Change
    } else {
        PlateAdvisory::Match
    };
    ResultView {
        verdict,
        reference_id: Some(id),
        ratio: Some(ratio),
        marks,
    }
}

fn compare(frame: &Grid, empty: &Grid, cells: &[usize]) -> Option<Difference> {
    if !empty.usable(cells) {
        return None;
    }
    // Compensate a moderate global exposure shift, not the colour of a new part.
    let mut shifts: Vec<_> = cells
        .iter()
        .map(|&i| frame.light(i) - empty.light(i))
        .collect();
    let delta = *shifts.select_nth_unstable(cells.len() / 2).1;
    if delta.abs() > 48 {
        return None;
    }
    let mut mask = vec![false; WIDTH * HEIGHT];
    let mut residual = 0;
    for &i in cells {
        let (changed, distance) = frame.difference(empty, i, delta);
        mask[i] = changed;
        residual += distance;
    }
    let mut marks: Vec<_> = cells
        .iter()
        .copied()
        .filter(|&i| mask[i] && clustered(&mask, i))
        .collect();
    // A compact patch counts even on a large plate. Discard only tiny noise
    // clusters, so a highlighted obstruction never accompanies a match.
    if marks.len() < 8 && marks.len() * 500 <= cells.len() {
        marks.clear();
    }
    Some(Difference { marks, residual })
}

// Discard isolated JPEG noise. Never join opposite edges of adjacent rows.
fn clustered(mask: &[bool], i: usize) -> bool {
    let (x, y) = (i % WIDTH, i / WIDTH);
    let mut count = 0;
    for row in y.saturating_sub(1)..=(y + 1).min(HEIGHT - 1) {
        for col in x.saturating_sub(1)..=(x + 1).min(WIDTH - 1) {
            count += usize::from(mask[row * WIDTH + col]);
        }
    }
    count >= 3
}

#[cfg(test)]
mod tests;
