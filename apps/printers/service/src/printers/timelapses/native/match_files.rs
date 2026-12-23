use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Recording, Scan, timelapse};

#[derive(Serialize, Deserialize)]
pub(super) struct Choice {
    id: Uuid,
    #[serde(flatten)]
    file: Recording,
}

pub(super) enum Match {
    Wait(Vec<Choice>),
    Review(Vec<Choice>),
    One(Recording),
}

fn possible(row: &Scan, ended: i64, file: &Recording) -> bool {
    // If a later job started, an undated file could be that job's video.
    // Without a baseline, never offer undated historical footage.
    match file.modified {
        Some(time) => {
            time >= row.started
                && time <= ended + 120
                && row.next_start.is_none_or(|next| time < next)
        }
        None => row.baseline.is_some() && row.next_start.is_none(),
    }
}

fn stable(row: &Scan, candidates: &[Recording]) -> bool {
    !candidates.is_empty()
        && candidates.len() == row.choices.len()
        && candidates
            .iter()
            .all(|f| row.choices.iter().any(|c| &c.file == f))
}

pub(super) fn select(row: &Scan, ended: i64, after: Vec<Recording>) -> Match {
    let before = row.baseline.as_ref().map(|entries| entries.0.as_slice());
    let mut candidates = timelapse::new_recordings(before.unwrap_or_default(), &after);
    candidates.retain(|file| possible(row, ended, file));
    let stable = stable(row, &candidates);
    if stable
        && row.confirmed_end
        && before.is_some()
        && candidates.len() == 1
        && candidates[0].modified.is_some()
    {
        return Match::One(candidates.remove(0));
    }
    let choices = candidates
        .into_iter()
        .map(|file| Choice {
            id: Uuid::new_v4(),
            file,
        })
        .collect();
    if stable {
        Match::Review(choices)
    } else {
        Match::Wait(choices)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::types::Json;

    fn file(name: &str, modified: Option<i64>) -> Recording {
        Recording {
            name: name.to_owned(),
            size: 8192,
            modified,
        }
    }

    fn scan() -> Scan {
        Scan {
            id: Uuid::new_v4(),
            printer_id: Uuid::new_v4(),
            started: 200,
            ended: Some(600),
            baseline: Some(Json(vec![file("existing.mp4", Some(210))])),
            next_start: None,
            confirmed_end: true,
            choices: Json(Vec::new()),
            attempts: 0,
        }
    }

    #[test]
    fn only_a_new_stable_dated_video_can_be_automatically_matched() {
        let mut row = scan();
        let mut list = vec![
            file("existing.mp4", Some(210)),
            file("too_old.avi", Some(100)),
            file("print.mp4", Some(605)),
        ];
        let first = waiting(select(&row, 600, list.clone()));
        assert_eq!(first.len(), 1);
        row.choices = Json(first);
        list[2].size += 500;
        let second = waiting(select(&row, 600, list.clone()));
        row.choices = Json(second);
        assert!(matches!(select(&row,600,list.clone()),Match::One(file) if file.name=="print.mp4"));
        row.confirmed_end = false;
        assert!(matches!(select(&row,600,list.clone()),Match::Review(v) if v.len()==1));
        row.next_start = Some(604);
        assert!(matches!(select(&row,600,list),Match::Wait(v) if v.is_empty()));
    }

    fn waiting(result: Match) -> Vec<Choice> {
        match result {
            Match::Wait(choices) => choices,
            _ => panic!("a listing must stabilize before a recording can be selected"),
        }
    }

    #[test]
    fn ambiguous_and_undated_clips_need_review_not_a_newest_file_guess() {
        let mut row = scan();
        let list = vec![file("one.mp4", None), file("two.avi", Some(530))];
        let first = waiting(select(&row, 600, list.clone()));
        row.choices = Json(first);
        assert!(matches!(select(&row,600,list.clone()),Match::Review(v) if v.len()==2));
        row.baseline = None;
        let first = waiting(select(&row, 600, list.clone()));
        assert_eq!(first.len(), 1);
        row.choices = Json(first);
        assert!(matches!(select(&row,600,list),Match::Review(v) if v.len()==1));
    }
}
