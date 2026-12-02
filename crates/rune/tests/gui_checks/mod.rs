#![allow(dead_code)]

use std::any::Any;

/// Ends a GUI test whose checks panicked: prints `<test>: failed: <the panic's message>` and
/// exits with code 1, since quitting the app would end the process with 0.
pub fn failed(test: &str, panic: &(dyn Any + Send)) -> ! {
    let reason = panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("a panic without a message");
    eprintln!("{test}: failed: {reason}");
    std::process::exit(1)
}
