//! Translations. The catalogs are gettext `.po` files in `po/`, compiled into the binary so the
//! app needs no install step (`cargo run`, Flatpak and distro packages behave the same).
//!
//! Mark text with [`tr`] (and [`trn`] for counts, [`trc`] when the same English needs two
//! translations); placeholders are `{name}` and are filled in with `str::replace` after
//! translating. The `catalogs_match_the_code` test fails until every marked string is translated
//! in every catalog. To refresh the template for translators:
//!
//! ```sh
//! xgettext --language=Rust --from-code=UTF-8 --keyword=tr --keyword=n_ --keyword=trn:1,2 \
//!     --keyword=trc:1c,2 --add-comments=TRANSLATORS --output=po/copiera.pot src/*.rs
//! ```

use std::collections::HashMap;
use std::sync::OnceLock;

/// Languages with a catalog, by gettext language code.
const CATALOGS: &[(&str, &str)] = &[("fr", include_str!("../po/fr.po")), ("ru", include_str!("../po/ru.po"))];

struct Catalog {
    language: &'static str,
    /// msgid (`msgctxt` + U+0004 + msgid with a context) → translations: one per plural form, a
    /// single one when there is no plural.
    messages: HashMap<String, Vec<String>>,
}

static CATALOG: OnceLock<Option<Catalog>> = OnceLock::new();

/// Picks the catalog for the user's languages (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`, in
/// GLib's order). English, `C` or a language without a catalog means the source strings.
pub fn init() {
    CATALOG.get_or_init(|| {
        let names: Vec<String> = glib::language_names().iter().map(|n| n.to_string()).collect();
        choose(&names).map(|(language, source)| Catalog { language, messages: parse(source) })
    });
}

fn choose(names: &[String]) -> Option<(&'static str, &'static str)> {
    for name in names {
        let language = name.split(['_', '.', '@']).next().unwrap_or_default();
        if language == "en" || language == "C" || language == "POSIX" {
            return None;
        }
        if let Some(found) = CATALOGS.iter().find(|(code, _)| *code == language) {
            return Some(*found);
        }
    }
    None
}

fn catalog() -> Option<&'static Catalog> {
    CATALOG.get_or_init(|| None).as_ref()
}

/// Marks a string for translation without translating it, for tables in `const` items; pass
/// the value through [`tr`] where it is shown.
pub const fn n_(msgid: &'static str) -> &'static str {
    msgid
}

/// The translation of `msgid`, or `msgid` itself.
pub fn tr(msgid: &'static str) -> &'static str {
    lookup(msgid).unwrap_or(msgid)
}

/// Like [`tr`], for English that needs another translation in this place (gettext's `msgctxt`).
pub fn trc(context: &'static str, msgid: &'static str) -> &'static str {
    lookup(&format!("{context}\u{4}{msgid}")).unwrap_or(msgid)
}

fn lookup(key: &str) -> Option<&'static str> {
    catalog()
        .and_then(|c| c.messages.get(key))
        .and_then(|forms| forms.first())
        .filter(|s| !s.is_empty())
        .map(String::as_str)
}

/// The form of `msgid` / `plural` for `n`, with `{n}` replaced by the number.
pub fn trn(msgid: &'static str, plural: &'static str, n: u64) -> String {
    let translated = catalog().and_then(|c| {
        let forms = c.messages.get(msgid)?;
        forms.get(plural_index(c.language, n)).filter(|s| !s.is_empty())
    });
    let text = match translated {
        Some(text) => text.as_str(),
        None if n == 1 => msgid,
        None => plural,
    };
    text.replace("{n}", &n.to_string())
}

/// gettext plural form index (the `Plural-Forms` header of each catalog).
fn plural_index(language: &str, n: u64) -> usize {
    match language {
        // nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2)
        "ru" => {
            let (m10, m100) = (n % 10, n % 100);
            if m10 == 1 && m100 != 11 {
                0
            } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
                1
            } else {
                2
            }
        }
        // nplurals=2; plural=(n > 1)
        "fr" => usize::from(n > 1),
        // nplurals=2; plural=(n != 1)
        _ => usize::from(n != 1),
    }
}

