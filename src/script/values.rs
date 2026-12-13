//! Value parsers for sbatch option values. Pure, never panic.

fn num(x: &str) -> Result<u64, String> {
    if x.is_empty() || !x.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("'{x}' is not a number"));
    }
    x.parse().map_err(|_| format!("'{x}' is too large"))
}

fn num32(x: &str) -> Result<u32, String> {
    u32::try_from(num(x)?).map_err(|_| format!("'{x}' is too large"))
}

pub fn parse_u32_pos(x: &str) -> Result<u32, String> {
    match num32(x)? {
        0 => Err("value must be > 0".into()),
        n => Ok(n),
    }
}

// ---- memory -------------------------------------------------------------------------------

/// `--mem`: bare number = MB, units K/M/G/T (binary). Returns MiB, rounded up.
/// Also accepts `Ki/Mi/Gi/Ti` so `mem_quantity` output parses back.
pub fn parse_mem(s: &str) -> Result<u64, String> {
    let s = s.trim();
    let i = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let (n, unit) = s.split_at(i);
    let n = num(n).map_err(|_| format!("invalid memory '{s}'"))?;
    let mib = match unit.to_ascii_uppercase().as_str() {
        "" | "M" | "MI" => Some(n),
        "K" | "KI" => Some(n.div_ceil(1024)),
        "G" | "GI" => n.checked_mul(1024),
        "T" | "TI" => n.checked_mul(1 << 20),
        _ => None,
    }
    .ok_or_else(|| format!("invalid memory '{s}' (use K, M, G or T)"))?;
    if mib == 0 {
        return Err("memory must be > 0".into());
    }
    Ok(mib)
}

/// MiB -> Kubernetes quantity.
pub fn mem_quantity(mib: u64) -> String {
    if mib.is_multiple_of(1024) {
        format!("{}Gi", mib / 1024)
    } else {
        format!("{mib}Mi")
    }
}

// ---- time ---------------------------------------------------------------------------------

/// `--time` -> seconds. `None` = no deadline (`0`, `UNLIMITED`, `INFINITE`).
pub fn parse_time(s: &str) -> Result<Option<u64>, String> {
    let t = s.trim();
    let bad = || format!("invalid time '{s}'");
    if t.eq_ignore_ascii_case("unlimited") || t.eq_ignore_ascii_case("infinite") {
        return Ok(None);
    }
    let (days, rest) = match t.split_once('-') {
        Some((d, r)) => (Some(num(d).map_err(|_| bad())?), r),
        None => (None, t),
    };
    let p = rest
        .split(':')
        .map(|x| num(x).map_err(|_| bad()))
        .collect::<Result<Vec<_>, _>>()?;
    let (h, m, sec) = match (days.is_some(), p.as_slice()) {
        (false, [m]) => (0, *m, 0),
        (false, [m, s]) => (0, *m, *s),
        (false, [h, m, s]) => (*h, *m, *s),
        (true, [h]) => (*h, 0, 0),
        (true, [h, m]) => (*h, *m, 0),
        (true, [h, m, s]) => (*h, *m, *s),
        _ => return Err(bad()),
    };
    let d = days.unwrap_or(0);
    if [d, h, m, sec].iter().any(|&x| x > 1_000_000) {
        return Err(bad());
    }
    let total = d * 86400 + h * 3600 + m * 60 + sec;
    Ok((total > 0).then_some(total))
}

pub fn format_time(secs: u64) -> String {
    let (d, h, m, s) = (secs / 86400, secs / 3600 % 24, secs / 60 % 60, secs % 60);
    if d > 0 {
        format!("{d}-{h:02}:{m:02}:{s:02}")
    } else {
        format!("{h}:{m:02}:{s:02}")
    }
}

// ---- array --------------------------------------------------------------------------------

pub const MAX_ARRAY: usize = 10_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Array {
    /// Sorted, unique task ids.
    pub ids: Vec<u32>,
    pub max_parallel: Option<u32>,
}

impl Array {
    /// ids are exactly `0..N`: maps straight onto an Indexed Job.
    pub fn is_contiguous(&self) -> bool {
        self.ids.iter().enumerate().all(|(i, &v)| v as usize == i)
    }
}

