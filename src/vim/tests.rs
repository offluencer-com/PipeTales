//! Tests for the Vim keys. `run("text", "keys")` types the keys into a buffer
//! holding the text. Special keys are written like in Vim: <Esc> <CR> <BS>
//! <Del> <Left> <Right> <Up> <Down> <C-r> <C-w> ...

use super::*;

fn keys(s: &str) -> Vec<KeyPress> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '<' {
            let name: String = chars.clone().take_while(|&c| c != '>').collect();
            if !name.is_empty() && chars.clone().nth(name.chars().count()) == Some('>') {
                for _ in 0..=name.chars().count() {
                    chars.next();
                }
                let k = match name.as_str() {
                    "Esc" => KeyPress::plain(Key::Esc),
                    "CR" => KeyPress::plain(Key::Enter),
                    "BS" => KeyPress::plain(Key::Backspace),
                    "Del" => KeyPress::plain(Key::Delete),
                    "Left" => KeyPress::plain(Key::Left),
                    "Right" => KeyPress::plain(Key::Right),
                    "Up" => KeyPress::plain(Key::Up),
                    "Down" => KeyPress::plain(Key::Down),
                    "End" => KeyPress::plain(Key::End),
                    "Home" => KeyPress::plain(Key::Home),
                    "S-Left" => KeyPress::shifted(Key::Left),
                    "S-Right" => KeyPress::shifted(Key::Right),
                    "S-End" => KeyPress::shifted(Key::End),
                    "S-Home" => KeyPress::shifted(Key::Home),
                    "C-S-z" => KeyPress::new(Key::Char('z'), true, true),
                    "C-Left" => KeyPress::new(Key::Left, true, false),
                    "C-S-Right" => KeyPress::new(Key::Right, true, true),
                    "lt" => KeyPress::ch('<'),
                    n if n.starts_with("C-") => KeyPress::ctrl(n.chars().nth(2).unwrap()),
                    other => panic!("unknown key <{other}>"),
                };
                out.push(k);
                continue;
            }
        }
        out.push(KeyPress::ch(c));
    }
    out
}

fn run_full(text: &str, ks: &str) -> (Buffer, Vim, Vec<Action>) {
    let mut buf = Buffer::from_text(text);
    let mut vim = Vim::new();
    let mut actions = Vec::new();
    for k in keys(ks) {
        vim.handle_key(&mut buf, &mut OneRowPerLine, k, &mut actions);
    }
    (buf, vim, actions)
}

fn run(text: &str, ks: &str) -> (String, Pos) {
    let (buf, _, _) = run_full(text, ks);
    (buf.to_text().trim_end_matches('\n').to_string(), buf.cursor)
}

fn text(t: &str, ks: &str) -> String {
    run(t, ks).0
}

#[test]
fn insert_and_escape() {
    assert_eq!(run("", "iZdravo<Esc>"), ("Zdravo".into(), Pos::new(0, 5)));
    assert_eq!(text("abc", "Ax<Esc>"), "abcx");
    assert_eq!(text("abc", "Ix<Esc>"), "xabc");
    assert_eq!(text("abc", "ax<Esc>"), "axbc");
    assert_eq!(text("ab", "onovi<Esc>"), "ab\nnovi");
    assert_eq!(text("ab", "Onovi<Esc>"), "novi\nab");
}

#[test]
fn enter_splits_paragraph_and_backspace_joins() {
    assert_eq!(run("", "iprvi<CR>drugi<Esc>"), ("prvi\ndrugi".into(), Pos::new(1, 4)));
    assert_eq!(text("ab\ncd", "jI<BS><Esc>"), "abcd");
    assert_eq!(text("abc", "A<BS><BS><Esc>"), "a");
}

#[test]
fn unicode_letters() {
    assert_eq!(text("", "ičćžšđ ČĆŽŠĐ<Esc>"), "čćžšđ ČĆŽŠĐ");
    assert_eq!(text("čćž", "lx"), "čž");
    assert_eq!(text("šuma je", "wD"), "šuma ");
    assert_eq!(text("đak", "~"), "Đak");
}

