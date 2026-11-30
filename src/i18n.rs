//! Translations: ZigZag's words in the language it's set to.
//!
//! Done the gettext way, as Inkscape and Ink/Stitch do it. The English
//! text is the key: `tr("Save As…")` is "Save As…" in English and
//! "Speichern unter …" in German. The translations are standard `.po` files
//! in `po/`, one for each language, which any PO editor (Poedit, Weblate,
//! an agent) can work on. They're compiled into the app.
//!
//! - `tr("Undo")`: a word or sentence, as `&str`. It takes any string,
//!   so labels kept in tables (the menus) are translated where they're
//!   shown.
//! - `trc("stitch", "Run")`: the same, for an English word that's
//!   translated two ways (gettext's `msgctxt`).
//! - `tr!("Saved {name}", name = file)`: with values put in by name, so
//!   a translation can put them in another order.
//! - `trn!("{n} stitch", "{n} stitches", n = count)`: singular and plural,
//!   picked by the language's own rule (some have one form, some three).
//!
//! `po/zigzag.pot` lists every string to translate. A test makes sure it's
//! current: run it with `ZIGZAG_UPDATE_PO=1` to write it again and add the
//! new strings to each language's file (see `studio/language.rs`).
//!
//! What agents see (MCP tools, their descriptions and results), the command
//! line and the files ZigZag writes stay in English.

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{LazyLock, Mutex};

/// A language there's a translation for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language {
    /// Its code, as the `.po` file is named: `de`, `pt_BR`, `zh_Hans`.
    pub code: &'static str,
    /// Its name in itself (what someone who speaks it looks for).
    pub name: &'static str,
}

/// The languages ZigZag has been translated into (English is the
/// original, not one of these).
pub const LANGUAGES: &[Language] = &[
    Language { code: "de", name: "Deutsch" },
    Language { code: "fr", name: "Français" },
    Language { code: "es", name: "Español" },
    Language { code: "it", name: "Italiano" },
    Language { code: "pt_BR", name: "Português (Brasil)" },
    Language { code: "nl", name: "Nederlands" },
    Language { code: "pl", name: "Polski" },
    Language { code: "tr", name: "Türkçe" },
    Language { code: "ja", name: "日本語" },
    Language { code: "zh_Hans", name: "简体中文" },
    Language { code: "ko", name: "한국어" },
];

/// Each language's translations, as the `.po` file has them.
const CATALOGS: &[(&str, &str)] = &[
    ("de", include_str!("../po/de.po")),
    ("fr", include_str!("../po/fr.po")),
    ("es", include_str!("../po/es.po")),
    ("it", include_str!("../po/it.po")),
    ("pt_BR", include_str!("../po/pt_BR.po")),
    ("nl", include_str!("../po/nl.po")),
    ("pl", include_str!("../po/pl.po")),
    ("tr", include_str!("../po/tr.po")),
    ("ja", include_str!("../po/ja.po")),
    ("zh_Hans", include_str!("../po/zh_Hans.po")),
    ("ko", include_str!("../po/ko.po")),
];

/// A made-up language for finding what isn't translated and what doesn't
/// have room: every string is accented, a third longer and in brackets
/// ("Save" is "[Šåvé ··]"). `ZIGZAG_LANG=qps`, or Settings in a debug
/// build. (`qps` is the code Windows uses for its pseudo-locales.)
pub const PSEUDO: &str = "qps";

/// The English text of `s` in the language in use.
pub fn tr(s: &str) -> &str {
    match current() {
        None => s,
        Some(c) => c.get(None, s).unwrap_or(s),
    }
}

/// As [`tr`], for a word whose translation depends on what it means here:
/// `trc("stitch", "Run")` against `trc("agent", "Run")`.
pub fn trc<'a>(context: &str, s: &'a str) -> &'a str {
    match current() {
        None => s,
        Some(c) => c.get(Some(context), s).unwrap_or(s),
    }
}

/// Singular or plural of a string, in the language in use, for `n`.
/// (Use [`trn!`], which puts `n` in too.)
pub fn trn<'a>(n: u64, one: &'a str, other: &'a str) -> &'a str {
    let english = if n == 1 { one } else { other };
    match current() {
        None => english,
        Some(c) => c.get_plural(n, one, other).unwrap_or(english),
    }
}

