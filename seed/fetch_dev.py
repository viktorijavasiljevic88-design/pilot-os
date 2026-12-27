#!/usr/bin/env python3
"""Builds seed/dev: the first files of a world with the tools that an agent uses every day.

    python3 seed/fetch.py             first: BusyBox, seed/busybox
    python3 seed/fetch_npm.py         then: Node and npm, seed/npm
    python3 seed/fetch_dev.py         then this: fetch, check, build the folder
    python3 seed/fetch_dev.py --check change nothing; say whether the folder is complete

What lies in seed/dev:

  all of seed/npm                    the shell and its tools, Node, npm
  bin/bash                           bash 5.2
  usr/bin/git, usr/lib/git-core/     git 2.43
  usr/bin/python3, usr/lib/python3.12/
                                     Python 3.12 with its library, `venv` and pip
  lib/x86_64-linux-gnu/*             the shared libraries that these programs name

All of it comes from packages of Ubuntu 24.04, unchanged. Each package has its
SHA-256 written below, as the signed list of the archive gives it, and any
other file is refused. The packages are kept in seed/.cache/, and so is the
copyright file of each one. Git ignores that folder and everything made here;
seed/LICENCES names every file with its licence.

Left out, because a library or a program for it is not here:
  - git's programs for http:// and https:// (they need libcurl and 20 more
    libraries; the way out of a world comes first), and gitweb, which is Perl;
  - Python's `_dbm` (Berkeley DB) and `_tkinter`, and its own tests.

Needs: python3, and dpkg-deb or zstd to open the packages.
"""

import argparse
import os
import shutil
import stat
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import fetch  # noqa: E402  the package code
import fetch_npm  # noqa: E402  seed/npm, and what an ELF file needs

SEED = fetch.SEED
TREE = SEED / "dev"
LIBS = "usr/lib/x86_64-linux-gnu/"
PYTHON = "usr/lib/python3.12"

# The programs: package, SHA-256, folder in the archive, and what is taken
# from it: the start of a path in the package -> its place in the world.
PROGRAMS = [
    ("bash_5.2.21-2ubuntu4_amd64.deb", "73de311a21e094e29ac01527d2b52226cc87fde0a5b57032902251b426d92c66", "main/b/bash",
     {"usr/bin/bash": "bin/bash"}),
    ("git_2.43.0-1ubuntu7.5_amd64.deb", "ed3a35ddf6bc131de8153dcbb66ffacb62285504d4fbb9ee8f6ef0507b71b77e", "main/g/git",
     {"usr/bin/git": "usr/bin/git", "usr/lib/git-core/": "usr/lib/git-core/",
      "usr/share/git-core/templates/": "usr/share/git-core/templates/"}),
    ("python3.12-minimal_3.12.3-1ubuntu0.19_amd64.deb", "88a2a37ce8d1d0bbf3a55728ece8c93b79542b9cbcac267a5431d766075498cd", "main/p/python3.12",
     {"usr/bin/python3.12": "usr/bin/python3.12"}),
    ("libpython3.12-minimal_3.12.3-1ubuntu0.19_amd64.deb", "f2dbc60ff8cbc3a6b956c0b2f5c43cc5138294e3859ad435dd926bb2064b0a2f", "main/p/python3.12",
     {f"{PYTHON}/": f"{PYTHON}/"}),
    ("libpython3.12-stdlib_3.12.3-1ubuntu0.19_amd64.deb", "0c5aba8692e8c0367f0a9fa3ac47715771f078e6c82e4da1e8813fa4968958f4", "main/p/python3.12",
     {f"{PYTHON}/": f"{PYTHON}/"}),
    ("python3.12-venv_3.12.3-1ubuntu0.19_amd64.deb", "e3cf0c8d7cbe500cdf031fdd935c4e37ea560136f732d5546760c1403c365de6", "universe/p/python3.12",
     {f"{PYTHON}/": f"{PYTHON}/"}),
    ("python3-pip-whl_24.0+dfsg-1ubuntu1.3_all.deb", "4b7c50db8f261b208c1d9cde8db148c1f682cc516957b986ada5088cfcee1359", "universe/p/python-pip",
     {"usr/share/python-wheels/": "usr/share/python-wheels/"}),
    ("python3-setuptools-whl_68.1.2-2ubuntu1.3_all.deb", "c4b2912515968660c23a77de762926e28d603cd3bbf3ed5e430eda2b26c58719", "universe/s/setuptools",
     {"usr/share/python-wheels/": "usr/share/python-wheels/"}),
]

