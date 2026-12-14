//! Only what the spools added use: a shelf or reusable spool type the import would add for
//! spools that are all left out is not added, and the spools' indices follow.

use super::Commit;
use super::Ref;

/// `commit` with only the places and reusable spool types a spool refers to.
pub(super) fn referenced(mut commit: Commit) -> Commit {
    let places: Vec<usize> = commit
        .spools
        .iter()
        .filter_map(|s| s.place?.added())
        .collect();
    let holders: Vec<usize> = commit
        .spools
        .iter()
        .filter_map(|s| s.holder?.added())
        .collect();
    let (names, place_at) = kept(commit.places, &places);
    let (types, holder_at) = kept(commit.reusable_spools, &holders);
    for spool in &mut commit.spools {
        spool.place = spool.place.map(|place| place.renumbered(&place_at));
        spool.holder = spool.holder.map(|holder| holder.renumbered(&holder_at));
    }
    commit.places = names;
    commit.reusable_spools = types;
    commit
}

/// The entries of `list` at `used`, in order, and where each entry kept now is.
fn kept<T>(list: Vec<T>, used: &[usize]) -> (Vec<T>, Vec<usize>) {
    let mut kept = Vec::new();
    let mut at = Vec::new();
    for (old, entry) in list.into_iter().enumerate() {
        at.push(kept.len());
        if used.contains(&old) {
            kept.push(entry);
        }
    }
    (kept, at)
}

impl Ref {
    fn added(self) -> Option<usize> {
        match self {
            Self::New(at) => Some(at),
            Self::Yours(_) => None,
        }
    }

    fn renumbered(self, at: &[usize]) -> Self {
        match self {
            Self::New(old) => Self::New(at[old]),
            yours => yours,
        }
    }
}
