# ksub

Submit Slurm-style batch scripts to a small k3s cluster as Kubernetes Jobs, and manage them with Slurm-like commands.

ksub reads the `#SBATCH` lines of an existing script, builds a Job, and submits it. The script runs in a container with `/shared` and `/scratch` mounted at the same paths as on the hosts.

Status: v1. Single-node, single-task jobs only.

## Install

```sh
cargo install --path .
```

ksub needs a kubeconfig (or in-cluster credentials) for the cluster. It can run on a cluster node or on any machine with a kubeconfig.

## Usage

```sh
ksub job.sh [args...]        # submit
ksub --dry-run job.sh        # print the Job YAML, call no API
```

Example script:

```bash
#!/bin/bash
#SBATCH --job-name=train
#SBATCH --cpus-per-task=4
#SBATCH --mem=8G
#SBATCH --time=2:00:00
#SBATCH --array=0-9%3

python train.py --seed "$SLURM_ARRAY_TASK_ID"
```

```console
$ ksub train.sh
Submitted job train-7f3k
$ ksub q
JOB          STATE    DONE  NODES  AGE  TIME LEFT
train-7f3k   RUNNING  2/10  hp-pc  41s  1h59m
$ ksub logs 7f3k -f
```

`<id>` is the full job name or its short suffix (`7f3k`).

| Command | Slurm equivalent |
|---|---|
| `ksub [opts] job.sh [args...]` | `sbatch` |
| `ksub q [--all]` | `squeue` |
| `ksub cancel <id>` | `scancel` |
| `ksub show <id>` | `scontrol show job` |
| `ksub logs <id> [-f] [--index N]` | `tail -f *.out` |
| `ksub hist` | `sacct` |
| `ksub nodes` | `sinfo` |
| `ksub hold <id>` / `ksub release <id>` | `scontrol hold` / `release` |
| `ksub run -it [opts]` | `srun --pty bash` |

Flags on the command line override the script. Order of precedence: command line, `SBATCH_*` environment variables, script, defaults.

## Supported options

`-J/--job-name`, `-c/--cpus-per-task`, `--mem`, `--mem-per-cpu`, `-t/--time`, `-a/--array` (with `%N`), `-o/--output`, `-e/--error`, `-w/--nodelist`, `-D/--chdir`, `--export`.

- Output patterns: `%x` name, `%j` job id, `%A` array job id, `%a` task id, `%N` node, `%u` user, `%%`. Relative paths are relative to `/shared/logs`.
- `--export`: by default only `SLURM_*` variables reach the container. `--export=VAR,VAR2=val` adds variables. `ALL` is treated as the default, with a warning.
- `--partition`, `--account`, `--qos`, `--mail-*` and unknown options are ignored with a warning.
- `--ntasks>1`, `--nodes>1`, `--gres=gpu*` and `--dependency` are errors, reported with file and line.

ksub-only options, as `#KSUB` lines or command-line flags:

```bash
#KSUB --image=python:3.13   # default: ubuntu:26.04
#KSUB --in-place            # run the script from its /shared path instead of a ConfigMap copy
```

## Configuration

Defaults suit the target cluster. Override any of them in `~/.config/ksub/config.toml`:

```toml
image = "ubuntu:26.04"
uid = 1000
gid = 1000
namespace = "default"
shared_dir = "/shared"
scratch_dir = "/scratch"
log_dir = "/shared/logs"
```

## How it works

- The job runs as uid/gid 1000 with `requests = limits` for CPU and memory.
- The script is delivered through a ConfigMap owned by the Job. Stdout and stderr are teed to the log file.
- Jobs are deleted 7 days after they finish.
- Arrays become Indexed Jobs. `SLURM_ARRAY_TASK_ID` is set from the completion index.
- `ksub hist` reads `/shared/logs/ksub-history.jsonl`.

## Development

```sh
cargo test                  # unit, snapshot and CLI tests, no cluster needed
cargo test -- --ignored     # integration tests, need the k3s cluster and kubectl
```

Snapshots live in `tests/snapshots/`. Update them with `INSTA_UPDATE=always cargo test --test snapshots` and review the diff.

See [SPEC.md](SPEC.md) for the design.

## Limitations

- No `--dependency`, no multi-node or multi-task jobs, no GPUs.
- `ksub run -it` does not forward terminal resizes.
- `ksub hist` records a job's finish the next time it runs, not at the moment the job ends.
