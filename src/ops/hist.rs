//! `/shared/logs/ksub-history.jsonl`: one JSON record per line. `submit` is written by ksub at
//! submit time. `finish` is written the next time `ksub hist` sees the Job done (no daemon).
use std::{collections::HashMap, io::Write};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::*;
use crate::spec::JobSpec;

#[derive(Serialize, Deserialize)]
struct Rec {
    event: String,
    name: String,
    job_name: String,
    user: String,
    time: String,
    state: Option<String>,
}

fn append(cfg: &Config, r: &Rec) -> Result<()> {
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(cfg.history_file())?;
    writeln!(f, "{}", serde_json::to_string(r)?)?;
    Ok(())
}

fn rec(event: &str, name: &str, job_name: &str, user: &str, state: Option<&str>) -> Rec {
    Rec {
        event: event.into(),
        name: name.into(),
        job_name: job_name.into(),
        user: user.into(),
        time: chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        state: state.map(Into::into),
    }
}

/// Best effort: a missing /shared on a Mac must not fail the submit.
pub fn record_submit(cfg: &Config, s: &JobSpec) {
    if let Err(e) = append(cfg, &rec("submit", &s.name, &s.job_name, &s.user, None)) {
        eprintln!("ksub: warning: history not written: {e}");
    }
}

fn read(cfg: &Config) -> Vec<Rec> {
    let text = std::fs::read_to_string(cfg.history_file()).unwrap_or_default();
    text.lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

pub async fn run(cfg: &Config) -> Result<()> {
    let me = user();
    let mut recs = read(cfg);
    // Record finished jobs that have no `finish` line yet.
    if let Ok(c) = client().await {
        let lp = kube::api::ListParams::default().labels(&format!("ksub/user={}", user_label()));
        if let Ok(list) = jobs(&c, cfg).list(&lp).await {
            for j in list.items.iter().filter(|j| is_done(j)) {
                let n = name(j);
                if recs.iter().any(|r| r.event == "finish" && r.name == n) {
                    continue;
                }
                let jn = annotation(j, "ksub/job-name").unwrap_or(&n);
                let r = rec("finish", &n, jn, &me, Some(state(j)));
                if append(cfg, &r).is_ok() {
                    recs.push(r);
                }
            }
        }
    }
    let finish: HashMap<&str, &Rec> = recs
        .iter()
        .filter(|r| r.event == "finish")
        .map(|r| (r.name.as_str(), r))
        .collect();
    let mut rows = vec![
        ["JOB", "NAME", "STATE", "SUBMITTED", "FINISHED"]
            .map(String::from)
            .to_vec(),
    ];
    for r in recs.iter().filter(|r| r.event == "submit" && r.user == me) {
        let f = finish.get(r.name.as_str());
        rows.push(vec![
            r.name.clone(),
            r.job_name.clone(),
            f.and_then(|f| f.state.clone()).unwrap_or("UNKNOWN".into()),
            r.time.clone(),
            f.map_or("-".into(), |f| f.time.clone()),
        ]);
    }
    table(rows);
    Ok(())
}