#[test]
fn word_motions() {
    let t = "jedan dva, tri";
    assert_eq!(run(t, "w").1, Pos::new(0, 6));
    assert_eq!(run(t, "ww").1, Pos::new(0, 9));
    assert_eq!(run(t, "www").1, Pos::new(0, 11));
    assert_eq!(run(t, "W").1, Pos::new(0, 6));
    assert_eq!(run(t, "WW").1, Pos::new(0, 11));
    assert_eq!(run(t, "e").1, Pos::new(0, 4));
    assert_eq!(run(t, "$b").1, Pos::new(0, 11));
    assert_eq!(run(t, "$bb").1, Pos::new(0, 9));
    assert_eq!(run("ab\ncd", "w").1, Pos::new(1, 0));
    assert_eq!(run("ab\n\ncd", "w").1, Pos::new(1, 0));
    assert_eq!(run("ab\ncd", "jb").1, Pos::new(0, 0));
}

#[test]
fn delete_with_motions() {
    assert_eq!(text("jedan dva tri", "dw"), "dva tri");
    assert_eq!(text("jedan dva tri", "d2w"), "tri");
    assert_eq!(text("jedan dva tri", "2dw"), "tri");
    assert_eq!(text("jedan dva tri", "de"), " dva tri");
    assert_eq!(text("jedan dva tri", "wd$"), "jedan ");
    assert_eq!(text("jedan dva tri", "$d0"), "i");
    assert_eq!(text("jedan dva", "wdb"), "dva");
    // dw on the last word of a line does not join lines
    assert_eq!(text("ab cd\nef", "wdw"), "ab \nef");
    assert_eq!(text("jedan dva tri", "dtt"), "tri");
    assert_eq!(text("jedan dva tri", "dfa"), "n dva tri");
}

#[test]
fn line_operations() {
    assert_eq!(text("a\nb\nc", "dd"), "b\nc");
    assert_eq!(text("a\nb\nc", "2dd"), "c");
    assert_eq!(text("a\nb\nc", "jdj"), "a");
    assert_eq!(text("a\nb\nc", "jdk"), "c");
    assert_eq!(text("a\nb\nc", "Gdgg"), "");
    assert_eq!(text("a\nb\nc", "yyp"), "a\na\nb\nc");
    assert_eq!(text("a\nb\nc", "yyjP"), "a\na\nb\nc");
    assert_eq!(text("a\nb\nc", "ddp"), "b\na\nc");
    assert_eq!(text("a\nb", "ccnovo<Esc>"), "novo\nb");
    assert_eq!(text("a\nb", "Snovo<Esc>"), "novo\nb");
    assert_eq!(text("a\nb\nc", "J"), "a b\nc");
    assert_eq!(text("a\nb\nc", "3J"), "a b c");
}

#[test]
fn change_commands() {
    assert_eq!(text("jedan dva", "cwtri<Esc>"), "tri dva");
    assert_eq!(text("a b c", "cwX<Esc>"), "X b c");
    assert_eq!(text("a b c", "2cwX<Esc>"), "X c");
    assert_eq!(text("jedan dva", "wciwtri<Esc>"), "jedan tri");
    assert_eq!(text("jedan dva", "wcawtri<Esc>"), "jedantri");
    assert_eq!(text("jedan dva", "diw"), " dva");
    assert_eq!(text("jedan dva", "daw"), "dva");
    assert_eq!(text("jedan dva", "Cx<Esc>"), "x");
    assert_eq!(text("jedan dva", "sJ<Esc>"), "Jedan dva");
    assert_eq!(text("abc", "rx"), "xbc");
    assert_eq!(text("abc", "2rx"), "xxc");
    assert_eq!(text("abc", "5rx"), "abc");
}

