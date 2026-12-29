#[path = "../generated/bok_service.rs"]
mod bok_service;

use bok_service::ServiceConfig;

fn main() {
    let _builder = ServiceConfig::builder().tls(true);
}
