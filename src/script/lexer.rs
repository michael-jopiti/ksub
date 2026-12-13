//! Extract `#SBATCH` / `#KSUB` option lines from a script. Pure text, no validation of keys.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawLine {
    pub line: usize,
    /// Option name without dashes: `J`, `job-name`.
    pub key: String,
    pub value: Option<String>,
}

pub fn lex(src: &str) -> Result<Vec<RawLine>, (usize, String)> {
    let mut out = Vec::new();
    for (i, line) in src.lines().enumerate() {
        let n = i + 1;
        let t = line.trim_start();
        if t.is_empty() {
            continue;
        }
        if !t.starts_with('#') {
            break; // sbatch stops at the first command
        }
        let rest = match line
            .strip_prefix("#SBATCH")
            .or_else(|| line.strip_prefix("#KSUB"))
        {
            Some(r) if r.is_empty() || r.starts_with(char::is_whitespace) => r,
            _ => continue,
        };
        let toks = tokenize(rest).map_err(|m| (n, m))?;
        let mut it = toks.into_iter().peekable();
        while let Some(t) = it.next() {
            let (key, mut value) =
                split_opt(&t).ok_or_else(|| (n, format!("unexpected argument '{t}'")))?;
            if value.is_none() && it.peek().is_some_and(|v| !v.starts_with('-')) {
                value = it.next();
            }
            out.push(RawLine {
                line: n,
                key,
                value,
            });
        }
    }
    Ok(out)
}

fn split_opt(t: &str) -> Option<(String, Option<String>)> {
    if let Some(l) = t.strip_prefix("--") {
        let (k, v) = match l.split_once('=') {
            Some((k, v)) => (k, Some(v.to_string())),
            None => (l, None),
        };
        (!k.is_empty()).then(|| (k.to_string(), v))
    } else {
        let s = t.strip_prefix('-')?;
        let c = s.chars().next()?;
        let rest = &s[c.len_utf8()..];
        Some((c.to_string(), (!rest.is_empty()).then(|| rest.to_string())))
    }
}

/// Shell-like split: whitespace, single/double quotes, backslash. Unquoted `#` at token start ends the line.
fn tokenize(s: &str) -> Result<Vec<String>, String> {
    let mut toks = Vec::new();
    let mut cur = String::new();
    let mut in_tok = false;
    let mut quote: Option<char> = None;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') => match chars.next() {
                Some(n @ ('"' | '\\')) => cur.push(n),
                Some(n) => {
                    cur.push('\\');
                    cur.push(n);
                }
                None => return Err("unterminated quote".into()),
            },
            (Some(_), c) => cur.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                in_tok = true;
            }
            (None, '\\') => {
                cur.push(chars.next().ok_or("trailing backslash")?);
                in_tok = true;
            }
            (None, c) if c.is_whitespace() => {
                if in_tok {
                    toks.push(std::mem::take(&mut cur));
                    in_tok = false;
                }
            }
            (None, '#') if !in_tok => break,
            (None, c) => {
                cur.push(c);
                in_tok = true;
            }
        }
    }
    if quote.is_some() {
        return Err("unterminated quote".into());
    }
    if in_tok {
        toks.push(cur);
    }
    Ok(toks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kv(src: &str) -> Vec<(String, Option<String>)> {
        lex(src)
            .unwrap()
            .into_iter()
            .map(|r| (r.key, r.value))
            .collect()
    }
    fn s(x: &str) -> Option<String> {
        Some(x.to_string())
    }

    #[test]
    fn forms() {
        let src = "#!/bin/bash\n#SBATCH --job-name=a\n#SBATCH --mem 4G\n#SBATCH -c4\n#SBATCH -t 1:00 # note\n";
        assert_eq!(
            kv(src),
            vec![
                ("job-name".into(), s("a")),
                ("mem".into(), s("4G")),
                ("c".into(), s("4")),
                ("t".into(), s("1:00")),
            ]
        );
    }

    #[test]
    fn quotes_and_multiple_per_line() {
        let src = "#SBATCH -J \"my job\" -c 2\n#SBATCH --export='A=b c'\n";
        assert_eq!(
            kv(src),
            vec![
                ("J".into(), s("my job")),
                ("c".into(), s("2")),
                ("export".into(), s("A=b c")),
            ]
        );
    }

    #[test]
    fn stops_at_first_command_and_ignores_lookalikes() {
        let src = "\n# SBATCH -c 1\n#SBATCHX -c 2\n#KSUB --in-place\nls\n#SBATCH -c 9\n";
        assert_eq!(kv(src), vec![("in-place".into(), None)]);
    }

    #[test]
    fn bad_quote() {
        assert_eq!(lex("#SBATCH -J 'x\n").unwrap_err().0, 1);
    }
}
