#!/usr/bin/env python3
"""Write the license notices of everything linked into the Linux binary.

Usage: third-party-notices.py OUTPUT

Reads `cargo tree`, `cargo metadata`, the unpacked crates in the cargo registry
and the notices of the installed Rust toolchain, and the data files embedded in
the binary. Exits with an error for every crate or data file whose license is
unknown, not reviewed or not backed by a text.
"""

import collections
import html
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
APP = "dlss-manager"

# Licenses reviewed for distribution together with an MIT binary. An expression
# passes when it can be satisfied with these alone, so "Apache-2.0 OR GPL-2.0-only"
# is used under Apache-2.0. Add an entry only after reading the license.
REVIEWED = {
    "0BSD", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause",
    "BSL-1.0", "CC0-1.0", "CDLA-Permissive-2.0", "ISC", "MIT", "MIT-0", "MPL-2.0", "OFL-1.1",
    "Ubuntu-font-1.0", "Unicode-3.0", "Unlicense", "Zlib",
}

LICENSE_FILE = re.compile(r"(licen[cs]e|copying|copyright|notice|unlicense|authors|patents|ofl|ufl)", re.I)
TEXT_SUFFIXES = {"", ".txt", ".md", ".lib"}
# Not compiled into the binary.
SKIPPED_DIRS = {"tests", "examples", "benches", "images"}

FONTS = "epaint_default_fonts"
FONT_FILES = {"Hack-Regular.ttf", "NotoEmoji-Regular.ttf", "Ubuntu-Light.ttf", "egui-icons.ttf", "emoji-icon-font.ttf"}
FONT_TEXTS = {"Hack-Regular.txt", "OFL.txt", "UFL.txt", "egui-icons.txt", "emoji-icon-font-mit-license.txt"}

NOTES = {
    FONTS: """Eingebettete Schriften:
- Hack: Copyright 2018 Source Foundry Authors, Copyright 2003 Bitstream, Inc. MIT und Bitstream Vera License.
- Noto Emoji: Copyright 2013 Google Inc. SIL Open Font License 1.1.
- Ubuntu Light: Copyright 2011 Canonical Ltd. Ubuntu Font Licence 1.0.
- emoji-icon-font und egui-icons: Copyright 2014 John Slegers. MIT.""",
    "option-ext": "MPL-2.0 gilt für die Dateien dieses Pakets. Es wird unverändert verwendet, der Quelltext steht unter "
    "der genannten Adresse.",
    "self_cell": "Verwendet unter Apache-2.0. Die ebenfalls angebotene GPL-2.0 wird nicht in Anspruch genommen.",
    "wayland-protocols-plasma": "Der Rust-Teil steht unter MIT. Die beigelegten KDE-Protokollbeschreibungen haben eigene "
    "Lizenzen. winit verwendet daraus blur.xml (LGPL-2.1-or-later, Copyright 2015 Martin Gräßlin und Marco Martin) "
    "für erzeugten Schnittstellencode. Die Datei ist unverändert und liegt dem Paket unter der genannten Adresse bei. "
    "Mit dem öffentlichen Quelltext von DLSS Manager lässt sich das Programm mit einer geänderten Fassung neu bauen.",
}

# Data files compiled into the binary and what they took from the project named in their "source" field.
DATA = ROOT / "src/library/data"
DATA_FILES = {
    "anticheat-rules.json": "Datei- und Ordnernamen von Anti-Cheat-Systemen, zum Teil aus rules.ini übernommen",
    "anticheat-steam-apps.json": "Steam-Spiele mit bekanntem Anti-Cheat, Auszug aus games.json",
}

# Parts of the Rust standard library that come from the Rust repository itself.
STD_IN_TREE = {
    "alloc", "compiler_builtins", "core", "panic_abort", "panic_unwind", "profiler_builtins", "rustc_std_workspace_alloc",
    "rustc_std_workspace_core", "rustc_std_workspace_std", "std", "std_detect", "sysroot", "unwind",
}
# Only used by test harnesses and procedural macros.
STD_UNUSED = {"getopts", "proc_macro", "rustc_literal_escaper", "test"}
# Shipped as a library but missing from the list of the toolchain (Rust 1.101). License according to crates.io.
STD_UNLISTED = {"addr2line": "Apache-2.0 OR MIT"}


def run(*command):
    return subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True).stdout


