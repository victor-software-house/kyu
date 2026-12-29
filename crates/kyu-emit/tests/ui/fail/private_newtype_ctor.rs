#[path = "../generated/combined.rs"]
mod combined;

use combined::Port;

fn main() {
    let _invalid = Port(0);
}