/// `template` with each `{name}` replaced by that value (`{{` and `}}`
/// for braces). A `{name}` with no value is left as it is.
pub fn format(template: &str, args: &[(&str, &dyn Display)]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push_str(&tail[..1]);
            rest = &tail[2..];
            continue;
        }
        if tail.starts_with('{')
            && let Some(end) = tail.find('}')
            && let Some((_, v)) = args.iter().find(|(k, _)| *k == &tail[1..end])
        {
            let _ = write!(out, "{v}");
            rest = &tail[end + 1..];
            continue;
        }
        out.push_str(&tail[..1]);
        rest = &tail[1..];
    }
    out.push_str(rest);
    out
}

/// A translated string with values put in by name:
/// `tr!("Saved {name}", name = file)`.
#[macro_export]
macro_rules! tr {
    ($s:literal) => {
        $crate::i18n::tr($s)
    };
    ($s:literal, $($k:ident = $v:expr),+ $(,)?) => {
        $crate::i18n::format(
            $crate::i18n::tr($s),
            &[$((stringify!($k), &$v as &dyn ::std::fmt::Display)),+],
        )
    };
}

/// A translated singular or plural, picked by `n`, which is put in as
/// `{n}` with any other values: `trn!("{n} stitch", "{n} stitches", n = count)`.
#[macro_export]
macro_rules! trn {
    ($one:literal, $other:literal, n = $n:expr $(, $k:ident = $v:expr)* $(,)?) => {{
        let n = $n;
        $crate::i18n::format(
            $crate::i18n::trn((n as i128).unsigned_abs().min(u64::MAX as u128) as u64, $one, $other),
            &[("n", &n as &dyn ::std::fmt::Display) $(, (stringify!($k), &$v as &dyn ::std::fmt::Display))*],
        )
    }};
}

/// Use this language from now on (its code, or [`PSEUDO`]); `None`, or a
/// code there's no translation for, for English. True if it's one there's
/// a translation for.
pub fn set_language(code: Option<&str>) -> bool {
    let c = code.and_then(catalog);
    let ptr = c.map_or(std::ptr::null_mut(), |c| {
        c as *const Catalog as *mut Catalog
    });
    CURRENT.store(ptr, Ordering::Release);
    c.is_some()
}

/// The language in use on this thread alone, whatever the app's is (for
/// tests, which run side by side). `None` goes back to the app's.
#[doc(hidden)]
pub fn set_thread_language(code: Option<&str>) {
    HERE.with(|h| h.set(code.map(|code| catalog(code))));
}

/// The code of the language in use (`en` when it's English).
pub fn language() -> &'static str {
    current().map_or("en", |c| c.code)
}

/// The language to use, of `wanted` (a system's preferred languages, best
/// first, as BCP 47 tags such as `de-AT` or `zh-Hans-CN`), if there's a
/// translation for one before English. `None` for English.
pub fn best_language<S: AsRef<str>>(wanted: impl IntoIterator<Item = S>) -> Option<&'static str> {
    for tag in wanted {
        let tag = tag.as_ref().replace('-', "_");
        let primary = tag.split('_').next().unwrap_or("").to_ascii_lowercase();
        if primary == "en" {
            return None;
        }
        // Chinese: Simplified where it's written (zh-CN and zh-SG, as Linux
        // and Windows name it, or zh-Hans); Traditional (zh-TW, zh-HK,
        // zh-Hant) has no translation, so it goes on to the next one.
        if primary == "zh" {
            let rest: Vec<String> = tag.split('_').skip(1).map(|p| p.to_ascii_lowercase()).collect();
            let traditional = rest.iter().any(|p| ["hant", "tw", "hk", "mo"].contains(&p.as_str()))
                && !rest.iter().any(|p| p == "hans");
            if !traditional && let Some(l) = LANGUAGES.iter().find(|l| l.code == "zh_Hans") {
                return Some(l.code);
            }
            continue;
        }
        // The whole tag first (pt_BR), then with its region left off
        // (zh_Hans_CN → zh_Hans), then the language alone (de_AT → de).
        let mut parts: Vec<&str> = tag.split('_').collect();
        while !parts.is_empty() {
            let code = parts.join("_");
            if let Some(l) = LANGUAGES
                .iter()
                .find(|l| l.code.eq_ignore_ascii_case(&code))
            {
                return Some(l.code);
            }
            parts.pop();
        }
    }
    None
}

static CURRENT: AtomicPtr<Catalog> = AtomicPtr::new(std::ptr::null_mut());

