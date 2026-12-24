use super::*;

#[test]
fn a_leading_tilde_slash_is_written_out_under_the_home_directory() {
    let home = Path::new("/h");
    assert_eq!(under("~/.cargo", Some(home)), Some("/h/.cargo".into()));
    assert_eq!(expanded("~/.cargo", Some(home)), PathBuf::from("/h/.cargo"));
}

#[test]
fn a_path_with_no_leading_tilde_slash_is_as_written() {
    let home = Path::new("/h");
    for path in ["/opt/x", "rel/x", "~", "~x/y", "a/~/b"] {
        assert_eq!(under(path, Some(home)), Some(path.into()), "{path}");
        assert_eq!(under(path, None), Some(path.into()), "{path}");
        assert_eq!(expanded(path, None), PathBuf::from(path), "{path}");
    }
}

/// With no home directory, `under` says so and `expanded` keeps the
/// path as it is written.
#[test]
fn with_no_home_directory_the_path_is_not_written_out() {
    assert_eq!(under("~/.cargo", None), None);
    assert_eq!(expanded("~/.cargo", None), PathBuf::from("~/.cargo"));
}

/// Only where the path names a directory is a bare `~` the home
/// directory; every other path is as `under` gives it.
#[test]
fn a_bare_tilde_is_the_home_directory_where_a_directory_is_named() {
    let home = Path::new("/h");
    assert_eq!(at_or_under("~", Some(home)), Some("/h".into()));
    assert_eq!(at_or_under("~", None), None);
    assert_eq!(at_or_under("~/.npm", Some(home)), Some("/h/.npm".into()));
    assert_eq!(at_or_under("~/.npm", None), None);
    assert_eq!(at_or_under("/opt/x", None), Some("/opt/x".into()));
}

/// `HOME` unset, or set to nothing, names no home directory.
#[test]
fn home_unset_or_empty_names_no_directory() {
    assert_eq!(named(None), None);
    assert_eq!(named(Some("".into())), None);
    assert_eq!(named(Some("/h".into())), Some(PathBuf::from("/h")));
}
