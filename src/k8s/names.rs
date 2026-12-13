//! DNS-1123 names and label values.

const MAX_BASE: usize = 58; // 63 - '-' - 4-char suffix

/// Lowercase `[a-z0-9-]`, no leading/trailing dash, short enough to take a suffix.
pub fn from(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        let c = if c.is_ascii_lowercase() || c.is_ascii_digit() {
            c
        } else {
            '-'
        };
        if c != '-' || !out.ends_with('-') {
            out.push(c);
        }
    }
    out.truncate(MAX_BASE);
    let out = out.trim_matches('-');
    if out.is_empty() {
        "job".into()
    } else {
        out.into()
    }
}

pub fn suffix() -> String {
    const CH: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    (0..4)
        .map(|_| CH[rand::random::<u32>() as usize % CH.len()] as char)
        .collect()
}

/// Valid label value: `[A-Za-z0-9_.-]`, alphanumeric at both ends, <= 63 chars.
pub fn label(s: &str) -> String {
    let mut o: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "_.-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    o.truncate(63);
    o.trim_matches(|c: char| !c.is_ascii_alphanumeric())
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(from("My_Job.sh"), "my-job-sh");
        assert_eq!(from("--"), "job");
        assert_eq!(from(&"a".repeat(100)).len(), 58);
        assert_eq!(suffix().len(), 4);
    }

    #[test]
    fn labels() {
        assert_eq!(label("my job!"), "my_job");
        assert_eq!(label("mike"), "mike");
    }
}
