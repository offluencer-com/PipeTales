# Vwriter

A minimal, fast app for writing novels, with Vim keys. Runs on Linux and Windows.

One window, no menus: just your text, with the line you are writing always kept in
the middle of the screen (typewriter scrolling). When you are done, `Space l` turns
the book into a beautifully typeset PDF through LaTeX: drop caps, ornamental scene
breaks, EB Garamond. LaTeX is built in, so there is nothing else to install.

Written in Rust ([egui](https://github.com/emilk/egui), OpenGL). It ships as a single
~7 MB executable, uses 0% CPU while you are not typing, and the app itself takes
about 20 MB of memory (plus the graphics driver's shared libraries).

## Download

Grab the latest build from [Releases](https://github.com/offluencer-com/vwriter/releases):

- **Windows:** `vwriter-windows-x86_64.exe`. No installer, just run it. The exe is not
  code-signed, so on first launch Windows may show *"Windows protected your PC"*:
  click **More info → Run anyway**.
- **Linux:** `vwriter-linux-x86_64`. Make it executable (`chmod +x`) and put it somewhere
  in your `PATH`, e.g. `~/.local/bin/vwriter`. `vwriter.desktop` in this repo adds it
  to your app launcher (edit `Exec=` to the full path if your launcher does not see
  `~/.local/bin`).

## Usage

```sh
vwriter                        # last book (first run: ~/Documents/Vwriter/My Book)
vwriter ~/Documents/MyNovel    # open or create a book in this folder
```

`Space o` opens or creates another book (type its folder path).

Under the side tree there are two buttons:

- **update**: checks GitHub for a newer Vwriter. If there is one, the button turns
  into *install vX.Y.Z*; click it again and Vwriter downloads the new version,
  replaces itself and restarts. Nothing is checked unless you click it.
- **settings**: theme, font, font size, line spacing and text width (see below).

## A book on disk

A book is a plain folder of plain text files, so it works with any editor, git and
backup tool.

```
MyNovel/
  chapters/              each chapter is a folder (folder name = chapter title)
    The Departure/
      Morning.txt        scenes are plain .txt files
  ideas/                 free-form notes, may contain pictures
  worldbuild/
    characters/          a new file starts from a character template (portrait)
    locations/           a new file starts from a location template (banner)
    lore/                add any other folders you like
  book.txt               title, author and date for the PDF
  images/                pictures dropped into the window are copied here
  build/                 LaTeX output
  MyNovel.pdf            the finished PDF (named after the title in book.txt)
  .vwriter/              trash (deleted files), daily word log, LaTeX template
```

The order of chapters and scenes is the order in the side tree (move items with
`J`/`K`), and the PDF follows it. It is stored in hidden `.order` files.

## Writing

- Every Enter starts a new paragraph; paragraphs are shown indented, like in a book.
- `--` turns into a long dialogue dash `—` as you type.
- `*italic*` and `**bold**` become italic and bold in the PDF.
- A line with only `***` is a scene break (ornament) inside a scene. Between the
  scenes of a chapter the ornament is added automatically.
- The first letter of every chapter is a drop cap in the PDF.
- Saving is automatic: under a second after you stop typing, when you switch files,
  when the window loses focus, and on exit. Files are written safely (to a temporary
  file, then swapped in), so a power cut can never leave half a file.

### Copy and paste

- Drag with the mouse to select text, double-click to select a word, `Ctrl+A`
  selects everything.
- `Ctrl+C` copies, `Ctrl+X` cuts, `Ctrl+V` pastes (also over a selection).
- The Vim way works too: `v`/`V` to select, `y` to copy (also to the system
  clipboard), `d` to cut, `p` to paste.

The bottom-right corner shows `words: N`, the number of words written in scenes
today. Click it (or press `Space g`) to set a daily goal; the number turns green when
you reach it.

## Keys

The leader key is `Space`, as in Neovim. Every leader shortcut also has a Ctrl
version, for when Space is not convenient.

| key | Ctrl | action |
|---|---|---|
| `Space e` | `Ctrl+E` | show the side tree / go to it / hide it |
| `Space l` (or `Space l l`) | `Ctrl+P` | build the PDF (in the background) and open it |
| `Space l v` | `Ctrl+Shift+P` | open the last built PDF |
| `Space g` | `Ctrl+G` | set the daily goal |
| `Space w` / `:w` | `Ctrl+S` | save |
| `Space q` / `:q` | `Ctrl+Q` | quit |
| `Space o` | `Ctrl+O` | open another book |
| | `Ctrl+H` / `Ctrl+L` | focus the tree / the text |
| `S` in the tree | `Ctrl+,` | settings |
| `U` in the tree | | update |

When the tree is open but you are typing in the text, `Space e` moves to the tree;
pressing it again hides the tree.

The PDF opens in [zathura](https://pwmt.org/projects/zathura/) if it is installed
(it reloads by itself after each build), otherwise in your default PDF viewer.

### Vim in the editor

- Modes: Normal, Insert (`i a I A o O`), Visual (`v`, `V`), command line `:` and
  search `/` `?` (smartcase, wraps around).
- Motions: `h j k l` (`j`/`k` move by screen rows, like `gj`/`gk`), `w b e W B E`,
  `0 ^ $`, `gg G 5G`, `{ }` (paragraph), `f t F T ; ,`, `n N`, `Ctrl+d Ctrl+u`.
- Editing: `d c y` + a motion or text object (`iw aw is as ip ap`), `dd cc yy`,
  `x X D C s S r J ~ p P`, counts (`3dd`, `d2w`), `u`, `Ctrl+r`, `.` repeats.
- `is`/`as` is a sentence: `das` deletes the whole sentence.
- Insert mode: `Ctrl+w` deletes a word, `Ctrl+u` to the start of the line,
  `Esc`/`Ctrl+[` leaves.
- `:wq`, `:q`, `:42` (go to paragraph 42), `:goal 1000`.
- Yanking (`y`) also copies to the system clipboard; `Ctrl+V` pastes.

### Side tree (nvim-tree style)

| key | action |
|---|---|
| `j k` | down / up |
| `Enter o l` | open a file / expand or collapse a folder |
| `h` | collapse folder / go to parent |
| `a` | add (on `chapters` = new chapter, on a chapter = new scene, `name/` = folder) |
| `d` | delete (asks y/n; goes to `.vwriter/trash`, nothing is lost) |
| `r` | rename |
| `x c p` | cut / copy / paste (e.g. move a scene to another chapter) |
| `J K` | move down / up: this is the order in the PDF |
| `y` | copy the name |
| `gg G R` | first / last / refresh |
| `q`, `Space e` | close the tree |
| `Esc` | back to the text, the tree stays open |

## Pictures

Drop a picture (png, jpg, webp) onto the window: it is copied to `images/` and
inserted as `![](images/picture.png)`. In a character file it becomes the portrait
(`![portrait]()`), in a location file the banner (`![banner]()`). With the cursor on
a picture line you see and edit its text; otherwise you see the picture.

## PDF / LaTeX

Nothing to install. If your computer already has LaTeX (TeX Live, MiKTeX), Vwriter
uses it: pdflatex first, then lualatex, then xelatex. If it has none, Vwriter uses
its own LaTeX, [Tectonic](https://tectonic-typesetting.github.io): on the first PDF it
downloads Tectonic once (about 15 MB) and the LaTeX packages the book needs. This
first build needs internet and takes a few minutes; after that it works offline.
Tectonic is kept in the Vwriter settings folder.

If you prefer a full LaTeX on Arch Linux: `texlive-basic texlive-latexextra
texlive-pictures texlive-fontsextra` (plus `texlive-binextra` for latexmk).

The PDF design lives in `<book>/.vwriter/template.tex`, created on the first build.
Change it freely: Vwriter only fills in the title, author, date and text at the
marked placeholders.

## Settings

Click **settings** under the tree (or press `S` in the tree, or `Ctrl+,`). Move with
`j`/`k`, change with `h`/`l` (or click the arrows), `r` resets a row to its default,
`Esc` closes. Every change shows at once and is saved.

- **Theme:** Dark (default), Wood (dark brown), Forest (dark green), Paper (soft
  warm white with dark text, easy on the eyes).
- **Font:** eight built-in fonts, all with Latin, Serbian and Russian Cyrillic:
  EB Garamond (default), Literata, PT Serif, Old Standard, Spectral, Lora, PT Sans,
  IBM Plex Mono. Only the chosen font is loaded, so they cost no speed or memory.
- **Font size** (default 21), **line spacing** (default 1.55), **text width**
  (default 680).

Everything is stored in `~/.config/vwriter/config.txt` (Windows:
`%APPDATA%\vwriter\config.txt`), which also holds the daily `goal` and `font`: a path
to your own .ttf/.otf font, used instead of the built-in ones.

`Ctrl +` / `Ctrl -` zoom everything.

## Building from source

```sh
cargo build --release            # Linux: target/release/vwriter
cargo test                       # tests (the real PDF test needs pdflatex)
./build-windows.sh               # Windows .exe from Linux (needs rustup + cargo-xwin)
```

GitHub Actions (`.github/workflows/build.yml`) builds and tests Linux and Windows on
every `v*` tag and attaches both executables to a release. It can also be started by
hand: Actions → build → Run workflow.

## License

MIT. The bundled fonts are under the SIL Open Font License
(`assets/fonts/OFL.txt`, copyright notices in `assets/fonts/COPYRIGHTS.txt`).
