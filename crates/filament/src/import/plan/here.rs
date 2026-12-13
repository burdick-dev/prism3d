//! Spools already in Prism3D, which the import skips, and spools you may have added by hand
//! before, which a person unticks.

use serde::Serialize;

use super::Yours;
use super::filaments::Filament;
use super::filaments::Group;
use super::filaments::Match;
use crate::import::ImportedSpool;

/// A spool the import skips.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AlreadyHere {
    pub source_id: String,
    /// The number of your spool it already is.
    pub number: i64,
    pub reason: Reason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// An earlier import from the same app added it.
    Imported,
    /// One of its tags is linked to that spool.
    Tag,
}

/// A spool in the file that looks like spools you added by hand: the same catalog color and the
/// same weight. It comes in unless a person unticks it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Duplicate {
    pub source_id: String,
    /// Your spools it looks like, by number.
    pub numbers: Vec<i64>,
}

/// A tag's UID as tags are compared: its letters and digits, upper case, so `04:a1:b2` and
/// `04A1B2` are the same tag.
pub fn tag_key(uid: &str) -> String {
    uid.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// The spools an earlier import recorded, then those with a tag linked to one of yours, in file
/// order.
pub(super) fn already_here(spools: &[ImportedSpool], yours: &Yours) -> Vec<AlreadyHere> {
    spools
        .iter()
        .filter_map(|spool| {
            let here = |number: i64, reason| AlreadyHere {
                source_id: spool.source_id.clone(),
                number,
                reason,
            };
            if let Some(number) = yours.imported.get(&spool.source_id) {
                return Some(here(*number, Reason::Imported));
            }
            spool
                .tag_uids
                .iter()
                .find_map(|uid| yours.tags.get(&tag_key(uid)))
                .map(|number| here(*number, Reason::Tag))
        })
        .collect()
}

/// Spools of a filament matched to a catalog color that look like your hand-added spools of it:
/// your spool started with the weight the file gives the spool when new, or has as much left as
/// the file says this one has.
pub(super) fn duplicates(
    spools: &[ImportedSpool],
    groups: &[Group],
    filaments: &[Filament],
    yours: &Yours,
) -> Vec<Duplicate> {
    let mut found: Vec<(usize, Duplicate)> = Vec::new();
    for (group, filament) in groups.iter().zip(filaments) {
        let Match::Matched { color, .. } = &filament.found else {
            continue;
        };
        let same_color: Vec<_> = yours
            .hand_added
            .iter()
            .filter(|spool| spool.color_id == color.id)
            .collect();
        for at in &group.members {
            let spool = &spools[*at];
            let numbers: Vec<i64> = same_color
                .iter()
                .filter(|yours| {
                    spool.net_weight_grams == Some(yours.starting_grams)
                        || spool.remaining_grams == Some(yours.remaining_grams)
                })
                .map(|yours| yours.number)
                .collect();
            if !numbers.is_empty() {
                let source_id = spool.source_id.clone();
                found.push((*at, Duplicate { source_id, numbers }));
            }
        }
    }
    found.sort_by_key(|(at, _)| *at);
    found.into_iter().map(|(_, duplicate)| duplicate).collect()
}