# The packages of the libraries: package, SHA-256, folder in the archive. Which
# files are taken follows from what the programs name (DT_NEEDED). libc6 and
# libgcc-s1 are the ones that Node uses, so their files are in seed/npm already.
LIBRARIES = [
    ("libpcre2-8-0_10.42-4ubuntu2.2_amd64.deb", "f41da7cb7e979d6b037ea92650c72ec8ec532ec3c93aa8d5b997207de56695ea", "main/p/pcre2"),
    ("zlib1g_1.3.dfsg-3.1ubuntu2.3_amd64.deb", "376249c8de139568221dbb242318cc8cb8f02299e3a62b7432948e1754fbddf9", "main/z/zlib"),
    ("libtinfo6_6.4+20240113-1ubuntu2.2_amd64.deb", "b67a6df2bdab61d273eabebd208bb6a3fb12618a390a067e1ee305a409ff03d9", "main/n/ncurses"),
    ("libncursesw6_6.4+20240113-1ubuntu2.2_amd64.deb", "579c9488755d1ddd70f66480cafd2f68776f68314d15d9cf4b5449d0de0fc968", "main/n/ncurses"),
    ("libreadline8t64_8.2-4build1_amd64.deb", "563977a16df03b611f5239cc1e9a0426e86479fcc616b5c9e200ea32063119e5", "main/r/readline"),
    ("libexpat1_2.6.1-2ubuntu0.10_amd64.deb", "e059cb8b504046e381a472dbe5ae781c940f9cd0f2f958dfd819490b5e6ca942", "main/e/expat"),
    ("libssl3t64_3.0.13-0ubuntu3.18_amd64.deb", "c2c941886904b537c1ce781eb0f6a4ff212c57daa699a1c721863693422049b9", "main/o/openssl"),
    ("libffi8_3.4.6-1build1_amd64.deb", "637e6a7744de08cd331a41f4efd0d24e6ea9064843dea9d1c6ca87bdb5f038a2", "main/libf/libffi"),
    ("libsqlite3-0_3.45.1-1ubuntu2.12_amd64.deb", "37f8c86a04ede6f07344b78c1d8f49c5af06ceafd74f92f35e9db9275bef9ea4", "main/s/sqlite3"),
    ("liblzma5_5.6.1+really5.4.5-1ubuntu0.4_amd64.deb", "5bcf5da2339331e21d3f42a831e82c61c54c6b2f29804010e8d59abd0ae52167", "main/x/xz-utils"),
    ("libbz2-1.0_1.0.8-5.1ubuntu0.1_amd64.deb", "36ee08b00b1ee5018b2fce02881b7d2d73c9b4e32990bde3388400d86c48126a", "main/b/bzip2"),
    ("libcrypt1_4.4.36-4build1_amd64.deb", "9474785cd6f398512bf8c305c3901dbb111569dccb6f5832002373c0a8ac5832", "main/libx/libxcrypt"),
    ("libc6_2.39-0ubuntu8.14_amd64.deb", "d8a19cfaa7f524f8027ba84763c984c2ca1667cc73f22c8bf9b9f8160e1019b6", "main/g/glibc"),
]

# A newer update takes a package out of the archive. Launchpad keeps every one.
ARCHIVES = ["http://archive.ubuntu.com/ubuntu/pool/{folder}/{name}",
            "http://security.ubuntu.com/ubuntu/pool/{folder}/{name}",
            "https://launchpad.net/ubuntu/+archive/primary/+files/{name}"]

# Paths in the world that are left out (see above), by their start.
LEFT_OUT = [
    "usr/lib/git-core/git-http-", "usr/lib/git-core/git-remote-http", "usr/lib/git-core/git-remote-ftp",
    "usr/lib/git-core/git-imap-send", "usr/lib/git-core/git-instaweb",
    f"{PYTHON}/test/", f"{PYTHON}/lib-dynload/_dbm.",
    f"{PYTHON}/sitecustomize.py",  # a link to a file in /etc that only reports crashes to Ubuntu
]
# Names that programs and scripts look for.
LINKS = {
    "usr/bin/bash": "../../bin/bash",
    "usr/lib/git-core/git": "../../bin/git",  # in the package it is a second name of the same file
    "usr/bin/python3": "python3.12",
    "usr/bin/python": "python3",
}
# How many files and links this tool adds to seed/npm, and one sum over all of them (see `sum_of`).
ADDED = 785
ADDED_SUM = "f6a03b1fe02065d0b7733cde3765846f7fd66a3df4fbb800b8aa879399d1f7f5"


def die(message):
    sys.exit(f"fetch_dev.py: {message}")


def say(message):
    print(f"fetch_dev.py: {message}", flush=True)


def opened(package):
    name, right_sha256, folder = package[:3]
    data = fetch.fetch_file(name, right_sha256, [url.format(folder=folder, name=name) for url in ARCHIVES])
    tree = fetch.package_tree(data)
    kind = name.split("_")[0]
    text = tree.get(f"usr/share/doc/{kind}/copyright")
    if isinstance(text, tuple):  # to be shipped with an image
        (fetch.CACHE / f"{kind}.copyright").write_bytes(text[0])
    return tree


def chosen():
    """{path in the world: (bytes, may it run) or the target of a link}: all that is added to seed/npm."""
    added = {}
    for package in PROGRAMS:
        places = package[3]
        for path, what in opened(package).items():
            start = next((start for start in places if path == start or start.endswith("/") and path.startswith(start)), None)
            if start is None:
                continue
            place = places[start] + path[len(start):]
            if not any(place.startswith(left) for left in LEFT_OUT):
                added[place] = what
    added.update(LINKS)
    return added | libraries([what[0] for what in added.values() if isinstance(what, tuple)])


