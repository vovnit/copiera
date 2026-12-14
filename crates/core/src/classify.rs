//! Category detection and display helpers for captured content.
//!
//! Heuristics are deliberately conservative: a wrong "Text" is harmless, a wrong
//! "Link" or "Phone" makes the card behave unexpectedly.

use std::sync::LazyLock;

use regex::Regex;

use crate::model::{CaptureInput, Category};

/// Longest text we run the (relatively expensive) code heuristics on.
const CODE_SCAN_LIMIT: usize = 16 * 1024;

pub fn classify(input: &CaptureInput) -> Category {
    if !input.files.is_empty() {
        return Category::File;
    }
    if input.image.is_some() && input.text.as_deref().is_none_or(|t| t.trim().is_empty()) {
        return Category::Image;
    }
    match input.text.as_deref() {
        Some(text) => classify_text(text),
        None if input.image.is_some() => Category::Image,
        None => Category::Text,
    }
}

pub fn classify_text(text: &str) -> Category {
    let t = text.trim();
    if t.is_empty() {
        return Category::Text;
    }
    let single_line = !t.contains('\n');
    if single_line && t.len() <= 64 && parse_color(t).is_some() {
        return Category::Color;
    }
    if single_line && is_email(t) {
        return Category::Email;
    }
    if single_line && is_link(t) {
        return Category::Link;
    }
    if single_line && is_phone(t) {
        return Category::Phone;
    }
    if is_code(t) {
        return Category::Code;
    }
    Category::Text
}

// ---------------------------------------------------------------------------
// Email / links / phones
// ---------------------------------------------------------------------------

static EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(mailto:)?[a-z0-9._%+\-]+@[a-z0-9](?:[a-z0-9\-]*[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9\-]*[a-z0-9])?)*\.[a-z]{2,}$").unwrap()
});

fn is_email(t: &str) -> bool {
    t.len() <= 254 && EMAIL.is_match(t)
}

static SCHEME_URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-zA-Z][a-zA-Z0-9+.\-]{1,31}://\S+$").unwrap());
static BARE_DOMAIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(www\.)?([a-z0-9](?:[a-z0-9\-]{0,61}[a-z0-9])?\.)+([a-z]{2,24})(:\d{1,5})?(/\S*)?$").unwrap()
});

/// TLDs accepted for scheme-less links. Keeps `notes.txt` or `main.rs` out of links.
const COMMON_TLDS: &[&str] = &[
    "com", "org", "net", "io", "dev", "app", "ai", "co", "me", "info", "biz", "edu", "gov", "fr", "ru", "de", "uk",
    "us", "eu", "es", "it", "nl", "be", "ch", "at", "pl", "pt", "se", "no", "fi", "dk", "cz", "ua", "by", "kz", "jp",
    "cn", "kr", "in", "br", "ca", "au", "nz", "tv", "xyz", "site", "online", "tech", "cloud", "page", "blog", "news",
    "shop", "store", "link",
];

fn is_link(t: &str) -> bool {
    if t.len() > 4096 || t.chars().any(char::is_whitespace) {
        return false;
    }
    if SCHEME_URL.is_match(t) {
        return url::Url::parse(t).is_ok();
    }
    if let Some(caps) = BARE_DOMAIN.captures(t) {
        let tld = caps.get(3).map(|m| m.as_str().to_ascii_lowercase()).unwrap_or_default();
        return caps.get(1).is_some() || COMMON_TLDS.contains(&tld.as_str());
    }
    false
}

/// Host shown on link cards (`github.com`), without the `www.` prefix.
pub fn link_host(t: &str) -> Option<String> {
    let t = t.trim();
    let parsed = url::Url::parse(t).or_else(|_| url::Url::parse(&format!("https://{t}"))).ok()?;
    let host = parsed.host_str()?;
    Some(host.strip_prefix("www.").unwrap_or(host).to_owned())
}

static ISO_DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{4}[-/.]\d{1,2}[-/.]\d{1,2}$|^\d{1,2}[-/.]\d{1,2}[-/.]\d{2,4}$").unwrap());

