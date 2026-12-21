//! A disposable issuer for loopback Bambu tests. Its private key never leaves the test process.

use std::sync::OnceLock;

use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, CertifiedKey, DnType,
    ExtendedKeyUsagePurpose, IsCa, KeyPair, KeyUsagePurpose, SigningKey,
};

/// [0] holds a certificate's version and [3] its extensions.
const VERSION: u8 = 0xa0;
const EXTENSIONS: u8 = 0xa3;

/// A certificate `rcgen` cannot build, with the key that serves it.
pub struct LegacyLeaf {
    pub der: Vec<u8>,
    pub signing_key: KeyPair,
}

pub struct TestCa(CertifiedIssuer<'static, KeyPair>);

impl Default for TestCa {
    fn default() -> Self {
        let mut params = CertificateParams::default();
        params
            .distinguished_name
            .push(DnType::CommonName, "Prism3D fixture CA");
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
        let key = KeyPair::generate().expect("generate fixture CA key");
        Self(CertifiedIssuer::self_signed(params, key).expect("sign fixture CA certificate"))
    }
}

impl TestCa {
    pub fn certificate_der(&self) -> Vec<u8> {
        self.0.der().to_vec()
    }

    pub fn intermediate(&self) -> Self {
        let mut params = CertificateParams::default();
        params
            .distinguished_name
            .push(DnType::CommonName, "Prism3D fixture intermediate");
        params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
        let key = KeyPair::generate().expect("generate fixture intermediate key");
        Self(
            CertifiedIssuer::signed_by(params, key, &self.0)
                .expect("sign fixture intermediate certificate"),
        )
    }

    /// Like a Bambu LAN leaf, the serial is in the Common Name, with no DNS SAN.
    pub fn issue(&self, serial: &str) -> CertifiedKey<KeyPair> {
        let mut params = CertificateParams::default();
        params.distinguished_name.push(DnType::CommonName, serial);
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        let signing_key = KeyPair::generate().expect("generate fixture server key");
        let cert = params
            .signed_by(&signing_key, &self.0)
            .expect("sign fixture server certificate");
        CertifiedKey { cert, signing_key }
    }

    /// Like an X1-series leaf: version 1, so it has no extensions.
    pub fn issue_v1(&self, serial: &str) -> LegacyLeaf {
        self.reissue(serial, &[VERSION, EXTENSIONS])
    }

    /// Not a valid certificate: it has no version field, so it is version 1, yet keeps the
    /// extensions only version 3 allows.
    pub fn issue_v1_with_extensions(&self, serial: &str) -> LegacyLeaf {
        self.reissue(serial, &[VERSION])
    }

    fn reissue(&self, serial: &str, without: &[u8]) -> LegacyLeaf {
        let CertifiedKey { cert, signing_key } = self.issue(serial);
        LegacyLeaf {
            der: reissue(cert.der(), self.0.key(), without),
            signing_key,
        }
    }
}

/// Sign `certificate` again after dropping the fields of its body tagged `without`.
fn reissue(certificate: &[u8], issuer: &impl SigningKey, without: &[u8]) -> Vec<u8> {
    let (_, signed, _) = element(certificate);
    let (_, mut fields, after_body) = element(signed);
    let (algorithm, _, _) = element(after_body);
    let mut body = Vec::new();
    while !fields.is_empty() {
        let (field, _, rest) = element(fields);
        if !without.contains(&field[0]) {
            body.extend(field);
        }
        fields = rest;
    }
    let body = wrap(0x30, &body);
    // A signature is a BIT STRING, whose first byte counts unused bits.
    let mut signature = vec![0];
    signature.extend(issuer.sign(&body).expect("sign fixture certificate"));
    wrap(0x30, &[&body, algorithm, &wrap(0x03, &signature)].concat())
}

/// Split the first DER element off `input`: all of it, its contents, and what follows it.
fn element(input: &[u8]) -> (&[u8], &[u8], &[u8]) {
    let (header, length) = match input[1] {
        short @ ..0x80 => (2, usize::from(short)),
        long => {
            let count = usize::from(long & 0x7f);
            let length = input[2..2 + count]
                .iter()
                .fold(0, |sum, byte| sum << 8 | usize::from(*byte));
            (2 + count, length)
        }
    };
    let (whole, rest) = input.split_at(header + length);
    (whole, &whole[header..], rest)
}

fn wrap(tag: u8, contents: &[u8]) -> Vec<u8> {
    let length = contents.len().to_be_bytes();
    let start = length.iter().position(|byte| *byte != 0);
    let length = &length[start.unwrap_or(length.len() - 1)..];
    let mut element = vec![tag];
    if contents.len() >= 0x80 {
        element.push(0x80 | u8::try_from(length.len()).expect("a length fits eight bytes"));
    }
    element.extend(length);
    element.extend(contents);
    element
}

pub fn bambu_ca() -> &'static TestCa {
    static CA: OnceLock<TestCa> = OnceLock::new();
    CA.get_or_init(TestCa::default)
}
