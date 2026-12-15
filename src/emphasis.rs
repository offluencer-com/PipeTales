//! Italic and bold in the text: `*italic*`, `**bold**`, `***both***`.
//! The file keeps the plain stars; the editor shows the words slanted or
//! heavier, with the stars faint (and almost hidden away from the cursor),
//! and the PDF makes them italic and bold. The same rule (`find_closing`,
//! shared with `compile`) decides what is emphasis everywhere.

use crate::buffer::{Buffer, Pos};

/// A piece of a paragraph, in characters `[start, end)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub bold: bool,
    pub italic: bool,
    /// The stars themselves.
    pub mark: bool,
}

/// Position of the closing `*` / `**` for an opening one ending at `from`.
pub fn find_closing(chars: &[char], from: usize, strong: bool) -> Option<usize> {
    let mut j = from;
    while j < chars.len() {
        if chars[j] == '*' {
            let double = j + 1 < chars.len() && chars[j + 1] == '*';
            if strong && double {
                // "***" closes the italic inside first, then the bold
                // ("***both***")
                let triple = j + 2 < chars.len() && chars[j + 2] == '*';
                return Some(if triple { j + 1 } else { j });
            }
            if !strong && !double {
                return Some(j);
            }
            if !strong && double {
                // skip a "**" pair inside italic text
                j += 2;
                continue;
            }
        }
        j += 1;
    }
    None
}

