//! Client secrets and access tokens: random values shown once, and kept only as hashes.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::Digest;
use sha2::Sha256;

/// A new random value, as the caller is given it, with the hash that is stored. 32 random bytes
/// cannot be found from their hash by guessing, so a plain SHA-256 is enough to keep them.
pub fn fresh() -> (String, Vec<u8>) {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).expect("operating system random");
    let value = URL_SAFE_NO_PAD.encode(bytes);
    let hash = hash(&value);
    (value, hash)
}

/// The stored form of a secret or token a caller sends.
pub fn hash(value: &str) -> Vec<u8> {
    Sha256::digest(value.as_bytes()).to_vec()
}

/// Whether two hashes are the same, taking as long whichever byte differs.
pub fn same(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .fold(0_u8, |differs, (a, b)| differs | (a ^ b))
            == 0
}

#[cfg(test)]
mod tests {
    use super::fresh;
    use super::hash;
    use super::same;

    #[test]
    fn a_fresh_value_is_new_each_time_and_matches_only_its_own_hash() {
        let (first, first_hash) = fresh();
        let (second, _) = fresh();
        assert_ne!(first, second);
        assert_eq!(first.len(), 43, "32 bytes, base64url without padding");
        assert!(same(&hash(&first), &first_hash));
        assert!(!same(&hash(&second), &first_hash));
        assert!(!same(&first_hash[..31], &first_hash));
    }
}
