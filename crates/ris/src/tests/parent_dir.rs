use super::made;

#[test]
fn the_directories_above_a_file_are_made_and_the_file_is_not() {
    let root = crate::scratch::dir("parent-dir-made");
    let file = root.join("a").join("b").join("out");
    made(&file).unwrap();
    assert!(root.join("a").join("b").is_dir());
    assert!(!file.exists());
}

#[test]
fn a_file_already_there_is_left_as_it_is() {
    let root = crate::scratch::dir("parent-dir-kept");
    let kept = root.join("kept");
    std::fs::write(&kept, "held").unwrap();
    made(&kept).unwrap();
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "held");
}

#[test]
fn a_path_with_no_directory_makes_nothing() {
    made(std::path::Path::new("")).unwrap();
}
