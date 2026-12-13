//! One variant per supported flag. Short and long forms map to the same variant.
use super::values::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Directive {
    JobName(String),
    Cpus(u32),
    Mem(u64),
    MemPerCpu(u64),
    Time(Option<u64>),
    Array(Array),
    OutputFile(String),
    ErrorFile(String),
    Nodelist(Vec<String>),
    Chdir(String),
    Export(String),
    Ntasks(u32),
    NodeCount(u32),
    Gres(String),
    Dependency(String),
    /// `#KSUB --image=...`
    Image(String),
    /// `#KSUB --in-place`
    InPlace,
    /// Known sbatch flag with no meaning here: warn.
    Ignored(String),
    Unknown(String),
}

impl Directive {
    pub fn parse(key: &str, val: Option<&str>) -> Result<Directive, String> {
        use Directive as D;
        let v = || val.ok_or_else(|| format!("option '{key}' requires a value"));
        Ok(match key {
            "J" | "job-name" => D::JobName(v()?.into()),
            "c" | "cpus-per-task" => D::Cpus(parse_u32_pos(v()?)?),
            "mem" => D::Mem(parse_mem(v()?)?),
            "mem-per-cpu" => D::MemPerCpu(parse_mem(v()?)?),
            "t" | "time" => D::Time(parse_time(v()?)?),
            "a" | "array" => D::Array(parse_array(v()?)?),
            "o" | "output" => D::OutputFile(v()?.into()),
            "e" | "error" => D::ErrorFile(v()?.into()),
            "w" | "nodelist" => D::Nodelist(parse_nodelist(v()?)?),
            "D" | "chdir" => D::Chdir(v()?.into()),
            "export" => D::Export(v()?.into()),
            "n" | "ntasks" => D::Ntasks(parse_u32_pos(v()?)?),
            // `--nodes=min[-max]`: the minimum decides
            "N" | "nodes" => D::NodeCount(parse_u32_pos(
                v()?.split(['-', ':']).next().unwrap_or_default(),
            )?),
            "gres" => D::Gres(v()?.into()),
            "d" | "dependency" => D::Dependency(v()?.into()),
            "image" => D::Image(v()?.into()),
            "in-place" => D::InPlace,
            "p" | "partition" | "A" | "account" | "q" | "qos" => D::Ignored(key.into()),
            k if k.starts_with("mail-") => D::Ignored(key.into()),
            k => D::Unknown(k.into()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_short_and_long() {
        assert_eq!(Directive::parse("c", Some("4")), Ok(Directive::Cpus(4)));
        assert_eq!(
            Directive::parse("cpus-per-task", Some("4")),
            Ok(Directive::Cpus(4))
        );
        assert_eq!(
            Directive::parse("nodes", Some("1-4")),
            Ok(Directive::NodeCount(1))
        );
        assert_eq!(
            Directive::parse("mail-user", Some("x")),
            Ok(Directive::Ignored("mail-user".into()))
        );
        assert_eq!(
            Directive::parse("zzz", None),
            Ok(Directive::Unknown("zzz".into()))
        );
    }

    #[test]
    fn errors() {
        assert!(Directive::parse("c", None).is_err());
        assert!(Directive::parse("c", Some("0")).is_err());
        assert!(Directive::parse("mem", Some("lots")).is_err());
    }
}