def allowed(expression, licenses):
    """Whether an SPDX expression can be satisfied with the given licenses alone."""
    tokens = re.findall(r"[()]|[^\s()]+", expression.replace("/", " OR "))

    def either():
        result = both()
        while tokens and tokens[0] == "OR":
            tokens.pop(0)
            result = both() or result
        return result

    def both():
        result = single()
        while tokens and tokens[0] == "AND":
            tokens.pop(0)
            result = single() and result
        return result

    def single():
        if not tokens:
            raise ValueError(expression)
        name = tokens.pop(0)
        if name == "(":
            result = either()
            if not tokens or tokens.pop(0) != ")":
                raise ValueError(expression)
            return result
        if name in {")", "AND", "OR", "WITH"}:
            raise ValueError(expression)
        if tokens[:1] == ["WITH"]:
            name = " ".join([name, *tokens[:2]])
            del tokens[:2]
        return name in licenses

    result = either()
    if tokens:
        raise ValueError(expression)
    return result


def read(path):
    data = path.read_bytes()
    try:
        text = data.decode("utf-8-sig")
    except UnicodeDecodeError:
        text = data.decode("latin-1")
    lines = [line.rstrip() for line in text.replace("\f", "\n").splitlines()]
    return "\n".join(lines).strip("\n")


class Texts:
    """Number license texts and keep only one copy of texts that differ in whitespace alone."""

    def __init__(self):
        self.numbers = {}
        self.entries = []

    def add(self, text, user):
        key = " ".join(text.split())
        if not key:
            raise ValueError(f"{user}: leerer Lizenztext")
        if key not in self.numbers:
            self.numbers[key] = len(self.entries) + 1
            self.entries.append((text, []))
        number = self.numbers[key]
        users = self.entries[number - 1][1]
        if user not in users:
            users.append(user)
        return number


def license_files(package):
    """Return license files of the package itself and those of code or data it bundles."""
    base = Path(package["manifest_path"]).parent
    own, bundled = [], []
    for path in sorted(base.rglob("*")):
        relative = path.relative_to(base)
        if not path.is_file() or SKIPPED_DIRS & set(relative.parts[:-1]) or path.suffix.lower() not in TEXT_SUFFIXES:
            continue
        in_fonts = package["name"] == FONTS and path.name in FONT_TEXTS
        if not (LICENSE_FILE.search(path.name) or "LICENSES" in relative.parts[:-1] or in_fonts):
            continue
        # The GPL alternative of a dual license is not used and would only be misleading.
        if re.search(r"(?<!L)GPL", path.name) and allowed(package["license"] or "", REVIEWED):
            continue
        (own if len(relative.parts) == 1 or relative.parts[0] == "LICENSES" else bundled).append(path)
    if package["license_file"]:
        path = base / package["license_file"]
        if path.is_file() and path not in own:
            own.append(path)
    return own, bundled


def protocol_notices(package):
    """Wayland protocol descriptions carry their notices in the XML files the code is generated from."""
    if not package["name"].startswith("wayland-"):
        return None
    base = Path(package["manifest_path"]).parent
    files = collections.defaultdict(list)
    for path in sorted(base.rglob("*.xml")):
        if SKIPPED_DIRS & set(path.relative_to(base).parts[:-1]):
            continue
        for notice in re.findall(r"<copyright>(.*?)</copyright>", read(path), re.S):
            notice = html.unescape(re.sub(r"^\s*<!\[CDATA\[|\]\]>\s*$", "", notice))
            files["\n".join(line.strip() for line in notice.strip().splitlines())].append(path.name)
    return "\n\n".join(f"{', '.join(names)}:\n\n{notice}" for notice, names in files.items()) or None


