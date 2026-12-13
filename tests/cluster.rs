//! Needs a real cluster: `cargo test -- --ignored`
use std::{
    io::Write,
    process::{Command, Stdio},
};

mod common;

fn kubectl(args: &[&str], stdin: Option<&str>) -> std::process::Output {
    let mut c = Command::new("kubectl")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("kubectl not found");
    c.stdin
        .take()
        .unwrap()
        .write_all(stdin.unwrap_or("").as_bytes())
        .unwrap();
    c.wait_with_output().unwrap()
}

#[test]
#[ignore]
fn server_accepts_every_fixture() {
    for (name, src) in common::fixtures() {
        let yaml = common::render(&name, &src);
        let out = kubectl(&["apply", "--dry-run=server", "-f", "-"], Some(&yaml));
        assert!(
            out.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
#[ignore]
fn submit_q_logs_cancel() {
    let bin = env!("CARGO_BIN_EXE_ksub");
    let dir = std::env::temp_dir();
    let script = dir.join("ksub-it.sh");
    std::fs::write(
        &script,
        "#!/bin/bash\n#SBATCH -J it\n#SBATCH -t 5\necho ksub-integration\nsleep 60\n",
    )
    .unwrap();
    let run = |args: &[&str]| {
        let o = Command::new(bin)
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    let out = run(&[script.to_str().unwrap()]);
    let name = out
        .trim()
        .strip_prefix("Submitted job ")
        .expect(&out)
        .to_string();
    assert!(run(&["q"]).contains(&name));
    std::thread::sleep(std::time::Duration::from_secs(15));
    assert!(run(&["logs", &name]).contains("ksub-integration"));
    run(&["cancel", &name]);
}
