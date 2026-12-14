//! Sensitive-content detection and masking.
//!
//! Detection runs locally, on capture, before anything is written to disk. It favours
//! precision for structured secrets (checksummed cards/IBANs, well-known token prefixes,
//! PEM keys) and uses a conservative heuristic for free-form passwords. Users can always
//! mark/unmark an item manually; source apps that flag their content (password managers)
//! are handled by [`crate::model::CaptureInput::concealed`] before this runs.

use std::sync::LazyLock;

use regex::Regex;

use crate::model::SensitiveKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detection {
    pub kind: SensitiveKind,
    /// Short non-secret hint for the masked card ("•••• 4242").
    pub hint: Option<String>,
}

/// Bullet used for masked previews.
pub const MASK: char = '•';

static PRIVATE_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY(?: BLOCK)?-----").unwrap());

static API_TOKENS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"\b(?:AKIA|ASIA|ABIA|ACCA)[0-9A-Z]{16}\b",        // AWS access key id
        r"\bgh[pousr]_[A-Za-z0-9]{36,255}\b",              // GitHub
        r"\bgithub_pat_[A-Za-z0-9_]{22,255}\b",            // GitHub fine-grained
        r"\bglpat-[A-Za-z0-9_\-]{20,}\b",                  // GitLab
        r"\bxox[abposr]-[A-Za-z0-9\-]{10,}\b",             // Slack
        r"\b[sr]k_(?:live|test)_[A-Za-z0-9]{16,}\b",       // Stripe
        r"\bAIza[0-9A-Za-z_\-]{35}\b",                     // Google API key
        r"\bsk-(?:ant-|proj-)?[A-Za-z0-9_\-]{20,}\b",      // Anthropic / OpenAI style
        r"\bhf_[A-Za-z0-9]{30,}\b",                        // Hugging Face
        r"\bnpm_[A-Za-z0-9]{36}\b",                        // npm
        r"\bSG\.[A-Za-z0-9_\-]{22}\.[A-Za-z0-9_\-]{43}\b", // SendGrid
    ]
    .iter()
    .map(|p| Regex::new(p).unwrap())
    .collect()
});

static JWT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\beyJ[A-Za-z0-9_\-]{8,}\.eyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}").unwrap());

static SECRET_ASSIGNMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?im)^\s*(?:export\s+)?["']?[A-Z0-9_.\-]*(?:PASSWORD|PASSWD|PASSPHRASE|PWD|SECRET|TOKEN|API[_\-]?KEY|ACCESS[_\-]?KEY|PRIVATE[_\-]?KEY|CLIENT[_\-]?SECRET)[A-Z0-9_.\-]*["']?\s*[=:]\s*["']?[^\s"']{4,}"#,
    )
    .unwrap()
});

static URL_WITH_CREDENTIALS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b[a-zA-Z][a-zA-Z0-9+.\-]*://[^\s/:@]+:[^\s/@]+@[^\s/]+").unwrap());

static CARD_CANDIDATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b\d(?:[ \-]?\d){12,18}\b").unwrap());

static IBAN_CANDIDATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]){11,30}\b").unwrap());

static UUID_LIKE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$").unwrap()
});

/// Detects sensitive content in `text`. Returns the most specific match.
pub fn detect(text: &str) -> Option<Detection> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if PRIVATE_KEY.is_match(t) {
        return Some(Detection { kind: SensitiveKind::PrivateKey, hint: None });
    }
    if API_TOKENS.iter().any(|r| r.is_match(t)) {
        return Some(Detection { kind: SensitiveKind::ApiToken, hint: None });
    }
    if JWT.is_match(t) {
        return Some(Detection { kind: SensitiveKind::Jwt, hint: None });
    }
    if let Some(last4) = find_payment_card(t) {
        return Some(Detection {
            kind: SensitiveKind::PaymentCard,
            hint: Some(format!("{MASK}{MASK}{MASK}{MASK} {last4}")),
        });
    }
    if let Some(hint) = find_iban(t) {
        return Some(Detection { kind: SensitiveKind::Iban, hint: Some(hint) });
    }
    if URL_WITH_CREDENTIALS.is_match(t) || SECRET_ASSIGNMENT.is_match(t) {
        return Some(Detection { kind: SensitiveKind::Credentials, hint: None });
    }
    if looks_like_password(t) {
        return Some(Detection { kind: SensitiveKind::Password, hint: None });
    }
    None
}

/// Masked preview for a sensitive item. Never derived from more than the length.
pub fn masked_preview(text_len_chars: usize) -> String {
    std::iter::repeat_n(MASK, text_len_chars.clamp(6, 16)).collect()
}