#[test]
fn sentence_objects() {
    let t = "Prva rečenica. Druga je ovdje! Treća.";
    assert_eq!(text(t, "fDdis"), "Prva rečenica.  Treća.");
    assert_eq!(text(t, "fDdas"), "Prva rečenica. Treća.");
    assert_eq!(text(t, "das"), "Druga je ovdje! Treća.");
    assert_eq!(text(t, "$das"), "Prva rečenica. Druga je ovdje! ");
}

#[test]
fn paragraph_object() {
    assert_eq!(text("a\nb\nc", "jdip"), "a\nc");
    assert_eq!(text("a\n\n\nb", "dap"), "b");
}

#[test]
fn undo_and_redo() {
    assert_eq!(text("abc", "xxuu"), "abc");
    assert_eq!(text("abc", "xxuu<C-r>"), "bc");
    assert_eq!(text("", "ijedan dva<Esc>u"), "");
    assert_eq!(text("abc", "dwu"), "abc");
    assert_eq!(text("a", "onovi<CR>red<Esc>u"), "a");
}

#[test]
fn dot_repeats_last_change() {
    assert_eq!(text("a b c d", "dw."), "c d");
    assert_eq!(text("abcdef", "x.."), "def");
    assert_eq!(text("a\nb", "A!<Esc>j."), "a!\nb!");
    assert_eq!(text("a b c", "cwX<Esc>w."), "X X c");
    assert_eq!(text("a\nb\nc\nd", "dd2."), "d");
}

#[test]
fn visual_mode() {
    assert_eq!(text("jedan dva", "vld"), "dan dva");
    assert_eq!(text("jedan dva", "vey$p"), "jedan dvajedan");
    assert_eq!(text("a\nb\nc", "Vjd"), "c");
    assert_eq!(text("a\nb\nc", "VjJ"), "a b\nc");
    assert_eq!(text("abc", "vlU"), "ABc");
    assert_eq!(text("jedan dva", "wvecxyz<Esc>"), "jedan xyz");
    let (_, vim, actions) = run_full("jedan dva", "vey");
    assert_eq!(vim.mode, Mode::Normal);
    assert_eq!(actions, vec![Action::Yank("jedan".into())]);
}

#[test]
fn counts_and_jumps() {
    let t = "1\n2\n3\n4\n5";
    assert_eq!(run(t, "G").1, Pos::new(4, 0));
    assert_eq!(run(t, "Ggg").1, Pos::new(0, 0));
    assert_eq!(run(t, "3G").1, Pos::new(2, 0));
    assert_eq!(run(t, "4gg").1, Pos::new(3, 0));
    assert_eq!(run(t, "3j").1, Pos::new(3, 0));
    assert_eq!(run(t, "10j").1, Pos::new(4, 0));
    assert_eq!(run(t, "}}").1, Pos::new(2, 0));
    assert_eq!(run(t, ":4<CR>").1, Pos::new(3, 0));
}

#[test]
fn j_and_k_keep_column() {
    let t = "abcdef\nab\nabcdef";
    assert_eq!(run(t, "4lj").1, Pos::new(1, 1));
    assert_eq!(run(t, "4ljj").1, Pos::new(2, 4));
}

#[test]
fn find_char_and_repeat() {
    let t = "a-b-c-d";
    assert_eq!(run(t, "f-").1, Pos::new(0, 1));
    assert_eq!(run(t, "f-;").1, Pos::new(0, 3));
    assert_eq!(run(t, "f-;,").1, Pos::new(0, 1));
    assert_eq!(run(t, "t-;").1, Pos::new(0, 2));
    assert_eq!(run(t, "$F-").1, Pos::new(0, 5));
    assert_eq!(run(t, "$T-").1, Pos::new(0, 6));
    assert_eq!(run(t, "fz").1, Pos::new(0, 0));
}

