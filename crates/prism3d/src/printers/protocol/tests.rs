use super::*;

#[tokio::test]
async fn the_generic_control_path_cannot_send_a_bambu_command() {
    let mut live = Protocol::Bambu.live(BambuTrust::default());
    let target = Target {
        address: "127.0.0.1",
        username: None,
        secret: None,
        serial: None,
    };
    for scope in [JobScope::IdleOnly, JobScope::Any] {
        assert_eq!(
            live.control(&reqwest::Client::new(), target, Control::LightOn, scope)
                .await,
            Err(ControlError::BambuMonitoringOnly)
        );
    }
}