fn is_phone(t: &str) -> bool {
    if t.len() > 32 || ISO_DATE.is_match(t) {
        return false;
    }
    if !t.chars().all(|c| c.is_ascii_digit() || " +-.()\u{a0}".contains(c)) {
        return false;
    }
    let digits = t.chars().filter(char::is_ascii_digit).count();
    if !(7..=15).contains(&digits) {
        return false;
    }
    let has_plus = t.starts_with('+');
    let has_separators = t.chars().any(|c| " -.()\u{a0}".contains(c));
    if t.matches('+').count() > 1 || (t.contains('+') && !has_plus) {
        return false;
    }
    // A bare run of digits is more often an amount, an id or an OTP than a phone number.
    has_plus || (has_separators && t.starts_with(|c: char| c.is_ascii_digit() || c == '('))
}

// ---------------------------------------------------------------------------
// Code
// ---------------------------------------------------------------------------

const SHELL_COMMANDS: &[&str] = &[
    "git ",
    "cd ",
    "ls ",
    "npm ",
    "npx ",
    "pnpm ",
    "yarn ",
    "cargo ",
    "rustup ",
    "sudo ",
    "docker ",
    "kubectl ",
    "curl ",
    "wget ",
    "brew ",
    "apt ",
    "apt-get ",
    "dnf ",
    "pacman ",
    "pip ",
    "pip3 ",
    "python ",
    "python3 ",
    "node ",
    "go ",
    "make ",
    "cmake ",
    "ssh ",
    "scp ",
    "chmod ",
    "chown ",
    "export ",
    "echo ",
    "cat ",
    "grep ",
    "find ",
    "mkdir ",
    "rm ",
    "mv ",
    "cp ",
    "xcodebuild ",
    "swift ",
    "gradle ",
    "./gradlew ",
    "dotnet ",
    "flatpak ",
    "systemctl ",
    "journalctl ",
    "$ ",
];

const LINE_KEYWORDS: &[&str] = &[
    "fn ",
    "pub fn ",
    "func ",
    "def ",
    "class ",
    "struct ",
    "enum ",
    "impl ",
    "trait ",
    "interface ",
    "import ",
    "from ",
    "#include",
    "#import",
    "package ",
    "using ",
    "namespace ",
    "public ",
    "private ",
    "protected ",
    "static ",
    "const ",
    "let ",
    "var ",
    "val ",
    "return ",
    "if (",
    "if ",
    "for (",
    "for ",
    "while ",
    "switch ",
    "case ",
    "else",
    "try ",
    "catch",
    "async ",
    "await ",
    "export ",
    "module ",
    "SELECT ",
    "INSERT ",
    "UPDATE ",
    "DELETE ",
    "CREATE ",
    "<?php",
    "#!/",
    "@",
    "//",
    "/*",
    "* ",
    "# ",
    "-- ",
];

fn is_code(t: &str) -> bool {
    let sample = match t.char_indices().nth(CODE_SCAN_LIMIT) {
        Some((i, _)) => &t[..i],
        None => t,
    };
    let lines: Vec<&str> = sample.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return false;
    }
    if lines.len() == 1 {
        let l = lines[0].trim_start();
        return SHELL_COMMANDS.iter().any(|c| l.starts_with(c))
            || (l.ends_with(';') && l.contains('(') && l.contains(')'))
            || l.contains("=>") && l.contains('(')
            || (l.starts_with('{') && l.ends_with('}') && l.contains("\":"));
    }

    let mut score = 0usize;
    for line in &lines {
        let trimmed = line.trim();
        let indented = line.starts_with("    ") || line.starts_with('\t') || line.starts_with("  ");
        let keyword = LINE_KEYWORDS.iter().any(|k| trimmed.starts_with(k));
        let ends_like_code = trimmed.ends_with(';')
            || trimmed.ends_with('{')
            || trimmed.ends_with('}')
            || trimmed.ends_with("};")
            || trimmed.ends_with(')')
            || trimmed.ends_with(':') && (indented || keyword)
            || trimmed.ends_with(',') && indented;
        let operators =
            ["=>", "->", "::", "==", "!=", "&&", "||", "+=", ":=", "</", "/>"].iter().any(|op| trimmed.contains(op));
        let line_score =
            usize::from(ends_like_code) + usize::from(keyword) + usize::from(operators) + usize::from(indented);
        if line_score >= 2 {
            score += 1;
        }
    }
    // At least 40% of non-empty lines look like code.
    score * 5 >= lines.len() * 2
}

// ---------------------------------------------------------------------------
// Colors
// ---------------------------------------------------------------------------

static HEX_COLOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^#?([0-9a-fA-F]{3}|[0-9a-fA-F]{4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$").unwrap());
static FUNC_COLOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(rgba?|hsla?)\(\s*([^)]*?)\s*\)$").unwrap());

