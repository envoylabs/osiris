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
