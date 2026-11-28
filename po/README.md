# Translations

ZigZag's interface in other languages, done the gettext way: the English
text is the key, and each language is a `.po` file here that any PO editor
(Poedit, Weblate) or an agent can work on. They're compiled into the app.

- `zigzag.pot`: every string to translate. Made by a test; don't edit it.
- `de.po`, …: one language each.
- `english-only.txt`: how much interface text in each file isn't marked for
  translation yet. These counts only go down.

## Marking text in the code

```rust
use zigzag::{i18n::tr, tr, trn};

ui.label(tr("Show advanced settings"));                  // a word or sentence
ui.label(tr!("Saved {name}", name = file));               // values, by name
ui.label(trn!("{n} stitch", "{n} stitches", n = count));  // singular / plural
trc("stitch", "Run")                                      // one English word, two meanings
```

- Values go in by name (`{name}`), so a translation can move them. `tr!` has
  no format specs: format a number first (`fmt_num(x)`), then put it in.
- A label kept in a table or a `match` is marked where it's written
  (`Kind::Run => tr("Run")`) if it's only shown, or translated where it's
  shown (`tr(label)`) if it's also a key: then the table is added to
  `template()` in `src/studio/language.rs` so it's collected.
- Not translated: what agents see (MCP tools, their descriptions and
  results, prompts), the command line, files ZigZag writes, logs, ids,
  settings keys, names of products and brands.

Where text has a fixed width (a label column, a tab), shorten it rather
than let it run over: `egui::Label::new(text).truncate()` shows it whole on
hover. Buttons grow to fit; notes wrap.

## After changing text

```text
ZIGZAG_UPDATE_PO=1 cargo test --features gui --bin zigzag-studio language::
```

writes `zigzag.pot` again, adds the new strings to each language (empty),
and lowers `english-only.txt`. Then translate the empty ones: the tests
fail until every language has every string. They also draw the panels in
each language and in a made-up one a third longer (`ZIGZAG_LANG=qps`), and
fail on text cut off or drawn over other text.

## German

For labels, buttons, menu items and headings, use the shortest natural
word or phrase the language has ("Ändern", not "Änderungen vornehmen"),
as Apple and Adobe do in that language: long German compounds crowd a panel
built for English. Sentences (hover text, notes) can say it in full.

Drafted by Claude; to be checked by someone whose language it is. Informal
("du"), Apple-style ellipsis with a space ("Öffnen …"), German quotes
(„Datei“). Words used throughout:

| English | Deutsch |
|---|---|
| stitch / stitches | Stich / Stiche |
| stitch type | Stichart |
| fill / satin / run (stitch) | Füllstich / Satinstich / Geradstich |
| underlay | Unterlage |
| density | Dichte |
| pull compensation | Zugausgleich |
| jump stitch | Sprungstich |
| trim (thread cut) | Fadenschnitt |
| lock stitches | Vernähstiche |
| color change | Farbwechsel |
| thread | Garn (a colour of it), Faden (the strand) |
| hoop | Rahmen |
| fabric | Stoff |
| sewing order | Stickreihenfolge |
| sew (a machine sewing) | sticken |
| design | Design |
| layer | Ebene |
| panel | Bedienfeld |
| canvas | Arbeitsfläche |
| toolbar | Werkzeugleiste |
| machine | Maschine |
| send (to a machine) | senden |
| export | exportieren |
| share | teilen |
| agent | Agent |
| settings | Einstellungen |
| issue (a design problem) | Problem |
| lettering | Beschriftung |
| font | Schrift |
| path / anchor point | Pfad / Ankerpunkt |
| outline | Umrandung (stitched) / Kontur |
| button | Schaltfläche |
