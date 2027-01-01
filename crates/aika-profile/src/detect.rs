//! Weighted signature evaluation and profile scoring engine.

use crate::asset_layout;
use crate::schema::{ProfileStatus, SignatureRule, VersionProfile};
use serde::Serialize;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Evaluation result of a single `[[detect.signature]]` rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SignatureMatch {
    /// Human-readable summary of the detection rule.
    pub summary: String,
    /// Score awarded when the rule matches.
    pub weight: u32,
    /// Whether the rule matched the client.
    pub matched: bool,
    /// Details of the rule evaluation.
    pub detail: String,
}

/// Total score and per-signature breakdown for a single candidate profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProfileScore {
    /// Identifier of the scored profile.
    pub profile_id: String,
    /// Human-readable profile name.
    pub display_name: String,
    /// Confidence status of this profile or specification.
    pub status: ProfileStatus,
    /// Total score awarded to this profile.
    pub score: u32,
    /// Minimum score needed for this profile to qualify.
    pub min_score: u32,
    /// Per-rule evaluation results.
    pub matches: Vec<SignatureMatch>,
}

/// High-level outcome of automatic profile detection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetectionOutcome {
    /// A single unique profile reached `min_score` with strictly highest score.
    Matched(
        /// The uniquely selected profile.
        Box<VersionProfile>,
    ),
    /// Two or more top profiles tied at `score >= min_score`; user must specify `--profile <id>`.
    Ambiguous {
        /// Identifiers of profiles sharing the highest qualifying score.
        tied_ids: Vec<String>,
        /// Highest score shared by the tied profiles.
        score: u32,
    },
    /// No profile reached its `min_score`; user must specify `--profile <id>`.
    Unknown,
}

/// Complete detection report including all scored candidates for debugging.
#[derive(Debug, Clone)]
pub struct DetectionReport {
    /// Final profile detection outcome.
    pub outcome: DetectionOutcome,
    /// Scores and rule results for all candidates.
    pub candidates: Vec<ProfileScore>,
}

/// Evaluates all concrete (non-abstract) profiles against `client_root`.
pub fn detect_profile(profiles: &[VersionProfile], client_root: &Path) -> DetectionReport {
    let mut candidates = Vec::new();
    let mut qualified: Vec<(u32, &VersionProfile)> = Vec::new();

    for profile in profiles {
        if profile.is_abstract {
            continue;
        }
        let mut total_score = 0u32;
        let mut matches = Vec::with_capacity(profile.detect.signature.len());
        for rule in &profile.detect.signature {
            let (matched, detail) = evaluate_rule(rule, client_root);
            if matched {
                total_score += rule.weight();
            }
            matches.push(SignatureMatch {
                summary: rule.summary(),
                weight: rule.weight(),
                matched,
                detail,
            });
        }
        if total_score >= profile.detect.min_score && profile.detect.min_score > 0 {
            qualified.push((total_score, profile));
        }
        candidates.push(ProfileScore {
            profile_id: profile.id.clone(),
            display_name: profile.display_name.clone(),
            status: profile.status,
            score: total_score,
            min_score: profile.detect.min_score,
            matches,
        });
    }

    candidates.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.profile_id.cmp(&b.profile_id))
    });

    qualified.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));

    let outcome = if qualified.is_empty() {
        DetectionOutcome::Unknown
    } else {
        let top_score = qualified[0].0;
        let tied: Vec<&VersionProfile> = qualified
            .iter()
            .take_while(|(s, _)| *s == top_score)
            .map(|(_, p)| *p)
            .collect();
        if tied.len() == 1 {
            DetectionOutcome::Matched(Box::new(tied[0].clone()))
        } else {
            DetectionOutcome::Ambiguous {
                tied_ids: tied.into_iter().map(|p| p.id.clone()).collect(),
                score: top_score,
            }
        }
    };

    DetectionReport {
        outcome,
        candidates,
    }
}

