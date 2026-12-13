//! JobSpec -> Job (+ ConfigMap holding the script).
use anyhow::Result;
use k8s_openapi::api::{batch::v1::Job, core::v1::ConfigMap};
use serde_json::{Value, json};

use super::{config::Config, names};
use crate::{
    script::values::{mem_quantity, pieces_to_pattern, pieces_to_shell, shell_quote},
    spec::JobSpec,
};

const SCRIPT_MOUNT: &str = "/ksub";
const TTL_SECS: i64 = 604_800;

fn kv(k: &str, v: &str) -> Value {
    json!({"name": k, "value": v})
}

fn env(s: &JobSpec, cfg: &Config) -> Vec<Value> {
    let mut e = vec![
        kv("SLURM_JOB_ID", &s.name),
        kv("SLURM_JOB_NAME", &s.job_name),
        kv("SLURM_CPUS_PER_TASK", &s.cpus.to_string()),
        kv("SLURM_SUBMIT_DIR", &s.submit_dir),
        // $(VAR) is expanded by Kubernetes from the entries above
        kv("TMPDIR", &format!("{}/$(SLURM_JOB_ID)", cfg.scratch_dir)),
        json!({"name": "SLURMD_NODENAME", "valueFrom": {"fieldRef": {"fieldPath": "spec.nodeName"}}}),
    ];
    if let Some(a) = &s.array {
        e.push(kv("SLURM_ARRAY_JOB_ID", &s.name));
        e.push(kv("SLURM_ARRAY_TASK_COUNT", &a.ids.len().to_string()));
        e.push(kv("SLURM_ARRAY_TASK_MIN", &a.ids[0].to_string()));
        e.push(kv(
            "SLURM_ARRAY_TASK_MAX",
            &a.ids[a.ids.len() - 1].to_string(),
        ));
        if !a.is_contiguous() {
            e.push(kv("KSUB_ARRAY_IDS", &ids_csv(&a.ids)));
        }
    }
    // `$$(` is the Kubernetes escape for a literal `$(`
    e.extend(s.export.iter().map(|(k, v)| kv(k, &v.replace("$(", "$$("))));
    e
}

fn ids_csv(ids: &[u32]) -> String {
    ids.iter().map(u32::to_string).collect::<Vec<_>>().join(",")
}

/// `bash -c` body: map array index, tee output to the log files, keep the script's exit code.
fn wrapper(s: &JobSpec) -> String {
    let script = if s.in_place {
        shell_quote(&s.script_path)
    } else {
        format!("{SCRIPT_MOUNT}/job.sh")
    };
    let run = format!("bash {script} \"$@\"");
    let mut w = String::from("set -o pipefail\nmkdir -p \"$TMPDIR\"\n");
    if let Some(a) = &s.array {
        w += if a.is_contiguous() {
            "export SLURM_ARRAY_TASK_ID=$JOB_COMPLETION_INDEX\n"
        } else {
            "IFS=, read -ra _ids <<<\"$KSUB_ARRAY_IDS\"\nexport SLURM_ARRAY_TASK_ID=${_ids[$JOB_COMPLETION_INDEX]}\n"
        };
    }
    w += &format!(
        "out={}\nmkdir -p \"$(dirname \"$out\")\"\n",
        pieces_to_shell(&s.output)
    );
    match &s.error {
        None => w += &format!("{run} 2>&1 | tee -a \"$out\"\n"),
        Some(e) => {
            w += &format!(
                "err={}\nmkdir -p \"$(dirname \"$err\")\"\n",
                pieces_to_shell(e)
            );
            w += &format!("( {run} 2>&1 1>&3 | tee -a \"$err\" >&2 ) 3>&1 | tee -a \"$out\"\n");
        }
    }
    w
}

