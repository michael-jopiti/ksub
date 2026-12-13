//! `ksub run -it`: interactive pod, deleted on exit.
use std::{process::Stdio, time::Duration};

use anyhow::{Context, Result, bail};
use k8s_openapi::api::core::v1::Pod;
use kube::{
    Api,
    api::{AttachParams, DeleteParams, PostParams},
    runtime::wait::{await_condition, conditions},
};
use serde_json::json;

use super::*;
use crate::{cli::Cmd, k8s::job::pod_spec, script::lexer::RawLine, spec};

pub async fn run(cfg: &Config, cmd: Cmd) -> Result<()> {
    let Cmd::Run {
        image,
        cpus_per_task,
        mem,
        nodelist,
        command,
        ..
    } = cmd
    else {
        unreachable!()
    };
    let cli: Vec<RawLine> = [
        ("image", image),
        ("cpus-per-task", cpus_per_task),
        ("mem", mem),
        ("nodelist", nodelist),
    ]
    .into_iter()
    .filter_map(|(k, v)| {
        Some(RawLine {
            line: 0,
            key: k.into(),
            value: Some(v?),
        })
    })
    .collect();
    let mut ctx = crate::submit::ctx()?;
    ctx.submit_dir = cfg.shared_dir.clone();
    let s = spec::build("run", "", &[], &cli, cfg, &ctx)?;
    let command = if command.is_empty() {
        vec!["bash".to_string()]
    } else {
        command
    };
    let mut spec = pod_spec(&s, cfg, Some(command));
    spec["containers"][0]["stdin"] = json!(true);
    spec["containers"][0]["tty"] = json!(true);
    let pod: Pod = serde_json::from_value(json!({
        "apiVersion": "v1", "kind": "Pod",
        "metadata": {"name": s.name, "namespace": cfg.namespace,
                     "labels": {"ksub/user": user_label(), "ksub/interactive": "true"}},
        "spec": spec,
    }))?;
    let pods: Api<Pod> = Api::namespaced(client().await?, &cfg.namespace);
    pods.create(&PostParams::default(), &pod).await?;
    eprintln!("ksub: pod {} starting...", s.name);
    let r = attach(&pods, &s.name).await;
    let _ = pods
        .delete(
            &s.name,
            &DeleteParams {
                grace_period_seconds: Some(0),
                ..Default::default()
            },
        )
        .await;
    r
}

fn stty(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("stty")
        .args(args)
        .stdin(Stdio::inherit())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

async fn attach(pods: &Api<Pod>, name: &str) -> Result<()> {
    let running = await_condition(pods.clone(), name, conditions::is_pod_running());
    if tokio::time::timeout(Duration::from_secs(180), running)
        .await
        .is_err()
    {
        bail!(
            "pod {name} did not start within 3 minutes (see: ksub show / kubectl describe pod {name})"
        );
    }
    let mut ap = pods
        .attach(name, &AttachParams::interactive_tty())
        .await
        .context("attach")?;
    let mut cin = ap.stdin().context("no stdin")?;
    let mut cout = ap.stdout().context("no stdout")?;
    // shortcut: raw mode through stty, no window-resize forwarding; use crossterm if that matters
    let saved = stty(&["-g"]);
    stty(&["raw", "-echo"]);
    let mut stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();
    tokio::select! {
        _ = tokio::io::copy(&mut stdin, &mut cin) => {}
        _ = tokio::io::copy(&mut cout, &mut stdout) => {}
    }
    if let Some(s) = saved {
        stty(&[&s]);
    }
    eprintln!();
    Ok(())
}