fn evaluate_rule(rule: &SignatureRule, root: &Path) -> (bool, String) {
    match rule {
        SignatureRule::FileExists { path, .. } => {
            let p = asset_layout::resolve(root, path);
            let ok = p.is_file();
            (ok, if ok { "found".into() } else { "missing".into() })
        }
        SignatureRule::DirExists { path, .. } => {
            let p = asset_layout::resolve(root, path);
            let ok = p.is_dir();
            (ok, if ok { "found".into() } else { "missing".into() })
        }
        SignatureRule::FileSize { path, equals, .. } => {
            let p = asset_layout::resolve(root, path);
            match fs::metadata(&p) {
                Ok(m) if m.is_file() => {
                    let sz = m.len();
                    (sz == *equals, format!("actual={sz} B"))
                }
                _ => (false, "missing".into()),
            }
        }
        SignatureRule::FileSizeMultipleOf { path, multiple, .. } => {
            if *multiple == 0 {
                return (false, "invalid multiple=0".into());
            }
            let p = asset_layout::resolve(root, path);
            match fs::metadata(&p) {
                Ok(m) if m.is_file() => {
                    let sz = m.len();
                    let ok = sz > 0 && sz.is_multiple_of(*multiple);
                    (ok, format!("actual={sz} B"))
                }
                _ => (false, "missing".into()),
            }
        }
        SignatureRule::MagicAt {
            path, offset, hex, ..
        } => {
            let Some(expected) = decode_hex(hex) else {
                return (false, format!("invalid hex '{hex}'"));
            };
            let p = asset_layout::resolve(root, path);
            match read_bytes_at(&p, *offset, expected.len()) {
                Ok(actual) => {
                    let ok = actual == expected;
                    (ok, format!("actual={}", encode_hex(&actual)))
                }
                Err(_) => (false, "unreadable/missing".into()),
            }
        }
        SignatureRule::TableHeaderTag {
            glob,
            offset,
            ascii,
            ..
        } => {
            let files = expand_glob(root, glob);
            if files.is_empty() {
                return (false, format!("no files match '{glob}'"));
            }
            let expected = ascii.as_bytes();
            for fp in &files {
                if let Ok(actual) = read_bytes_at(fp, *offset, expected.len()) {
                    if actual == expected {
                        let name = fp
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        return (true, format!("matched in {name}"));
                    }
                }
            }
            (
                false,
                format!("tag {ascii:?} not found in {} file(s)", files.len()),
            )
        }
        SignatureRule::IniKey {
            path,
            section,
            key,
            regex,
            ..
        } => {
            let p = root.join(path);
            let Ok(text) = fs::read_to_string(&p) else {
                return (false, "missing".into());
            };
            if let Some(val) = find_ini_value(&text, section, key) {
                let ok = simple_regex_match(regex, &val);
                (ok, format!("value={val:?}"))
            } else {
                (false, format!("[{section}] {key} not found"))
            }
        }
        SignatureRule::FileCount { glob, min, max, .. } => {
            let count = expand_glob(root, glob).len();
            let above_min = min.is_none_or(|m| count >= m);
            let below_max = max.is_none_or(|m| count <= m);
            (above_min && below_max, format!("count={count}"))
        }
    }
}

fn read_bytes_at(path: &Path, offset: u64, len: usize) -> std::io::Result<Vec<u8>> {
    let mut f = File::open(path)?;
    f.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0u8; len];
    f.read_exact(&mut buf)?;
    Ok(buf)
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    let clean: String = s.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    if !clean.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    for pair in clean.as_bytes().as_chunks::<2>().0 {
        let hex_str = std::str::from_utf8(pair).ok()?;
        let byte = u8::from_str_radix(hex_str, 16).ok()?;
        out.push(byte);
    }
    Some(out)
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02X}");
    }
    out
}

/// Expands a simple relative glob like `"ItemList*.bin"` or `"Env/*.akm"`.
fn expand_glob(root: &Path, glob: &str) -> Vec<PathBuf> {
    let norm = glob.replace('\\', "/");
    let (dir_part, file_pat) = match norm.rsplit_once('/') {
        Some((d, f)) => (root.join(d), f),
        None => (root.to_path_buf(), norm.as_str()),
    };
    let Ok(entries) = fs::read_dir(&dir_part) else {
        return Vec::new();
    };
    let mut matched: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.metadata().is_ok_and(|m| m.is_file()))
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            wildcard_match_ci(file_pat, &name)
        })
        .map(|e| e.path())
        .collect();
    matched.sort();
    matched
}

