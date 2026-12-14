//! Spools already in Prism3D, which the import skips, and spools you may have added by hand
//! before, which a person unticks.

use rust_decimal::Decimal;
use serde::Serialize;

use super::HandAdded;
use super::Yours;
use super::filaments::Filament;
use super::filaments::Group;
use super::filaments::Match;
use crate::import::ImportedSpool;

/// A spool the import skips.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AlreadyHere {
    pub source_id: String,
    /// The code of your spool it already is.
    pub code: String,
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
    /// Your spools it looks like, in your order, each with the weight it shares.
    pub yours: Vec<Lookalike>,
}

/// One of your spools a file spool looks like.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Lookalike {
    pub code: String,
    /// The weight they share: the file's net weight when your spool started with it, else what
    /// is left of both.
    pub grams: Decimal,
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
            let here = |code: &String, reason| AlreadyHere {
                source_id: spool.source_id.clone(),
                code: code.clone(),
                reason,
            };
            if let Some(code) = yours.imported.get(&spool.source_id) {
                return Some(here(code, Reason::Imported));
            }
            spool
                .tag_uids
                .iter()
                .find_map(|uid| yours.tags.get(&tag_key(uid)))
                .map(|code| here(code, Reason::Tag))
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
    let mut found: Vec<(usize, Duplicate)> = groups
        .iter()
        .zip(filaments)
        .filter_map(|(group, filament)| Some((group, same_color(yours, matched(filament)?))))
        .flat_map(|(group, same)| {
            let lookalikes = group.members.iter().map(move |at| (*at, &spools[*at]));
            lookalikes
                .filter_map(move |(at, spool)| Some((at, lookalike(spool, &same)?)))
                .collect::<Vec<_>>()
        })
        .collect();
    found.sort_by_key(|(at, _)| *at);
    found.into_iter().map(|(_, duplicate)| duplicate).collect()
}

/// The catalog color a filament matched, if it did.
fn matched(filament: &Filament) -> Option<&str> {
    match &filament.found {
        Match::Matched { color, .. } => Some(&color.id),
        _ => None,
    }
}

fn same_color<'a>(yours: &'a Yours, color_id: &str) -> Vec<&'a HandAdded> {
    yours
        .hand_added
        .iter()
        .filter(|spool| spool.color_id == color_id)
        .collect()
}

/// `spool` as a duplicate of the spools in `same` it looks like, or `None` when it looks like none.
fn lookalike(spool: &ImportedSpool, same: &[&HandAdded]) -> Option<Duplicate> {
    let yours: Vec<Lookalike> = same
        .iter()
        .filter_map(|yours| {
            Some(Lookalike {
                code: yours.code.clone(),
                grams: shared_grams(spool, yours)?.normalize(),
            })
        })
        .collect();
    (!yours.is_empty()).then(|| Duplicate {
        source_id: spool.source_id.clone(),
        yours,
    })
}

/// The weight your spool shares with the file's: it started with the weight the file gives the
/// spool when new, or has as much left. `None` when it looks like neither.
fn shared_grams(spool: &ImportedSpool, yours: &HandAdded) -> Option<Decimal> {
    if spool.net_weight_grams == Some(yours.starting_grams) {
        return Some(yours.starting_grams);
    }
    (spool.remaining_grams == Some(yours.remaining_grams)).then_some(yours.remaining_grams)
}