thread_local! {
    /// This thread's language, when it has one of its own (see
    /// `set_thread_language`): `Some(None)` is English.
    static HERE: Cell<Option<Option<&'static Catalog>>> = const { Cell::new(None) };
}

fn current() -> Option<&'static Catalog> {
    if let Some(here) = HERE.with(|h| h.get()) {
        return here;
    }
    let ptr = CURRENT.load(Ordering::Acquire);
    // SAFETY: CURRENT only ever holds null or a pointer from `catalog`,
    // which leaks each catalog it makes and never frees it.
    unsafe { ptr.as_ref() }
}

/// The catalog for `code`, read the first time it's asked for and kept.
fn catalog(code: &str) -> Option<&'static Catalog> {
    static LOADED: LazyLock<Mutex<HashMap<String, &'static Catalog>>> =
        LazyLock::new(Default::default);
    let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = loaded.get(code) {
        return Some(c);
    }
    let c = if code == PSEUDO {
        Catalog {
            code: PSEUDO,
            plain: HashMap::new(),
            contextual: HashMap::new(),
            plurals: HashMap::new(),
            plural: |n| usize::from(n != 1),
            pseudo: Some(Mutex::new(HashMap::new())),
        }
    } else {
        let (code, text) = CATALOGS.iter().find(|(c, _)| *c == code)?;
        Catalog::parse(code, text)
    };
    let c: &'static Catalog = Box::leak(Box::new(c));
    loaded.insert(code.to_string(), c);
    Some(c)
}

/// One language's translations.
struct Catalog {
    code: &'static str,
    /// Uncontextualized translations by English text.
    plain: HashMap<&'static str, &'static str>,
    /// Contextualized translations by context, then English text.
    contextual: HashMap<&'static str, HashMap<&'static str, &'static str>>,
    /// Plural translations (uncontextualized) by English singular text.
    plurals: HashMap<&'static str, Box<[&'static str]>>,
    /// Which plural form `n` takes.
    plural: fn(u64) -> usize,
    /// The made-up language's strings, made as they're asked for.
    pseudo: Option<Mutex<HashMap<String, &'static str>>>,
}

impl Catalog {
    fn get(&self, context: Option<&str>, s: &str) -> Option<&'static str> {
        if let Some(p) = &self.pseudo {
            return Some(pseudo(p, s));
        }
        match context {
            None => self.plain.get(s).copied(),
            Some(ctx) => self.contextual.get(ctx)?.get(s).copied(),
        }
    }

    fn get_plural(&self, n: u64, one: &str, other: &str) -> Option<&'static str> {
        if let Some(p) = &self.pseudo {
            return Some(pseudo(p, if n == 1 { one } else { other }));
        }
        let idx = (self.plural)(n);
        if let Some(forms) = self.plurals.get(one) {
            return forms.get(idx).copied();
        }
        if idx == 0 {
            return self.plain.get(one).copied();
        }
        None
    }

    fn parse(code: &'static str, text: &str) -> Catalog {
        let mut plain: HashMap<&'static str, &'static str> = HashMap::new();
        let mut contextual: HashMap<&'static str, HashMap<&'static str, &'static str>> =
            HashMap::new();
        let mut plurals: HashMap<&'static str, Box<[&'static str]>> = HashMap::new();
        for e in parse_po_inner(text, false) {
            // (Not yet checked by a translator, not translated, or the
            // header: English stands.)
            if e.fuzzy
                || e.id.is_empty()
                || e.strs.is_empty()
                || e.strs.iter().any(|s| s.is_empty())
            {
                continue;
            }
            let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
            let id = leak(e.id);
            match e.context {
                Some(ctx) => {
                    let ctx = leak(ctx);
                    let first = leak(e.strs.into_iter().next().unwrap());
                    contextual.entry(ctx).or_default().entry(id).or_insert(first);
                }
                None => {
                    let is_plural = e.plural.is_some() || e.strs.len() > 1;
                    let forms: Vec<&'static str> = e.strs.into_iter().map(leak).collect();
                    plain.entry(id).or_insert(forms[0]);
                    if is_plural {
                        plurals
                            .entry(id)
                            .or_insert_with(|| forms.into_boxed_slice());
                    }
                }
            }
        }
        Catalog {
            code,
            plain,
            contextual,
            plurals,
            plural: plural_rule(code),
            pseudo: None,
        }
    }
}

