//! The tests run without core dumps, as `.cargo/config.toml` sets: a
//! crashed process whose dump the system pipes to a program ends only when
//! the program has read its memory, and tests that wait for the end of a
//! program they crash would then fail by chance.

use rustix::process::{Resource, getrlimit};

/// One byte makes the kernel skip the dump, and 0 does not. A hard limit of
/// 0 set before cargo cannot be raised, and a test program started without
/// cargo has the limit it is given.
#[test]
fn cargo_starts_the_tests_with_a_core_limit_of_one_byte() {
    let core = getrlimit(Resource::Core);
    if core.maximum == Some(0) || std::env::var_os("CARGO_MANIFEST_DIR").is_none() {
        return;
    }
    assert_eq!(
        (core.current, core.maximum),
        (Some(1), Some(1)),
        "was cargo started in the checkout, and is `prlimit` of util-linux installed?"
    );
}
