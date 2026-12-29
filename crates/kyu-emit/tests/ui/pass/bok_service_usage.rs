#[path = "../generated/bok_service.rs"]
mod bok_service;

#[path = "../generated/bok_hoist.rs"]
mod bok_hoist;

use std::str::FromStr;

use bok_hoist::{AppConfig, AuthConfig, Codec, HoistedDefaults, PartialAppConfig, PartialTlsConfig};
use bok_service::{
    Auth, Format, PartialServiceConfig, PartialServiceConfigLabels, ServiceConfig,
    ServiceConfigLabels,
};

fn main() {
    // Check `bok::EnumStr` strings, aliases, and `serde`.
    assert_eq!(Format::Yaml.as_str(), "yaml");
    assert_eq!(Format::from_str("yml"), Ok(Format::Yaml));
    assert_eq!(
        serde_json::from_str::<Format>(r#""yml""#).expect("alias parses"),
        Format::Yaml
    );
    assert_eq!(Codec::Http.as_str(), "http");
    assert_eq!(Codec::from_str("h1"), Ok(Codec::Http));
    assert_eq!(Codec::HttpClient.as_str(), "http-client");
    assert_eq!(Codec::FooBar.as_str(), "FooBar");

    // Check builder defaults, flags, `With`, `Getter`, and `Partial`.
    let labels = ServiceConfigLabels::builder()
        .env("prod")
        .extra([("tier".to_owned(), serde_json::json!("edge"))])
        .build();
    let mut cfg = ServiceConfig::builder()
        .name("gateway")
        .follow_redirects()
        .proxy(None)
        .auth(Auth::Token {
            token: String::from("secret"),
        })
        .labels(labels)
        .build()
        .with_port(9090);

    assert_eq!(cfg.name(), "gateway");
    assert_eq!(cfg.port(), 9090);
    assert_eq!(cfg.retries(), 3);
    assert!(cfg.tls());
    assert!(cfg.follow_redirects());
    assert_eq!(cfg.format(), Format::Json);

    let patch = PartialServiceConfig {
        port: Some(8443),
        labels: Some(PartialServiceConfigLabels {
            env: Some(String::from("staging")),
            ..PartialServiceConfigLabels::default()
        }),
        ..PartialServiceConfig::default()
    };
    patch.apply_to(&mut cfg);
    assert_eq!(cfg.port(), 8443);
    assert_eq!(cfg.labels().env(), "staging");

    // Check `on(_, default)`, nested builders, `bool_param`, and `iter`.
    let hoisted = HoistedDefaults::default();
    assert_eq!(hoisted.codec(), Codec::Json);
    assert_eq!(hoisted.tls().min_version(), "1.3");
    let hoisted_param = HoistedDefaults::builder().extra_a(true).build();
    assert!(hoisted_param.extra_a());

    let mut app = AppConfig::builder()
        .name("demo")
        .enabled()
        .tls(|b| b.with_allow_insecure())
        .opt_tls(|b| b.with_min_version("1.2"))
        .auth(AuthConfig::builder().token("tok").build())
        .tags(["alpha".to_owned(), "beta".to_owned()])
        .labels([("env".to_owned(), "qa".to_owned())])
        .proxy(Some(String::from("https://proxy.internal")))
        .build();
    assert!(app.tls().allow_insecure());
    assert_eq!(app.opt_tls().expect("opt tls").min_version(), "1.2");

    let app_patch = PartialAppConfig {
        tls: Some(PartialTlsConfig {
            min_version: Some(String::from("1.3")),
            ..PartialTlsConfig::default()
        }),
        ..PartialAppConfig::default()
    };
    app_patch.apply_to(&mut app);
    assert_eq!(app.tls().min_version(), "1.3");
}