/// Which plural form a number takes, as gettext's `Plural-Forms` has it for
/// the language.
fn plural_rule(code: &str) -> fn(u64) -> usize {
    match code.split('_').next().unwrap_or(code) {
        // One form.
        "ja" | "zh" | "ko" | "vi" | "th" | "id" => |_| 0,
        // One for 0 and 1.
        "fr" => |n| usize::from(n > 1),
        "pt" if code == "pt_BR" => |n| usize::from(n > 1),
        "pl" => |n| {
            if n == 1 {
                0
            } else if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) {
                1
            } else {
                2
            }
        },
        "ru" | "uk" => |n| {
            if n % 10 == 1 && n % 100 != 11 {
                0
            } else if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) {
                1
            } else {
                2
            }
        },
        // One for 1 (English, German, Spanish, Italian, Dutch…).
        _ => |n| usize::from(n != 1),
    }
}

/// Which of `code`'s plural forms is used for `n`.
pub fn plural_form(code: &str, n: u64) -> usize {
    plural_rule(code)(n)
}

/// [`plural_rule`] as gettext writes it, for a `.po` file's `Plural-Forms`
/// (which PO editors such as Poedit read).
pub fn plural_expr(code: &str) -> &'static str {
    match code.split('_').next().unwrap_or(code) {
        "ja" | "zh" | "ko" | "vi" | "th" | "id" => "0",
        "fr" => "(n > 1)",
        "pt" if code == "pt_BR" => "(n > 1)",
        "pl" => "(n==1 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2)",
        "ru" | "uk" => {
            "(n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2)"
        }
        _ => "(n != 1)",
    }
}

/// How many plural forms language `code` has (its `.po` file's `nplurals`).
pub fn plural_count(code: &str) -> usize {
    let rule = plural_rule(code);
    (0..200).map(rule).max().unwrap_or(0) + 1
}

/// One entry of a `.po` file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PoEntry {
    pub context: Option<String>,
    pub id: String,
    pub plural: Option<String>,
    /// `msgstr`, or `msgstr[0]`, `msgstr[1]`… for a plural.
    pub strs: Vec<String>,
    /// `#, fuzzy`: a guess no one has checked, not used.
    pub fuzzy: bool,
    /// Its comments, as they are (`#.`, `#:`, `#,` and `# ` lines).
    pub comments: Vec<String>,
}

/// The entries of a `.po` file (obsolete `#~` ones left out).
pub fn parse_po(text: &str) -> Vec<PoEntry> {
    parse_po_inner(text, true)
}

fn parse_po_inner(text: &str, keep_comments: bool) -> Vec<PoEntry> {
    #[derive(PartialEq)]
    enum Field {
        None,
        Context,
        Id,
        Plural,
        Str(usize),
    }
    let mut out = Vec::new();
    let mut e = PoEntry::default();
    let mut field = Field::None;
    let mut started = false;
    let finish = |e: &mut PoEntry, started: &mut bool, out: &mut Vec<PoEntry>| {
        if *started {
            out.push(std::mem::take(e));
        }
        *started = false;
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            finish(&mut e, &mut started, &mut out);
            field = Field::None;
            continue;
        }
        if line.starts_with("#~") {
            continue;
        }
        if line.starts_with('#') {
            // A comment after a msgstr starts the next entry.
            if matches!(field, Field::Str(_)) {
                finish(&mut e, &mut started, &mut out);
                field = Field::None;
            }
            if line.starts_with("#,") && line.contains("fuzzy") {
                e.fuzzy = true;
            }
            if keep_comments {
                e.comments.push(line.to_string());
            }
            continue;
        }
        let (keyword, rest) = match line.find(' ') {
            Some(i) if !line.starts_with('"') => (&line[..i], line[i..].trim()),
            _ => ("", line),
        };
        let value = unquote(rest);
        match keyword {
            "msgctxt" => {
                if matches!(field, Field::Str(_)) {
                    finish(&mut e, &mut started, &mut out);
                }
                started = true;
                field = Field::Context;
                e.context = Some(value);
            }
            "msgid" => {
                if matches!(field, Field::Str(_)) {
                    finish(&mut e, &mut started, &mut out);
                }
                started = true;
                field = Field::Id;
                e.id = value;
            }
            "msgid_plural" => {
                field = Field::Plural;
                e.plural = Some(value);
            }
            k if k == "msgstr" || k.starts_with("msgstr[") => {
                let i = k
                    .strip_prefix("msgstr[")
                    .and_then(|k| k.strip_suffix(']'))
                    .and_then(|i| i.parse().ok())
                    .unwrap_or(0);
                if i < 16 {
                    while e.strs.len() <= i {
                        e.strs.push(String::new());
                    }
                    e.strs[i] = value;
                    field = Field::Str(i);
                } else {
                    field = Field::None;
                }
            }
            "" => match field {
                Field::Context => e.context.get_or_insert_default().push_str(&value),
                Field::Id => e.id.push_str(&value),
                Field::Plural => e.plural.get_or_insert_default().push_str(&value),
                Field::Str(i) => e.strs[i].push_str(&value),
                Field::None => {}
            },
            _ => {}
        }
    }
    finish(&mut e, &mut started, &mut out);
    out
}