def linked_packages(target):
    """Return the third-party crates of the normal dependency tree.

    `cargo metadata` alone also lists optional crates that no enabled feature uses. Build and
    dev-dependencies are left out. Procedural macros stay in because their output is compiled in.
    """
    metadata = json.loads(
        run("cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target)
    )
    packages = collections.defaultdict(list)
    for package in metadata["packages"]:
        packages[package["name"], package["version"]].append(package)
    tree = run(
        "cargo", "tree", "--locked", "--package", APP, "--target", target, "--edges", "normal", "--prefix", "none",
        "--format", "{p}",
    )
    result = {}
    for line in filter(None, tree.splitlines()):
        name, version = line.split()[:2]
        found = packages[name, version.removeprefix("v")]
        if len(found) != 1:
            raise ValueError(f"{name} {version}: nicht eindeutig in cargo metadata")
        if found[0]["id"] not in metadata["workspace_members"]:
            result[found[0]["id"]] = found[0]
    if not result:
        raise ValueError("cargo tree nennt keine Abhängigkeiten")
    return sorted(result.values(), key=lambda package: (package["name"], package["version"]))


def describe(package, texts, standard):
    """Return the entry for one crate or raise ValueError when its license is unclear."""
    title = f"{package['name']} {package['version']}"
    expression = package["license"]
    own, bundled = license_files(package)
    if not expression:
        found = ", ".join(path.name for path in own + bundled) or "keine Lizenzdatei"
        raise ValueError(f"{title}: kein Lizenzausdruck angegeben ({found})")
    if not allowed(expression, REVIEWED):
        raise ValueError(f"{title}: Lizenz nicht geprüft: {expression}")
    covered = set()
    if package["name"] == FONTS:
        fonts = {path.name for path in Path(package["manifest_path"]).parent.rglob("*.[to]tf")}
        missing = FONT_TEXTS - {path.name for path in bundled}
        if fonts != FONT_FILES or missing:
            raise ValueError(f"{title}: Schriften oder deren Lizenztexte haben sich geändert, Angaben neu prüfen")
        covered = {"OFL-1.1", "Ubuntu-font-1.0"}

    authors = ", ".join(package["authors"])
    numbers = [texts.add(read(path), title) for path in own + bundled]
    lines = [title, f"  Lizenz: {expression}"]
    if authors:
        lines.append(f"  Urheber laut Paket: {authors}")
    if package["source"] and package["source"].startswith("registry+"):
        lines.append(f"  Quelle: https://crates.io/crates/{package['name']}/{package['version']}")
    elif package["repository"]:
        lines.append(f"  Quelle: {package['repository']}")
    if not own:
        for name in ("Apache-2.0", "MIT"):
            if allowed(expression, covered | {name}):
                break
        else:
            raise ValueError(f"{title}: keine Lizenzdatei und kein Standardtext für {expression}")
        text = standard[name]
        if name == "MIT":
            text = text.replace("<year> <copyright holders>", authors or f"{package['name']} contributors")
        numbers.append(texts.add(text, title))
        lines.append(f"  Das Paket enthält keinen eigenen Lizenztext. Verwendet unter {name}, Standardtext beigefügt.")
    protocols = protocol_notices(package)
    if protocols:
        numbers.append(texts.add(protocols, f"{title} (Protokolldateien)"))
    lines.append("  Texte: " + ", ".join(f"[{number}]" for number in sorted(set(numbers))))
    if package["name"] in NOTES:
        lines += ["  " + line for line in NOTES[package["name"]].splitlines()]
    return "\n".join(lines)


def embedded_data(texts):
    """Describe the data files from the origin and the license text that each of them carries."""
    if {path.name for path in DATA.iterdir()} != set(DATA_FILES):
        raise ValueError(f"{DATA}: Dateien haben sich geändert, Herkunft und Lizenz in DATA_FILES eintragen")
    result = []
    for name, content in DATA_FILES.items():
        data = json.loads((DATA / name).read_text(encoding="utf-8"))
        for field in ("source", "commit", "license"):
            if not isinstance(data.get(field), str) or not data[field].strip():
                raise ValueError(f"{name}: Feld {field} fehlt oder ist leer")
        if not data["license"].startswith("MIT License\n"):
            raise ValueError(f"{name}: Lizenz nicht geprüft: {data['license'].splitlines()[0]}")
        number = texts.add(data["license"], f"{name} (eingebettete Daten)")
        result.append(
            f"{name}\n  Inhalt: {content}\n  Lizenz: MIT\n  Quelle: {data['source']}\n"
            f"  Stand: Commit {data['commit']}\n  Texte: [{number}]"
        )
    return result


def plain(fragment):
    text = html.unescape(re.sub(r"<[^>]+>", "", fragment))
    return "\n".join(line.strip() for line in text.splitlines() if line.strip())


def standard_library(target, sysroot, texts):
    """Describe the statically linked Rust standard library from the notices of the toolchain."""
    libraries = sysroot / "lib/rustlib" / target / "lib"
    names = {re.sub(r"^lib|-[0-9a-f]+$", "", path.stem) for path in libraries.glob("*.rlib")}
    names -= STD_IN_TREE | STD_UNUSED
    # compiler_builtins contains the math functions of the libm crate.
    names.add("libm")
    if len(names) == 1:
        raise ValueError(f"Keine Standardbibliothek unter {libraries}")
    page = (sysroot / "share/doc/rust/COPYRIGHT-library.html").read_text(encoding="utf-8")
    in_tree = re.search(r'<h2 id="in-tree-files">.*?</h2>(.*?)<h2 id="out-of-tree', page, re.S)
    if not in_tree:
        raise ValueError("COPYRIGHT-library.html hat einen unbekannten Aufbau")
    licenses = sysroot / "share/doc/rust/licenses"
    numbers = [
        texts.add(read(licenses / f"{name}.txt"), "Rust-Standardbibliothek")
        for name in ("Apache-2.0", "MIT", "LLVM-exception", "Unicode-3.0", "BSD-2-Clause")
    ]
    result = [
        "Rust-Standardbibliothek\n  Texte: " + ", ".join(f"[{number}]" for number in numbers) + "\n"
        + "\n".join("  " + line for line in plain(in_tree[1]).splitlines())
    ]
    entries = collections.defaultdict(list)
    for name, version, body in re.findall(r"<h3>\S+ ([\w-]+?)-(\d[^<]*)</h3>(.*?)(?=<h3>|</body>)", page, re.S):
        entries[name.replace("-", "_")].append((name, version, body))
    for library in sorted(names):
        if library not in entries:
            expression = STD_UNLISTED.get(library)
            if not expression:
                raise ValueError(f"Standardbibliothek: {library} fehlt in COPYRIGHT-library.html")
            result.append(
                f"{library}\n  Lizenz: {expression}\n  Quelle: https://crates.io/crates/{library}\n"
                f"  In der Liste der Rust-Toolchain nicht aufgeführt. Standardtext beigefügt.\n  Texte: [{numbers[0]}]"
            )
            texts.add(read(licenses / "Apache-2.0.txt"), f"{library} (Standardbibliothek)")
            continue
        for name, version, body in entries[library]:
            title = f"{name} {version}"
            expression = re.search(r"<b>License:</b>([^<]*)", body)
            expression = html.unescape(expression[1]).strip() if expression else ""
            if not expression or not allowed(expression, REVIEWED):
                raise ValueError(f"Standardbibliothek: {title}: Lizenz nicht geprüft: {expression or 'keine Angabe'}")
            notices = [html.unescape(text).strip("\n") for text in re.findall(r"<pre>(.*?)</pre>", body, re.S)]
            if not notices:
                raise ValueError(f"Standardbibliothek: {title}: kein Lizenztext")
            used = sorted({texts.add(text, f"{title} (Standardbibliothek)") for text in notices})
            result.append(
                f"{title}\n  Lizenz: {expression}\n  Quelle: https://crates.io/crates/{name}/{version}\n"
                "  Texte: " + ", ".join(f"[{number}]" for number in used)
            )
    return result


def main():
    if len(sys.argv) != 2:
        sys.exit("Usage: third-party-notices.py OUTPUT")
    rustc = run("rustc", "-vV")
    target = re.search(r"^host: (.+)$", rustc, re.M)[1]
    sysroot = Path(run("rustc", "--print", "sysroot").strip())
    standard = {name: read(sysroot / "share/doc/rust/licenses" / f"{name}.txt") for name in ("Apache-2.0", "MIT")}

    texts, entries, errors = Texts(), [], []
    packages = linked_packages(target)
    for package in packages:
        try:
            entries.append(describe(package, texts, standard))
        except ValueError as error:
            errors.append(str(error))
    if errors:
        sys.exit("Lizenzangaben unvollständig:\n" + "\n".join(errors))
    data = embedded_data(texts)
    library = standard_library(target, sysroot, texts)
    counts = collections.Counter(package["license"] for package in packages)

    line = "=" * 80
    sections = [
        "Lizenzhinweise zu DLSS Manager",
        "DLSS Manager steht unter der MIT-Lizenz, siehe LICENSE. Das Programm enthält die folgenden Pakete,\n"
        "Schriften und Daten anderer Urheber. Dafür gelten deren Lizenzen. Nummern in eckigen Klammern verweisen auf\n"
        "die Texte am Ende. Gleiche Texte sind nur einmal enthalten.\n\n"
        f"Erzeugt mit packaging/third-party-notices.py für {target} und {rustc.splitlines()[0]}.",
        f"{line}\nLizenzangaben der {len(packages)} Pakete\n{line}",
        "\n".join(f"{count:4}  {name}" for name, count in sorted(counts.items(), key=lambda item: (-item[1], item[0]))),
        f"{line}\nPakete\n{line}",
        *entries,
        f"{line}\nEingebettete Daten\n{line}",
        *data,
        f"{line}\nRust-Standardbibliothek\n{line}",
        "Bei mehreren Versionen eines Pakets nennt die Rust-Toolchain nicht, welche davon eingebunden ist.",
        *library,
        f"{line}\nTexte\n{line}",
        *(
            f"[{number}] {', '.join(users)}\n{'-' * 80}\n{text}"
            for number, (text, users) in enumerate(texts.entries, 1)
        ),
    ]
    Path(sys.argv[1]).write_text("\n\n".join(sections) + "\n", encoding="utf-8")
    print(f"Lizenzhinweise für {len(packages)} Pakete und {len(data)} Datendateien mit {len(texts.entries)} Texten erzeugt.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"Lizenzhinweise nicht erzeugt: {error}")
