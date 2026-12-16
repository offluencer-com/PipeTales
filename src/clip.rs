//! Text from other programs: the system clipboard, and cleaning what is
//! pasted so it becomes plain paragraphs of a book.
//!
//! Ctrl+V reaches the app through egui (it reads the system clipboard).
//! Vim's `p` reads it here, so text copied in a browser can be put with
//! `p` too, like Vim with `clipboard=unnamedplus`.

/// Makes pasted text fit the book:
/// - Windows and old Mac line ends become plain ones;
/// - tabs become a space; invisible characters (zero-width, BOM, soft
///   hyphen) are dropped; no-break spaces become normal spaces;
/// - spaces at the end of a line go (not after the last word: a pasted
///   "word " keeps its space before the text that follows);
/// - text whose paragraphs are separated by empty lines (web pages, many
///   e-mails) becomes one line per paragraph, with no empty lines between.
pub fn clean(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\t' => out.push(' '),
            '\u{a0}' | '\u{202f}' | '\u{2007}' => out.push(' '),
            '\u{200b}' | '\u{feff}' | '\u{ad}' | '\u{2060}' => {}
            c => out.push(c),
        }
    }
    // the spaces after the last word stay
    let tail = &out[out.trim_end_matches(' ').len()..];
    let tail = if out.ends_with('\n') { "" } else { tail };
    let lines: Vec<&str> = out.split('\n').map(str::trim_end).collect();
    // paragraphs separated by empty lines: one line each
    let blank_separated = lines.windows(3).any(|w| !w[0].is_empty() && w[1].is_empty() && !w[2].is_empty());
    if !blank_separated {
        return lines.join("\n") + tail;
    }
    let mut paras: Vec<String> = Vec::new();
    let mut cur = String::new();
    for l in lines {
        if l.trim().is_empty() {
            if !cur.is_empty() {
                paras.push(std::mem::take(&mut cur));
            }
        } else {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(l.trim_start());
        }
    }
    if !cur.is_empty() {
        paras.push(cur);
    }
    paras.join("\n") + tail
}

/// The system clipboard, opened on first use.
#[derive(Default)]
pub struct SystemClipboard {
    inner: Option<arboard::Clipboard>,
}

impl SystemClipboard {
    /// The text other programs copied, if there is any (None when the
    /// clipboard cannot be read, for example on a desktop without support).
    pub fn read(&mut self) -> Option<String> {
        if self.inner.is_none() {
            self.inner = arboard::Clipboard::new().ok();
        }
        self.inner.as_mut()?.get_text().ok().filter(|t| !t.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn pasted_text_becomes_plain_paragraphs() {
        // Windows line ends, tabs, invisible characters, no-break spaces
        assert_eq!(clean("Prvi red\r\nDrugi\tred\u{200b}\u{feff}  \r\n"), "Prvi red\nDrugi red\n");
        assert_eq!(clean("broj\u{a0}7 i po\u{ad}tom"), "broj 7 i potom");
        // a web page: paragraphs with empty lines between, lines broken inside
        let web = "Kao krivac pred sudom,\nna sjeveru zima.\n\n— Konji su spremni!\n\n\nDanas je dan.";
        assert_eq!(clean(web), "Kao krivac pred sudom, na sjeveru zima.\n— Konji su spremni!\nDanas je dan.");
        // already one line per paragraph (Word, our own text): kept as it is
        let word = "Prvi pasus.\nDrugi pasus.\n— Dijalog.";
        assert_eq!(clean(word), word);
        // one word, a line ending with Enter (Vim yanks a whole line so)
        assert_eq!(clean("riječ"), "riječ");
        // a pasted "word " keeps its space before the text after it
        assert_eq!(clean("Drugi pasus. "), "Drugi pasus. ");
        assert_eq!(clean("a\n\nb.\t"), "a\nb. ");
        assert_eq!(clean("cijeli red\n"), "cijeli red\n");
        // Serbian, Russian and dialogue marks stay untouched
        assert_eq!(clean("Šćepan — «Чаша»… „navodnici“"), "Šćepan — «Чаша»… „navodnici“");
    }
}