/// Reads the entries of a `.po` file: optional `msgctxt`, `msgid`, optional `msgid_plural`,
/// `msgstr` or `msgstr[i]`, with multi-line strings. Fuzzy entries and the header are skipped.
fn parse(source: &str) -> HashMap<String, Vec<String>> {
    #[derive(PartialEq)]
    enum Field {
        None,
        Context,
        Id,
        Plural,
        Str(usize),
    }

    #[derive(Default)]
    struct Entry {
        context: Option<String>,
        id: String,
        forms: Vec<String>,
        fuzzy: bool,
    }

    let mut messages = HashMap::new();
    let (mut entry, mut field) = (Entry::default(), Field::None);
    let mut flush = |entry: &mut Entry| {
        let Entry { context, id, forms, fuzzy } = std::mem::take(entry);
        if !id.is_empty() && !fuzzy && forms.iter().any(|f| !f.is_empty()) {
            let key = match context {
                Some(context) => format!("{context}\u{4}{id}"),
                None => id,
            };
            messages.insert(key, forms);
        }
    };

    for line in source.lines().map(str::trim) {
        if line.is_empty() {
            flush(&mut entry);
            field = Field::None;
        } else if let Some(flags) = line.strip_prefix("#,") {
            entry.fuzzy |= flags.split(',').any(|f| f.trim() == "fuzzy");
        } else if line.starts_with('#') {
            continue;
        } else if line.starts_with("msgid_plural ") {
            field = Field::Plural;
        } else if let Some(rest) = line.strip_prefix("msgctxt ") {
            if field != Field::None {
                flush(&mut entry);
            }
            field = Field::Context;
            entry.context = Some(unquote(rest));
        } else if let Some(rest) = line.strip_prefix("msgid ") {
            if !matches!(field, Field::None | Field::Context) {
                flush(&mut entry);
            }
            field = Field::Id;
            entry.id = unquote(rest);
        } else if let Some(rest) = line.strip_prefix("msgstr[") {
            let (index, text) = rest.split_once("] ").unwrap_or(("0", "\"\""));
            let index = index.parse().unwrap_or(0);
            if entry.forms.len() <= index {
                entry.forms.resize(index + 1, String::new());
            }
            entry.forms[index] = unquote(text);
            field = Field::Str(index);
        } else if let Some(rest) = line.strip_prefix("msgstr ") {
            entry.forms = vec![unquote(rest)];
            field = Field::Str(0);
        } else if line.starts_with('"') {
            let more = unquote(line);
            match field {
                Field::Context => entry.context.get_or_insert_default().push_str(&more),
                Field::Id => entry.id.push_str(&more),
                Field::Str(i) => entry.forms[i].push_str(&more),
                Field::Plural | Field::None => {}
            }
        }
    }
    flush(&mut entry);
    messages
}

