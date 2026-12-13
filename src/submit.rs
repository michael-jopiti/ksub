use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use k8s_openapi::{
    api::{batch::v1::Job, core::v1::ConfigMap},
    apimachinery::pkg::apis::meta::v1::OwnerReference,
};
use kube::{
    Api, Client,
    api::{DeleteParams, PostParams},
};

use crate::{
    cli::SubmitArgs,
    k8s::{config::Config, job, names},
    ops::{self, hist},
    spec::{self, Ctx, JobSpec},
};

pub fn ctx() -> Result<Ctx> {
    Ok(Ctx {
        user: ops::user(),
        submit_dir: std::env::current_dir()?.to_string_lossy().into(),
        suffix: names::suffix(),
        env: std::env::vars().collect::<BTreeMap<_, _>>(),
    })
}

pub fn spec_from_args(a: &SubmitArgs, cfg: &Config) -> Result<JobSpec> {
    let Some(script) = &a.script else {
        bail!("no script given, see ksub --help")
    };
    let src = std::fs::read_to_string(script)
        .with_context(|| format!("cannot read {}", script.display()))?;
    let abs = std::path::absolute(script)?;
    let spec = spec::build(
        &abs.to_string_lossy(),
        &src,
        &a.args,
        &a.lines(),
        cfg,
        &ctx()?,
    )?;
    for w in &spec.warnings {
        eprintln!("ksub: warning: {w}");
    }
    Ok(spec)
}

pub async fn run(a: SubmitArgs, cfg: &Config) -> Result<()> {
    let spec = spec_from_args(&a, cfg)?;
    if a.dry_run {
        print!("{}", job::render(&spec, cfg)?);
        return Ok(());
    }
    if spec.script.len() > 900_000 {
        bail!("script is larger than the 1 MiB ConfigMap limit, use --in-place");
    }
    submit(&ops::client().await?, cfg, &spec).await?;
    println!("Submitted job {}", spec.name);
    hist::record_submit(cfg, &spec);
    Ok(())
}

/// Create the Job, then the ConfigMap owned by it (so TTL cleanup removes both).
pub async fn submit(client: &Client, cfg: &Config, spec: &JobSpec) -> Result<()> {
    let (job, cm) = job::build(spec, cfg)?;
    let jobs: Api<Job> = Api::namespaced(client.clone(), &cfg.namespace);
    let created = jobs
        .create(&PostParams::default(), &job)
        .await
        .context("creating Job")?;
    let Some(mut cm) = cm else { return Ok(()) };
    cm.metadata.owner_references = Some(vec![OwnerReference {
        api_version: "batch/v1".into(),
        kind: "Job".into(),
        name: spec.name.clone(),
        uid: created.metadata.uid.clone().unwrap_or_default(),
        ..Default::default()
    }]);
    let cms: Api<ConfigMap> = Api::namespaced(client.clone(), &cfg.namespace);
    if let Err(e) = cms.create(&PostParams::default(), &cm).await {
        let _ = jobs.delete(&spec.name, &DeleteParams::foreground()).await;
        return Err(e).context("creating script ConfigMap (Job removed)");
    }
    Ok(())
}
