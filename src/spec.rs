//! Merge defaults < script < env SBATCH_* < CLI flags into a `JobSpec`. No Kubernetes types here.
use std::{collections::BTreeMap, path::Path};

use crate::{
    error::{KsubError, Loc},
    k8s::{config::Config, names},
    script::{
        directive::Directive,
        lexer::{RawLine, lex},
        values::{Array, Piece, parse_output},
    },
};

#[derive(Debug, Clone)]
pub struct JobSpec {
    /// Kubernetes name = slurm job id (`<name>-<suffix>`).
    pub name: String,
    pub job_name: String,
    pub user: String,
    pub script_path: String,
    pub script: String,
    pub args: Vec<String>,
    pub image: String,
    pub in_place: bool,
    pub cpus: u32,
    pub mem_mib: u64,
    pub time_secs: Option<u64>,
    pub array: Option<Array>,
    pub output: Vec<Piece>,
    /// `None` = stderr goes to the output file.
    pub error: Option<Vec<Piece>>,
    pub nodes: Vec<String>,
    pub workdir: String,
    pub submit_dir: String,
    pub export: Vec<(String, String)>,
    pub warnings: Vec<String>,
}

/// Everything impure, passed in so `build` stays a pure function.
pub struct Ctx {
    pub user: String,
    pub submit_dir: String,
    pub suffix: String,
    pub env: BTreeMap<String, String>,
}

fn parse_lines(
    dirs: &mut Vec<(Loc, Directive)>,
    file: &str,
    lines: &[RawLine],
) -> Result<(), KsubError> {
    for r in lines {
        let loc = Loc::new(file, r.line);
        let d =
            Directive::parse(&r.key, r.value.as_deref()).map_err(|m| KsubError::new(&loc, m))?;
        dirs.push((loc, d));
    }
    Ok(())
}

fn under(p: &str, root: &str) -> bool {
    Path::new(p).starts_with(root)
}