#[test]
fn search_forward_backward_and_smartcase() {
    let t = "Vorlje je grad.\nU Vorlju je hladno.\nvorlje";
    assert_eq!(run(t, "/vorl<CR>").1, Pos::new(1, 2));
    assert_eq!(run(t, "/vorl<CR>n").1, Pos::new(2, 0));
    assert_eq!(run(t, "/vorl<CR>nn").1, Pos::new(0, 0));
    assert_eq!(run(t, "/vorl<CR>N").1, Pos::new(0, 0));
    assert_eq!(run(t, "/Vorlju<CR>").1, Pos::new(1, 2));
    assert_eq!(run(t, "?hladno<CR>").1, Pos::new(1, 12));
    let (_, _, actions) = run_full(t, "/nema<CR>");
    assert_eq!(actions, vec![Action::Message("not found: nema".into())]);
}

#[test]
fn space_starts_a_shortcut_only_when_idle() {
    // (the app catches Space shortcuts; the editor only says when it may)
    let (_, vim, _) = run_full("abc", "");
    assert!(vim.is_idle());
    let (_, vim, _) = run_full("abc", "i");
    assert!(!vim.is_idle(), "typing: Space is a space");
    let (_, vim, _) = run_full("abc", "d");
    assert!(!vim.is_idle(), "half a command");
    let (_, vim, _) = run_full("abc", "f");
    assert!(!vim.is_idle(), "f waits for a letter (f Space finds a space)");
    // a Space that reaches the editor in Normal mode changes nothing
    let (buf, _, actions) = run_full("abc", " ");
    assert_eq!((buf.to_text().as_str(), actions.len()), ("abc\n", 0));
}

#[test]
fn ex_commands() {
    assert_eq!(run_full("", ":w<CR>").2, vec![Action::Save]);
    assert_eq!(run_full("", ":wq<CR>").2, vec![Action::Save, Action::Quit]);
    assert_eq!(run_full("", ":goal 1500<CR>").2, vec![Action::SetGoal(1500)]);
    assert_eq!(run_full("", ":xyz<CR>").2, vec![Action::Message("unknown command: xyz".into())]);
    // Backspace on an empty command line leaves it
    let (_, vim, _) = run_full("", ":<BS>");
    assert_eq!(vim.mode, Mode::Normal);
}

#[test]
fn insert_mode_ctrl_w_and_arrows() {
    assert_eq!(text("", "ijedan dva<C-w>tri<Esc>"), "jedan tri");
    assert_eq!(text("", "iab<Left>X<Esc>"), "aXb");
    assert_eq!(text("ab\ncd", "A<Down>X<Esc>"), "ab\ncdX");
}

#[test]
fn escape_cancels_pending_and_ctrl_bracket_is_escape() {
    assert_eq!(text("abc", "d<Esc>x"), "bc");
    assert_eq!(run_full("", "ix<C-[>").1.mode, Mode::Normal);
}

#[test]
fn cursor_never_leaves_the_text() {
    // random-ish key soup must not panic and must keep the cursor valid
    let soup = "dwxpPu<C-r>3J$0wbeGggVjdvlyp.ciwx<Esc>daw.dis.ddp~rxA<BS><BS><BS><BS><Esc>u.u.";
    for start in ["", "a", "ab cd\nef\n\ngh", "čć šđ. Ž! dž?\n\n\n"] {
        let (buf, _, _) = run_full(start, soup);
        let c = buf.cursor;
        assert!(c.line < buf.line_count());
        assert!(c.col <= buf.line_len(c.line));
    }
}

#[test]
fn double_dash_becomes_long_dash_while_typing() {
    assert_eq!(text("", "i-- Stoj! -- reče.<Esc>"), "— Stoj! — reče.");
    assert_eq!(text("", "ia-b<Esc>"), "a-b");
    assert_eq!(text("", "i--<Esc>u"), "");
}