/// The paragraph cut into plain, italic, bold and star pieces, in order and
/// covering every character. Empty when there is no emphasis at all.
pub fn spans(text: &str) -> Vec<Span> {
    if !text.contains('*') {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    walk(&chars, 0, chars.len(), false, false, &mut out);
    if out.iter().all(|s| !s.mark) {
        return Vec::new();
    }
    out
}

fn walk(chars: &[char], from: usize, to: usize, bold: bool, italic: bool, out: &mut Vec<Span>) {
    let push = |start: usize, end: usize, bold: bool, italic: bool, mark: bool, out: &mut Vec<Span>| {
        if end > start {
            out.push(Span { start, end, bold, italic, mark });
        }
    };
    let (mut i, mut plain) = (from, from);
    while i < to {
        if chars[i] == '*' {
            let strong = i + 1 < to && chars[i + 1] == '*';
            let n = if strong { 2 } else { 1 };
            let start = i + n;
            if start < to
                && !chars[start].is_whitespace()
                && let Some(end) = find_closing(&chars[..to], start, strong)
                && end > start
            {
                push(plain, i, bold, italic, false, out);
                push(i, start, bold, italic, true, out);
                walk(chars, start, end, bold || strong, italic || !strong, out);
                push(end, end + n, bold, italic, true, out);
                i = end + n;
                plain = i;
                continue;
            }
        }
        i += 1;
    }
    push(plain, to, bold, italic, false, out);
}

/// Ctrl+B (`strong`) or Ctrl+I on the characters `[a, b)` of one line:
/// adds the stars around them, or takes them away when they are there.
/// Spaces at the ends stay outside. Returns where the text after it is.
pub fn toggle(buf: &mut Buffer, line: usize, a: usize, b: usize, strong: bool) -> usize {
    let chars: Vec<char> = buf.line(line).chars().collect();
    let (mut a, mut b) = (a.min(chars.len()), b.min(chars.len()));
    while a < b && chars[a].is_whitespace() {
        a += 1;
    }
    while b > a && chars[b - 1].is_whitespace() {
        b -= 1;
    }
    // stars right before and right after
    let before = chars[..a].iter().rev().take_while(|c| **c == '*').count();
    let after = chars[b..].iter().take_while(|c| **c == '*').count();
    let n = before.min(after);
    let has = if strong { n >= 2 } else { n == 1 || n >= 3 };
    let k = if strong { 2 } else { 1 };
    if has {
        buf.delete_range(Pos::new(line, b), Pos::new(line, b + k));
        buf.delete_range(Pos::new(line, a - k), Pos::new(line, a));
        b - k
    } else {
        let mark = if strong { "**" } else { "*" };
        buf.insert_text(Pos::new(line, b), mark);
        buf.insert_text(Pos::new(line, a), mark);
        b + 2 * k
    }
}

/// Ctrl+B / Ctrl+I while typing, with nothing selected: just before the
/// closing stars it steps over them (emphasis off); in an empty pair it
/// takes the pair away; otherwise it puts a pair and types inside it.
pub fn toggle_typing(buf: &mut Buffer, at: Pos, strong: bool) -> Pos {
    let mark = if strong { "**" } else { "*" };
    let k = mark.len();
    let chars: Vec<char> = buf.line(at.line).chars().collect();
    let is = |from: usize| from + k <= chars.len() && chars[from..from + k].iter().all(|c| *c == '*');
    let next_is_mark = is(at.col) && (strong || chars.get(at.col + 1) != Some(&'*'));
    if next_is_mark {
        if at.col >= k && is(at.col - k) {
            // an empty pair: nothing was typed, take it away
            buf.delete_range(Pos::new(at.line, at.col - k), Pos::new(at.line, at.col + k));
            return Pos::new(at.line, at.col - k);
        }
        return Pos::new(at.line, at.col + k);
    }
    buf.insert_text(at, &format!("{mark}{mark}"));
    Pos::new(at.line, at.col + k)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> String {
        // ‹i…› italic, ‹b…› bold, [..] stars
        let chars: Vec<char> = text.chars().collect();
        spans(text)
            .iter()
            .map(|s| {
                let t: String = chars[s.start..s.end].iter().collect();
                match (s.mark, s.bold, s.italic) {
                    (true, ..) => format!("[{t}]"),
                    (false, true, true) => format!("‹bi {t}›"),
                    (false, true, false) => format!("‹b {t}›"),
                    (false, false, true) => format!("‹i {t}›"),
                    _ => t,
                }
            })
            .collect()
    }

    #[test]
    fn the_same_rule_as_the_pdf() {
        assert_eq!(shown("*Znači istina je*, pomisli."), "[*]‹i Znači istina je›[*], pomisli.");
        assert_eq!(shown("**jako** i *malo*"), "[**]‹b jako›[**] i [*]‹i malo›[*]");
        assert_eq!(shown("*a **b** c*"), "[*]‹i a ›[**]‹bi b›[**]‹i  c›[*]");
        assert_eq!(shown("***oboje***"), "[**][*]‹bi oboje›[*][**]");
        // no emphasis: nothing to style
        for plain in ["bez zvjezdica", "***", "* * *", "**", "2 * 3 = 6", "* nije"] {
            assert!(spans(plain).is_empty(), "{plain}");
        }
        // every character is in exactly one piece
        let t = "Rekao je *tiho* i **glasno**, pa ***oboje***.";
        let s = spans(t);
        assert_eq!(s.first().unwrap().start, 0);
        assert_eq!(s.last().unwrap().end, t.chars().count());
        assert!(s.windows(2).all(|w| w[0].end == w[1].start));
    }

    #[test]
    fn toggling_a_selection() {
        let mut b = Buffer::from_text("Vladis spava");
        assert_eq!(toggle(&mut b, 0, 0, 6, false), 8);
        assert_eq!(b.line(0), "*Vladis* spava");
        toggle(&mut b, 0, 1, 7, true);
        assert_eq!(b.line(0), "***Vladis*** spava", "bold on top of italic");
        toggle(&mut b, 0, 3, 9, false);
        assert_eq!(b.line(0), "**Vladis** spava", "italic off, bold stays");
        toggle(&mut b, 0, 2, 8, true);
        assert_eq!(b.line(0), "Vladis spava");
        // spaces at the ends of a selection stay outside
        toggle(&mut b, 0, 6, 12, true);
        assert_eq!(b.line(0), "Vladis **spava**");
    }

    #[test]
    fn toggling_while_typing() {
        let mut b = Buffer::from_text("Rekao je ");
        let p = toggle_typing(&mut b, Pos::new(0, 9), false);
        assert_eq!((b.line(0), p), ("Rekao je **", Pos::new(0, 10)));
        let p = b.insert_text(p, "tiho");
        let p = toggle_typing(&mut b, p, false);
        assert_eq!((b.line(0), p), ("Rekao je *tiho*", Pos::new(0, 15)), "steps over the closing star");
        // on and off at once: nothing is left
        let p = toggle_typing(&mut b, p, true);
        let p = toggle_typing(&mut b, p, true);
        assert_eq!((b.line(0), p), ("Rekao je *tiho*", Pos::new(0, 15)));
    }
}
