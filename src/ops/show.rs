use anyhow::Result;
use k8s_openapi::api::core::v1::{Event, Pod};
use kube::{Api, api::ListParams};

use super::*;

pub async fn run(cfg: &Config, id: &str) -> Result<()> {
    let c = client().await?;
    let j = resolve(&c, cfg, id).await?;
    let n = name(&j);
    let spec = j.spec.as_ref();
    let tpl = spec.map(|s| &s.template);
    let ctr = tpl
        .and_then(|t| t.spec.as_ref())
        .and_then(|s| s.containers.first());
    let ts = |t: Option<&k8s_openapi::apimachinery::pkg::apis::meta::v1::Time>| {
        t.and_then(epoch)
            .map_or("-".into(), |e| format!("{} ago", fmt_dur(now() - e)))
    };
    println!("Name:       {n}");
    println!("State:      {}", state(&j));
    println!(
        "Script:     {}",
        annotation(&j, "ksub/script").unwrap_or("-")
    );
    println!(
        "Output:     {}",
        annotation(&j, "ksub/output").unwrap_or("-")
    );
    println!(
        "Image:      {}",
        ctr.and_then(|c| c.image.as_deref()).unwrap_or("-")
    );
    if let Some(r) = ctr
        .and_then(|c| c.resources.as_ref())
        .and_then(|r| r.requests.as_ref())
    {
        let g = |k: &str| r.get(k).map_or("-".into(), |q| q.0.clone());
        println!("Resources:  cpu={} memory={}", g("cpu"), g("memory"));
    }
    if let Some(d) = spec.and_then(|s| s.active_deadline_seconds) {
        println!(
            "Time limit: {}",
            crate::script::values::format_time(d as u64)
        );
    }
    println!("Created:    {}", ts(j.metadata.creation_timestamp.as_ref()));
    println!(
        "Started:    {}",
        ts(j.status.as_ref().and_then(|s| s.start_time.as_ref()))
    );
    println!(
        "Finished:   {}",
        ts(j.status.as_ref().and_then(|s| s.completion_time.as_ref()))
    );

    let pods = Api::<Pod>::namespaced(c.clone(), &cfg.namespace)
        .list(&ListParams::default().labels(&format!("job-name={n}")))
        .await?
        .items;
    println!("\nPods:");
    let mut rows = vec![
        ["POD", "PHASE", "NODE", "RESTARTS"]
            .map(String::from)
            .to_vec(),
    ];
    for p in &pods {
        let phase = p
            .status
            .as_ref()
            .and_then(|s| s.phase.clone())
            .unwrap_or_default();
        let node = p
            .spec
            .as_ref()
            .and_then(|s| s.node_name.clone())
            .unwrap_or("-".into());
        let restarts: i32 = p
            .status
            .iter()
            .flat_map(|s| s.container_statuses.iter().flatten())
            .map(|c| c.restart_count)
            .sum();
        rows.push(vec![
            p.metadata.name.clone().unwrap_or_default(),
            phase,
            node,
            restarts.to_string(),
        ]);
    }
    table(rows);

    println!("\nEvents:");
    let events = Api::<Event>::namespaced(c, &cfg.namespace);
    let mut evs = Vec::new();
    let names =
        std::iter::once(n.clone()).chain(pods.iter().filter_map(|p| p.metadata.name.clone()));
    for o in names {
        let lp = ListParams::default().fields(&format!("involvedObject.name={o}"));
        evs.extend(events.list(&lp).await?.items);
    }
    evs.sort_by_key(|e| e.metadata.creation_timestamp.as_ref().and_then(epoch));
    for e in evs {
        let t = ts(e.metadata.creation_timestamp.as_ref());
        println!(
            "{t:>12}  {:<8} {:<20} {}",
            e.type_.unwrap_or_default(),
            e.reason.unwrap_or_default(),
            e.message.unwrap_or_default()
        );
    }
    Ok(())
}