/// `0-9`, `1,3,5`, `0-30:2`, combinations, optional `%N` limit.
pub fn parse_array(s: &str) -> Result<Array, String> {
    let s = s.trim();
    let (list, max_parallel) = match s.rsplit_once('%') {
        Some((l, m)) => (l, Some(parse_u32_pos(m)?)),
        None => (s, None),
    };
    let mut ids: Vec<u32> = Vec::new();
    for item in list.split(',') {
        let (range, step) = match item.split_once(':') {
            Some((r, st)) => (r, parse_u32_pos(st)?),
            None => (item, 1),
        };
        let (a, b) = match range.split_once('-') {
            Some((a, b)) => (num32(a)?, num32(b)?),
            None => (num32(range)?, num32(range)?),
        };
        if a > b {
            return Err(format!("invalid array range '{item}'"));
        }
        if ids.len() + ((b - a) / step) as usize + 1 > MAX_ARRAY {
            return Err(format!("array has more than {MAX_ARRAY} tasks"));
        }
        ids.extend((a..=b).step_by(step as usize));
    }
    ids.sort_unstable();
    ids.dedup();
    Ok(Array { ids, max_parallel })
}

// ---- output pattern -----------------------------------------------------------------------

/// A resolved output path: `%a` and `%N` are only known inside the pod.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Lit(String),
    TaskId,
    Node,
}

/// `%x` job name, `%j`/`%A` job id, `%u` user, `%a` task id, `%N` node, `%%`. Others stay literal.
pub fn parse_output(pattern: &str, job_name: &str, id: &str, user: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut lit = String::new();
    let mut cs = pattern.chars();
    while let Some(c) = cs.next() {
        if c != '%' {
            lit.push(c);
            continue;
        }
        match cs.next() {
            Some('x') => lit.push_str(job_name),
            Some('j' | 'A') => lit.push_str(id),
            Some('u') => lit.push_str(user),
            Some('%') => lit.push('%'),
            Some(t @ ('a' | 'N')) => {
                if !lit.is_empty() {
                    out.push(Piece::Lit(std::mem::take(&mut lit)));
                }
                out.push(if t == 'a' { Piece::TaskId } else { Piece::Node });
            }
            Some(o) => {
                lit.push('%');
                lit.push(o);
            }
            None => lit.push('%'),
        }
    }
    if !lit.is_empty() {
        out.push(Piece::Lit(lit));
    }
    out
}

/// Fill the pod-time placeholders.
pub fn pieces_to_string(p: &[Piece], task: &str, node: &str) -> String {
    p.iter()
        .map(|x| match x {
            Piece::Lit(s) => s.as_str(),
            Piece::TaskId => task,
            Piece::Node => node,
        })
        .collect()
}

/// Back to a pattern that `parse_output` reads unchanged (stored in annotations).
pub fn pieces_to_pattern(p: &[Piece]) -> String {
    p.iter()
        .map(|x| match x {
            Piece::Lit(s) => s.replace('%', "%%"),
            Piece::TaskId => "%a".into(),
            Piece::Node => "%N".into(),
        })
        .collect()
}

pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// A bash word: literals single-quoted, placeholders expanded from env at run time.
pub fn pieces_to_shell(p: &[Piece]) -> String {
    p.iter()
        .map(|x| match x {
            Piece::Lit(s) => shell_quote(s),
            Piece::TaskId => r#""${SLURM_ARRAY_TASK_ID:-0}""#.into(),
            Piece::Node => r#""${SLURMD_NODENAME}""#.into(),
        })
        .collect()
}

// ---- nodelist -----------------------------------------------------------------------------

