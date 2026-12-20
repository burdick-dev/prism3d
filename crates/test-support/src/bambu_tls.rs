//! A disposable issuer for loopback Bambu tests. Its private key never leaves the test process.

use std::sync::OnceLock;

use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, CertifiedKey, DnType,
    ExtendedKeyUsagePurpose, IsCa, KeyPair, KeyUsagePurpose,
};

pub struct TestCa(CertifiedIssuer<'static, KeyPair>);

impl TestCa {
    pub fn new() -> Self {
        let mut params = CertificateParams::default();
        params
            .distinguished_name
            .push(DnType::CommonName, "Prism3D fixture CA");
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
        let key = KeyPair::generate().expect("generate fixture CA key");
        Self(CertifiedIssuer::self_signed(params, key).expect("sign fixture CA certificate"))
    }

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
}

impl Default for TestCa {
    fn default() -> Self {
        Self::new()
    }
}

pub fn bambu_ca() -> &'static TestCa {
    static CA: OnceLock<TestCa> = OnceLock::new();
    CA.get_or_init(TestCa::new)
}