#[test]
fn mouse_and_ctrl_a_selection_copy_cut_paste() {
    let mut buf = Buffer::from_text("Prva rečenica ovdje.\nDruga linija.");
    let mut vim = Vim::new();
    let mut rows = OneRowPerLine;
    let mut actions = Vec::new();

    // drag from "rečenica" to "ovdje"
    vim.select(&mut buf, Pos::new(0, 5), Pos::new(0, 18));
    assert_eq!(vim.mode, Mode::Visual);
    vim.copy_selection(&mut buf, &mut actions);
    assert_eq!(actions, vec![Action::Yank("rečenica ovdje".into())]);
    assert_eq!(vim.mode, Mode::Normal);

    // double click on a word with č selects just that word
    actions.clear();
    vim.select_word(&mut buf, Pos::new(0, 7));
    vim.cut_selection(&mut buf, &mut actions);
    assert_eq!(actions, vec![Action::Yank("rečenica".into())]);
    assert_eq!(buf.line(0), "Prva  ovdje.");

    // paste over a selection replaces it
    vim.select_word(&mut buf, Pos::new(1, 0));
    vim.paste_text(&mut buf, "Treća");
    assert_eq!(buf.line(1), "Treća linija.");

    // selecting from Insert mode ends Insert mode cleanly and undo still works
    vim.handle_key(&mut buf, &mut rows, KeyPress::ch('A'), &mut actions);
    vim.handle_key(&mut buf, &mut rows, KeyPress::ch('!'), &mut actions);
    vim.select_all(&mut buf);
    assert_eq!(vim.mode, Mode::VisualLine);
    actions.clear();
    vim.copy_selection(&mut buf, &mut actions);
    assert_eq!(actions, vec![Action::Yank("Prva  ovdje.\nTreća linija.!\n".into())]);
    vim.handle_key(&mut buf, &mut rows, KeyPress::ch('u'), &mut actions);
    assert_eq!(buf.line(1), "Treća linija.");

    // double click on an empty line does not panic
    let mut empty = Buffer::from_text("a\n\nb");
    vim.select_word(&mut empty, Pos::new(1, 0));
    vim.select_word(&mut empty, Pos::new(9, 9));
}

// ----------------------------------------------------------------------
// Standard typing (like Word)
// ----------------------------------------------------------------------

fn std_run(text: &str, ks: &str) -> (Buffer, Vim, Vec<Action>) {
    let mut buf = Buffer::from_text(text);
    let mut vim = Vim::new();
    vim.set_standard(true);
    let mut actions = Vec::new();
    for k in keys(ks) {
        vim.handle_key(&mut buf, &mut OneRowPerLine, k, &mut actions);
    }
    (buf, vim, actions)
}

fn std_text(text: &str, ks: &str) -> String {
    std_run(text, ks).0.to_text().trim_end_matches('\n').to_string()
}

#[test]
fn standard_typing_needs_no_modes() {
    // letters that are commands in Vim are just letters, Space is a space
    assert_eq!(std_text("", "dd jj x u:w"), "dd jj x u:w");
    assert_eq!(std_text("abc", "<End> i<BS><BS>"), "abc");
    assert_eq!(std_text("ab", "<Right>-<Esc>X"), "a-Xb", "Esc keeps typing");
    assert_eq!(std_text("", "a--b"), "a—b", "the long dash too");
    let (_, vim, _) = std_run("", "");
    assert!(!vim.is_idle(), "Space never starts a shortcut");
    assert_eq!(vim.mode, Mode::Insert);
}

#[test]
fn standard_selection_with_shift_replaces_and_deletes() {
    assert_eq!(std_text("Vladis spava", "<S-Right><S-Right><S-Right><S-Right><S-Right><S-Right>Nikita"), "Nikita spava");
    assert_eq!(std_text("Vladis spava", "<End><S-Left><S-Left><S-Left><S-Left><S-Left><BS>"), "Vladis ");
    assert_eq!(std_text("one two", "<S-End><Del>"), "");
    // ← and → first go to that end of the selection
    let (buf, vim, _) = std_run("abcdef", "<Right><S-Right><S-Right><Left>");
    assert_eq!((buf.cursor, vim.selection(&buf)), (Pos::new(0, 1), None));
    // the selection as drawn is inclusive
    let (buf, vim, _) = std_run("abcdef", "<S-Right><S-Right>");
    assert_eq!(vim.selection(&buf), Some((Pos::new(0, 0), Pos::new(0, 1), false)));
    // a word with Ctrl+Shift+→
    assert_eq!(std_text("Vladis spava", "<C-S-Right>X"), "Xspava");
    assert_eq!(std_text("Vladis spava", "<C-Left><End><C-Left>!"), "Vladis !spava");
}

