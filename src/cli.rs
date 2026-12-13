use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use crate::script::lexer::RawLine;

#[derive(Parser)]
#[command(
    name = "ksub",
    version,
    about = "Submit Slurm-style batch scripts as Kubernetes Jobs",
    args_conflicts_with_subcommands = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub cmd: Option<Cmd>,
    #[command(flatten)]
    pub submit: SubmitArgs,
}

/// `ksub [opts] job.sh [args...]`: option flags take sbatch's meaning and override `#SBATCH` lines.
#[derive(Args)]
pub struct SubmitArgs {
    /// Print the Job YAML, call no API
    #[arg(long)]
    pub dry_run: bool,
    #[arg(short = 'J', long)]
    pub job_name: Option<String>,
    #[arg(short = 'c', long)]
    pub cpus_per_task: Option<String>,
    #[arg(long)]
    pub mem: Option<String>,
    #[arg(long)]
    pub mem_per_cpu: Option<String>,
    #[arg(short = 't', long)]
    pub time: Option<String>,
    #[arg(short = 'a', long)]
    pub array: Option<String>,
    #[arg(short = 'o', long)]
    pub output: Option<String>,
    #[arg(short = 'e', long)]
    pub error: Option<String>,
    #[arg(short = 'w', long)]
    pub nodelist: Option<String>,
    #[arg(short = 'D', long)]
    pub chdir: Option<String>,
    #[arg(long)]
    pub export: Option<String>,
    /// Container image
    #[arg(long)]
    pub image: Option<String>,
    /// Run the script from its /shared path instead of a ConfigMap copy
    #[arg(long)]
    pub in_place: bool,
    pub script: Option<PathBuf>,
    /// Arguments passed to the script
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    pub args: Vec<String>,
}

impl SubmitArgs {
    pub fn lines(&self) -> Vec<RawLine> {
        let opts = [
            ("job-name", &self.job_name),
            ("cpus-per-task", &self.cpus_per_task),
            ("mem", &self.mem),
            ("mem-per-cpu", &self.mem_per_cpu),
            ("time", &self.time),
            ("array", &self.array),
            ("output", &self.output),
            ("error", &self.error),
            ("nodelist", &self.nodelist),
            ("chdir", &self.chdir),
            ("export", &self.export),
            ("image", &self.image),
        ];
        let mut v: Vec<RawLine> = opts
            .into_iter()
            .filter_map(|(k, val)| {
                val.as_ref().map(|x| RawLine {
                    line: 0,
                    key: k.into(),
                    value: Some(x.clone()),
                })
            })
            .collect();
        if self.in_place {
            v.push(RawLine {
                line: 0,
                key: "in-place".into(),
                value: None,
            });
        }
        v
    }
}

#[derive(Subcommand)]
pub enum Cmd {
    /// List jobs (squeue)
    Q {
        /// Jobs of all users
        #[arg(long)]
        all: bool,
    },
    /// Delete a job (scancel)
    Cancel { id: String },
    /// Job details, pods and events (scontrol show job)
    Show { id: String },
    /// Print or follow a job's log
    Logs {
        id: String,
        #[arg(short, long)]
        follow: bool,
        /// Array task index
        #[arg(long, default_value_t = 0)]
        index: usize,
    },
    /// Job history (sacct)
    Hist,
    /// Nodes and requested resources (sinfo)
    Nodes,
    /// Suspend a job (scontrol hold)
    Hold { id: String },
    /// Resume a held job (scontrol release)
    Release { id: String },
    /// Interactive pod, deleted on exit (srun --pty bash)
    Run {
        #[arg(short, long)]
        interactive: bool,
        #[arg(short, long)]
        tty: bool,
        #[arg(long)]
        image: Option<String>,
        #[arg(short = 'c', long)]
        cpus_per_task: Option<String>,
        #[arg(long)]
        mem: Option<String>,
        #[arg(short = 'w', long)]
        nodelist: Option<String>,
        /// Command to run (default: bash)
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        command: Vec<String>,
    },
}
