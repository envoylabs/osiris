use super::*;

/// Of the commits blame cites, the one with the latest committer time;
/// a line of the file that looks like a commit is not one, and a line
/// not committed yet cites none.
#[test]
fn the_latest_commit_blamed_is_the_last_to_change_a_line() {
    let older = "a".repeat(40);
    let newer = "b".repeat(40);
    let zeros = "0".repeat(40);
    let lookalike = "c".repeat(40);
    let blame = format!(
        "{older} 1 1 1\nauthor x\ncommitter-time 100\nfilename f.rs\n\t{lookalike} 1 1\n\
         {newer} 2 2 1\ncommitter-time 300\nfilename f.rs\n\tline two\n\
         {zeros} 3 3 1\ncommitter-time 900\nfilename f.rs\n\tline three\n\
         {older} 4 4 1\nfilename f.rs\n\tline four\n"
    );
    assert_eq!(latest_blamed(&blame), Some(newer.as_str()));
    assert_eq!(
        latest_blamed(&format!("{zeros} 1 1 1\ncommitter-time 900\n")),
        None
    );
    assert_eq!(latest_blamed(""), None);
}
