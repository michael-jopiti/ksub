use std::collections::HashMap;

use anyhow::Result;
use k8s_openapi::api::core::v1::{Node, Pod};
use kube::{Api, api::ListParams};

use super::*;

/// Kubernetes quantity -> f64 (cores or bytes).
fn qty(q: &str) -> f64 {
    let i = q
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(q.len());
    let n: f64 = q[..i].parse().unwrap_or(0.0);
    n * match &q[i..] {
        "m" => 1e-3,
        "k" => 1e3,
        "M" => 1e6,
        "G" => 1e9,
        "T" => 1e12,
        "Ki" => 1024.0,
        "Mi" => 1024f64.powi(2),
        "Gi" => 1024f64.powi(3),
        "Ti" => 1024f64.powi(4),
        _ => 1.0,
    }
}

fn gib(b: f64) -> String {
    format!("{:.1}Gi", b / 1024f64.powi(3))
}

pub async fn run(_cfg: &Config) -> Result<()> {
    let c = client().await?;
    let nodes = Api::<Node>::all(c.clone())
        .list(&ListParams::default())
        .await?
        .items;
    let pods = Api::<Pod>::all(c)
        .list(&ListParams::default().fields("status.phase!=Succeeded,status.phase!=Failed"))
        .await?
        .items;
    let mut used: HashMap<String, (f64, f64)> = HashMap::new();
    for p in pods {
        let Some(spec) = p.spec else { continue };
        let Some(n) = spec.node_name else { continue };
        let e = used.entry(n).or_default();
        for r in spec
            .containers
            .iter()
            .filter_map(|c| c.resources.as_ref()?.requests.as_ref())
        {
            e.0 += r.get("cpu").map_or(0.0, |q| qty(&q.0));
            e.1 += r.get("memory").map_or(0.0, |q| qty(&q.0));
        }
    }
    let mut rows = vec![
        ["NODE", "READY", "CPU (req/alloc)", "MEM (req/alloc)"]
            .map(String::from)
            .to_vec(),
    ];
    for n in nodes {
        let name = n.metadata.name.clone().unwrap_or_default();
        let alloc = n.status.as_ref().and_then(|s| s.allocatable.as_ref());
        let a = |k: &str| alloc.and_then(|m| m.get(k)).map_or(0.0, |q| qty(&q.0));
        let ready = n
            .status
            .iter()
            .flat_map(|s| s.conditions.iter().flatten())
            .any(|c| c.type_ == "Ready" && c.status == "True");
        let (cpu, mem) = used.get(&name).copied().unwrap_or_default();
        rows.push(vec![
            name,
            if ready { "yes" } else { "no" }.into(),
            format!("{cpu:.1}/{:.0}", a("cpu")),
            format!("{}/{}", gib(mem), gib(a("memory"))),
        ]);
    }
    table(rows);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantities() {
        assert_eq!(qty("500m"), 0.5);
        assert_eq!(qty("2"), 2.0);
        assert_eq!(qty("1Gi"), 1073741824.0);
        assert_eq!(qty("128974848"), 128974848.0);
    }
}