/// Parses a CSS-like color and returns a normalized `#RRGGBB` or `#RRGGBBAA` string.
///
/// Accepts `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()/rgba()` and `hsl()/hsla()` with
/// comma or space syntax. Bare hex without `#` is accepted only for 6 or 8 digits that
/// contain at least one letter, so `123456` stays a number.
pub fn parse_color(t: &str) -> Option<String> {
    let t = t.trim();
    if let Some(caps) = HEX_COLOR.captures(t) {
        let hex = caps.get(1)?.as_str();
        if !t.starts_with('#') && (hex.len() < 6 || hex.chars().all(|c| c.is_ascii_digit())) {
            return None;
        }
        let expanded: String = match hex.len() {
            3 | 4 => hex.chars().flat_map(|c| [c, c]).collect(),
            _ => hex.to_owned(),
        };
        let expanded = expanded.to_ascii_uppercase();
        return Some(match expanded.strip_suffix("FF") {
            Some(rgb) if expanded.len() == 8 => format!("#{rgb}"),
            _ => format!("#{expanded}"),
        });
    }
    let caps = FUNC_COLOR.captures(t)?;
    let func = caps.get(1)?.as_str().to_ascii_lowercase();
    let args = caps.get(2)?.as_str();
    let (main, alpha_part) = match args.split_once('/') {
        Some((m, a)) => (m, Some(a.trim())),
        None => (args, None),
    };
    let mut parts: Vec<&str> = main.split([',', ' ']).map(str::trim).filter(|s| !s.is_empty()).collect();
    let alpha = match alpha_part {
        Some(a) => Some(parse_alpha(a)?),
        None if parts.len() == 4 => Some(parse_alpha(parts.pop()?)?),
        None => None,
    };
    if parts.len() != 3 {
        return None;
    }
    let (r, g, b) = if func.starts_with("rgb") {
        (parse_channel(parts[0])?, parse_channel(parts[1])?, parse_channel(parts[2])?)
    } else {
        let h = parts[0].trim_end_matches("deg").parse::<f64>().ok()?;
        let s = parse_percent(parts[1])?;
        let l = parse_percent(parts[2])?;
        hsl_to_rgb(h, s, l)
    };
    Some(match alpha {
        Some(a) if a < 255 => format!("#{r:02X}{g:02X}{b:02X}{a:02X}"),
        _ => format!("#{r:02X}{g:02X}{b:02X}"),
    })
}

fn parse_channel(s: &str) -> Option<u8> {
    if let Some(p) = s.strip_suffix('%') {
        let v = p.parse::<f64>().ok()?;
        return (0.0..=100.0).contains(&v).then(|| (v / 100.0 * 255.0).round() as u8);
    }
    let v = s.parse::<f64>().ok()?;
    (0.0..=255.0).contains(&v).then(|| v.round() as u8)
}

fn parse_percent(s: &str) -> Option<f64> {
    let v = s.strip_suffix('%')?.parse::<f64>().ok()?;
    (0.0..=100.0).contains(&v).then_some(v / 100.0)
}

fn parse_alpha(s: &str) -> Option<u8> {
    if let Some(p) = s.strip_suffix('%') {
        let v = p.parse::<f64>().ok()?;
        return (0.0..=100.0).contains(&v).then(|| (v / 100.0 * 255.0).round() as u8);
    }
    let v = s.parse::<f64>().ok()?;
    (0.0..=1.0).contains(&v).then(|| (v * 255.0).round() as u8)
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (u8, u8, u8) {
    let h = h.rem_euclid(360.0) / 360.0;
    if s == 0.0 {
        let v = (l * 255.0).round() as u8;
        return (v, v, v);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let hue = |mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v * 255.0).round() as u8
    };
    (hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0))
}

// ---------------------------------------------------------------------------
// Preview
// ---------------------------------------------------------------------------

/// Max characters kept in a card preview. Cards show ~8 lines; full text is fetched on demand.
pub const PREVIEW_CHARS: usize = 400;

