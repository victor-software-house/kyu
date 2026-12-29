//! The `kyu` binary.
//!
//! Runs commands through `ctl_core::App`.

use ctl_core::prelude::ExitCode;
use kyu_cli::{app, execute};
#[cfg(target_env = "musl")]
use mimalloc::MiMalloc;

/// Static musl builds use `mimalloc` instead of `mallocng` for fast locking.
#[cfg(target_env = "musl")]
#[global_allocator]
static ALLOCATOR: MiMalloc = MiMalloc;

fn main() -> ExitCode {
    app().run(execute)
}
