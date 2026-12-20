//! What a panic caught by `std::panic::catch_unwind` said.

use std::any::Any;

/// The text a caught panic carried: its message where it was given one,
/// as `panic!` gives a `String` or a `&str`, and otherwise that it
/// panicked.
pub fn panic_text(payload: Box<dyn Any + Send>) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_else(|| "it panicked".to_owned())
}