/// A `.po` string's text: the quotes off and the escapes undone.
fn unquote(s: &str) -> String {
    let s = s.strip_prefix('"').unwrap_or(s);
    let s = s.strip_suffix('"').unwrap_or(s);
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(c) => out.push(c),
            None => {}
        }
    }
    out
}

/// `s` as a `.po` string: quoted, with its escapes.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The `{name}`s in a string, in order (what a translation must keep).
pub fn placeholders(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find('{') {
        let tail = &rest[i..];
        if tail.starts_with("{{") {
            rest = &tail[2..];
            continue;
        }
        match tail.find('}') {
            Some(end) => {
                out.push(&tail[1..end]);
                rest = &tail[end + 1..];
            }
            None => break,
        }
    }
    out
}

/// The made-up language's version of `s`, made once.
fn pseudo(made: &Mutex<HashMap<String, &'static str>>, s: &str) -> &'static str {
    let mut made = made.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = made.get(s) {
        return p;
    }
    let p: &'static str = Box::leak(pseudo_text(s).into_boxed_str());
    made.insert(s.to_string(), p);
    p
}

fn pseudo_text(s: &str) -> String {
    let mut out = String::from("[");
    let mut letters = 0;
    let mut in_name = false;
    for c in s.chars() {
        // (A `{name}` stays as it is, for `format` to fill in.)
        match c {
            '{' => in_name = true,
            '}' => in_name = false,
            _ => {}
        }
        if in_name {
            out.push(c);
            continue;
        }
        if c.is_alphabetic() {
            letters += 1;
        }
        out.push(match c {
            'a' => 'å',
            'e' => 'é',
            'i' => 'î',
            'o' => 'ö',
            'u' => 'ü',
            'c' => 'ç',
            'n' => 'ñ',
            's' => 'š',
            'y' => 'ý',
            'z' => 'ž',
            'A' => 'Å',
            'E' => 'É',
            'I' => 'Î',
            'O' => 'Ö',
            'U' => 'Ü',
            'C' => 'Ç',
            'N' => 'Ñ',
            'S' => 'Š',
            c => c,
        });
    }
    // A third longer: German and French often are.
    let pad = (letters + 2) / 3;
    if pad > 0 {
        out.push(' ');
        out.extend(std::iter::repeat_n('·', pad));
    }
    out.push(']');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_po_entries() {
        let po = r#"
# A comment
msgid ""
msgstr ""
"Content-Type: text/plain; charset=UTF-8\n"

#. menu
msgid "Save As…"
msgstr "Speichern unter …"

msgctxt "stitch"
msgid "Run"
msgstr "Geradstich"

#, fuzzy
msgid "Undo"
msgstr "Rückgängig"

msgid "{n} stitch"
msgid_plural "{n} stitches"
msgstr[0] "{n} Stich"
msgstr[1] "{n} Stiche"

msgid "Two "
"lines \"quoted\""
msgstr ""
"Zwei Zeilen"

#~ msgid "Gone"
#~ msgstr "Weg"
"#;
        let e = parse_po(po);
        assert_eq!(e.len(), 6);
        assert_eq!(e[1].id, "Save As…");
        assert_eq!(e[1].strs, ["Speichern unter …"]);
        assert_eq!(e[2].context.as_deref(), Some("stitch"));
        assert!(e[3].fuzzy);
        assert_eq!(e[4].plural.as_deref(), Some("{n} stitches"));
        assert_eq!(e[4].strs, ["{n} Stich", "{n} Stiche"]);
        assert_eq!(e[5].id, "Two lines \"quoted\"");
        assert_eq!(e[5].strs, ["Zwei Zeilen"]);

        let c = Catalog::parse("de", po);
        assert_eq!(c.get(None, "Save As…"), Some("Speichern unter …"));
        assert_eq!(c.get(Some("stitch"), "Run"), Some("Geradstich"));
        assert_eq!(c.get(None, "Run"), None, "the context is part of the key");
        assert_eq!(c.get(None, "Undo"), None, "fuzzy ones aren't used");
        assert_eq!(
            c.get_plural(1, "{n} stitch", "{n} stitches"),
            Some("{n} Stich")
        );
        assert_eq!(
            c.get_plural(3, "{n} stitch", "{n} stitches"),
            Some("{n} Stiche")
        );
    }

    #[test]
    fn quoting_round_trips() {
        for s in ["plain", "a \"b\"", "back\\slash", "two\nlines", "tab\there"] {
            assert_eq!(unquote(&quote(s)), s);
        }
    }

    #[test]
    fn fills_in_values_by_name() {
        assert_eq!(format("Saved {name}", &[("name", &"a.pes")]), "Saved a.pes");
        assert_eq!(
            format("{b} before {a}", &[("a", &1), ("b", &2)]),
            "2 before 1"
        );
        assert_eq!(format("{{literal}} {x}", &[("x", &"y")]), "{literal} y");
        assert_eq!(format("{missing}", &[]), "{missing}");
        assert_eq!(placeholders("{n} of {total} {{not}}"), ["n", "total"]);
    }

    #[test]
    fn english_is_what_is_written() {
        set_thread_language(None);
        assert_eq!(tr("Save As…"), "Save As…");
        assert_eq!(trn!("{n} stitch", "{n} stitches", n = 1), "1 stitch");
        assert_eq!(trn!("{n} stitch", "{n} stitches", n = 2), "2 stitches");
        assert_eq!(tr!("Saved {name}", name = "a.pes"), "Saved a.pes");
    }

    #[test]
    fn german_menus_are_german() {
        set_thread_language(Some("de"));
        assert_eq!(tr("Save As…"), "Speichern unter …");
        assert_eq!(tr("Not a string ZigZag has"), "Not a string ZigZag has");
        set_thread_language(None);
        assert_eq!(tr("Save As…"), "Save As…");
    }

    #[test]
    fn pseudo_language_is_longer_and_keeps_names() {
        set_thread_language(Some(PSEUDO));
        let p = tr("Save");
        assert!(p.starts_with("[Šåvé") && p.ends_with(']'), "{p}");
        assert!(p.chars().count() > "Save".len() + 2);
        assert_eq!(placeholders(tr("Saved {name}")), ["name"]);
        set_thread_language(None);
    }

    #[test]
    fn picks_the_systems_language() {
        assert_eq!(best_language(["de-AT", "en-US"]), Some("de"));
        assert_eq!(best_language(["en-GB", "de-DE"]), None);
        assert_eq!(best_language(["xx-YY", "de"]), Some("de"));
        assert_eq!(best_language(["xx"]), None);
        assert_eq!(best_language(Vec::<String>::new()), None);
        // Chinese, as each system names it.
        for t in ["zh-Hans-CN", "zh-CN", "zh_CN", "zh-SG", "zh", "zh-Hans-HK"] {
            assert_eq!(best_language([t]), Some("zh_Hans"), "{t}");
        }
        for t in ["zh-TW", "zh-Hant-TW", "zh-HK", "zh-Hant"] {
            assert_eq!(best_language([t, "de"]), Some("de"), "{t}");
        }
    }

    #[test]
    fn plural_rules() {
        let pl = plural_rule("pl");
        assert_eq!([1, 2, 5, 12, 22, 25].map(pl), [0, 1, 2, 2, 1, 2]);
        let fr = plural_rule("fr");
        assert_eq!([0, 1, 2].map(fr), [0, 0, 1]);
        let de = plural_rule("de");
        assert_eq!([0, 1, 2].map(de), [1, 0, 1]);
        assert_eq!(plural_rule("ja")(5), 0);
    }

    #[test]
    fn parse_po_caps_plural_index_and_trn_handles_negative_counts() {
        let po = "msgid \"x\"\nmsgstr[999999999] \"boom\"\n\"cont\"\n";
        let entries = parse_po(po);
        assert_eq!(entries.len(), 1);
        assert!(entries[0].strs.is_empty());

        set_thread_language(None);
        assert_eq!(trn!("{n} stitch", "{n} stitches", n = -1i32), "-1 stitch");
        assert_eq!(trn!("{n} stitch", "{n} stitches", n = -2i32), "-2 stitches");
    }
}
