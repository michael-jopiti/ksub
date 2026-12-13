use anyhow::Result;
use kube::api::DeleteParams;

use super::*;

pub async fn run(cfg: &Config, id: &str) -> Result<()> {
    let c = client().await?;
    let job = resolve(&c, cfg, id).await?;
    jobs(&c, cfg)
        .delete(&name(&job), &DeleteParams::foreground())
        .await?;
    println!("Cancelled job {}", name(&job));
    Ok(())
}
