//! Each `tests/fixtures/*.sh` -> `--dry-run` YAML must match `tests/snapshots/`.
mod common;

#[test]
fn snapshots() {
    for (name, src) in common::fixtures() {
        insta::assert_snapshot!(name.clone(), common::render(&name, &src));
    }
}
