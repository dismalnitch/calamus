//! An equation that runs away is cut off at the time limit, and only so
//! many may run on at once.
use std::time::Instant;

use calamus_math::{Options, RUNAWAYS_ALLOWED, TIME_LIMIT, set};

/// A loop Typst doesn't stop by itself (its own cap is on `while`, not
/// `for`): minutes of work, even in a release build.
fn runaway(n: usize) -> String {
    format!("#{{ let x = 0; for i in range(2000000000) {{ x += {n} }}; x }}")
}

#[test]
fn runaway_equations_are_cut_off() {
    // An ordinary equation is untouched.
    assert!(set("x^2", Options::default()).is_ok());

    for n in 0..RUNAWAYS_ALLOWED {
        let start = Instant::now();
        let problems = set(&runaway(n), Options::default()).unwrap_err();
        let took = start.elapsed();
        assert!(problems[0].message.contains("took too long"), "{problems:?}");
        assert!(took >= TIME_LIMIT && took < TIME_LIMIT * 2, "{took:?}");
    }

    // With as many running on as are allowed, the next is refused at once.
    let start = Instant::now();
    let problems = set("y^2", Options::default()).unwrap_err();
    assert!(problems[0].message.contains("still finishing"), "{problems:?}");
    assert!(start.elapsed() < TIME_LIMIT / 4);
}
