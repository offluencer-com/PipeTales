# Vwriter

Minimalna, brza aplikacija za pisanje romana, sa Vim tasterima. Radi na Linuxu i
Windowsu. Jedan prozor bez menija: samo tekst, a red koji pišeš je uvijek na
sredini ekrana (typewriter scrolling). Na kraju, `Space l` napravi lijep PDF
preko LaTeX-a (izgled iz Metanoja setupa: drop cap, ornamenti, Libron/EB Garamond).

Napisana u Rustu ([egui](https://github.com/emilk/egui), OpenGL): jedan izvršni
fajl od ~7 MB. Kad ne kucaš, troši 0% procesora, a sama aplikacija zauzima
oko 20 MB memorije (plus dijeljene biblioteke grafičkog drajvera).

## Pokretanje

```sh
vwriter                       # posljednja knjiga (prvi put: ~/Documents/Vwriter/Nova knjiga)
vwriter ~/Documents/Writing/MojaKnjiga
```

`Space o` otvara ili pravi drugu knjigu (upišeš folder).

## Knjiga na disku

```
MojaKnjiga/
  chapters/              svako poglavlje je folder (ime foldera = naslov poglavlja)
    Polazak/
      Jutro.txt          scene su obični .txt fajlovi
  ideas/                 slobodne bilješke, mogu imati slike
  worldbuild/
    characters/          novi fajl dobija šablon lika (portret)
    locations/           novi fajl dobija šablon lokacije (baner)
    lore/
  book.txt               naslov, autor, datum za PDF
  images/                slike koje prevučeš u prozor kopiraju se ovdje
  build/                 LaTeX izlaz
  MojaKnjiga.pdf         gotov PDF (naziv iz book.txt)
  .vwriter/              smeće (obrisani fajlovi), dnevni log riječi, LaTeX šablon
```

Redoslijed poglavlja i scena je redoslijed u tree-u (`J`/`K` pomjeraju), i PDF ga
prati. Čuva se u skrivenim `.order` fajlovima.

## Pisanje

- Svaki Enter je novi pasus; pasusi se prikazuju uvučeni, kao u knjizi.
- `--` se dok kucaš pretvara u dugu crtu `—` za dijalog.
- `*kurziv*` i `**masno**` postaju kurziv/masno u PDF-u.
- Red sa samo `***` je prelom scene (ornament) unutar jedne scene; između
  scena u poglavlju ornament ide automatski.
- Prvo slovo poglavlja u PDF-u je veliko (drop cap).
- Snimanje je automatsko (manje od sekunde poslije kucanja, pri promjeni fajla,
  kad prozor izgubi fokus i pri zatvaranju). Snima se sigurno: prvo u privremeni
  fajl pa zamjena, pa nestanak struje ne može da ostavi pola fajla.

Dole desno je `words: N`, broj riječi napisanih danas u scenama. Klik na njega
(ili `Space g`) i upišeš dnevni cilj; kad ga dostigneš, broj postane zelen.

## Tasteri

Leader je `Space`, kao u tvom Neovimu. Svaka prečica ima i Ctrl verziju.

| taster | Ctrl | radnja |
|---|---|---|
| `Space e` | `Ctrl+E` | otvori / zatvori tree |
| `Space l` (ili `Space l l`) | `Ctrl+P` | napravi PDF (u pozadini) i otvori ga |
| `Space l v` | `Ctrl+Shift+P` | otvori posljednji PDF |
| `Space g` | `Ctrl+G` | dnevni cilj |
| `Space w` / `:w` | `Ctrl+S` | snimi |
| `Space q` / `:q` | `Ctrl+Q` | izađi |
| `Space o` | `Ctrl+O` | otvori drugu knjigu |
| | `Ctrl+H` / `Ctrl+L` | fokus na tree / na tekst |

PDF se otvara u zathuri ako je instalirana (sama se osvježava poslije svakog
compile-a), inače u podrazumijevanom programu.

### Vim u tekstu

- Modovi: Normal, Insert (`i a I A o O`), Visual (`v`, `V`), komande `:` i pretraga `/` `?`.
- Kretanje: `h j k l` (j/k idu po redovima na ekranu, kao `gj`/`gk`), `w b e W B E`,
  `0 ^ $`, `gg G 5G`, `{ }` (pasus), `f t F T ; ,`, `n N`, `Ctrl+d Ctrl+u`.
- Izmjene: `d c y` + kretanje ili objekat (`iw aw is as ip ap`), `dd cc yy`,
  `x X D C s S r J ~ p P`, brojevi (`3dd`, `d2w`), `u`, `Ctrl+r`, `.` ponavlja.
- `is`/`as` je rečenica: `das` briše cijelu rečenicu.
- Insert: `Ctrl+w` briše riječ, `Ctrl+u` do početka reda, `Esc`/`Ctrl+[` izlaz.
- `:wq`, `:q`, `:42` (idi na pasus 42), `:goal 1000`.
- Kopiranje (`y`) ide i u sistemski clipboard; `Ctrl+V` lijepi.

### Tree (kao nvim-tree)

| taster | radnja |
|---|---|
| `j k` | dole / gore |
| `Enter o l` | otvori fajl / otvori-zatvori folder |
| `h` | zatvori folder / idi na roditelja |
| `a` | dodaj (na `chapters` = novo poglavlje, na poglavlju = nova scena, `ime/` = folder) |
| `d` | obriši (pita y/n; ide u `.vwriter/trash`, ništa se ne gubi) |
| `r` | preimenuj |
| `x c p` | isijeci / kopiraj / zalijepi (npr. scena u drugo poglavlje) |
| `J K` | pomjeri dole / gore: to je redoslijed u PDF-u |
| `y` | kopiraj ime |
| `gg G R` | prvi / posljednji / osvježi |
| `q`, `Space e` | zatvori tree |
| `Esc` | nazad na tekst, tree ostaje otvoren |

## Slike

Prevuci sliku (png, jpg, webp) u prozor: kopira se u `images/` i ubaci u tekst kao
`![](images/slika.png)`. U fajlu lika slika ide u portret (`![portrait]()`),
u lokaciji u baner (`![banner]()`). Kad je kursor na redu sa slikom, vidiš i
mijenjaš njen tekst; inače vidiš sliku.

## PDF / LaTeX

Treba LaTeX: na Arch-u `texlive-basic texlive-latexextra texlive-pictures texlive-fontsextra` (+ `texlive-binextra` za latexmk)
(pdflatex, pgfornament, lettrine, ebgaramond), na Windowsu
[MiKTeX](https://miktex.org) (sam instalira pakete koji fale). Koristi se
pdflatex, kao u Metanoja setupu; ako ga nema, lualatex pa xelatex.

Izgled PDF-a je u `<knjiga>/.vwriter/template.tex` (pravi se pri prvom
compile-u). Mijenjaj ga slobodno; Vwriter samo popuni naslov, autora, datum i
tekst na označenim mjestima.

## Podešavanja

`~/.config/vwriter/config.txt` (Windows: `%APPDATA%\vwriter\config.txt`):
`font_size`, `width` (širina kolone teksta), `font` (putanja do .ttf/.otf;
prazno = ugrađeni EB Garamond), `goal`. `Ctrl +` / `Ctrl -` mijenjaju veličinu svega.

## Build

```sh
cargo build --release            # Linux: target/release/vwriter
cargo test                       # testovi (pravi PDF test treba pdflatex)
./build-windows.sh               # Windows .exe sa Linuxa (treba rustup + cargo-xwin)
```

Windows `.exe` pravi i GitHub Actions (`.github/workflows/build.yml`) na svaki tag
`v*` ili ručno (Actions → build → Run workflow).

## Licenca

MIT. Ugrađeni font EB Garamond je pod SIL Open Font License (`assets/fonts/OFL.txt`).
