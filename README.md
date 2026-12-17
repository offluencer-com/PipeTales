# PipeTales

<img src="assets/icon.png" width="96" align="right" alt="PipeTales icon: a pipe on dark brown">

A minimal, fast app for writing novels, with Vim keys. Runs on Linux and Windows.

One window, no menus: just your text, with the line you are writing always kept in
the middle of the screen (typewriter scrolling). When you are done, `Space l` turns
the book into a beautifully typeset PDF through LaTeX: drop caps, ornamental scene
breaks, EB Garamond. LaTeX is built in, so there is nothing else to install.

Written in Rust ([egui](https://github.com/emilk/egui), OpenGL). It ships as a single
~10 MB executable, uses 0% CPU while you are not typing, and the app itself takes
about 18 MB of memory (plus the graphics driver's shared libraries).

## Download

Grab the latest build from [Releases](https://github.com/offluencer-com/PipeTales/releases):

- **Windows:** `pipetales-windows-x86_64.exe`. No installer, just run it. The exe is not
  code-signed, so on first launch Windows may show *"Windows protected your PC"*:
  click **More info → Run anyway**.
- **Linux:** `pipetales-linux-x86_64`. Make it executable (`chmod +x`) and put it somewhere
  in your `PATH`, e.g. `~/.local/bin/pipetales`. `pipetales.desktop` in this repo adds it
  to your app launcher (edit `Exec=` to the full path if your launcher does not see
  `~/.local/bin`); copy `assets/icon.png` to
  `~/.local/share/icons/hicolor/256x256/apps/pipetales.png` for its icon.

**Coming from Vwriter?** PipeTales is the same app with its final name. Vwriter 0.4
and later find it with their **update** button (the releases still carry the old
file names for them). Your settings are copied once from the `vwriter` settings
folder, and your books need no change: the hidden `.vwriter` folder inside a book
keeps its name.

## Usage

```sh
pipetales                        # last book (first run: ~/Documents/PipeTales/My Book)
pipetales ~/Documents/MyNovel    # open or create a book in this folder
```

`Space o` (or the book menu › Open another book) opens the system's folder window:
choose the book's folder, or an empty folder for a new book. A folder that is neither
is refused, so a wrong click never fills it with book folders.

**Finding things.** Three ways, all showing the same names and shortcuts:

- **Command palette:** `Space Space` or `Ctrl+K`, then type what you want ("pdf",
  "backup", "zip", "theme"…) and press `Enter`. Every command is there, with its
  shortcut next to it.
- **Space reminder:** press `Space` and wait half a second: a small panel shows the
  keys that can follow and what they do.
- **Book menu:** click the book's title (**Metanoja ▾**) at the top of the tree:
  open another book, show the book folder, export or import the project, PDF,
  history, backup, settings, keyboard shortcuts, updates.

Under the side tree there are two buttons:

- **update**: checks GitHub for a newer PipeTales. If there is one, the button turns
  into *install vX.Y.Z*; click it again and PipeTales downloads the new version,
  replaces itself and restarts. Nothing is checked unless you click it.
- **settings**: the Settings page (see below).

## A book on disk

A book is a plain folder of plain text files, so it works with any editor, git and
backup tool.

```
MyNovel/
  chapters/              each chapter is a folder (folder name = chapter title)
    The Departure/
      Morning.txt        scenes are plain .txt files
  dedication.txt         the dedication page of the PDF (leave empty for none)
  book.txt               title, author and date for the PDF
  ideas/                 free-form notes, may contain pictures
  worldbuild/
    characters/          a new file starts from a character template (portrait)
    locations/           a new file starts from a location template (banner)
    houses/              noble houses / factions (banner, colour, sigil, motto)
    lore/                add any other folders you like
    map/                 the world map and one file per region or city
  images/                pictures dropped into the window are copied here
  build/                 LaTeX output
  MyNovel.pdf            the finished PDF (named after the title in book.txt)
  .vwriter/              trash (deleted files), history (older versions), daily word
                         logs, LaTeX template, format.txt (the version of this layout)
```

The order of chapters and scenes is the order in the side tree (move items with
`J`/`K`), and the PDF follows it. It is stored in hidden `.order` files.

## Writing

- Every Enter starts a new paragraph; paragraphs are shown indented, like in a book.
- **Alignment** (Settings › Page): Left, Center, or Justify, where both edges are
  straight, like a printed book (short lines and the last line of a paragraph are
  never stretched). The dedication is always centred.
- A scene shows where it stands in the book: the first scene of a chapter has the
  chapter's title above it, every other scene the scene-break ornament. (Only shown,
  never written into the file.)
- `--` turns into a long dialogue dash `—` as you type.
- `*italic*` and `**bold**` become italic and bold in the PDF. In the editor
  they are already shown slanted and bold; the stars are hidden except on the
  paragraph you are in.
- **Ctrl+B** bold, **Ctrl+I** italic: on the selection, on the word under the
  cursor (Vim Normal mode), or on and off while typing. Pressed again, they take
  it away.
- A line with only `***` is a scene break (ornament) inside a scene. Between the
  scenes of a chapter the ornament is added automatically.
- The first letter of every chapter is a drop cap in the PDF.
- Saving is automatic: under a second after you stop typing, when you switch files,
  when the window loses focus, and on exit. Files are written safely (to a temporary
  file, then swapped in), so a power cut can never leave half a file.

### Focus

- While you keep typing, after 15 seconds the tree and the word counter slowly fade
  away; the text itself never moves. Move the mouse or press `Esc` (in Vim's Normal
  mode) and everything comes back.
- `F11` (or `Space z`) is full screen; pressed again, it goes back.
- Opening the tree never moves the text: the text stays in the middle of the
  window and the tree lies over the page at the left. As soon as you type in
  the text, the tree steps back (whether you closed it or not) and the page is
  all yours; move the mouse or press `Esc` and it is there again.
- Beside the word counter sits a small **pipe**. It is grey while you write and
  turns gold when you reach your daily goal, with a little smoke for a moment.

### Notes of a scene

`Ctrl+N` (or `Space n`) opens the **notes** of the scene: a small card that floats
over the page, at the top right; pressed again, it closes them. Take the card by
its title to put it anywhere. Like the tree, it steps back when you type in the
text, unless it is pinned.

- Above: free notes, anything about the scene (ideas, questions, what to check).
- Below: a **to do** list. *Add a task*, type it, `Enter` (the next one is ready at
  once; an empty `Enter` stops). Click the box to mark it done, click the text to
  change it, the × to delete it.
- The **pin** keeps the notes with their scene: they open by themselves with it
  and stay on the page while you write.
- Keys: `Tab` between the notes and the list; in the list `j`/`k` move, `x` or
  `Space` marks done, `a` adds, `Enter` changes, `d` deletes (`u` brings it back),
  `J`/`K` move a task; `Esc` goes back to the text.
- They are kept in a hidden file beside the scene (`Jutro.txt` →
  `.Jutro.notes.txt`, plain text with `[ ]` and `[x]` lines). It follows the scene
  when you rename, move or delete it, and it is never printed or counted.
- The plot page shows the tasks of each scene (`1/3`).

### Find and replace

- `Ctrl+F` (or `/` in Vim) finds in the open text, `Enter` goes to the next place.
- `Space /` or `Ctrl+Shift+F` opens the **Find and replace** page; `Space r` or
  `Ctrl+Shift+R` opens it in the *Replace with* field. Selected words become what is
  looked for.
- Choose **This file** or **Whole book** (scenes, worldbuilding, ideas), and
  **Match case** and **Whole word** (so "pas" does not find "pasti"). Serbian and
  Russian letters work both ways (š finds Š).
- Every place is listed under its file, with the words around it. `↑ ↓` choose,
  `Enter` (or a click) opens the place in the text.
- `Tab` goes to *Replace with*: there `Enter` (or **Replace**) changes the chosen
  place, `Ctrl+Enter` (or **Replace all**) changes every place, in every file.
  **Undo** brings all the files back at once; the old text is also kept in each
  file's history.

### Copy and paste

- Drag with the mouse to select text, double-click to select a word, `Ctrl+A`
  selects everything. While you drag, the text holds still; move past the top or
  bottom edge and it runs on, slowly near the edge and faster further away. Let
  go and the line glides back to the middle.
- `Ctrl+C` copies, `Ctrl+X` cuts, `Ctrl+V` pastes (also over a selection).
- Text copied in other programs (a browser, Word, a PDF) pastes as clean
  paragraphs: Windows line ends, tabs and invisible characters are tidied, and
  paragraphs separated by empty lines become one paragraph each.
- The Vim way works too: `v`/`V` to select, `y` to copy (also to the system
  clipboard), `d` to cut, `p` to paste (what you copied in another program, too).

The bottom-right corner shows `words: N`, the number of words written in scenes
today. Click it (or press `Space g`) to set a daily goal; the number turns green when
you reach it.

## History and backup

Your text is protected in two ways, without you doing anything.

**History.** PipeTales keeps earlier versions of every file: when you stop writing
for 2 minutes, when you open another file and when you close the app. `Space h`
shows the history of the open file: every version with its time and word count on
the left, its text on the right. `j`/`k` choose a version, `Enter` (or the
**restore this version** button) puts it back, `Esc` goes back to writing. Restoring
never loses anything: the text you had stays in the history, and `u` undoes the
restore.

The same text is stored only once, so the history stays small (a whole novel with
thousands of versions takes a few MB). Old versions are thinned out: every version
of the last 2 days, then one per day for 30 days, then one per week, kept forever.
The history lives in the book (`.vwriter/history`), so it travels with the book.

**Backup.** Choose a backup folder once (press `Space b`, or Settings › Backup &
Sync › **Choose…**: your system's folder window opens): a USB disk, or the folder of Proton Drive, Dropbox or Google Drive, so the
backup also goes to the cloud. From then on, every time a file is saved it is copied
there at once, in the background, so typing never waits. The whole book is checked
again when you close PipeTales, and whenever you press `Space b` or click the small
sign left of the word counter. Only changed files are copied. If the backup folder
cannot be reached (the USB disk is out), you are told once, your text is still
saved, and the backup tries again with the next save. Nothing in the backup is ever deleted: a
file you removed from the book moves to `.vwriter/removed` inside the backup.

The sign left of the word counter shows the backup: ✓ done, ○ no backup folder yet,
a dot while it runs, ! when the last backup failed. Point at it to see when the last
backup was made.

## Export and import

Book menu › **Export project (.zip)…** packs the whole book into one .zip file, to
send it to someone or to move it to another computer. Left out: the `build` folder
and the book's PDF (both are made again by `Space l`) and the history of versions
(that is what the backup is for).

Book menu › **Import project (.zip)…** unpacks such a zip next to the open book and
opens it. It never overwrites anything: if a book with that name is already there,
the new one is called "Metanoja (2)". A zip with file names that would leave its
folder (`../`) is refused, and so is a zip without a book in it.

## Keys

The leader key is `Space`, as in Neovim. Every leader shortcut also has a Ctrl
version, for when Space is not convenient. These are the defaults: every one of them
can be changed in Settings › Keys.

| key | Ctrl | action |
|---|---|---|
| `Space e` | `Ctrl+E` | show the side tree / go to it / hide it |
| `Space l` (or `Space l l`) | `Ctrl+P` | build the PDF (in the background) and open it |
| `Space l v` | `Ctrl+Shift+P` | open the last built PDF |
| `Space g` | `Ctrl+G` | set the daily goal |
| `Space w` / `:w` | `Ctrl+S` | save |
| `Space q` / `:q` | `Ctrl+Q` | quit |
| `Space o` | `Ctrl+O` | open another book |
| `Space p` | `Ctrl+Shift+B` | plot page |
| `Space m` | `Ctrl+Shift+M` | map |
| `Space h` | `Ctrl+Shift+H` | history of the open file (older versions) |
| `Space b` | `Ctrl+Shift+S` | back up the book now |
| | `Ctrl+H` / `Ctrl+L` | focus the tree / the text |
| `Space s`, `S` in the tree | `Ctrl+,` | settings |
| `Space Space` | `Ctrl+K` | command palette: find any command |
| `Space /` | `Ctrl+Shift+F` | find in the book |
| `Space r` | `Ctrl+Shift+R` | find and replace |
| `Space z` | `F11` | full screen |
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

### Standard typing (no Vim)

Settings › Keys › **Typing: Standard** makes the text work like Word or Typora:

- you type at once, there are no modes, and Space is a space;
- arrows move, `Shift`+arrows select, `Ctrl`+arrows jump a word, `Home`/`End`;
- typing over a selection replaces it; `Backspace`/`Delete` remove it;
- `Ctrl+Z` undo (word by word), `Ctrl+Y` or `Ctrl+Shift+Z` redo, `Ctrl+F` find
  (then `Enter` finds the next one), `Ctrl+A` select all, `Ctrl+C`/`X`/`V`;
- the app's shortcuts are the Ctrl ones (`Ctrl+E` tree, `Ctrl+P` PDF, `Ctrl+K`
  palette…), shown first everywhere. Space shortcuts still work outside the text.

Every shortcut can still be changed in Settings › Keys, in both ways of typing.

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

### The tree with the mouse

- **Right-click** a scene, a chapter or the empty space for a menu: New scene, New
  chapter, Rename, Move up, Move down, History, Show in folder, Change icon…, Delete.
  Each shows its key.
- **Change icon…** (on a folder) gives it an icon of its own: a castle, a sword, a
  ship, a crown, a tree… (type to find one; the mouse wheel scrolls through them all). A folder you make (a name ending with
  `/`) is offered one at once; *Skip* leaves it plain, *Usual icon* takes it back.
  The choice is a hidden `.icon` file in the folder, so it moves with the folder
  and goes with the book everywhere.
- **Rename** happens right on the row; **New scene/chapter** gets its own row under
  the one you clicked; **Delete** asks on the row itself, with **Delete** and
  **Cancel** buttons (or `y` / `n`).
- **Drag** a scene or a chapter to move it: a line shows where it will land. Drop a
  scene on a chapter's name to put it first in that chapter. Chapters move only among
  chapters, and a scene only into a chapter; `Esc` while dragging cancels. The PDF
  follows the new order, and the history follows a moved scene.

## The side tree

At the top: the book's title, the author and the words in the whole book, and two
buttons, **Plot** and **Map**, for the book's two pages. Below it the manuscript (chapters, dedication, book), then a line and **worldcraft**:
ideas and the world of the book. The main folders have small icons.

## Character, location, house and region pages

Files in `characters/`, `locations/`, `houses/` and `map/` are shown as pages, not
as plain text (the text is still plain and you edit it the same way):

- a character has a round portrait with the name and the basic facts next to it;
  the `Role:` (Protagonist, Villain, …) is shown as a coloured label;
- locations, houses and regions have a wide banner with the name written over it,
  and the facts (`Key: value` lines) in a panel with two columns;
- a house has a `Color:` (a name like `orange`, or `#b03a2e`) that is drawn as a
  stripe under the banner;
- `## Headings` become section titles with a line;
- at the bottom, **Appears in** / **Scenes set here** lists every scene that
  mentions the name. Click one to open it.

## Plot page

`Space p` opens the plot page. It has two views, **Grid** and **Timeline**
(switch at the top, or with `Tab`).

### Grid

The whole book as one table. Every scene is a row
(in book order, under its chapter), and every **plot line** is a column: the main
story, a mystery, a romance, a character's arc. Its idea comes from how novelists
plan on paper: J. K. Rowling's hand-drawn grid for *Order of the Phoenix*, Joseph
Heller's chart for *Catch-22*, Tolkien's tables of who is where on which day.

- **`+ plot line`** (or `n`) adds a plot line: a name and a colour.
- **Click a cell** to put that scene in that plot line. Click it again (or
  double-click) to write one short line: what happens to this plot line here.
- A scene can be in as many plot lines as it needs.
- **Right-click** anything for its menu: a cell (role, write, take out), a scene
  (point of view, status, summary), a plot line's name (rename, colour, main
  idea, move, delete).
- **Roles** mark the promises a book makes: a *setup* (a gun on the wall), a
  *clue*, a *red herring* and a *payoff*. They show as small tags in the cell.
- Double-click a plot line's name (or choose *Show only this plot line*) to see
  **only that plot line**, from start to end, as a list of its lines: read it
  like a short story.
- **Filter** (the magnifier at the top, or `/`): type a few words and only the
  scenes that have them stay, by name, point of view, status, summary, time or
  what their plot lines say ("Mira payoff", "draft"). The × or `Esc` shows all.
- **Chapters fold**: click a chapter (or `c`) to fold it into one row, which
  still shows how many of its scenes each plot line has; *fold all* (or `C`)
  folds every chapter. The chapter of the scene you are writing stays open.

The page also notices, quietly, at the top right:

- a plot line that has rested for many scenes (a dashed mark in its column
  shows the gap);
- setups that have no payoff after them;
- scenes in no plot line.

Click a note to jump to the place.

| Key | |
|-----|-|
| `h j k l`, arrows | move between cells |
| `Enter` | on a cell: write its line; on a scene: open it |
| `a` / `x` | put the scene in the plot line / take it out |
| `r` | role: setup → clue → red herring → payoff → none |
| `m` | the menu of the cell |
| `f` | only this plot line (`Esc` back) |
| `n` / `R` | new plot line / rename it |
| `H` / `L` | move the plot line left / right |
| `s` / `S`, `p`, `e` | status, point of view, summary of the scene |
| `o` | open the scene |
| `J` / `K` | move the scene down / up (the order of the book changes too) |
| `c` / `C` | fold the chapter / all chapters (again: open) |
| `/` | filter: only the scenes with these words (`Esc` shows all again) |
| `Tab` | grid ↔ timeline |
| `u`, `Ctrl+Z` | undo |
| `Esc`, `q`, `Space p` | close |

### Timeline

When things happen in the story, left to right. Each plot line is a lane, and
each moment is one column: scenes in the same column happen at the same time.

- **Write when a scene happens** (`Enter`, or double-click its card): in your own
  words and any calendar — "Day 3", "Year 412 of the Second Age", "300 years
  before". Nothing asks for a date. Type the same words as another moment and
  the scene joins it.
- **Drag a card** to another moment (the same time) or between two moments (a
  new one); at *← earlier* and *later →* the story's time grows into the past
  or the future. `H` / `L` do the same from the keyboard.
- **Branches draw themselves.** The "now" line is the longest run of scenes
  that come in the same order in the book and in the story. A scene read in
  one place but happening long before grows an arc from where it is read into
  the past: a *flashback*, or *before the story* when it comes before
  everything. One happening later is a *flash-forward*.
- A scene with no time yet gets a **guessed place** from the book order and is
  drawn hollow, so a guess never looks like a choice. `x` sends a scene back
  to its guess.
- **Landmarks** (`m`, or right-click › *Add a landmark here*) are moments every
  plot line shares — a full moon, a battle, a feast — drawn as a line across
  all lanes.
- **Reading path** (top right, or `r`) draws a line through the scenes in the
  order the reader meets them, and numbers the cards.
- A scene in several plot lines sits in the lane of the first one, with a dot
  in the others.

| Key | |
|-----|-|
| `h` / `l` | earlier / later card in the lane |
| `j` / `k` | the lane below / above |
| `H` / `L` | move the scene earlier / later |
| `Enter`, `e` | write when it happens |
| `x` | back to a guessed place |
| `m` | a landmark at this moment |
| `r` | reading path on / off |
| `o` | open the scene |

### Where it is kept

Nothing is ever written into your text. The plot lines of the book are in
`plots.txt`, and the notes of each scene sit in a small hidden file beside it
(`Polazak.txt` → `.Polazak.plot.txt`). It follows the scene when you rename,
move, copy or delete it in the tree, and it is not counted as words or printed.

```
pov: Vladis
status: draft
summary: Vladis leaves home and sees snow for the first time.
when: Day 1, dawn
at: 1
plot: Exile | setup | the letter with no name
plot: Mira | Mira watches him go
```

`at:` is the scene's place on the timeline; it only sets the order, and
dragging writes it. The landmarks are in `timeline.txt`
(`mark: Full moon | at: 12`).

Books from older versions kept these notes as `%%` lines at the top of a scene.
They are moved into the hidden file the first time the book is opened.

## Map

`Space m` (or `Enter` on the `map` folder in the tree) opens the map page: the
world map as one big picture, and under it a card for every region or city.

- Drop a picture on the world map to set it; `Enter` on the map opens it in the
  system picture viewer, for zooming.
- `a` adds a region; a card opens the region's page (banner, ruler, capital,
  climate, …). Drop a picture on a selected card to make it the region's banner.
- `h j k l` move, `Esc`, `q` or `Space m` close.

## Dedication

Write the dedication in `dedication.txt` (in the tree, under the chapters). It is
printed alone on a page after the title page, centred and in italics. An empty
file means no dedication page.

## Pictures

Drop a picture (png, jpg, webp) onto the window: it is copied to `images/` and
inserted as `![](images/picture.png)`. In a character file it becomes the portrait
(`![portrait]()`), in a location file the banner (`![banner]()`). With the cursor on
a picture line you see and edit its text; otherwise you see the picture.

## PDF / LaTeX

Nothing to install. If your computer already has LaTeX (TeX Live, MiKTeX), PipeTales
uses it: pdflatex first, then lualatex, then xelatex. If it has none, PipeTales uses
its own LaTeX, [Tectonic](https://tectonic-typesetting.github.io): on the first PDF it
downloads Tectonic once (about 15 MB) and the LaTeX packages the book needs. This
first build needs internet and takes a few minutes; after that it works offline.
Tectonic is kept in the PipeTales settings folder.

If you prefer a full LaTeX on Arch Linux: `texlive-basic texlive-latexextra
texlive-pictures texlive-fontsextra` (plus `texlive-binextra` for latexmk).

The PDF design lives in `<book>/.vwriter/template.tex`, created on the first build.
Change it freely: PipeTales only fills in the title, author, date and text at the
marked placeholders.

## Settings

Click **settings** under the tree (or press `Space s`, `S` in the tree, or `Ctrl+,`).
Settings is a page with four parts, chosen by clicking their names or with `Tab`
(or `1`…`4`). Everything works with the mouse; with keys, `j`/`k` choose a row,
`h`/`l` change it, `Enter` opens or presses it, `r` puts it back to its default and
`Esc` (or the ← arrow) goes back to your text. Every change shows at once and is
saved. Space shortcuts (`Space e`, `Space s`…) work here as everywhere.

**Page**, how your text looks, with a preview of your own text. Click a value (or
press `Enter`) to see the list of all choices; `h`/`l` or the arrows still go one
step at a time.

- **Theme:** Dark (default), Wood (dark brown), Forest (dark green), Paper (soft
  warm white with dark text, easy on the eyes).
- **Font:** eight built-in fonts, all with Latin, Serbian and Russian Cyrillic:
  EB Garamond (default), Literata, PT Serif, Old Standard, Spectral, Lora, PT Sans,
  IBM Plex Mono. Only the chosen font is loaded, so they cost no speed or memory.
- **Font size** (default 21), **line spacing** (default 1.55), **text width**
  (default 680), **alignment** (Left, Center, Justify).
- **Interface size** (90%–200%): everything bigger or smaller, also with
  `Ctrl+=` / `Ctrl+-`, and `Ctrl+0` for 100%. It is kept for each computer, since a
  laptop and a big screen want different sizes.
- **Your own themes:** open the theme list and choose **+ New theme…**. A theme is
  four colours: *background*, *tree* (the side panel), *text* and *accent* (titles,
  cursor). Pick each one on the colour wheel, with the *Hue*, *Saturation* and
  *Brightness* sliders, or type it (`#1d1d20`). The whole app shows the theme while
  you make it. Give it a name and **Save theme**. Your themes are in the same list,
  with **edit** and **delete**. They are kept in `themes.txt` next to the settings
  file (copy it to use them on another computer).

**Compile:** **Build the PDF** and **Open the PDF**. The settings of the PDF (page
size, fonts, chapter start, page numbers) will come here.

**Backup & Sync:**

- **Backup folder:** where the book is backed up (see *History and backup*).
  **Choose…** opens your system's folder window; click the field to type the path
  instead; `x` turns the backup off.
- **Back up now**, and when the last backup was made.
- **Device name:** this computer's name (the host name at first), typed right in its
  field. It shows in the history when you write the same book on more than one
  computer.

**Keys:** first **Typing: Vim / Standard** (see *Standard typing*), then every
command with its shortcuts. `Enter` (or a click) on a command, then
press the new shortcut: `Space` and one to three letters followed by `Enter`, or
`Ctrl` (+ `Shift`) with a key. If another command had that shortcut, it gives it up
(the message says which). `r` gives a command its default shortcuts back, `x`
removes them. Keys used for writing (`Ctrl+C`, `Ctrl+V`, `Ctrl+Z`…) cannot be taken.
Your shortcuts are kept in `keys.txt` next to the settings file.

Everything is stored in `~/.config/pipetales/config.txt` (Windows:
`%APPDATA%\pipetales\config.txt`), which also holds the daily `goal` and `font`: a path
to your own .ttf/.otf font, used instead of the built-in ones.

`Ctrl +` / `Ctrl -` zoom everything.

## Building from source

```sh
cargo build --release            # Linux: target/release/pipetales
cargo test                       # tests (the real PDF test needs pdflatex)
./build-windows.sh               # Windows .exe from Linux (needs rustup + cargo-xwin)
```

GitHub Actions (`.github/workflows/build.yml`) builds and tests Linux and Windows on
every `v*` tag and attaches both executables to a release. It can also be started by
hand: Actions → build → Run workflow.

## License

MIT. The pipe in the icon (and beside the word counter, `assets/fonts/Pipe.ttf`) is
*smoking-pipe* from [Material Design Icons](https://pictogrammers.com/library/mdi/)
(Apache License 2.0); the name under it is set in MedievalSharp (SIL Open Font License).
The small icons are from [Lucide](https://lucide.dev) (ISC licence,
`assets/fonts/LUCIDE-LICENSE.txt`); `tools/icons.py` and `tools/pipe_font.py` make
their fonts.
The bundled fonts are under the SIL Open Font License
(`assets/fonts/OFL.txt`, copyright notices in `assets/fonts/COPYRIGHTS.txt`).
