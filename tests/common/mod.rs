//! Shared by snapshot and cluster tests.
use std::{collections::BTreeMap, fs, path::PathBuf};

use ksub::{
    k8s::{config::Config, job},
    spec::{self, Ctx},
};

pub fn fixtures() -> Vec<(String, String)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut v: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "sh"))
        .map(|p| {
            (
                p.file_stem().unwrap().to_string_lossy().into_owned(),
                fs::read_to_string(p).unwrap(),
            )
        })
        .collect();
    v.sort();
    v
}

pub fn render(name: &str, src: &str) -> String {
    let ctx = Ctx {
        user: "mike".into(),
        submit_dir: "/shared/mike/proj".into(),
        suffix: "ab12".into(),
        env: BTreeMap::from([("MYVAR".to_string(), "from-env".to_string())]),
    };
    let cfg = Config::default();
    let args = vec!["--flag".to_string(), "two words".to_string()];
    let s = spec::build(
        &format!("/shared/mike/proj/{name}.sh"),
        src,
        &args,
        &[],
        &cfg,
        &ctx,
    )
    .unwrap();
    job::render(&s, &cfg).unwrap()
}
