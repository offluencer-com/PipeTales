//! The small icon font (a part of Lucide, ISC licence): names and code points.
//! The font holds only these icons; it is made with `pyftsubset` from the
//! full Lucide font (an icon added here must be added to the font too).

/// Icons a folder can be given (right-click › Change icon…), in the order shown.
pub const FOLDER: &[(&str, char)] = &[
    ("folder", '\u{e0d7}'),
    ("book-open", '\u{e05f}'),
    ("book", '\u{e05e}'),
    ("library", '\u{e100}'),
    ("notebook", '\u{e595}'),
    ("scroll", '\u{e2ed}'),
    ("scroll-text", '\u{e45f}'),
    ("feather", '\u{e0be}'),
    ("pen-tool", '\u{e131}'),
    ("lightbulb", '\u{e1c2}'),
    ("brain", '\u{e3c6}'),
    ("puzzle", '\u{e29c}'),
    ("info", '\u{e0f9}'),
    ("user", '\u{e19f}'),
    ("users", '\u{e1a4}'),
    ("baby", '\u{e2ce}'),
    ("crown", '\u{e1d6}'),
    ("drama", '\u{e521}'),
    ("ghost", '\u{e20e}'),
    ("skull", '\u{e221}'),
    ("heart", '\u{e0f2}'),
    ("eye", '\u{e0ba}'),
    ("castle", '\u{e3e0}'),
    ("landmark", '\u{e23a}'),
    ("church", '\u{e3e1}'),
    ("house", '\u{e0f5}'),
    ("tent", '\u{e227}'),
    ("flag", '\u{e0d1}'),
    ("tower-control", '\u{e3bc}'),
    ("sword", '\u{e2b3}'),
    ("swords", '\u{e2b4}'),
    ("shield", '\u{e158}'),
    ("axe", '\u{e050}'),
    ("hammer", '\u{e0ec}'),
    ("gavel", '\u{e0e0}'),
    ("scale", '\u{e212}'),
    ("key-round", '\u{e4a3}'),
    ("lock", '\u{e10b}'),
    ("gem", '\u{e242}'),
    ("coins", '\u{e097}'),
    ("wand-sparkles", '\u{e357}'),
    ("sparkles", '\u{e412}'),
    ("map", '\u{e110}'),
    ("map-pin", '\u{e111}'),
    ("globe", '\u{e0e8}'),
    ("compass", '\u{e09b}'),
    ("mountain", '\u{e231}'),
    ("mountain-snow", '\u{e232}'),
    ("trees", '\u{e2f5}'),
    ("tree-pine", '\u{e2f4}'),
    ("tree-deciduous", '\u{e2f3}'),
    ("sprout", '\u{e1eb}'),
    ("leaf", '\u{e2de}'),
    ("flower", '\u{e2d3}'),
    ("waves", '\u{e283}'),
    ("anchor", '\u{e03f}'),
    ("ship", '\u{e3ba}'),
    ("sailboat", '\u{e37e}'),
    ("cloud", '\u{e088}'),
    ("snowflake", '\u{e165}'),
    ("flame", '\u{e0d2}'),
    ("droplet", '\u{e0b4}'),
    ("moon", '\u{e11e}'),
    ("sun", '\u{e178}'),
    ("star", '\u{e176}'),
    ("hourglass", '\u{e296}'),
    ("calendar", '\u{e063}'),
    ("clock", '\u{e087}'),
    ("bird", '\u{e3c5}'),
    ("cat", '\u{e38c}'),
    ("dog", '\u{e38d}'),
    ("fish", '\u{e3a6}'),
    ("rabbit", '\u{e4f6}'),
    ("bug", '\u{e20c}'),
    ("music", '\u{e122}'),
    ("palette", '\u{e1dd}'),
    ("image", '\u{e0f6}'),
];

pub const KANBAN: char = '\u{e170}';
pub const PIN: char = '\u{e259}';
pub const X: char = '\u{e1b2}';
pub const CHECK: char = '\u{e06c}';
pub const PLUS: char = '\u{e13d}';
pub const REFRESH_CW: char = '\u{e145}';
pub const CIRCLE_CHECK: char = '\u{e226}';
pub const ARROW_DOWN_TO_LINE: char = '\u{e455}';
pub const SEARCH: char = '\u{e151}';
/// The pipe of the logo (its own small font, `Pipe.ttf`, made by
/// `tools/pipe_font.py` from `assets/icon-small.svg`).
pub const PIPE: char = '\u{f140d}';

/// The icon of this name (as written in a folder's `.icon` file).
pub fn by_name(name: &str) -> Option<char> {
    let name = name.trim();
    FOLDER.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, c)| *c)
}