pub fn build(
    script_path: &str,
    src: &str,
    args: &[String],
    cli: &[RawLine],
    cfg: &Config,
    ctx: &Ctx,
) -> Result<JobSpec, KsubError> {
    use Directive as D;
    let mut dirs = Vec::new();
    let lines = lex(src).map_err(|(l, m)| KsubError::new(&Loc::new(script_path, l), m))?;
    parse_lines(&mut dirs, script_path, &lines)?;
    for (k, v) in &ctx.env {
        let Some(rest) = k.strip_prefix("SBATCH_") else {
            continue;
        };
        let key = match rest {
            "TIMELIMIT" => "time".to_string(),
            "ARRAY_INDEX" => "array".into(),
            "MEM_PER_NODE" => "mem".into(),
            r => r.to_lowercase().replace('_', "-"),
        };
        let loc = Loc::new(&format!("${k}"), 0);
        match Directive::parse(&key, Some(v)).map_err(|m| KsubError::new(&loc, m))? {
            D::Unknown(_) | D::Ignored(_) => {} // sbatch has many env vars we do not model
            d => dirs.push((loc, d)),
        }
    }
    parse_lines(&mut dirs, "<command line>", cli)?;

    let mut job_name = None;
    let (mut cpus, mut mem, mut per_cpu, mut time) = (1u32, None, None, None);
    let (mut array, mut out, mut err, mut nodes, mut chdir) = (None, None, None, vec![], None);
    let mut export = Vec::new();
    let (mut image, mut in_place) = (cfg.image.clone(), false);
    let (mut ntasks, mut node_count, mut gres, mut dep) = (None, None, None, None);
    let mut warnings = Vec::new();

    for (loc, d) in dirs {
        match d {
            D::JobName(v) => job_name = Some(v),
            D::Cpus(v) => cpus = v,
            D::Mem(v) => (mem, per_cpu) = (Some(v), None),
            D::MemPerCpu(v) => (mem, per_cpu) = (None, Some(v)),
            D::Time(v) => time = v,
            D::Array(v) => array = Some(v),
            D::OutputFile(v) => out = Some(v),
            D::ErrorFile(v) => err = Some(v),
            D::Nodelist(v) => nodes = v,
            D::Chdir(v) => chdir = Some(v),
            D::Export(v) => export = resolve_export(&v, ctx, &loc, &mut warnings),
            D::Ntasks(v) => ntasks = Some((loc, v)),
            D::NodeCount(v) => node_count = Some((loc, v)),
            D::Gres(v) => gres = Some((loc, v)),
            D::Dependency(v) => dep = Some((loc, v)),
            D::Image(v) => image = v,
            D::InPlace => in_place = true,
            D::Ignored(k) => warnings.push(format!("{loc}: option '{k}' is ignored")),
            D::Unknown(k) => warnings.push(format!("{loc}: unknown option '{k}' ignored")),
        }
    }

    if let Some((loc, n)) = ntasks.filter(|(_, n)| *n > 1) {
        return Err(KsubError::new(
            &loc,
            format!("--ntasks={n} is not supported (single task only)"),
        ));
    }
    if let Some((loc, n)) = node_count.filter(|(_, n)| *n > 1) {
        return Err(KsubError::new(
            &loc,
            format!("--nodes={n} is not supported (single node only)"),
        ));
    }
    match gres {
        Some((loc, g)) if g.contains("gpu") => {
            return Err(KsubError::new(
                &loc,
                format!("--gres={g}: GPUs are not supported"),
            ));
        }
        Some((loc, g)) => warnings.push(format!("{loc}: --gres={g} is ignored")),
        None => {}
    }
    if let Some((loc, _)) = dep {
        return Err(KsubError::new(&loc, "--dependency is not supported yet"));
    }
    if in_place && !under(script_path, &cfg.shared_dir) {
        return Err(KsubError::new(
            &Loc::new(script_path, 0),
            format!("--in-place needs a script under {}", cfg.shared_dir),
        ));
    }

    let job_name = job_name.unwrap_or_else(|| {
        Path::new(script_path)
            .file_name()
            .map_or("ksub-job".into(), |f| f.to_string_lossy().into())
    });
    let name = format!("{}-{}", names::from(&job_name), ctx.suffix);
    let pat = |p: &str| {
        let p = if p.starts_with('/') {
            p.to_string()
        } else {
            format!(
                "{}/{p}",
                cfg.log_dir.trim_end_matches('/').replace('%', "%%")
            )
        };
        parse_output(&p, &job_name, &name, &ctx.user)
    };
    let default_out = if array.is_some() {
        "%x_%A_%a.out"
    } else {
        "%x_%j.out"
    };
    let output = pat(out.as_deref().unwrap_or(default_out));
    let error = err.map(|e| pat(&e)).filter(|e| *e != output);

    let workdir = match chdir {
        Some(d) if d.starts_with('/') => d,
        Some(d) => format!("{}/{d}", ctx.submit_dir.trim_end_matches('/')),
        None if under(&ctx.submit_dir, &cfg.shared_dir) => ctx.submit_dir.clone(),
        None => cfg.shared_dir.clone(),
    };

    Ok(JobSpec {
        name,
        job_name,
        user: ctx.user.clone(),
        script_path: script_path.into(),
        script: src.into(),
        args: args.to_vec(),
        image,
        in_place,
        cpus,
        mem_mib: mem
            .or(per_cpu.map(|m: u64| m.saturating_mul(cpus.into())))
            .unwrap_or(1024),
        time_secs: time,
        array,
        output,
        error,
        nodes,
        workdir,
        submit_dir: ctx.submit_dir.clone(),
        export,
        warnings,
    })
}

