use std::collections::{BTreeSet, HashMap};

use anyhow::Result;
use k8s_openapi::api::core::v1::Pod;
use kube::{Api, api::ListParams};

use super::*;

pub async fn run(cfg: &Config, all: bool) -> Result<()> {
    let c = client().await?;
    let sel = if all {
        "ksub/user".to_string()
    } else {
        format!("ksub/user={}", user_label())
    };
    let lp = ListParams::default().labels(&sel);
    let mut jobs = jobs(&c, cfg).list(&lp).await?.items;
    let pods = Api::<Pod>::namespaced(c, &cfg.namespace)
        .list(&lp)
        .await?
        .items;
    let mut nodes: HashMap<String, BTreeSet<String>> = HashMap::new();
    for p in pods {
        let job = p
            .metadata
            .labels
            .as_ref()
            .and_then(|l| l.get("job-name"))
            .cloned();
        if let (Some(job), Some(n)) = (job, p.spec.and_then(|s| s.node_name)) {
            nodes.entry(job).or_default().insert(n);
        }
    }
    jobs.sort_by_key(|j| j.metadata.creation_timestamp.as_ref().and_then(epoch));
    let mut rows = vec![
        ["JOB", "STATE", "DONE", "NODES", "AGE", "TIME LEFT"]
            .map(String::from)
            .to_vec(),
    ];
    for j in &jobs {
        let st = state(j);
        let spec = j.spec.as_ref();
        let done = j.status.as_ref().and_then(|s| s.succeeded).unwrap_or(0);
        let total = spec.and_then(|s| s.completions).unwrap_or(1);
        let age = j
            .metadata
            .creation_timestamp
            .as_ref()
            .and_then(epoch)
            .map_or("-".into(), |t| fmt_dur(now() - t));
        let left = match (
            st,
            spec.and_then(|s| s.active_deadline_seconds),
            j.status
                .as_ref()
                .and_then(|s| s.start_time.as_ref())
                .and_then(epoch),
        ) {
            ("RUNNING", Some(d), Some(start)) => fmt_dur(start + d - now()),
            _ => "-".into(),
        };
        let n = nodes
            .get(&name(j))
            .map(|s| s.iter().cloned().collect::<Vec<_>>().join(","))
            .unwrap_or("-".into());
        rows.push(vec![
            name(j),
            st.into(),
            format!("{done}/{total}"),
            n,
            age,
            left,
        ]);
    }
    table(rows);
    Ok(())
}
