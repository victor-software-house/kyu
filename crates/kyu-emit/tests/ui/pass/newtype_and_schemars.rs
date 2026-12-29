#[path = "../generated/combined.rs"]
mod combined;

use combined::{
    HttpStatus, Listener, ListenerName, ListenerNote, ListenerPort, ListenerRatio, ListenerRetries,
    ListenerTags, Mode, Port, Target, TargetHost,
};

fn main() {
    // Check numeric `TryFrom` bounds and `serde`.
    let port = Port::try_from(8080).expect("valid port");
    assert_eq!(port.get(), 8080);
    assert!(Port::try_from(0).is_err());
    assert!(serde_json::from_str::<Port>("0").is_err());

    let retries = ListenerRetries::try_from(9).expect("max exclusive 10 => 9");
    assert_eq!(retries.get(), 9);
    assert!(ListenerRetries::try_from(0).is_err());
    assert!(ListenerRetries::try_from(10).is_err());

    let ratio = ListenerRatio::try_from(0.5).expect("in [0.0, 1.0]");
    assert_eq!(ratio.get(), 0.5);
    assert!(ListenerRatio::try_from(f64::NAN).is_err());
    assert!(ListenerRatio::try_from(1.1).is_err());

    // Check string length and unique list bounds.
    let name = ListenerName::try_from(String::from("api")).expect("valid length");
    assert_eq!(name.as_str(), "api");
    assert!(ListenerName::try_from(String::from("x")).is_err());

    let tags = ListenerTags::try_from(vec![String::from("a"), String::from("b")]).expect("unique");
    assert_eq!(tags.as_slice().len(), 2);
    assert!(ListenerTags::try_from(Vec::new()).is_err());
    assert!(ListenerTags::try_from(vec![String::from("a"), String::from("a")]).is_err());

    // Check `bok::Builder` with newtypes and `schemars`.
    let target = Target::builder()
        .host(TargetHost::try_from(String::from("localhost")).expect("non-empty"))
        .build();
    assert_eq!(target.port().get(), 8080);

    let listener = Listener::builder()
        .name(name)
        .full_u16(0)
        .note(ListenerNote::try_from(String::from("ok")).expect("non-empty"))
        .tags(tags)
        .target(target)
        .build();
    assert_eq!(listener.port(), ListenerPort::try_from(8080).expect("valid"));
    assert_eq!(listener.mode(), Mode::Fast);
    assert_eq!(listener.status(), HttpStatus::V200);

    let status_schema = schemars::schema_for!(HttpStatus);
    let status_json = serde_json::to_value(&status_schema).expect("json schema");
    assert_eq!(status_json["enum"], serde_json::json!([200, 404, 500]));
    let listener_schema = schemars::schema_for!(Listener);
    assert!(serde_json::to_value(&listener_schema).is_ok());
}
