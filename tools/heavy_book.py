#!/usr/bin/env python3
"""Makes a huge fake book, the size of a long fantasy series, for the heavy test.

    python3 tools/heavy_book.py /path/to/HeavyBook

Always the same book (fixed seed): about 70 chapters, 700 scenes and 1.5
million words (one scene of 40 000 words), hundreds of characters,
locations, houses and regions with placeholder pictures (made with
ImageMagick: `magick`), lore, ideas and a big world map. The text is
invented, with dialogue, *italic*, **bold**, scene breaks and the plot
board's %% lines, and it mentions the characters, so "Appears in" has work.
"""

import os
import random
import subprocess
import sys

R = random.Random(2026)

SYL = ["ra", "ve", "lo", "mi", "dan", "gor", "ša", "ni", "ko", "va", "bre", "zor", "li", "tar",
       "ju", "še", "ri", "mol", "da", "vin", "ka", "do", "sla", "ve", "ne", "ro", "gal", "ći", "ja", "ston"]
WORDS = ("i u na je se da su ne od za sa kao što ali kada već još samo tada onda gdje tamo ovdje "
         "dan noć zima snijeg vatra dim šuma planina rijeka kamen grad kuća put konj mač štit kralj "
         "kraljica vojska more brod vjetar nebo zvijezda mjesec sunce krv vino hljeb pismo knjiga tinta "
         "glas pogled ruka oči lice srce strah nada istina laž zakletva sjećanje san tišina pjesma "
         "stari mladi hladan topao tamni svijetli dug kratak tih glasan sporo brzo daleko blizu "
         "gledao reče hodao čekao znao mislio osjetio vidio čuo pao ustao krenuo stao okrenuo "
         "šapnu viknu nasmija zadrhta pogleda zatvori otvori uze dade ostavi pronađe izgubi").split()


def name():
    n = "".join(R.choice(SYL) for _ in range(R.randint(2, 3)))
    return n.capitalize()


def unique_names(n):
    seen = set()
    out = []
    while len(out) < n:
        x = name()
        if x not in seen:
            seen.add(x)
            out.append(x)
    return out


def sentence(names):
    words = [R.choice(WORDS) for _ in range(R.randint(6, 18))]
    if R.random() < 0.5:
        words[R.randrange(len(words))] = R.choice(names)
    if R.random() < 0.06:
        i = R.randrange(len(words))
        words[i] = f"*{words[i]}*"
    if R.random() < 0.03:
        i = R.randrange(len(words))
        words[i] = f"**{words[i]}**"
    s = " ".join(words)
    return s[0].upper() + s[1:] + R.choice([".", ".", ".", "!", "?", "…"])


def paragraph(names):
    if R.random() < 0.3:
        return f"— {sentence(names)} — reče {R.choice(names)}."
    return " ".join(sentence(names) for _ in range(R.randint(2, 6)))


def scene_text(words, names, pov):
    out = [f"%% pov: {pov}", f"%% status: {R.choice(['idea', 'draft', 'revised', 'done'])}",
           f"%% summary: {sentence(names)}"]
    count = 0
    while count < words:
        p = paragraph(names)
        out.append(p)
        count += len(p.split())
        if R.random() < 0.01:
            out.append("***")
    return "\n".join(out) + "\n"


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


def picture(path, w, h, label):
    """A placeholder picture: a colour gradient, some noise and a label."""
    c1 = "#%06x" % R.randrange(0x1000000)
    c2 = "#%06x" % R.randrange(0x1000000)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    subprocess.run(["magick", "-size", f"{w}x{h}", f"gradient:{c1}-{c2}", "-attenuate", "0.4",
                    "+noise", "Gaussian", "-gravity", "center", "-fill", "white",
                    "-pointsize", str(max(12, h // 6)), "-annotate", "0", label, path], check=True)


def main():
    root = sys.argv[1]
    if os.path.exists(root) and os.listdir(root):
        sys.exit(f"{root} is not empty")
    write(f"{root}/book.txt", "title: The Heavy Book\nauthor: Test\ndate: 2026\n")
    write(f"{root}/dedication.txt", "For every long book.\n")

    people = unique_names(320)
    places = unique_names(160)
    houses = unique_names(40)
    regions = unique_names(60)
    everyone = people + places + houses

    # pictures
    for i, n in enumerate(people):
        picture(f"{root}/images/{n.lower()}.jpg", 512, 512, n[:2])
    for n in places + houses + regions:
        picture(f"{root}/images/{n.lower()}-banner.jpg", 1600, 500, n)
    picture(f"{root}/images/world-map.png", 8000, 5000, "WORLD MAP")

    # worldbuild
    groups = ["main"] * 20 + ["supportive"] * 80 + ["villains"] * 30 + ["minor"] * 190
    for n, g in zip(people, groups):
        write(f"{root}/worldbuild/characters/{g}/{n}.txt",
              f"![portrait](images/{n.lower()}.jpg)\n# {n}\n\nRole: {R.choice(['Protagonist', 'Villain', 'Mentor', 'Ally', 'Rival'])}\n"
              f"Age: {R.randint(12, 90)}\nHouse: {R.choice(houses)}\nOrigin: {R.choice(places)}\n\n"
              + "".join(f"## {h}\n{paragraph(everyone)}\n\n" for h in ["Appearance", "Personality", "Backstory", "Arc"]))
    for n in places:
        write(f"{root}/worldbuild/locations/{n}.txt",
              f"![banner](images/{n.lower()}-banner.jpg)\n# {n}\n\nKind: grad\nRegion: {R.choice(regions)}\nRuler: {R.choice(people)}\n\n"
              f"## Overview\n{paragraph(everyone)}\n{paragraph(everyone)}\n")
    for n in houses:
        write(f"{root}/worldbuild/houses/{n}.txt",
              f"![banner](images/{n.lower()}-banner.jpg)\n# {n}\n\nWords: {sentence(everyone)}\nColor: #%06x\nSeat: {R.choice(places)}\n\n"
              f"## Overview\n{paragraph(everyone)}\n" % R.randrange(0x1000000))
    write(f"{root}/worldbuild/map/.world-map", "images/world-map.png")
    for n in regions:
        write(f"{root}/worldbuild/map/{n}.txt",
              f"![banner](images/{n.lower()}-banner.jpg)\n# {n}\n\nType: kraljevina\nRuled by: {R.choice(houses)}\nCapital: {R.choice(places)}\n\n"
              f"## Overview\n{paragraph(everyone)}\n")
    for i in range(30):
        write(f"{root}/worldbuild/lore/{name()} {i}.txt", "\n".join(paragraph(everyone) for _ in range(30)) + "\n")
    for i in range(50):
        write(f"{root}/ideas/Ideja {i}.txt", "\n".join(paragraph(everyone) for _ in range(5)) + "\n")

    # the manuscript
    chapters = []
    total = 0
    for c in range(70):
        title = f"{name()} {c + 1}"
        chapters.append(title)
        scenes = []
        for s in range(R.randint(8, 12)):
            sname = f"{name()} {s + 1}"
            scenes.append(sname + ".txt")
            words = 40000 if (c, s) == (35, 0) else R.randint(1200, 3000)
            text = scene_text(words, everyone, R.choice(people[:20]))
            total += len(text.split())
            write(f"{root}/chapters/{title}/{sname}.txt", text)
        write(f"{root}/chapters/{title}/.order", "\n".join(scenes) + "\n")
    write(f"{root}/chapters/.order", "\n".join(chapters) + "\n")
    print(f"{root}: {len(chapters)} chapters, {sum(1 for _ in os.scandir(root))} top items, about {total} words")


main()
