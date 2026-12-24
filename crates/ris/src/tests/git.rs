use super::{git, head, is_repository};

#[path = "git_identity.rs"]
mod identity;

#[test]
fn repository_and_head_follow_git_initialization_and_commit() {
    let dir = crate::scratch::dir("git-repository-and-head");
    assert!(!is_repository(&dir));

    let run = |args: &[&str]| git(&dir, args);
    crate::git_apart::repository(run);
    assert!(is_repository(&dir));
    assert!(head(&dir).is_err());

    run(&["config", "user.name", identity::NAME]).unwrap();
    run(&["config", "user.email", identity::EMAIL]).unwrap();
    run(&["commit", "--no-gpg-sign", "--allow-empty", "-m", "base"]).unwrap();
    assert_eq!(
        head(&dir).unwrap(),
        run(&["log", "-1", "--format=%H"]).unwrap()
    );
    std::fs::remove_dir_all(dir).unwrap();
}
