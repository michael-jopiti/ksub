use std::{io::SeekFrom, time::Duration};

use anyhow::{Result, bail};
use futures::{AsyncBufReadExt, TryStreamExt};
use k8s_openapi::api::{batch::v1::Job, core::v1::Pod};
use kube::{
    Api,
    api::{ListParams, LogParams},
};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use super::*;
use crate::script::values::{parse_output, pieces_to_string};

/// Log file of task `index`, from the stored output pattern.
fn log_path(j: &Job, index: usize, node: &str) -> Option<String> {
    let pat = annotation(j, "ksub/output")?;
    let task = match annotation(j, "ksub/array-ids") {
        Some(ids) => ids.split(',').nth(index)?.to_string(),
        None => index.to_string(),
    };
    Some(pieces_to_string(
        &parse_output(pat, "", "", ""),
        &task,
        node,
    ))
}

pub async fn run(cfg: &Config, id: &str, follow: bool, index: usize) -> Result<()> {
    let c = client().await?;
    let job = resolve(&c, cfg, id).await?;
    let n = name(&job);
    let pods = Api::<Pod>::namespaced(c.clone(), &cfg.namespace);
    let list = pods
        .list(&ListParams::default().labels(&format!("job-name={n}")))
        .await?
        .items;
    let idx = index.to_string();
    let pod = list
        .iter()
        .find(|p| {
            p.metadata
                .labels
                .as_ref()
                .and_then(|l| l.get("batch.kubernetes.io/job-completion-index"))
                == Some(&idx)
        })
        .or(list.first());
    let node = pod
        .and_then(|p| p.spec.as_ref()?.node_name.clone())
        .unwrap_or_default();

    if let Some(path) = log_path(&job, index, &node).filter(|p| std::path::Path::new(p).exists()) {
        return tail_file(&path, follow, &c, cfg, &n).await;
    }
    // No local log file (ksub on a Mac, or job not started): ask the pod.
    let Some(pod) = pod.and_then(|p| p.metadata.name.clone()) else {
        bail!("job {n} has no pod yet")
    };
    eprintln!("ksub: log file not readable here, using pod logs");
    if follow {
        let mut lines = pods
            .log_stream(
                &pod,
                &LogParams {
                    follow: true,
                    ..Default::default()
                },
            )
            .await?
            .lines();
        while let Some(l) = lines.try_next().await? {
            println!("{l}");
        }
    } else {
        print!("{}", pods.logs(&pod, &LogParams::default()).await?);
    }
    Ok(())
}

async fn tail_file(
    path: &str,
    follow: bool,
    c: &kube::Client,
    cfg: &Config,
    job: &str,
) -> Result<()> {
    let mut f = tokio::fs::File::open(path).await?;
    let mut pos = 0u64;
    let mut buf = Vec::new();
    let mut last_check = std::time::Instant::now();
    let mut finished = false;
    loop {
        f.seek(SeekFrom::Start(pos)).await?;
        buf.clear();
        pos += f.read_to_end(&mut buf).await? as u64;
        use std::io::Write;
        std::io::stdout().write_all(&buf)?;
        if !follow || (finished && buf.is_empty()) {
            return Ok(());
        }
        if buf.is_empty() {
            tokio::time::sleep(Duration::from_millis(500)).await;
            if last_check.elapsed() > Duration::from_secs(3) {
                last_check = std::time::Instant::now();
                finished = jobs(c, cfg)
                    .get(job)
                    .await
                    .map(|j| is_done(&j))
                    .unwrap_or(false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_from_annotations() {
        let mut j = Job::default();
        j.metadata.annotations = Some(
            [
                ("ksub/output", "/l/j_%a_%N.out"),
                ("ksub/array-ids", "1,3,5"),
            ]
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .into(),
        );
        assert_eq!(log_path(&j, 1, "hp").as_deref(), Some("/l/j_3_hp.out"));
        assert_eq!(log_path(&j, 9, "hp"), None);
    }
}