/// Builds the card preview: leading blank lines removed, common indentation stripped
/// (so code stays readable in narrow cards), truncated on a char boundary.
pub fn preview_text(text: &str) -> String {
    let lines: Vec<&str> = text.lines().skip_while(|l| l.trim().is_empty()).take(40).collect();
    let indent =
        lines.iter().filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
    let mut out = String::new();
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(line.get(indent..).unwrap_or(line.trim_start()).trim_end());
        if out.chars().count() >= PREVIEW_CHARS {
            break;
        }
    }
    let trimmed = out.trim_end();
    match trimmed.char_indices().nth(PREVIEW_CHARS) {
        Some((i, _)) => format!("{}…", &trimmed[..i]),
        None => trimmed.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cat(t: &str) -> Category {
        classify_text(t)
    }

    #[test]
    fn links() {
        assert_eq!(cat("https://github.com/vovnit/copiera"), Category::Link);
        assert_eq!(cat("  www.example.org  "), Category::Link);
        assert_eq!(cat("example.fr/page?x=1"), Category::Link);
        assert_eq!(cat("obsidian://open?vault=x"), Category::Link);
        assert_eq!(cat("notes.txt"), Category::Text);
        assert_eq!(cat("main.rs"), Category::Text);
        assert_eq!(cat("see https://x.com for more"), Category::Text);
        assert_eq!(link_host("https://www.github.com/a").as_deref(), Some("github.com"));
        assert_eq!(link_host("example.fr/page").as_deref(), Some("example.fr"));
    }

    #[test]
    fn emails_and_phones() {
        assert_eq!(cat("jane.doe+tag@example.co.uk"), Category::Email);
        assert_eq!(cat("mailto:a@b.io"), Category::Email);
        assert_eq!(cat("+33 6 12 34 56 78"), Category::Phone);
        assert_eq!(cat("06 12 34 56 78"), Category::Phone);
        assert_eq!(cat("(555) 123-4567"), Category::Phone);
        assert_eq!(cat("12345678"), Category::Text, "bare digits are not phones");
        assert_eq!(cat("2026-12-13"), Category::Text, "dates are not phones");
        assert_eq!(cat("4242 4242 4242 4242"), Category::Text, "too many digits");
    }

    #[test]
    fn colors() {
        assert_eq!(parse_color("#fff").as_deref(), Some("#FFFFFF"));
        assert_eq!(parse_color("#336699").as_deref(), Some("#336699"));
        assert_eq!(parse_color("#336699ff").as_deref(), Some("#336699"));
        assert_eq!(parse_color("#33669980").as_deref(), Some("#33669980"));
        assert_eq!(parse_color("A1B2C3").as_deref(), Some("#A1B2C3"));
        assert_eq!(parse_color("123456"), None);
        assert_eq!(parse_color("rgb(255, 0, 0)").as_deref(), Some("#FF0000"));
        assert_eq!(parse_color("rgba(0,0,255,0.5)").as_deref(), Some("#0000FF80"));
        assert_eq!(parse_color("rgb(0 128 0 / 50%)").as_deref(), Some("#00800080"));
        assert_eq!(parse_color("hsl(120, 100%, 25%)").as_deref(), Some("#008000"));
        assert_eq!(parse_color("rgb(300, 0, 0)"), None);
        assert_eq!(cat("#ff8800"), Category::Color);
    }

    #[test]
    fn code() {
        let rust = "fn main() {\n    let x = 1;\n    println!(\"{x}\");\n}";
        assert_eq!(cat(rust), Category::Code);
        let py = "def greet(name):\n    return f\"hi {name}\"\n\nprint(greet('a'))";
        assert_eq!(cat(py), Category::Code);
        assert_eq!(cat("git commit -m \"init\""), Category::Code);
        assert_eq!(cat("{\"a\": 1, \"b\": [1,2]}"), Category::Code);
        let prose = "Dear team,\nthe meeting is moved to Friday.\nThanks, Vova";
        assert_eq!(cat(prose), Category::Text);
        assert_eq!(cat("Hello world"), Category::Text);
    }

    #[test]
    fn preview_strips_indent_and_truncates() {
        assert_eq!(preview_text("\n\n    a\n      b\n"), "a\n  b");
        let long = "x".repeat(1000);
        let p = preview_text(&long);
        assert_eq!(p.chars().count(), PREVIEW_CHARS + 1);
        assert!(p.ends_with('…'));
        // Multi-byte safety
        let cyr = "Привет ".repeat(200);
        assert!(preview_text(&cyr).ends_with('…'));
    }

    #[test]
    fn capture_level_classification() {
        let mut input = CaptureInput { files: vec!["file:///tmp/a.pdf".into()], ..Default::default() };
        assert_eq!(classify(&input), Category::File);
        input.files.clear();
        input.image = Some(crate::model::ImageInput { png: vec![1], thumbnail_png: None, width: 1, height: 1 });
        assert_eq!(classify(&input), Category::Image);
    }
}
