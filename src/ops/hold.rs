use anyhow::Result;
use kube::api::{Patch, PatchParams};
use serde_json::json;

use super::*;

/// `hold = true` suspends the Job (running pods are stopped), `false` resumes it.
pub async fn run(cfg: &Config, id: &str, hold: bool) -> Result<()> {
    let c = client().await?;
    let job = resolve(&c, cfg, id).await?;
    let patch = Patch::Merge(json!({"spec": {"suspend": hold}}));
    jobs(&c, cfg)
        .patch(&name(&job), &PatchParams::default(), &patch)
        .await?;
    println!(
        "{} job {}",
        if hold { "Held" } else { "Released" },
        name(&job)
    );
    Ok(())
}
