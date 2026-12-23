use std::ops::ControlFlow::{Break, Continue};

use super::*;

#[test]
fn each_step_is_given_what_the_one_before_left_until_one_breaks() {
    let ended = until_break(0u32, |n| {
        if n == 3 {
            Break(n * 10)
        } else {
            Continue(n + 1)
        }
    });
    assert_eq!(ended, 30);
}

#[test]
fn a_step_that_breaks_at_once_runs_once() {
    let ended = until_break((), |()| Break::<_, ()>("first"));
    assert_eq!(ended, "first");
}

#[test]
fn a_failing_step_ends_the_steps_with_its_failure() {
    let ended: Result<(), String> = try_until_break(0u32, |n| {
        if n == 2 {
            Err(format!("failed at {n}"))
        } else {
            Ok(Continue(n + 1))
        }
    });
    assert_eq!(ended, Err("failed at 2".to_owned()));
}

#[test]
fn a_step_that_can_fail_and_breaks_gives_what_it_broke_with() {
    let ended: Result<u32, String> = try_until_break(0u32, |n| {
        Ok(if n == 4 { Break(n) } else { Continue(n + 1) })
    });
    assert_eq!(ended, Ok(4));
}
