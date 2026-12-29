#[path = "../generated/bok_service.rs"]
mod bok_service;

use bok_service::{Auth, ServiceConfig, ServiceConfigLabels};

fn main() {
    let labels = ServiceConfigLabels::builder().env("prod").build();
    let _cfg = ServiceConfig::builder()
        .name("gateway")
        .auth(Auth::Token {
            token: String::from("secret"),
        })
        .labels(labels)
        .build();
}
