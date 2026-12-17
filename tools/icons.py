"""Makes assets/fonts/LucideIcons.ttf (only the icons the app uses) and
src/icons.rs (their names and code points).

    python3 tools/icons.py <lucide-font-folder>

The folder holds Lucide's icon font as released (lucide-font: info.json and
a .ttf without its broken ligature table, here `nolayout.ttf`; strip it with
`pyftsubset lucide.ttf --unicodes='*' --layout-features= --output-file=nolayout.ttf`).
Needs fontTools (pip install fonttools)."""
import json, os, subprocess, sys

I = sys.argv[1]
P = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
d = json.load(open(I + "/info.json"))

# icons of the app itself: (Lucide name, name in Rust)
ui = [("square-kanban", "KANBAN"), ("pin", "PIN"), ("x", "X"), ("check", "CHECK"), ("plus", "PLUS"),
      ("refresh-cw", "REFRESH_CW"), ("circle-check", "CIRCLE_CHECK"), ("arrow-down-to-line", "ARROW_DOWN_TO_LINE"),
      ("search", "SEARCH")]
# folder icons: offered in "Change icon...", in this order
folder = """folder book-open book library notebook scroll scroll-text feather pen-tool lightbulb brain puzzle info
user users baby crown drama ghost skull heart eye
castle landmark church house tent flag tower-control
sword swords shield axe hammer gavel scale key-round lock gem coins wand-sparkles sparkles
map map-pin globe compass mountain mountain-snow trees tree-pine tree-deciduous sprout leaf flower waves anchor ship sailboat
cloud snowflake flame droplet moon sun star hourglass calendar clock
bird cat dog fish rabbit bug music palette image""".split()


def cp(n):
    return int(d[n]["encodedCode"][1:], 16)


names = list(dict.fromkeys([n for n, _ in ui] + folder))
subprocess.run(
    ["pyftsubset", I + "/nolayout.ttf", "--unicodes=" + ",".join("%04x" % cp(n) for n in names),
     "--output-file=" + P + "/assets/fonts/LucideIcons.ttf", "--no-hinting", "--layout-features="],
    check=True,
)
bs = "\\"
out = [
    "//! The small icon font (a part of Lucide, ISC licence): names and code points.",
    "//! The font holds only these icons; it is made with `pyftsubset` from the",
    "//! full Lucide font (an icon added here must be added to the font too).",
    "",
    "/// Icons a folder can be given (right-click › Change icon…), in the order shown.",
    "pub const FOLDER: &[(&str, char)] = &[",
]
for n in folder:
    out.append('    ("%s", \'%su{%x}\'),' % (n, bs, cp(n)))
out.append("];")
out.append("")
for n, const in ui:
    out.append("pub const %s: char = '%su{%x}';" % (const, bs, cp(n)))
out += [
    "/// The pipe of the logo (its own small font, `Pipe.ttf`, made by",
    "/// `tools/pipe_font.py` from `assets/icon-small.svg`).",
    "pub const PIPE: char = '%su{f140d}';" % bs,
    "",
    "/// The icon of this name (as written in a folder's `.icon` file).",
    "pub fn by_name(name: &str) -> Option<char> {",
    "    let name = name.trim();",
    "    FOLDER.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, c)| *c)",
    "}",
]
open(P + "/src/icons.rs", "w").write("\n".join(out) + "\n")
print(len(names), "icons")