/// Case-insensitive wildcard matcher supporting `*` and `?`.
fn wildcard_match_ci(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_ascii_lowercase().chars().collect();
    let t: Vec<char> = text.to_ascii_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = Some(pi);
            star_t = ti;
            pi += 1;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Finds an INI value under `[section]` (`key=value` or `[section] value` when `key` is empty).
fn find_ini_value(text: &str, target_section: &str, target_key: &str) -> Option<String> {
    let mut current_section = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('[') {
            if let Some((sec, after)) = rest.split_once(']') {
                current_section = sec.trim().to_string();
                let inline_val = after.trim();
                if target_key.is_empty()
                    && current_section.eq_ignore_ascii_case(target_section)
                    && !inline_val.is_empty()
                {
                    return Some(inline_val.to_string());
                }
                continue;
            }
        }
        if current_section.eq_ignore_ascii_case(target_section) {
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim().eq_ignore_ascii_case(target_key) {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

/// Lightweight pure-Rust regex matcher supporting `^`, `$`, `.`, `\d`, `\w`, `*`, `+`, `?`,
/// and literal characters.
pub fn simple_regex_match(pattern: &str, text: &str) -> bool {
    let anchored_start = pattern.starts_with('^');
    let anchored_end = pattern.ends_with('$');
    let inner = pattern
        .strip_prefix('^')
        .unwrap_or(pattern)
        .strip_suffix('$')
        .unwrap_or(pattern.strip_prefix('^').unwrap_or(pattern));

    let tokens = compile_simple_tokens(inner);
    let chars: Vec<char> = text.chars().collect();

    if anchored_start {
        match_here(&tokens, &chars, 0, anchored_end)
    } else {
        (0..=chars.len()).any(|start| match_here(&tokens, &chars, start, anchored_end))
    }
}

/// Atom supported by the lightweight pattern matcher.
#[derive(Debug, Clone, Copy)]
enum Atom {
    /// Matches any single character.
    Any,
    /// Matches a digit.
    Digit,
    /// Matches a word character.
    Word,
    /// Matches the contained literal character.
    Literal(
        /// Character to match literally.
        char,
    ),
}

/// Repetition qualifier for a pattern atom.
#[derive(Debug, Clone, Copy)]
enum Quant {
    /// Match exactly one occurrence.
    One,
    /// Match zero or more occurrences.
    ZeroOrMore,
    /// Match one or more occurrences.
    OneOrMore,
    /// Match zero or one occurrence.
    ZeroOrOne,
}

fn compile_simple_tokens(pat: &str) -> Vec<(Atom, Quant)> {
    let chars: Vec<char> = pat.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let atom = if chars[i] == '\\' && i + 1 < chars.len() {
            i += 1;
            match chars[i] {
                'd' => Atom::Digit,
                'w' => Atom::Word,
                c => Atom::Literal(c),
            }
        } else if chars[i] == '.' {
            Atom::Any
        } else {
            Atom::Literal(chars[i])
        };
        i += 1;
        let quant = if i < chars.len() {
            match chars[i] {
                '*' => {
                    i += 1;
                    Quant::ZeroOrMore
                }
                '+' => {
                    i += 1;
                    Quant::OneOrMore
                }
                '?' => {
                    i += 1;
                    Quant::ZeroOrOne
                }
                _ => Quant::One,
            }
        } else {
            Quant::One
        };
        out.push((atom, quant));
    }
    out
}

fn atom_matches(atom: Atom, ch: char) -> bool {
    match atom {
        Atom::Any => true,
        Atom::Digit => ch.is_ascii_digit(),
        Atom::Word => ch.is_ascii_alphanumeric() || ch == '_',
        Atom::Literal(c) => ch == c,
    }
}

fn match_here(tokens: &[(Atom, Quant)], chars: &[char], pos: usize, anchored_end: bool) -> bool {
    let Some(&(atom, quant)) = tokens.first() else {
        return !anchored_end || pos == chars.len();
    };
    let rest = &tokens[1..];
    match quant {
        Quant::One => {
            pos < chars.len()
                && atom_matches(atom, chars[pos])
                && match_here(rest, chars, pos + 1, anchored_end)
        }
        Quant::ZeroOrOne => {
            (pos < chars.len()
                && atom_matches(atom, chars[pos])
                && match_here(rest, chars, pos + 1, anchored_end))
                || match_here(rest, chars, pos, anchored_end)
        }
        Quant::ZeroOrMore => {
            let mut end = pos;
            while end < chars.len() && atom_matches(atom, chars[end]) {
                end += 1;
            }
            for k in (pos..=end).rev() {
                if match_here(rest, chars, k, anchored_end) {
                    return true;
                }
            }
            false
        }
        Quant::OneOrMore => {
            let mut end = pos;
            while end < chars.len() && atom_matches(atom, chars[end]) {
                end += 1;
            }
            if end == pos {
                return false;
            }
            for k in ((pos + 1)..=end).rev() {
                if match_here(rest, chars, k, anchored_end) {
                    return true;
                }
            }
            false
        }
    }
}
