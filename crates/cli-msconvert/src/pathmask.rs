// Ported from ProteoWizard pwiz/utility/misc/Filesystem.cpp (expand_pathmask, non-WIN32 branch)
// at ed8dc8a (Apache-2.0). See NOTICE. The glob(3) matching rules are reimplemented from POSIX.
//! `expand_pathmask`: POSIX `glob(pattern, 0)` keeping matches that are directories or regular
//! files.
//!
//! The reference build is the Windows one (FindFirstFileExW under Wine): it matches
//! case-insensitively, joins results with `\` and supports only `*` and `?`. This port follows
//! the pwiz POSIX code path instead: case-sensitive, `*`, `?`, `[...]` and `\` escapes, a
//! wildcard never matches a leading `.`, and results are sorted bytewise.

use std::path::Path;

fn has_magic(s: &str) -> bool {
    let mut escaped = false;
    for c in s.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '*' | '?' | '[' => return true,
            _ => {}
        }
    }
    false
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(n) = chars.next() {
                out.push(n);
            } else {
                out.push('\\');
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Matches a bracket expression starting after `[`; returns (matched, chars consumed incl. `]`)
/// or `None` if the bracket is not closed (then `[` is literal).
fn match_bracket(p: &[char], c: char) -> Option<(bool, usize)> {
    let mut i = 0;
    let negate = matches!(p.first(), Some('!') | Some('^'));
    if negate {
        i += 1;
    }
    let mut matched = false;
    let mut first = true;
    while i < p.len() {
        let mut lo = p[i];
        if lo == ']' && !first {
            return Some((matched != negate, i + 1));
        }
        first = false;
        if lo == '\\' && i + 1 < p.len() {
            i += 1;
            lo = p[i];
        }
        i += 1;
        if i + 1 < p.len() && p[i] == '-' && p[i + 1] != ']' {
            let mut hi = p[i + 1];
            i += 2;
            if hi == '\\' && i < p.len() {
                hi = p[i];
                i += 1;
            }
            if lo <= c && c <= hi {
                matched = true;
            }
        } else if lo == c {
            matched = true;
        }
    }
    None
}

/// fnmatch(3) for one path component, without FNM_PERIOD handling (done by the caller).
fn fnmatch(p: &[char], s: &[char]) -> bool {
    if p.is_empty() {
        return s.is_empty();
    }
    match p[0] {
        '*' => (0..=s.len()).any(|k| fnmatch(&p[1..], &s[k..])),
        '?' => !s.is_empty() && fnmatch(&p[1..], &s[1..]),
        '[' => {
            if s.is_empty() {
                return false;
            }
            match match_bracket(&p[1..], s[0]) {
                Some((true, n)) => fnmatch(&p[1 + n..], &s[1..]),
                Some((false, _)) => false,
                None => s[0] == '[' && fnmatch(&p[1..], &s[1..]),
            }
        }
        '\\' if p.len() > 1 => !s.is_empty() && s[0] == p[1] && fnmatch(&p[2..], &s[1..]),
        c => !s.is_empty() && s[0] == c && fnmatch(&p[1..], &s[1..]),
    }
}

fn component_matches(pattern: &str, name: &str) -> bool {
    if name.starts_with('.') && !pattern.starts_with('.') {
        return false;
    }
    let p: Vec<char> = pattern.chars().collect();
    let s: Vec<char> = name.chars().collect();
    fnmatch(&p, &s)
}

fn list_dir(dir: &str) -> Vec<String> {
    let path = if dir.is_empty() { "." } else { dir };
    let Ok(rd) = std::fs::read_dir(path) else {
        return Vec::new();
    };
    let mut names: Vec<String> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

fn join(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else if prefix.ends_with('/') {
        format!("{prefix}{name}")
    } else {
        format!("{prefix}/{name}")
    }
}

/// glob(3) with flags 0.
fn glob(pattern: &str) -> Vec<String> {
    if !has_magic(pattern) {
        let literal = unescape(pattern);
        return if std::fs::symlink_metadata(&literal).is_ok() {
            vec![literal]
        } else {
            Vec::new()
        };
    }
    let absolute = pattern.starts_with('/');
    let components: Vec<&str> = pattern.split('/').filter(|c| !c.is_empty()).collect();
    let mut prefixes: Vec<String> = vec![if absolute { "/".into() } else { String::new() }];
    for (k, comp) in components.iter().enumerate() {
        let last = k + 1 == components.len();
        let mut next = Vec::new();
        for prefix in &prefixes {
            if has_magic(comp) {
                for name in list_dir(prefix) {
                    if component_matches(comp, &name) {
                        let candidate = join(prefix, &name);
                        if last || Path::new(&candidate).is_dir() {
                            next.push(candidate);
                        }
                    }
                }
            } else {
                let candidate = join(prefix, &unescape(comp));
                let exists = if last {
                    std::fs::symlink_metadata(&candidate).is_ok()
                } else {
                    Path::new(&candidate).is_dir()
                };
                if exists {
                    next.push(candidate);
                }
            }
        }
        prefixes = next;
    }
    if pattern.ends_with('/') {
        prefixes.retain(|p| Path::new(p).is_dir());
        for p in &mut prefixes {
            p.push('/');
        }
    }
    prefixes.sort();
    prefixes
}

/// `expand_pathmask(pathmask, matchingPaths)`: the matching paths, in glob order, that `stat`
/// as a directory or regular file.
pub fn expand_pathmask(pathmask: &str) -> Vec<String> {
    glob(pathmask)
        .into_iter()
        .filter(|p| {
            std::fs::metadata(p)
                .map(|m| m.is_dir() || m.is_file())
                .unwrap_or(false)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnmatch_rules() {
        let m = |p: &str, s: &str| component_matches(p, s);
        assert!(m("*.txt", "a.txt"));
        assert!(!m("*.txt", ".hidden.txt"));
        assert!(m(".*", ".hidden"));
        assert!(m("a.tx?", "a.txt"));
        assert!(m("[ab].txt", "b.txt"));
        assert!(!m("[!ab].txt", "b.txt"));
        assert!(m("[a-c]x", "bx"));
        assert!(m("\\*", "*"));
        assert!(!m("\\*", "a"));
        assert!(m("[", "["));
    }

    #[test]
    fn expands_in_a_directory() {
        let dir = std::env::temp_dir().join(format!("msc-cli-glob-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub.d")).unwrap();
        for f in ["b.txt", "a.txt", "list.txt", "c.raw"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        let d = dir.to_str().unwrap();
        assert_eq!(
            expand_pathmask(&format!("{d}/*.txt")),
            vec![
                format!("{d}/a.txt"),
                format!("{d}/b.txt"),
                format!("{d}/list.txt")
            ]
        );
        assert_eq!(
            expand_pathmask(&format!("{d}/sub.?")),
            vec![format!("{d}/sub.d")]
        );
        assert_eq!(
            expand_pathmask(&format!("{d}/c.raw")),
            vec![format!("{d}/c.raw")]
        );
        assert!(expand_pathmask(&format!("{d}/*.nothing")).is_empty());
        assert!(expand_pathmask(&format!("{d}/missing.raw")).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
