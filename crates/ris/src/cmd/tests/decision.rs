//! What `ris decision explain` reads of what it is typed, against a
//! real store (`cmd::own`) for the project's policy. Whether a case is
//! accepted (by whom, with a point for every option, while the decision
//! is open) is the core's and is tested there.

use ris::project::CliError;

use super::points;
use crate::cmd::own;

#[test]
fn a_point_names_its_option_by_number() {
    let p = own::project("decision-points");
    let typed = |list: &[&str]| {
        let list: Vec<String> = list.iter().map(|s| (*s).to_owned()).collect();
        points(&p, "pro", &list)
    };
    let read = typed(&["0: bundled, nothing to install", " 1 :fast appends"]).unwrap();
    let read: Vec<(usize, &str)> = read.iter().map(|(n, t)| (*n, t.as_str())).collect();
    assert_eq!(
        read,
        [(0, "bundled, nothing to install"), (1, "fast appends")]
    );
    for bad in ["zero: x", "no option at all"] {
        match typed(&[bad]) {
            Err(CliError::Other(why)) => assert_eq!(
                why,
                "--pro takes \"<option number>: <text>\", as in --pro \"0: cheaper to reverse\""
            ),
            other => panic!("{bad}: expected a refusal in words, got {other:?}"),
        }
    }
}