#[test]
fn standard_undo_is_word_by_word() {
    assert_eq!(std_text("", "Kao krivac pred<C-z>"), "Kao krivac");
    assert_eq!(std_text("", "Kao krivac pred<C-z><C-z>"), "Kao");
    assert_eq!(std_text("", "Kao krivac<C-z><C-z><C-y>"), "Kao");
    assert_eq!(std_text("", "Kao krivac<C-z><C-S-z>"), "Kao krivac", "Ctrl+Shift+Z is redo too");
    // deleting is its own step
    assert_eq!(std_text("", "Kao<BS><BS><C-z>"), "Kao");
}

#[test]
fn standard_find_copy_cut_paste_and_mouse() {
    let (buf, vim, _) = std_run("Vladis i Nikita\nNikita spava", "<C-f>Nik<CR>");
    assert_eq!((buf.cursor, vim.mode), (Pos::new(0, 9), Mode::Insert), "after finding, typing goes on");
    let (_, _, actions) = std_run("Vladis i Nikita", "<C-f>Radagast<CR>");
    assert_eq!(actions, vec![Action::Message("not found: Radagast".into())]);

    let mut buf = Buffer::from_text("Vladis spava");
    let mut vim = Vim::new();
    vim.set_standard(true);
    let mut actions = Vec::new();
    vim.select_word(&mut buf, Pos::new(0, 2));
    vim.copy_selection(&mut buf, &mut actions);
    assert_eq!(actions, vec![Action::Yank("Vladis".into())], "double click selects the whole word");
    vim.cut_selection(&mut buf, &mut actions);
    assert_eq!(buf.to_text(), " spava\n");
    vim.select_all(&mut buf);
    vim.paste_text(&mut buf, "Nikita");
    assert_eq!(buf.to_text(), "Nikita\n", "pasting replaces the selection");
    vim.click(&mut buf, Pos::new(0, 6));
    vim.handle_key(&mut buf, &mut OneRowPerLine, KeyPress::ch('!'), &mut actions);
    assert_eq!(buf.to_text(), "Nikita!\n", "a click puts the cursor after the last letter too");
    // back to Vim: Normal mode again
    vim.set_standard(false);
    assert!(vim.is_idle());
}

// ----------------------------------------------------------------------
// Ctrl+B / Ctrl+I
// ----------------------------------------------------------------------

fn emph(standard: bool, text: &str, ks: &str, strong: bool) -> (String, Pos, Vec<Action>) {
    let mut buf = Buffer::from_text(text);
    let mut vim = Vim::new();
    vim.set_standard(standard);
    let mut actions = Vec::new();
    for k in keys(ks) {
        vim.handle_key(&mut buf, &mut OneRowPerLine, k, &mut actions);
    }
    vim.emphasis(&mut buf, strong, &mut actions);
    (buf.to_text().trim_end_matches('\n').to_string(), buf.cursor, actions)
}

