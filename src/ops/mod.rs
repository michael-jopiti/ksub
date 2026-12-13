//! Cluster commands. Only this module and `submit.rs` touch the network.
use anyhow::{Result, bail};
use k8s_openapi::{api::batch::v1::Job, apimachinery::pkg::apis::meta::v1::Time};
use kube::{Api, Client, api::ListParams};

use crate::k8s::{config::Config, names};

pub mod cancel;
pub mod hist;
pub mod hold;
pub mod logs;
pub mod nodes;
pub mod q;
pub mod run;
pub mod show;

pub fn user() -> String {
    std::env::var("USER").unwrap_or_else(|_| "unknown".into())
}

pub fn user_label() -> String {
    names::label(&user())
}

pub async fn client() -> Result<Client> {
    Ok(Client::try_default().await?)
}

pub fn jobs(c: &Client, cfg: &Config) -> Api<Job> {
    Api::namespaced(c.clone(), &cfg.namespace)
}

pub fn state(j: &Job) -> &'static str {
    let cond = |t: &str| {
        j.status
            .as_ref()
            .and_then(|s| s.conditions.as_ref())
            .and_then(|c| c.iter().find(|c| c.type_ == t && c.status == "True"))
    };
    if cond("Complete").is_some() {
        "COMPLETED"
    } else if let Some(f) = cond("Failed") {
        if f.reason.as_deref() == Some("DeadlineExceeded") {
            "TIMEOUT"
        } else {
            "FAILED"
        }
    } else if j.spec.as_ref().and_then(|s| s.suspend) == Some(true) {
        "HELD"
    } else if j.status.as_ref().and_then(|s| s.active).unwrap_or(0) > 0 {
        "RUNNING"
    } else {
        "PENDING"
    }
}

pub fn is_done(j: &Job) -> bool {
    matches!(state(j), "COMPLETED" | "FAILED" | "TIMEOUT")
}

/// Unix seconds of a k8s timestamp (read through its RFC 3339 form, independent of the time crate).
pub fn epoch(t: &Time) -> Option<i64> {
    let v = serde_json::to_value(t).ok()?;
    chrono::DateTime::parse_from_rfc3339(v.as_str()?)
        .ok()
        .map(|d| d.timestamp())
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn fmt_dur(secs: i64) -> String {
    let s = secs.max(0);
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m{:02}s", s / 60, s % 60),
        3600..86400 => format!("{}h{:02}m", s / 3600, s / 60 % 60),
        _ => format!("{}d{:02}h", s / 86400, s / 3600 % 24),
    }
}

pub fn table(rows: Vec<Vec<String>>) {
    let cols = rows.first().map_or(0, Vec::len);
    let w: Vec<usize> = (0..cols)
        .map(|i| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0))
        .collect();
    for r in rows {
        let line: Vec<String> = r.iter().zip(&w).map(|(c, w)| format!("{c:<w$}")).collect();
        println!("{}", line.join("  ").trim_end());
    }
}

/// Full job name or its short suffix (`7f3k`).
pub async fn resolve(c: &Client, cfg: &Config, id: &str) -> Result<Job> {
    let list = jobs(c, cfg)
        .list(&ListParams::default().labels("ksub/user"))
        .await?;
    let hits: Vec<Job> = list
        .items
        .into_iter()
        .filter(|j| {
            let n = j.metadata.name.as_deref().unwrap_or("");
            n == id || n.ends_with(&format!("-{id}"))
        })
        .collect();
    match hits.len() {
        1 => Ok(hits.into_iter().next().unwrap()),
        0 => bail!("no job matches '{id}'"),
        _ => bail!("'{id}' is ambiguous, use the full name"),
    }
}

pub fn name(j: &Job) -> String {
    j.metadata.name.clone().unwrap_or_default()
}

pub fn annotation<'a>(j: &'a Job, k: &str) -> Option<&'a str> {
    j.metadata.annotations.as_ref()?.get(k).map(String::as_str)
}
