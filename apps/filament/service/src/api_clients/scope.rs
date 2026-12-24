//! What a client of the public API may do (ADR 0021). Each area has its own read and write scope.

/// Every scope, in the order settings lists them.
pub const SCOPES: [&str; 8] = [
    "spools:read",
    "spools:write",
    "places:read",
    "places:write",
    "condition:read",
    "condition:write",
    "catalog:read",
    "labels:read",
];

/// The scopes in `wanted`, each once and in the order of `SCOPES`, or the first one that is not a
/// scope. Nothing wanted is an empty list.
pub fn parse<'a>(wanted: impl IntoIterator<Item = &'a str>) -> Result<Vec<String>, String> {
    let mut chosen = [false; SCOPES.len()];
    for scope in wanted {
        let index = SCOPES
            .iter()
            .position(|known| *known == scope)
            .ok_or_else(|| scope.to_string())?;
        chosen[index] = true;
    }
    Ok(SCOPES
        .iter()
        .zip(chosen)
        .filter(|(_, chosen)| *chosen)
        .map(|(scope, _)| (*scope).to_string())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn scopes_are_read_once_each_in_a_fixed_order_and_an_unknown_one_is_named() {
        assert_eq!(
            parse(["condition:write", "spools:read", "condition:write"]),
            Ok(vec![
                "spools:read".to_string(),
                "condition:write".to_string()
            ])
        );
        assert_eq!(parse([]), Ok(vec![]));
        assert_eq!(
            parse(["spools:read", "spools:admin"]),
            Err("spools:admin".to_string())
        );
    }
}