#[test]
fn bold_and_italic_in_vim() {
    // Normal mode: the word under the cursor, and again to take it away
    assert_eq!(emph(false, "Vladis spava", "w", false).0, "Vladis *spava*");
    assert_eq!(emph(false, "Vladis *spava*", "fp", false).0, "Vladis spava");
    assert_eq!(emph(false, "Vladis spava", "", true).0, "**Vladis** spava");
    // on a space: a hint, nothing changes
    let (t, _, a) = emph(false, "Vladis spava", "6l", true);
    assert_eq!((t.as_str(), a.len()), ("Vladis spava", 1));
    // Visual: the selection; undo brings it back in one step
    assert_eq!(emph(false, "Vladis spava dugo", "wve", true).0, "Vladis **spava** dugo");
    let mut buf = Buffer::from_text("Vladis spava");
    let mut vim = Vim::new();
    vim.emphasis(&mut buf, false, &mut Vec::new());
    vim.handle_key(&mut buf, &mut OneRowPerLine, KeyPress::ch('u'), &mut Vec::new());
    assert_eq!(buf.to_text(), "Vladis spava\n");
    // Insert mode: on, type, off, type on
    let mut buf = Buffer::from_text("");
    let mut vim = Vim::new();
    let mut a = Vec::new();
    for k in keys("iRekao je ") {
        vim.handle_key(&mut buf, &mut OneRowPerLine, k, &mut a);
    }
    vim.emphasis(&mut buf, false, &mut a);
    for k in keys("tiho") {
        vim.handle_key(&mut buf, &mut OneRowPerLine, k, &mut a);
    }
    vim.emphasis(&mut buf, false, &mut a);
    for k in keys(" i otišao") {
        vim.handle_key(&mut buf, &mut OneRowPerLine, k, &mut a);
    }
    assert_eq!(buf.to_text(), "Rekao je *tiho* i otišao\n");
    // a selection over two paragraphs is refused
    let (t, _, a) = emph(false, "jedan\ndva", "vj", true);
    assert_eq!((t.as_str(), a.len()), ("jedan\ndva", 1));
}

#[test]
fn bold_and_italic_in_standard_typing() {
    let (t, cur, _) = emph(true, "Vladis spava", "<End><S-Left><S-Left><S-Left><S-Left><S-Left>", true);
    assert_eq!((t.as_str(), cur), ("Vladis **spava**", Pos::new(0, 16)));
    // typing: on, word, off
    let mut buf = Buffer::from_text("");
    let mut vim = Vim::new();
    vim.set_standard(true);
    let mut a = Vec::new();
    for k in keys("Rekao je ") {
        vim.handle_key(&mut buf, &mut OneRowPerLine, k, &mut a);
    }
    vim.emphasis(&mut buf, true, &mut a);
    for k in keys("glasno") {
        vim.handle_key(&mut buf, &mut OneRowPerLine, k, &mut a);
    }
    vim.emphasis(&mut buf, true, &mut a);
    for k in keys(".") {
        vim.handle_key(&mut buf, &mut OneRowPerLine, k, &mut a);
    }
    assert_eq!(buf.to_text(), "Rekao je **glasno**.\n");
}

#[test]
fn p_puts_what_another_program_copied() {
    let put = |text: &str, clip: &str, ks: &str| {
        let mut buf = Buffer::from_text(text);
        let mut vim = Vim::new();
        let mut actions = Vec::new();
        assert!(vim.can_put());
        vim.use_clipboard(clip.to_string());
        for k in keys(ks) {
            vim.handle_key(&mut buf, &mut OneRowPerLine, k, &mut actions);
        }
        buf.to_text().trim_end_matches('\n').to_string()
    };
    // words go after the cursor, a whole line (ends with Enter) below it
    assert_eq!(put("ab", "XY", "p"), "aXYb");
    assert_eq!(put("prvi\ndrugi", "novi red\n", "p"), "prvi\nnovi red\ndrugi");
    assert_eq!(put("prvi\ndrugi", "novi red\n", "P"), "novi red\nprvi\ndrugi");
    // over a selection
    assert_eq!(put("abc", "Z", "vlp"), "Zc");

    // `p` takes the clipboard only when it would put now: not while typing,
    // after an operator or in a half-typed command (`dp`, `fp`)
    let mut vim = Vim::new();
    let mut buf = Buffer::from_text("abc");
    let mut actions = Vec::new();
    for (ks, ok) in [("", true), ("3", true), ("d", false), ("<Esc>f", false), ("<Esc>i", false), ("<Esc>v", true)] {
        for k in keys(ks) {
            vim.handle_key(&mut buf, &mut OneRowPerLine, k, &mut actions);
        }
        assert_eq!(vim.can_put(), ok, "after {ks:?}");
    }
}