def libraries(files):
    """The shared libraries that these files need, also through each other, but not those of seed/npm."""
    home = {}  # name of a library -> its bytes
    for package in LIBRARIES:
        tree = opened(package)
        for path, what in tree.items():
            if path.startswith(LIBS) and "/" not in path[len(LIBS):]:
                while isinstance(what, str):  # libz.so.1 is a link to libz.so.1.3
                    what = tree.get(LIBS + what, (b"", False))
                home[path[len(LIBS):]] = what[0]
    todo = [name for data in files if data[:4] == b"\x7fELF" for name in fetch_npm.needed_by_library(data)]
    found = {}
    while todo:
        name = todo.pop()
        place = f"{fetch_npm.LIBRARY_FOLDER}/{name}"
        if place in found or name == fetch_npm.LOADER:
            continue
        if name not in home:
            die(f"the library {name} is needed, and no package of this tool has it")
        todo += fetch_npm.needed_by_library(home[name])
        there = fetch_npm.TREE / place
        if not there.is_file():
            found[place] = (home[name], True)
        elif there.read_bytes() != home[name]:
            die(f"seed/npm has another {name} than the package here")
    return found


def sum_of(added):
    """One sum over files and links, whatever machine they lie on."""
    line = lambda path, what: f"l {what} {path}\n" if isinstance(what, str) else f"{'x' if what[1] else '-'} {fetch.sha256(what[0])} {path}\n"
    return fetch.sha256("".join(sorted(line(path, what) for path, what in added.items())).encode())


def build():
    wrong = fetch_npm.check()
    if wrong:
        die("seed/npm is not complete (" + wrong[0] + "): run python3 seed/fetch_npm.py first")
    added = chosen()
    if (len(added), sum_of(added)) != (ADDED, ADDED_SUM):
        die(f"these are {len(added)} files with the sum {sum_of(added)}; the right ones are {ADDED} with {ADDED_SUM}. Refused.")
    if TREE.exists():
        shutil.rmtree(TREE)
    shutil.copytree(fetch_npm.TREE, TREE, symlinks=True)
    for path, what in added.items():
        place = TREE / path
        place.parent.mkdir(parents=True, exist_ok=True)
        if place.is_symlink() or place.exists():
            place.unlink()  # a link of BusyBox under the same name
        if isinstance(what, str):
            os.symlink(what, place)
        else:
            place.write_bytes(what[0])
            place.chmod(0o755 if what[1] else 0o644)
    # The same rights on every machine; the folders of seed/npm have theirs already.
    for path, folders, _ in os.walk(TREE):
        for folder in folders:
            full = Path(path, folder)
            if not full.is_symlink() and not (fetch_npm.TREE / full.relative_to(TREE)).is_dir():
                full.chmod(0o755)
    TREE.chmod(0o755)
    say(f"seed/dev is built: seed/npm with bash, git and Python, {len(added)} files and links more")


def check():
    """Says what is wrong with seed/dev, without changing anything. Empty list = complete."""
    if not (TREE / "bin/bash").is_file():
        return ["bin/bash is missing: run python3 seed/fetch_dev.py"]
    wrong, added = [], {}
    for path, folders, files in os.walk(TREE):
        for name in folders + files:
            full = Path(path, name)
            inside = str(full.relative_to(TREE))
            old = fetch_npm.TREE / inside
            if full.is_symlink():
                what = os.readlink(full)
                same = old.is_symlink() and os.readlink(old) == what
            elif full.is_dir():
                continue
            else:
                what = (full.read_bytes(), bool(full.stat().st_mode & 0o100))
                same = old.is_file() and not old.is_symlink() and old.read_bytes() == what[0]
            if not same:
                added[inside] = what
    if (len(added), sum_of(added)) != (ADDED, ADDED_SUM):
        wrong.append(f"what it has beside seed/npm are {len(added)} files, and not the {ADDED} right ones: run python3 seed/fetch_dev.py")
    for path, folders, files in os.walk(fetch_npm.TREE):
        for name in folders + files:
            if not os.path.lexists(TREE / os.path.relpath(os.path.join(path, name), fetch_npm.TREE)):
                wrong.append(f"{name} of seed/npm is missing")
    if stat.S_IMODE((TREE / "tmp").stat().st_mode) != 0o1777:
        wrong.append("tmp has the wrong rights")
    return wrong


def main():
    parser = argparse.ArgumentParser(description="Builds seed/dev: seed/npm with bash, git and Python.")
    parser.add_argument("--check", action="store_true", help="change nothing; say whether seed/dev is complete")
    args = parser.parse_args()
    if not args.check:
        build()
    wrong = check()
    for line in wrong:
        say(line)
    if wrong:
        die("seed/dev is not complete")
    if args.check:
        say("seed/dev is complete")


if __name__ == "__main__":
    main()