/// `ALL`/`NONE` -> default (only SLURM_* vars). `VAR` copies from the submit env, `VAR=val` sets.
fn resolve_export(
    v: &str,
    ctx: &Ctx,
    loc: &Loc,
    warnings: &mut Vec<String>,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for item in v.split(',').map(str::trim).filter(|i| !i.is_empty()) {
        match item.split_once('=') {
            Some((k, val)) => out.push((k.into(), val.into())),
            None if item.eq_ignore_ascii_case("all") => warnings.push(format!(
                "{loc}: --export=ALL would break the container; passing only SLURM_* variables"
            )),
            None if item.eq_ignore_ascii_case("none") || item.eq_ignore_ascii_case("nil") => {}
            None => match ctx.env.get(item) {
                Some(val) => out.push((item.into(), val.clone())),
                None => warnings.push(format!("{loc}: --export: {item} is not set, skipped")),
            },
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(env: &[(&str, &str)]) -> Ctx {
        Ctx {
            user: "mike".into(),
            submit_dir: "/shared/mike".into(),
            suffix: "ab12".into(),
            env: env
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }
    }

    fn b(src: &str, cli: &[(&str, &str)], env: &[(&str, &str)]) -> Result<JobSpec, KsubError> {
        let cli: Vec<_> = cli
            .iter()
            .map(|(k, v)| RawLine {
                line: 0,
                key: k.to_string(),
                value: Some(v.to_string()),
            })
            .collect();
        build(
            "/shared/mike/job.sh",
            src,
            &[],
            &cli,
            &Config::default(),
            &ctx(env),
        )
    }

    #[test]
    fn defaults() {
        let s = b("#!/bin/bash\n", &[], &[]).unwrap();
        assert_eq!((s.cpus, s.mem_mib, s.time_secs), (1, 1024, None));
        assert_eq!(s.name, "job-sh-ab12");
        assert_eq!(s.workdir, "/shared/mike");
    }

    #[test]
    fn precedence_cli_env_script() {
        let src = "#SBATCH -c 2\n#SBATCH -c 3\n";
        assert_eq!(b(src, &[], &[]).unwrap().cpus, 3); // later line wins
        assert_eq!(
            b(src, &[], &[("SBATCH_CPUS_PER_TASK", "4")]).unwrap().cpus,
            4
        );
        assert_eq!(
            b(src, &[("c", "5")], &[("SBATCH_CPUS_PER_TASK", "4")])
                .unwrap()
                .cpus,
            5
        );
    }

    #[test]
    fn mem_per_cpu_times_cpus_and_mutual_override() {
        let s = b("#SBATCH -c 4\n#SBATCH --mem-per-cpu=2G\n", &[], &[]).unwrap();
        assert_eq!(s.mem_mib, 8192);
        let s = b(
            "#SBATCH -c 4\n#SBATCH --mem-per-cpu=2G\n#SBATCH --mem=1G\n",
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(s.mem_mib, 1024);
    }

    #[test]
    fn errors_carry_line() {
        for (src, line) in [
            ("#!/bin/sh\n#SBATCH --ntasks=4\n", 2),
            ("#SBATCH --nodes=2\n", 1),
            ("\n\n#SBATCH --gres=gpu:1\n", 3),
            ("#SBATCH --dependency=afterok:1\n", 1),
            ("#SBATCH --mem=lots\n", 1),
        ] {
            let e = b(src, &[], &[]).unwrap_err();
            assert_eq!(e.loc.line, line, "{src}: {e}");
        }
        assert!(b("#SBATCH --ntasks=1\n#SBATCH --nodes=1\n", &[], &[]).is_ok());
        // later value overrides the invalid one
        assert!(b("#SBATCH --ntasks=4\n#SBATCH --ntasks=1\n", &[], &[]).is_ok());
    }

    #[test]
    fn warnings_not_errors() {
        let s = b(
            "#SBATCH -p short\n#SBATCH --bogus=1\n#SBATCH --export=ALL\n",
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(s.warnings.len(), 3);
    }

    #[test]
    fn export_list() {
        let s = b("#SBATCH --export=FOO,BAR=1,MISSING\n", &[], &[("FOO", "x")]).unwrap();
        assert_eq!(
            s.export,
            [("FOO".into(), "x".into()), ("BAR".into(), "1".into())]
        );
        assert_eq!(s.warnings.len(), 1);
    }

    #[test]
    fn output_defaults_and_same_error() {
        let s = b("#SBATCH -a 0-3\n", &[], &[]).unwrap();
        assert_eq!(
            crate::script::values::pieces_to_pattern(&s.output),
            "/shared/logs/job.sh_job-sh-ab12_%a.out"
        );
        let s = b("#SBATCH -o x.out\n#SBATCH -e x.out\n", &[], &[]).unwrap();
        assert!(s.error.is_none());
    }

    #[test]
    fn workdir() {
        let s = b("#SBATCH -D sub\n", &[], &[]).unwrap();
        assert_eq!(s.workdir, "/shared/mike/sub");
        let mut c = ctx(&[]);
        c.submit_dir = "/Users/mac/x".into();
        let s = build("/shared/job.sh", "", &[], &[], &Config::default(), &c).unwrap();
        assert_eq!(s.workdir, "/shared");
    }

    #[test]
    fn in_place_needs_shared() {
        let c = ctx(&[]);
        let r = build(
            "/home/x/job.sh",
            "#KSUB --in-place\n",
            &[],
            &[],
            &Config::default(),
            &c,
        );
        assert!(r.is_err());
    }
}
