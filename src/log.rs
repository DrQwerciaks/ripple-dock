//! Lines for whoever looks for a fault: only in a debug build, to the error output.

pub fn debug(s: &str) {
    if cfg!(debug_assertions) {
        eprintln!("{s}");
    }
}