fn unquote(s: &str) -> String {
    let inner = s.trim().strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or_default();
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn russian_and_french_plural_forms() {
        let ru: Vec<usize> =
            [0, 1, 2, 4, 5, 11, 12, 14, 21, 22, 25, 101, 111].iter().map(|n| plural_index("ru", *n)).collect();
        assert_eq!(ru, [2, 0, 1, 1, 2, 2, 2, 2, 0, 1, 2, 0, 2]);
        assert_eq!([0, 1, 2].map(|n| plural_index("fr", n)), [0, 0, 1]);
        assert_eq!([0, 1, 2].map(|n| plural_index("en", n)), [1, 0, 1]);
    }

    #[test]
    fn parses_po_entries() {
        let po = r#"
msgid ""
msgstr "Plural-Forms: nplurals=2; plural=(n > 1);\n"

#. TRANSLATORS: a comment
msgid "Copy"
msgstr "Copier"

msgid "{n} item"
msgid_plural "{n} items"
msgstr[0] "{n} élément"
msgstr[1] "{n} "
"éléments"

#, fuzzy
msgid "Delete"
msgstr "Supprimer ?"

msgid "Say \"hi\""
msgstr "Dis « salut »\n"

msgctxt "filter"
msgid "Pinned"
msgstr "Épinglés"
"#;
        let m = parse(po);
        assert_eq!(m["Copy"], ["Copier"]);
        assert_eq!(m["{n} item"], ["{n} élément", "{n} éléments"]);
        assert!(!m.contains_key("Delete"), "fuzzy entries are not used");
        assert_eq!(m["Say \"hi\""], ["Dis « salut »\n"]);
        assert_eq!(m["filter\u{4}Pinned"], ["Épinglés"]);
        assert!(!m.contains_key("Pinned"));
        assert!(!m.contains_key(""));
    }

    #[test]
    fn language_choice_follows_the_user_list() {
        let names = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(choose(&names(&["fr_FR.UTF-8", "fr_FR", "fr", "C"])).map(|c| c.0), Some("fr"));
        assert_eq!(choose(&names(&["de_DE", "de", "ru", "C"])).map(|c| c.0), Some("ru"));
        assert_eq!(choose(&names(&["en_GB", "en", "fr", "C"])), None);
        assert_eq!(choose(&names(&["C"])), None);
    }

    /// Every string the code marks has a translation in every catalog, with the same
    /// placeholders, and the catalogs hold nothing the code no longer uses.
    #[test]
    fn catalogs_match_the_code() {
        let src = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        let mut used: Vec<(String, Option<String>)> = Vec::new();
        for entry in std::fs::read_dir(src).unwrap() {
            let path = entry.unwrap().path();
            // This file only mentions the markers in documentation.
            if path.ends_with("i18n.rs") {
                continue;
            }
            used.extend(marked_strings(&std::fs::read_to_string(path).unwrap()));
        }
        assert!(used.len() > 100, "found only {} marked strings", used.len());
        let placeholders = |s: &str| -> BTreeSet<String> {
            let mut set = BTreeSet::new();
            let mut rest = s;
            while let Some(start) = rest.find('{') {
                let Some(end) = rest[start..].find('}') else { break };
                set.insert(rest[start..=start + end].to_owned());
                rest = &rest[start + end + 1..];
            }
            set
        };
        for (language, source) in CATALOGS {
            let messages = parse(source);
            let forms = if *language == "ru" { 3 } else { 2 };
            for (id, plural) in &used {
                let translated = messages.get(id).unwrap_or_else(|| panic!("{language}: no translation for {id:?}"));
                let expected = placeholders(plural.as_deref().unwrap_or(id));
                if plural.is_some() {
                    assert_eq!(translated.len(), forms, "{language}: {id:?} needs {forms} plural forms");
                }
                for text in translated {
                    assert_eq!(placeholders(text), expected, "{language}: placeholders differ in {id:?}");
                }
            }
            let ids: BTreeSet<&str> = used.iter().map(|(id, _)| id.as_str()).collect();
            let stale: Vec<&String> = messages.keys().filter(|k| !ids.contains(k.as_str())).collect();
            assert!(stale.is_empty(), "{language}: unused translations {stale:?}");
        }
    }

    /// `tr("…")`, `n_("…")`, `trn("…", "…", n)` and `trc("…", "…")` calls with literal
    /// arguments, as (catalog key, plural).
    fn marked_strings(code: &str) -> Vec<(String, Option<String>)> {
        let mut out = Vec::new();
        for call in ["tr(", "n_(", "trn(", "trc("] {
            let mut rest = code;
            while let Some(at) = rest.find(call) {
                let before = rest[..at].chars().last();
                rest = rest[at + call.len()..].trim_start();
                if before.is_some_and(|c| c.is_alphanumeric() || c == '_') || !rest.starts_with('"') {
                    continue;
                }
                let (first, after) = literal(rest);
                let second = || literal(after.trim_start().trim_start_matches(',').trim_start()).0;
                out.push(match call {
                    "trn(" => (first, Some(second())),
                    "trc(" => (format!("{first}\u{4}{}", second()), None),
                    _ => (first, None),
                });
            }
        }
        out
    }

    fn literal(s: &str) -> (String, &str) {
        let mut out = String::new();
        let mut chars = s.char_indices().skip(1);
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => return (out, &s[i + 1..]),
                '\\' => match chars.next() {
                    Some((_, 'n')) => out.push('\n'),
                    Some((_, other)) => out.push(other),
                    None => break,
                },
                _ => out.push(c),
            }
        }
        (out, "")
    }
}