/// Pod spec. `command: Some` = plain command (interactive `run`), `None` = the script wrapper.
pub fn pod_spec(s: &JobSpec, cfg: &Config, command: Option<Vec<String>>) -> Value {
    let mut mounts = Vec::new();
    let mut volumes = Vec::new();
    for (i, p) in cfg.mounts().iter().enumerate() {
        mounts.push(json!({"name": format!("mount-{i}"), "mountPath": p}));
        volumes.push(
            json!({"name": format!("mount-{i}"), "hostPath": {"path": p, "type": "Directory"}}),
        );
    }
    let command = match command {
        Some(c) => c,
        None => {
            if !s.in_place {
                mounts.push(json!({"name": "script", "mountPath": SCRIPT_MOUNT, "readOnly": true}));
                volumes.push(
                    json!({"name": "script", "configMap": {"name": format!("{}-script", s.name)}}),
                );
            }
            ["bash".into(), "-c".into(), wrapper(s), "ksub".into()]
                .into_iter()
                .chain(s.args.iter().cloned())
                .collect()
        }
    };
    let res = json!({"cpu": s.cpus.to_string(), "memory": mem_quantity(s.mem_mib)});
    let mut pod = json!({
        "restartPolicy": "Never",
        "securityContext": {"runAsUser": cfg.uid, "runAsGroup": cfg.gid},
        "containers": [{
            "name": "main",
            "image": s.image,
            "command": command,
            "workingDir": s.workdir,
            "env": env(s, cfg),
            "resources": {"requests": res, "limits": res},
            "volumeMounts": mounts,
        }],
        "volumes": volumes,
    });
    match s.nodes.as_slice() {
        [] => {}
        [n] => pod["nodeSelector"] = json!({"kubernetes.io/hostname": n}),
        many => {
            pod["affinity"] = json!({"nodeAffinity": {"requiredDuringSchedulingIgnoredDuringExecution": {
                "nodeSelectorTerms": [{"matchExpressions": [
                    {"key": "kubernetes.io/hostname", "operator": "In", "values": many}
                ]}]
            }}});
        }
    }
    pod
}

pub fn build(s: &JobSpec, cfg: &Config) -> Result<(Job, Option<ConfigMap>)> {
    let labels =
        json!({"ksub/user": names::label(&s.user), "ksub/name": names::label(&s.job_name)});
    let mut ann = json!({
        "ksub/script": s.script_path,
        "ksub/job-name": s.job_name,
        "ksub/output": pieces_to_pattern(&s.output),
    });
    if let Some(e) = &s.error {
        ann["ksub/error"] = json!(pieces_to_pattern(e));
    }
    let mut spec = json!({
        "backoffLimit": 0,
        "ttlSecondsAfterFinished": TTL_SECS,
        "template": {"metadata": {"labels": labels}, "spec": pod_spec(s, cfg, None)},
    });
    if let Some(t) = s.time_secs {
        spec["activeDeadlineSeconds"] = json!(t);
    }
    if let Some(a) = &s.array {
        let n = a.ids.len();
        spec["completionMode"] = json!("Indexed");
        spec["completions"] = json!(n);
        spec["parallelism"] = json!(a.max_parallel.map_or(n, |m| (m as usize).min(n)));
        if !a.is_contiguous() {
            ann["ksub/array-ids"] = json!(ids_csv(&a.ids));
        }
    }
    let job = serde_json::from_value(json!({
        "apiVersion": "batch/v1", "kind": "Job",
        "metadata": {"name": s.name, "namespace": cfg.namespace, "labels": labels, "annotations": ann},
        "spec": spec,
    }))?;
    let cm = (!s.in_place)
        .then(|| {
            serde_json::from_value(json!({
                "apiVersion": "v1", "kind": "ConfigMap",
                "metadata": {"name": format!("{}-script", s.name), "namespace": cfg.namespace, "labels": labels},
                "data": {"job.sh": s.script},
            }))
        })
        .transpose()?;
    Ok((job, cm))
}

/// Dry-run output: Job, then ConfigMap.
pub fn render(s: &JobSpec, cfg: &Config) -> Result<String> {
    let (job, cm) = build(s, cfg)?;
    let mut out = serde_yaml::to_string(&job)?;
    if let Some(cm) = cm {
        out += "---\n";
        out += &serde_yaml::to_string(&cm)?;
    }
    Ok(out)
}