/// `a,b` and `node[1-3,5]` (zero padding kept).
pub fn parse_nodelist(s: &str) -> Result<Vec<String>, String> {
    let mut parts = vec![String::new()];
    let mut depth = 0i32;
    for c in s.chars() {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(String::new());
                continue;
            }
            _ => {}
        }
        if depth < 0 {
            return Err(format!("invalid nodelist '{s}'"));
        }
        parts.last_mut().unwrap().push(c);
    }
    if depth != 0 {
        return Err(format!("invalid nodelist '{s}'"));
    }
    let mut out = Vec::new();
    for p in parts {
        let p = p.trim();
        if p.is_empty() {
            return Err(format!("empty node name in '{s}'"));
        }
        let Some((pre, rest)) = p.split_once('[') else {
            out.push(p.to_string());
            continue;
        };
        let (inner, post) = rest
            .split_once(']')
            .ok_or_else(|| format!("invalid nodelist '{s}'"))?;
        for item in inner.split(',') {
            let (a, b) = item.split_once('-').unwrap_or((item, item));
            let (x, y) = (num(a)?, num(b)?);
            if x > y || y - x > 1000 {
                return Err(format!("invalid node range '{item}'"));
            }
            let w = a.len();
            out.extend((x..=y).map(|i| format!("{pre}{i:0w$}{post}")));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn mem() {
        assert_eq!(parse_mem("512"), Ok(512));
        assert_eq!(parse_mem("4G"), Ok(4096));
        assert_eq!(parse_mem("4g"), Ok(4096));
        assert_eq!(parse_mem("1T"), Ok(1 << 20));
        assert_eq!(parse_mem("1025K"), Ok(2));
        assert_eq!(mem_quantity(4096), "4Gi");
        assert_eq!(mem_quantity(1500), "1500Mi");
        for bad in [
            "",
            "G",
            "0",
            "0G",
            "-1",
            "1.5G",
            "4GB",
            "4X",
            "99999999999999999999T",
        ] {
            assert!(parse_mem(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn time() {
        assert_eq!(parse_time("30"), Ok(Some(1800)));
        assert_eq!(parse_time("2:30"), Ok(Some(150)));
        assert_eq!(parse_time("1:00:00"), Ok(Some(3600)));
        assert_eq!(parse_time("1-2"), Ok(Some(93600)));
        assert_eq!(parse_time("1-2:30"), Ok(Some(95400)));
        assert_eq!(parse_time("1-2:30:15"), Ok(Some(95415)));
        assert_eq!(parse_time("0"), Ok(None));
        assert_eq!(parse_time("UNLIMITED"), Ok(None));
        for bad in [
            "",
            "x",
            "1:2:3:4",
            "-1",
            "1-",
            "1--2",
            "+5",
            "1:x",
            "9999999999",
        ] {
            assert!(parse_time(bad).is_err(), "{bad}");
        }
        assert_eq!(format_time(95415), "1-02:30:15");
        assert_eq!(format_time(3600), "1:00:00");
    }

    #[test]
    fn array() {
        let a = parse_array("0-9").unwrap();
        assert!(a.is_contiguous());
        assert_eq!(a.ids.len(), 10);
        assert_eq!(parse_array("1,3,5").unwrap().ids, [1, 3, 5]);
        assert_eq!(parse_array("0-30:2").unwrap().ids.len(), 16);
        assert_eq!(parse_array("5,1-3,2").unwrap().ids, [1, 2, 3, 5]);
        let a = parse_array("0-99%10").unwrap();
        assert_eq!(a.max_parallel, Some(10));
        assert!(!parse_array("1-3").unwrap().is_contiguous());
        for bad in [
            "", "3-1", "a", "1-", "0-5:0", "0-5%0", "0-5%", "0-99999", "1,,2", "-1",
        ] {
            assert!(parse_array(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn output() {
        let p = parse_output("%x_%j_%a_%N_%u_%%_%Q.out", "job", "job-ab12", "mike");
        assert_eq!(
            pieces_to_string(&p, "3", "hp-pc"),
            "job_job-ab12_3_hp-pc_mike_%_%Q.out"
        );
        assert_eq!(parse_output(&pieces_to_pattern(&p), "", "", ""), p);
        assert_eq!(
            pieces_to_shell(&parse_output("it's.out", "", "", "")),
            r"'it'\''s.out'"
        );
    }

    #[test]
    fn nodelist() {
        assert_eq!(parse_nodelist("hp-pc"), Ok(vec!["hp-pc".into()]));
        assert_eq!(parse_nodelist("a,b"), Ok(vec!["a".into(), "b".into()]));
        assert_eq!(
            parse_nodelist("n[08-10,12]x").unwrap(),
            ["n08x", "n09x", "n10x", "n12x"]
        );
        for bad in ["", "a,", "n[1-", "n]1[", "n[3-1]", "n[a]"] {
            assert!(parse_nodelist(bad).is_err(), "{bad}");
        }
    }

    proptest! {
        #[test]
        fn never_panic(s in ".*") {
            let _ = (parse_mem(&s), parse_time(&s), parse_array(&s), parse_nodelist(&s));
            let _ = parse_output(&s, "a", "b", "c");
        }

        #[test]
        fn mem_round_trip(mib in 1u64..1 << 40) {
            prop_assert_eq!(parse_mem(&mem_quantity(mib)), Ok(mib));
        }

        #[test]
        fn time_round_trip(secs in 1u64..80_000_000_000) {
            prop_assert_eq!(parse_time(&format_time(secs)), Ok(Some(secs)));
        }

        #[test]
        fn output_round_trip(s in ".*") {
            let p = parse_output(&s, "x", "j", "u");
            prop_assert_eq!(parse_output(&pieces_to_pattern(&p), "", "", ""), p);
        }
    }
}
