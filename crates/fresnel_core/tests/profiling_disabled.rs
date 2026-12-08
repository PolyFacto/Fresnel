//! Without the `profiling` feature, the profiling macros compile but evaluate nothing.

#![cfg(not(feature = "profiling"))]

use std::cell::Cell;

use fresnel_core::{profile_count, profile_scope, profile_set};

#[test]
fn disabled_macros_do_not_evaluate_their_arguments() {
    let evaluations = Cell::new(0_u64);
    let evaluate = || {
        evaluations.set(evaluations.get() + 1);
        1
    };
    profile_scope!("disabled");
    profile_count!("test.count", evaluate());
    profile_set!("test.set", evaluate());
    assert_eq!(evaluations.get(), 0);
}
