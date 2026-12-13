//! The identity provider's published signing keys: which one signed a token, and how to verify it.

use jsonwebtoken::Algorithm;
use jsonwebtoken::DecodingKey;
use serde::Deserialize;

pub(super) fn decoding_key(alg: &Algorithm, jwk: &Jwk) -> Option<DecodingKey> {
    match alg {
        Algorithm::RS256 => {
            let (n, e) = (jwk.n.as_deref()?, jwk.e.as_deref()?);
            DecodingKey::from_rsa_components(n, e).ok()
        }
        Algorithm::ES256 if jwk.crv.as_deref() == Some("P-256") => {
            let (x, y) = (jwk.x.as_deref()?, jwk.y.as_deref()?);
            DecodingKey::from_ec_components(x, y).ok()
        }
        _ => None,
    }
}

pub(super) fn select_key<'a>(jwks: &'a Jwks, kid: Option<&str>) -> Option<&'a Jwk> {
    if let Some(kid) = kid
        && let Some(key) = jwks.keys.iter().find(|key| key.kid.as_deref() == Some(kid))
    {
        return Some(key);
    }
    if jwks.keys.len() == 1 {
        jwks.keys.first()
    } else {
        None
    }
}

#[derive(Deserialize)]
pub(super) struct Jwks {
    keys: Vec<Jwk>,
}

#[derive(Deserialize)]
pub(super) struct Jwk {
    kid: Option<String>,
    n: Option<String>,
    e: Option<String>,
    x: Option<String>,
    y: Option<String>,
    crv: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(json: serde_json::Value) -> Jwks {
        serde_json::from_value(json).expect("jwks")
    }

    #[test]
    fn the_key_named_by_the_token_is_chosen() {
        let jwks = keys(serde_json::json!({"keys": [{"kid": "a"}, {"kid": "b"}]}));
        assert_eq!(
            select_key(&jwks, Some("b")).unwrap().kid.as_deref(),
            Some("b")
        );
    }

    #[test]
    fn an_unknown_or_missing_key_id_is_accepted_only_when_the_provider_has_one_key() {
        let one = keys(serde_json::json!({"keys": [{"kid": "a"}]}));
        assert_eq!(
            select_key(&one, Some("z")).unwrap().kid.as_deref(),
            Some("a")
        );
        assert!(select_key(&one, None).is_some());
        let two = keys(serde_json::json!({"keys": [{"kid": "a"}, {"kid": "b"}]}));
        assert!(select_key(&two, Some("z")).is_none());
        assert!(select_key(&two, None).is_none());
        assert!(select_key(&keys(serde_json::json!({"keys": []})), None).is_none());
    }

    #[test]
    fn only_rs256_and_p256_es256_keys_with_their_parts_verify() {
        let rsa = keys(
            serde_json::json!({"keys": [{"n": "sXchDaQebHnPiGvyDOAT4saGEUetSyo9MKLOoWFsueri23bOdgWp4Dy1WlUzewbgBHod5pcM9H95GQRV3JDXboIRROSBigeC5yjU1hGzHHyXss8UDprecbAYxknTcQkhslANGRUZmdTOQ5qTRsLAt6BTYuyvVRdhS8exSZEy_c4gs_7svlJJQ4H9_NxsiIoLwAEk7-Q3UXERGYw_75IDrGA84-lA_-Ct4eTlXHBIY2EaV7t7LjJaynVJCpkv4LKjTTAumiGUIuQhrNhZLuF_RJLqHpM2kgWFLU7-VTdL1VbC2tejvcI2BlMkEpk1BzBZI0KQB0GaDWFLN-aEAw3vqw", "e": "AQAB"}]}),
        );
        let jwk = &rsa.keys[0];
        assert!(decoding_key(&Algorithm::RS256, jwk).is_some());
        assert!(
            decoding_key(&Algorithm::HS256, jwk).is_none(),
            "a shared-secret algorithm never verifies with a published key"
        );
        assert!(decoding_key(&Algorithm::ES256, jwk).is_none());
        let bare = keys(serde_json::json!({"keys": [{"kid": "a"}]}));
        assert!(decoding_key(&Algorithm::RS256, &bare.keys[0]).is_none());
        let curve = keys(serde_json::json!({"keys": [{"crv": "P-384", "x": "AA", "y": "AA"}]}));
        assert!(decoding_key(&Algorithm::ES256, &curve.keys[0]).is_none());
    }
}