/// Default hint when the detector did not provide one.
pub fn length_hint(text_len_chars: usize) -> String {
    format!("{text_len_chars} characters")
}

// ---------------------------------------------------------------------------
// Payment cards (Luhn + IIN ranges)
// ---------------------------------------------------------------------------

fn find_payment_card(t: &str) -> Option<String> {
    for m in CARD_CANDIDATE.find_iter(t) {
        let digits: Vec<u8> = m.as_str().bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
        if (13..=19).contains(&digits.len()) && known_iin(&digits) && luhn_valid(&digits) {
            let last4: String = digits[digits.len() - 4..].iter().map(|d| char::from(b'0' + d)).collect();
            return Some(last4);
        }
    }
    None
}

fn luhn_valid(digits: &[u8]) -> bool {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &d)| {
            let d = u32::from(d);
            if i % 2 == 1 {
                let dd = d * 2;
                if dd > 9 { dd - 9 } else { dd }
            } else {
                d
            }
        })
        .sum();
    sum % 10 == 0
}

fn known_iin(d: &[u8]) -> bool {
    let n = |k: usize| d.iter().take(k).fold(0u32, |acc, &x| acc * 10 + u32::from(x));
    match d[0] {
        4 => true,                                                                    // Visa
        5 => (51..=55).contains(&n(2)),                                               // Mastercard
        2 => (2221..=2720).contains(&n(4)),                                           // Mastercard 2-series
        3 => (34..=39).contains(&n(2)) || n(3) == 300,                                // Amex, JCB, Diners
        6 => n(4) == 6011 || n(2) == 65 || n(2) == 62 || (644..=649).contains(&n(3)), // Discover, UnionPay
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// IBAN (ISO 13616 mod-97)
// ---------------------------------------------------------------------------

fn find_iban(t: &str) -> Option<String> {
    for m in IBAN_CANDIDATE.find_iter(t) {
        let compact: String = m.as_str().chars().filter(|c| !c.is_whitespace()).collect();
        if (15..=34).contains(&compact.len()) && iban_valid(&compact) {
            let country = &compact[..4];
            let last4 = &compact[compact.len() - 4..];
            return Some(format!("{country} {MASK}{MASK}{MASK}{MASK} {last4}"));
        }
    }
    None
}

fn iban_valid(iban: &str) -> bool {
    let rearranged = iban[4..].chars().chain(iban[..4].chars());
    let mut rem: u32 = 0;
    for c in rearranged {
        let v = match c {
            '0'..='9' => c as u32 - '0' as u32,
            'A'..='Z' => c as u32 - 'A' as u32 + 10,
            _ => return false,
        };
        rem = if v >= 10 { (rem * 100 + v) % 97 } else { (rem * 10 + v) % 97 };
    }
    rem == 1
}

// ---------------------------------------------------------------------------
// Free-form password heuristic
// ---------------------------------------------------------------------------

fn looks_like_password(t: &str) -> bool {
    let len = t.chars().count();
    if !(8..=128).contains(&len) || t.chars().any(char::is_whitespace) {
        return false;
    }
    // Things people copy all the time that look random but are not secrets.
    if t.contains("://")
        || t.starts_with('/')
        || t.starts_with("~/")
        || t.contains(":\\")
        || UUID_LIKE.is_match(t)
        || t.chars().all(|c| c.is_ascii_hexdigit())
        || t.contains('@') && t.contains('.')
        || crate::classify::parse_color(t).is_some()
    {
        return false;
    }
    let lower = t.chars().any(|c| c.is_lowercase());
    let upper = t.chars().any(|c| c.is_uppercase());
    let digit = t.chars().any(|c| c.is_ascii_digit());
    let symbol = t.chars().any(|c| !c.is_alphanumeric());
    let classes = [lower, upper, digit, symbol].iter().filter(|&&b| b).count();
    if classes < 3 {
        return false;
    }
    // Code-ish tokens: `obj.method()`, `a::b`, `snake_case_name`.
    if t.contains("()") || t.contains("::") || t.contains("->") {
        return false;
    }
    let longest_word = longest_letter_run(t);
    let entropy = shannon_entropy(t);
    if symbol {
        // `Password123!` and generated passwords; reject long dictionary-ish identifiers.
        entropy >= 2.8 && longest_word <= 12
    } else {
        // Alphanumeric generated passwords are usually long and switch classes often.
        len >= 14 && entropy >= 3.3 && longest_word <= 5 && class_switch_ratio(t) >= 0.35
    }
}

fn longest_letter_run(t: &str) -> usize {
    let mut best = 0;
    let mut cur = 0;
    for c in t.chars() {
        if c.is_alphabetic() {
            cur += 1;
            best = best.max(cur);
        } else {
            cur = 0;
        }
    }
    best
}

fn shannon_entropy(t: &str) -> f64 {
    let mut counts = std::collections::HashMap::new();
    let mut n = 0f64;
    for c in t.chars() {
        *counts.entry(c).or_insert(0u32) += 1;
        n += 1.0;
    }
    counts
        .values()
        .map(|&c| {
            let p = f64::from(c) / n;
            -p * p.log2()
        })
        .sum()
}

fn class_switch_ratio(t: &str) -> f64 {
    let class = |c: char| {
        if c.is_lowercase() {
            0
        } else if c.is_uppercase() {
            1
        } else if c.is_ascii_digit() {
            2
        } else {
            3
        }
    };
    let chars: Vec<u8> = t.chars().map(class).collect();
    let switches = chars.windows(2).filter(|w| w[0] != w[1]).count();
    switches as f64 / (chars.len().max(2) - 1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(t: &str) -> Option<SensitiveKind> {
        detect(t).map(|d| d.kind)
    }

    #[test]
    fn payment_cards() {
        let d = detect("4242 4242 4242 4242").unwrap();
        assert_eq!(d.kind, SensitiveKind::PaymentCard);
        assert_eq!(d.hint.as_deref(), Some("•••• 4242"));
        assert_eq!(kind("5555-5555-5555-4444"), Some(SensitiveKind::PaymentCard));
        assert_eq!(kind("my amex 378282246310005 thanks"), Some(SensitiveKind::PaymentCard));
        assert_eq!(kind("4242 4242 4242 4241"), None, "Luhn must fail");
        assert_eq!(kind("1234567890123456"), None, "unknown IIN");
    }

    #[test]
    fn ibans() {
        let d = detect("FR76 3000 6000 0112 3456 7890 189").unwrap();
        assert_eq!(d.kind, SensitiveKind::Iban);
        assert_eq!(d.hint.as_deref(), Some("FR76 •••• 0189"));
        assert_eq!(kind("DE89370400440532013000"), Some(SensitiveKind::Iban));
        assert_eq!(kind("DE89370400440532013001"), None, "checksum must fail");
    }

    #[test]
    fn tokens_and_keys() {
        assert_eq!(kind("AKIAIOSFODNN7EXAMPLE"), Some(SensitiveKind::ApiToken));
        assert_eq!(kind(&format!("ghp_{}", "a".repeat(36))), Some(SensitiveKind::ApiToken));
        assert_eq!(kind("sk-ant-api03-abcdefghijklmnopqrstuvwxyz"), Some(SensitiveKind::ApiToken));
        assert_eq!(
            kind("-----BEGIN OPENSSH PRIVATE KEY-----\nb3Blbn\n-----END OPENSSH PRIVATE KEY-----"),
            Some(SensitiveKind::PrivateKey)
        );
        assert_eq!(
            kind("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U"),
            Some(SensitiveKind::Jwt)
        );
    }

    #[test]
    fn credentials() {
        assert_eq!(kind("postgres://admin:s3cr3t@db.local:5432/app"), Some(SensitiveKind::Credentials));
        assert_eq!(kind("DATABASE_PASSWORD=hunter2hunter2"), Some(SensitiveKind::Credentials));
        assert_eq!(kind("export GITHUB_TOKEN=abcd1234"), Some(SensitiveKind::Credentials));
        assert_eq!(kind("password: correct-horse"), Some(SensitiveKind::Credentials));
        assert_eq!(kind("https://example.com/login"), None);
    }

    #[test]
    fn passwords() {
        assert_eq!(kind("Xk9#mP2$vL"), Some(SensitiveKind::Password));
        assert_eq!(kind("Password123!"), Some(SensitiveKind::Password));
        assert_eq!(kind("q7RtY2mK9pLx4WzB"), Some(SensitiveKind::Password));
        // Common non-secrets
        for t in [
            "getUserById2",
            "hello world",
            "550e8400-e29b-41d4-a716-446655440000",
            "a94a8fe5ccb19ba61c4c0873d391e987982fbbd3",
            "/usr/local/bin/cargo",
            "jane@example.com",
            "obj.getName()",
            "#FF8800",
            "Copiera",
            "std::collections::HashMap",
            "ClipboardManagerService",
        ] {
            assert_eq!(kind(t), None, "{t} should not be sensitive");
        }
    }

    #[test]
    fn masking() {
        assert_eq!(masked_preview(3).chars().count(), 6);
        assert_eq!(masked_preview(100).chars().count(), 16);
        assert_eq!(length_hint(12), "12 characters");
    }
}
