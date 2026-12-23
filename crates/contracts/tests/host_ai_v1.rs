mod support;

use std::future::{Future, ready};
use std::pin::Pin;

use prism3d_contracts::host::ai_v1::{
    BackupChoice, FilamentHint, FilamentPackaging, InvoiceAi, InvoiceAiAccess, InvoiceAiError,
    InvoiceAiGrant, InvoiceDocument, InvoiceDocumentError, InvoiceFindings, InvoiceLine,
    InvoiceModel, InvoiceModelFailure, InvoiceReading, MAX_INVOICE_BYTES, VERSION, bind_invoice_ai,
};
use prism3d_contracts::host::identity_v1::{
    Caller, CallerIssuer, IdentityError, ProfileId, bind_caller_audience,
};
use uuid::Uuid;

use support::resolve;

struct RequestProfile(Option<ProfileId>);

struct Host {
    access: InvoiceAiAccess,
    available: bool,
    configured_for: ProfileId,
    revoked: Option<ProfileId>,
    preferred_reachable: bool,
    backup_saved: bool,
}

fn profile(value: u128) -> ProfileId {
    Uuid::from_u128(value).into()
}

fn fixture() -> (InvoiceAiGrant, Host, CallerIssuer) {
    let (grant, access, issuer) = bind_invoice_ai();
    let host = Host {
        access,
        available: true,
        configured_for: profile(1),
        revoked: None,
        preferred_reachable: true,
        backup_saved: true,
    };
    (grant, host, issuer)
}

impl InvoiceAi for Host {
    fn read_invoice<'a>(
        &'a self,
        grant: &'a InvoiceAiGrant,
        caller: &'a Caller,
        model: InvoiceModel,
        document: InvoiceDocument<'a>,
    ) -> Pin<Box<dyn Future<Output = Result<InvoiceReading, InvoiceAiError>> + Send + 'a>> {
        Box::pin(ready(self.read(grant, caller, model, document)))
    }
}

impl Host {
    fn read(
        &self,
        grant: &InvoiceAiGrant,
        caller: &Caller,
        model: InvoiceModel,
        document: InvoiceDocument<'_>,
    ) -> Result<InvoiceReading, InvoiceAiError> {
        let RequestProfile(profile) = self.access.evidence(grant, caller)?;
        let profile = profile.ok_or(IdentityError::NotAdmitted)?;
        if self.revoked == Some(profile) {
            return Err(IdentityError::NotAdmitted.into());
        }
        if !self.available {
            return Err(InvoiceAiError::Unavailable);
        }
        if self.configured_for != profile {
            return Ok(InvoiceReading::NoProvider);
        }
        match model {
            InvoiceModel::Backup if !self.backup_saved => return Ok(InvoiceReading::NoModel),
            InvoiceModel::Preferred if !self.preferred_reachable => {
                return Err(InvoiceAiError::Model {
                    reason: InvoiceModelFailure::ProviderUnavailable,
                    backup: if self.backup_saved {
                        BackupChoice::Configured
                    } else {
                        BackupChoice::NotAvailable
                    },
                });
            }
            InvoiceModel::Preferred | InvoiceModel::Backup => {}
        }
        match document.bytes() {
            b"Blank page" => Ok(InvoiceReading::NoPurchase),
            b"Missing items" => Ok(InvoiceReading::NoItems),
            b"Invoice scan" => Ok(InvoiceReading::Found(findings())),
            _ => Err(InvoiceAiError::UnsupportedDocument),
        }
    }
}

fn findings() -> InvoiceFindings {
    InvoiceFindings {
        seller: Some("Sample shop".to_owned()),
        order_number: Some("R-0004".to_owned()),
        order_date: Some("2028-02-29".to_owned()),
        invoice_date: None,
        currency: Some("USD".to_owned()),
        lines: vec![InvoiceLine {
            name: "Paper refill".to_owned(),
            detail: Some("Cardboard wrap".to_owned()),
            sku: None,
            quantity: Some(2.0),
            total: Some("24.125".to_owned()),
            gift: false,
            filament: Some(FilamentHint {
                brand: Some("Sample".to_owned()),
                product: Some("PLA".to_owned()),
                color: Some("Paper".to_owned()),
                code: None,
                bought_as: Some(FilamentPackaging::Refill),
                net_grams: Some("750.5".to_owned()),
                pack: None,
                bundle: false,
            }),
        }],
    }
}

fn read(
    host: &dyn InvoiceAi,
    grant: &InvoiceAiGrant,
    caller: &Caller,
    model: InvoiceModel,
) -> Result<InvoiceReading, InvoiceAiError> {
    resolve(host.read_invoice(
        grant,
        caller,
        model,
        InvoiceDocument::new(b"Invoice scan").unwrap(),
    ))
}

#[test]
fn the_v1_invoice_boundary_bounds_the_document_and_borrows_its_bytes() {
    assert_eq!(VERSION, 1_u16);
    assert_eq!(MAX_INVOICE_BYTES, 16 * 1024 * 1024);
    assert_eq!(
        InvoiceDocument::new(b"").err(),
        Some(InvoiceDocumentError::Empty)
    );
    let bytes = vec![1; MAX_INVOICE_BYTES + 1];
    let (at_limit, _) = bytes.split_at(MAX_INVOICE_BYTES);
    assert_eq!(InvoiceDocument::new(at_limit).unwrap().bytes(), at_limit);
    assert_eq!(
        InvoiceDocument::new(&bytes).err(),
        Some(InvoiceDocumentError::TooLarge)
    );
}

