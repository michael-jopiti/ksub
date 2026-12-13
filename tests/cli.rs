use assert_cmd::Command;

fn ksub() -> Command {
    Command::cargo_bin("ksub").unwrap()
}

#[test]
fn dry_run_prints_job_without_cluster() {
    let out = ksub()
        .args(["--dry-run", "-c", "3", "tests/fixtures/basic.sh", "arg1"])
        .assert()
        .success();
    let s = String::from_utf8(out.get_output().stdout.clone()).unwrap();
    assert!(s.contains("kind: Job") && s.contains("kind: ConfigMap"));
    assert!(s.contains("cpu: '3'")); // CLI flag beats the script's 2
    assert!(s.contains("- arg1"));
}

#[test]
fn unsupported_option_fails_with_line() {
    let dir = std::env::temp_dir().join("ksub-cli-test");
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("bad.sh");
    std::fs::write(&f, "#!/bin/bash\n#SBATCH --ntasks=4\n").unwrap();
    ksub()
        .args(["--dry-run", f.to_str().unwrap()])
        .assert()
        .failure()
        .stderr(predicates::str::contains("bad.sh:2"));
}
