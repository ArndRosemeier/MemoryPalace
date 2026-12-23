//! One damaged file must not end the app: [`catch`] turns a panic inside a
//! decoder (other people's code, on whatever is in the folder) into an
//! error for that file.
//!
//! Catching alone is not enough: the Engine's panic hook stops the run on
//! any panic outside the main thread. [`install`] puts a hook before it
//! that keeps panics inside [`catch`] to itself.

use std::cell::Cell;
use std::panic::{catch_unwind, set_hook, take_hook, AssertUnwindSafe};

thread_local! {
    static GUARDED: Cell<bool> = const { Cell::new(false) };
}

/// Call once, after the Engine has set its own hook (in the first frame).
pub fn install() {
    let engine = take_hook();
    set_hook(Box::new(move |info| {
        if GUARDED.get() {
            eprintln!("a file could not be decoded: {info}");
        } else {
            engine(info);
        }
    }));
}

/// Run `f`; a panic in it is an error with the panic's message.
pub fn catch<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let before = GUARDED.replace(true);
    // Unwind safe: whatever `f` was making is dropped with the panic.
    let out = catch_unwind(AssertUnwindSafe(f));
    GUARDED.set(before);
    out.unwrap_or_else(|p| {
        let why = p.downcast_ref::<String>().map(String::as_str).or_else(|| p.downcast_ref::<&str>().copied()).unwrap_or("no reason given");
        Err(format!("damaged file, its decoder gave up: {why}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_in_a_decoder_is_an_error_for_that_file() {
        assert_eq!(catch(|| Ok(1)), Ok(1));
        let e = catch::<()>(|| panic!("index {} out of range", 9)).unwrap_err();
        assert!(e.contains("index 9 out of range"), "{e}");
        assert!(!GUARDED.get(), "panics after it reach the Engine again");
    }
}