#[test]
fn a_foreign_feature_or_caller_audience_cannot_use_the_invoice_task() {
    let (grant, host, issuer) = fixture();
    let (foreign_grant, _, _) = bind_invoice_ai();
    let (foreign_issuer, _) = bind_caller_audience();
    let caller = issuer.issue(RequestProfile(Some(profile(1))));
    let foreign_caller = foreign_issuer.issue(RequestProfile(Some(profile(1))));
    assert_eq!(
        read(&host, &foreign_grant, &caller, InvoiceModel::Preferred).err(),
        Some(InvoiceAiError::Forbidden)
    );
    for wrong in [
        foreign_caller,
        issuer.issue(profile(1)),
        issuer.issue(RequestProfile(None)),
    ] {
        assert_eq!(
            read(&host, &grant, &wrong, InvoiceModel::Preferred).err(),
            Some(InvoiceAiError::Identity(IdentityError::NotAdmitted))
        );
    }
}

#[test]
fn a_separate_profile_has_no_access_to_the_saved_personal_model() {
    let (grant, host, issuer) = fixture();
    let unrelated = issuer.issue(RequestProfile(Some(profile(2))));
    for model in [InvoiceModel::Preferred, InvoiceModel::Backup] {
        assert!(matches!(
            read(&host, &grant, &unrelated, model),
            Ok(InvoiceReading::NoProvider)
        ));
    }
}

#[test]
fn outage_does_not_offer_setup_and_recovery_still_checks_the_same_profile() {
    let (grant, mut host, issuer) = fixture();
    let caller = issuer.issue(RequestProfile(Some(profile(1))));
    host.available = false;
    assert_eq!(
        read(&host, &grant, &caller, InvoiceModel::Preferred).err(),
        Some(InvoiceAiError::Unavailable)
    );
    host.available = true;
    let result = read(&host, &grant, &caller, InvoiceModel::Preferred).unwrap();
    let InvoiceReading::Found(InvoiceFindings {
        seller,
        order_number,
        order_date,
        invoice_date,
        currency,
        lines,
    }) = result
    else {
        panic!("the recovered profile received no findings");
    };
    assert_eq!(seller.as_deref(), Some("Sample shop"));
    assert_eq!(order_number.as_deref(), Some("R-0004"));
    assert_eq!(order_date.as_deref(), Some("2028-02-29"));
    assert_eq!(invoice_date, None);
    assert_eq!(currency.as_deref(), Some("USD"));
    let [
        InvoiceLine {
            name,
            detail,
            sku,
            quantity,
            total,
            gift,
            filament,
        },
    ] = lines.as_slice()
    else {
        panic!("expected one unreviewed line");
    };
    assert_eq!(
        (name.as_str(), detail.as_deref(), sku.as_deref()),
        ("Paper refill", Some("Cardboard wrap"), None)
    );
    assert_eq!(
        (*quantity, total.as_deref(), *gift),
        (Some(2.0), Some("24.125"), false)
    );
    let FilamentHint {
        brand,
        product,
        color,
        code,
        bought_as,
        net_grams,
        pack,
        bundle,
    } = filament.as_ref().unwrap();
    assert_eq!(
        (
            brand.as_deref(),
            product.as_deref(),
            color.as_deref(),
            code.as_deref()
        ),
        (Some("Sample"), Some("PLA"), Some("Paper"), None)
    );
    assert_eq!(
        (*bought_as, net_grams.as_deref(), *pack, *bundle),
        (Some(FilamentPackaging::Refill), Some("750.5"), None, false)
    );
}

#[test]
fn a_preferred_model_failure_does_not_reserve_backup_authority() {
    let (grant, mut host, issuer) = fixture();
    let caller = issuer.issue(RequestProfile(Some(profile(1))));
    host.preferred_reachable = false;
    assert_eq!(
        read(&host, &grant, &caller, InvoiceModel::Preferred).err(),
        Some(InvoiceAiError::Model {
            reason: InvoiceModelFailure::ProviderUnavailable,
            backup: BackupChoice::Configured,
        })
    );
    host.backup_saved = false;
    assert!(matches!(
        read(&host, &grant, &caller, InvoiceModel::Backup),
        Ok(InvoiceReading::NoModel)
    ));
    host.backup_saved = true;
    host.revoked = Some(profile(1));
    assert_eq!(
        read(&host, &grant, &caller, InvoiceModel::Backup).err(),
        Some(InvoiceAiError::Identity(IdentityError::NotAdmitted))
    );
}

#[test]
fn a_model_that_finds_no_purchase_or_items_does_not_report_a_retryable_failure() {
    let (grant, host, issuer) = fixture();
    let caller = issuer.issue(RequestProfile(Some(profile(1))));
    let read = |bytes| {
        resolve(host.read_invoice(
            &grant,
            &caller,
            InvoiceModel::Preferred,
            InvoiceDocument::new(bytes).unwrap(),
        ))
    };
    assert!(matches!(
        read(b"Blank page"),
        Ok(InvoiceReading::NoPurchase)
    ));
    assert!(matches!(
        read(b"Missing items"),
        Ok(InvoiceReading::NoItems)
    ));
}
