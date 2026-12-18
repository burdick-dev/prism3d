use super::*;

#[test]
fn a_spool_sits_on_its_own_spool_before_a_reusable_one_and_a_refill_has_none() {
    let reusable = Uuid::nil();
    let name = Some("Masterspool".to_string());
    assert!(matches!(
        held(Some(250.0), Some(reusable), &name, Some(200.0)),
        Some(Holder::Own { empty_grams }) if empty_grams == 250.0
    ));
    assert!(matches!(
        held(None, Some(reusable), &name, Some(200.0)),
        Some(Holder::Reusable { empty_grams, .. }) if empty_grams == 200.0
    ));
    assert!(held(None, Some(reusable), &None, Some(200.0)).is_none());
    assert!(held(None, Some(reusable), &name, None).is_none());
    assert!(held(None, None, &None, None).is_none());
}
