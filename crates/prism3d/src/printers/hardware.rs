//! Hardware evidence shared by PrusaLink and Prusa Connect, not a permission.

use sha2::{Digest, Sha256};

/// Both protocols use these spellings. Do not choose between conflicting reports.
pub(crate) fn reported_hardware(info: &serde_json::Value) -> Option<[u8; 32]> {
    use serde_json::Value;
    let serial = match (&info["serial"], &info["serial_number"]) {
        (Value::Null, value) | (value, Value::Null) => value,
        (left, right) if left == right => left,
        _ => return None,
    };
    prusa_hardware(serial.as_str()?)
}

/// Only call with a serial reported by an authenticated printer or provider.
/// Keep the exact spelling: an uncertain match is worse than no match.
fn prusa_hardware(serial: &str) -> Option<[u8; 32]> {
    if !reliable_serial(serial) {
        return None;
    }
    let mut hash = Sha256::new();
    hash.update(b"prism3d:prusa:hardware:v1\0");
    hash.update(serial.as_bytes());
    Some(hash.finalize().into())
}

fn reliable_serial(serial: &str) -> bool {
    // PrusaLink's legacy CZPX and newer SN labels, plus Buddy's board serials.
    if !(12..=23).contains(&serial.len()) || !serial.is_ascii() {
        return false;
    }
    if let Some(body) = serial.strip_prefix("CZPX") {
        return czpx_label(body) && nonzero(body);
    }
    if let Some(body) = serial.strip_prefix("SN") {
        return sn_label(body);
    }
    buddy_serial(serial)
}

fn czpx_label(body: &str) -> bool {
    if digits(body) {
        return body.len() <= 18;
    }
    body.len() == 15
        && digits(&body[..4])
        && &body[4..5] == "X"
        && digits(&body[5..8])
        && &body[8..9] == "X"
        && body.as_bytes()[9].is_ascii_uppercase()
        && digits(&body[10..])
}

fn sn_label(body: &str) -> bool {
    body.len() == 12
        && digits(&body[..5])
        && &body[..2] > "20"
        && matches!(body.as_bytes()[5], b'K' | b'C')
        && digits(&body[6..])
}

/// Buddy data matrix: product, revision, supplier, then date and sequence.
/// The firmware uses a daily or weekly sequence depending on product ID.
fn buddy_serial(serial: &str) -> bool {
    let Some((product, body)) = serial.split_once('-') else {
        return false;
    };
    (4..=5).contains(&product.len())
        && digits(product)
        && !product.starts_with('0')
        && buddy_label(body, product.len() == 4 || product < "10381")
}

fn buddy_label(body: &str, daily: bool) -> bool {
    body.len() == if daily { 17 } else { 16 }
        && digits(&body[..2])
        && body[2..8]
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && digits(&body[8..])
        && nonzero(&body[8..])
}

fn digits(value: &str) -> bool {
    value.bytes().all(|b| b.is_ascii_digit())
}

fn nonzero(value: &str) -> bool {
    value.bytes().any(|b| matches!(b, b'1'..=b'9'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognized_prusa_serials_have_distinct_hardware_digests() {
        let old = prusa_hardware("CZPX0422X003XC01234").unwrap();
        assert_ne!(old, prusa_hardware("CZPX0422X003XC01235").unwrap());
        for serial in [
            "CZPX05192234",
            "SN24004K123456",
            "14558-0200001952299999",
            "4558-0200AB19005259999",
        ] {
            assert!(prusa_hardware(serial).is_some(), "{serial}");
        }
    }

    #[test]
    fn placeholders_and_malformed_serials_are_not_hardware() {
        for serial in [
            "",
            "unknown",
            "SN invalid",
            "0000000000000000",
            "CZPX00000000",
            "CZPX123",
            "CZPX0422X003XC*****",
            "CZPX0422X003XC01234 ",
            "SN00000C000000",
            "SN2400é123456",
            "14558-0000000000000000",
            "14558-020000195229999X",
        ] {
            assert_eq!(prusa_hardware(serial), None, "{serial}");
        }
    }
}
