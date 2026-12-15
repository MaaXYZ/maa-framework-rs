#![cfg(feature = "dynamic")]

use maa_framework::{MaaError, controller::Controller};

// This test binary intentionally does not use the shared runtime-loading fixture.
#[test]
fn harmonyos_validates_json_before_loading_native_symbols() {
    for invalid in ["{", "[]", r#""string""#, "null", "{} {}"] {
        assert!(matches!(
            Controller::new_harmonyos(
                "hdc",
                "",
                Default::default(),
                Default::default(),
                invalid,
                ""
            ),
            Err(MaaError::InvalidConfig(_))
        ));
    }
}

#[test]
fn optional_controllers_report_an_unloaded_runtime() {
    use maa_framework::{BrowserConnection, toolkit::Toolkit};
    let attach = BrowserConnection::default();
    assert!(matches!(
        Controller::new_browser("tab", &attach, Default::default()),
        Err(MaaError::InvalidArgument(_))
    ));
    assert!(matches!(
        Toolkit::find_browser_pages(&attach),
        Err(MaaError::InvalidArgument(_))
    ));
    assert!(matches!(
        Toolkit::find_harmonyos_devices(None),
        Err(MaaError::InvalidArgument(_))
    ));
    assert!(matches!(
        Toolkit::find_harmonyos_devices(Some("bad\0path")),
        Err(MaaError::NulError(_))
    ));
    assert!(matches!(
        Controller::new_harmonyos("hdc", "", Default::default(), Default::default(), "{}", ""),
        Err(MaaError::InvalidArgument(_))
    ));
    assert!(matches!(
        Controller::new_ipc(r#"{"endpoint":"tcp://127.0.0.1:12345","token":"test"}"#),
        Err(MaaError::InvalidArgument(_))
    ));
    #[cfg(feature = "toolkit")]
    assert!(matches!(
        maa_framework::toolkit::Win32ChildSession::start(),
        Err(MaaError::InvalidArgument(message)) if message.contains("not loaded")
    ));
}
