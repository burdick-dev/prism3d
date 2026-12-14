//! An imported spool's notes and seller. Prism3D keeps a seller's name but no purchase link, last
//! dried date, flow ratio or pressure advance, so the notes keep those (decision 7): the file's
//! notes, its purchase notes, then each value with no field as a "Label: value" line, those the
//! reader names first and then the file's other values in its order. The seller is the purchase
//! link's site, such as `example.com`.

use crate::import::ImportedSpool;
use crate::spool::filled;

/// The spool's notes, or `None` when the file gives none.
pub(super) fn notes(spool: &ImportedSpool) -> Option<String> {
    let lines: Vec<String> = spool
        .notes
        .iter()
        .chain(&spool.purchase_notes)
        .cloned()
        .chain(labelled(spool))
        .chain(spool.extra.iter().map(|(label, value)| line(label, value)))
        .collect();
    filled(Some(lines.join("\n")))
}

/// The values the reader names that a spool has no field for.
fn labelled(spool: &ImportedSpool) -> impl Iterator<Item = String> {
    [
        ("Purchase link", spool.purchase_link.clone()),
        (
            "Last dried",
            spool.last_dried_on.map(|date| date.to_string()),
        ),
        (
            "Flow ratio",
            spool.flow_ratio.map(|ratio| ratio.to_string()),
        ),
        (
            "Pressure advance",
            spool.pressure_advance.map(|k| k.to_string()),
        ),
        ("Bambu filament ID", spool.bambu_filament_id.clone()),
    ]
    .into_iter()
    .filter_map(|(label, value)| Some(line(label, &value?)))
}

fn line(label: &str, value: &str) -> String {
    format!("{label}: {value}")
}

/// The site of the spool's purchase link, without `www.`, as its seller.
pub(super) fn seller(spool: &ImportedSpool) -> Option<String> {
    let link = spool.purchase_link.as_deref()?;
    let rest = link.split_once("://").map_or(link, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let host = without_port(host).to_ascii_lowercase();
    filled(Some(host.strip_prefix("www.").unwrap_or(&host).to_string()))
}

/// The host without its port: `[2001:db8::1]` keeps the colons inside its brackets.
fn without_port(host: &str) -> &str {
    match host.find(']') {
        Some(end) if host.starts_with('[') => &host[..=end],
        _ => host.split(':').next().unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spool() -> ImportedSpool {
        ImportedSpool {
            source_id: "a1".into(),
            ..ImportedSpool::default()
        }
    }

    #[test]
    fn the_seller_is_the_purchase_links_site() {
        let bought = |link: &str| {
            seller(&ImportedSpool {
                purchase_link: Some(link.into()),
                ..spool()
            })
        };
        assert_eq!(
            bought("https://www.Example.com/item/1?x=2"),
            Some("example.com".into())
        );
        assert_eq!(bought("shop.example/abc"), Some("shop.example".into()));
        assert_eq!(
            bought("https://WWW.Shop.example:8443/abc"),
            Some("shop.example".into())
        );
        assert_eq!(
            bought("https://[2001:db8::1]:8443/item"),
            Some("[2001:db8::1]".into())
        );
        assert_eq!(
            bought("https://me@www.shop.example/abc"),
            Some("shop.example".into())
        );
        assert_eq!(bought("https:///"), None);
        assert_eq!(seller(&spool()), None);
    }

    #[test]
    fn notes_come_first_then_values_with_no_field() {
        let noted = ImportedSpool {
            notes: Some("Dry first".into()),
            purchase_notes: Some("Gift".into()),
            purchase_link: Some("https://example.com/1".into()),
            last_dried_on: chrono::NaiveDate::from_ymd_opt(2026, 1, 2),
            flow_ratio: Some("0.98".parse().expect("ratio")),
            pressure_advance: Some("0.02".parse().expect("k")),
            bambu_filament_id: Some("GFA00".into()),
            extra: vec![("Batch".into(), "B7".into())],
            ..spool()
        };
        assert_eq!(
            notes(&noted).as_deref(),
            Some(
                "Dry first\nGift\nPurchase link: https://example.com/1\nLast dried: 2026-01-02\n\
                 Flow ratio: 0.98\nPressure advance: 0.02\nBambu filament ID: GFA00\nBatch: B7"
            )
        );
        assert_eq!(notes(&spool()), None);
    }
}
