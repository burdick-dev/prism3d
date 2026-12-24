//! Lists in the public API answer `{items, next}` and take `limit` and `cursor` (ADR 0021). The
//! cursor is opaque to clients: today it carries where the next page starts.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use super::problem::FieldError;

const DEFAULT_LIMIT: usize = 50;
const MAX_LIMIT: usize = 200;

/// Which part of a list a client asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    pub offset: usize,
    pub limit: usize,
}

fn limit(value: Option<&str>) -> Result<usize, FieldError> {
    let Some(value) = value else {
        return Ok(DEFAULT_LIMIT);
    };
    value
        .parse::<usize>()
        .ok()
        .filter(|limit| (1..=MAX_LIMIT).contains(limit))
        .ok_or_else(|| {
            FieldError::parameter("limit", format!("A page holds 1 to {MAX_LIMIT} items."))
        })
}

fn offset(cursor: Option<&str>) -> Result<usize, FieldError> {
    let Some(cursor) = cursor else {
        return Ok(0);
    };
    URL_SAFE_NO_PAD
        .decode(cursor)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|text| text.strip_prefix("offset:")?.parse().ok())
        .ok_or_else(|| {
            FieldError::parameter("cursor", "Send the next of the page before, unchanged.")
        })
}

impl Page {
    /// The page `limit` and `cursor` ask for, or each thing wrong with them.
    pub fn parse(limit_value: Option<&str>, cursor: Option<&str>) -> Result<Self, Vec<FieldError>> {
        match (limit(limit_value), offset(cursor)) {
            (Ok(limit), Ok(offset)) => Ok(Self { offset, limit }),
            (limit, offset) => Err([limit.err(), offset.err()].into_iter().flatten().collect()),
        }
    }

    /// The cursor for the page after this one, which showed `shown` items, or `None` when it was
    /// the last of `total`.
    pub fn next(self, shown: usize, total: usize) -> Option<String> {
        let next = self.offset + shown;
        (shown > 0 && next < total).then(|| URL_SAFE_NO_PAD.encode(format!("offset:{next}")))
    }
}

#[cfg(test)]
mod tests {
    use super::Page;

    #[test]
    fn a_cursor_carries_on_from_where_its_page_ended() {
        let first = Page::parse(None, None).unwrap();
        assert_eq!(
            first,
            Page {
                offset: 0,
                limit: 50
            }
        );
        assert_eq!(first.next(0, 120), None, "an empty page has no next");
        let next = first.next(50, 120).expect("a second page");
        let second = Page::parse(Some("50"), Some(&next)).unwrap();
        assert_eq!(
            second,
            Page {
                offset: 50,
                limit: 50
            }
        );
        assert_eq!(second.next(50, 100), None, "the last page has no next");
    }

    #[test]
    fn a_wrong_limit_and_cursor_are_both_named() {
        let errors = Page::parse(Some("0"), Some("not a cursor")).unwrap_err();
        let pointers: Vec<_> = errors.iter().map(|error| error.pointer.as_str()).collect();
        assert_eq!(pointers, ["#/limit", "#/cursor"]);
        assert!(Page::parse(Some("201"), None).is_err());
        assert!(Page::parse(Some("200"), None).is_ok());
    }
}
