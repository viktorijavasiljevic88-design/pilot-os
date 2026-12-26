#!/usr/bin/env python3
"""Builds seed/npm: the first files of a world that can run Node and npm.

    python3 seed/fetch.py             first: BusyBox, seed/busybox
    python3 seed/fetch_npm.py         then this: fetch, check, build the folder
    python3 seed/fetch_npm.py --check change nothing; say whether the folder is complete

    --node DIR   take Node and npm from this folder (it holds bin/node and
                 lib/node_modules/npm). Only the two known Node files are taken.
    --official   take the package of nodejs.org, also if this machine has the other file

What lies in seed/npm:

  all of seed/busybox                          the shell and its tools (seed/fetch.py)
  usr/bin/node                                 Node v22.24.0
  usr/bin/npm, usr/bin/npx                     links into the next folder, as in the package of Node
  usr/lib/node_modules/npm/                    npm 10.9.9, 1,964 files
  lib64/ld-linux-x86-64.so.2, lib/x86_64-linux-gnu/*
                                               the shared libraries that the Node file names,
                                               from packages of Ubuntu 24.04
  root/.npmrc                                  what npm must know (contract, 8.7); in git
  root/demo/                                   the project of appendix A; in git

Which Node file. Appendix C of the contract names one file by its SHA-256.
CONTRACT? That file is not the one in the package of nodejs.org: it is another
build of the same version, and no public address for it is known. So this tool
knows both. It takes the file of appendix C where a machine has it (--node, or
the `node` of PATH), and else fetches the package of nodejs.org. It always says
which one it took. npm is the same in both, file by file (checked by one sum
over all 1,964 files).

Everything that is fetched has its SHA-256 written below, and any other file is
refused. It is kept in seed/.cache/. Git ignores that folder and everything
made here; seed/LICENCES names every file with its licence.

Needs: python3, and dpkg-deb or zstd to open the packages.
"""

import argparse
import io
import os
import shutil
import stat
import struct
import sys
import tarfile
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import fetch  # noqa: E402  seed/fetch.py: the package code and seed/busybox

SEED = fetch.SEED
TREE = SEED / "npm"

NODE_VERSION = "v22.24.0"
# Contract, appendix C. A build of this version that has no public address.
NODE_CONTRACT = "e3484c40c368946dc7e0cb7098bb30303c3a470da15f69ad6303935cee9b4d19"
# The same version as nodejs.org gives it, and the package it lies in (SHASUMS256.txt of that release).
NODE_OFFICIAL = "72e21d4997cdf1d1b4046a02d2d8556a5efae6d1d734d077674bc6b1e83a117e"
NODE_PACKAGE = f"node-{NODE_VERSION}-linux-x64.tar.xz"
NODE_PACKAGE_SHA256 = "d97f6cf3dcda8aac8401ffc168b0e6b6debb387a10816752e40e4bc88de33fa2"
NODE_URLS = [f"https://nodejs.org/dist/{NODE_VERSION}/{NODE_PACKAGE}"]
# npm 10.9.9: how many files, and one sum over all of them (see `npm_sum`).
NPM_FILES = 1964
NPM_SUM = "515cb5d72a8b67c7c3e35659caeb38736d5e193924256850af512c8bdece42b6"

LIBS = "usr/lib/x86_64-linux-gnu/"
# The packages of Ubuntu 24.04 that hold the shared libraries: file, SHA-256 (as
# the signed list of the archive gives it), folder in the archive, and which
# libraries come from it: name in the world -> path in the package.
PACKAGES = [
    ("libc6_2.39-0ubuntu8.14_amd64.deb", "d8a19cfaa7f524f8027ba84763c984c2ca1667cc73f22c8bf9b9f8160e1019b6", "glibc", {
        "ld-linux-x86-64.so.2": LIBS + "ld-linux-x86-64.so.2",
        "libc.so.6": LIBS + "libc.so.6",
        "libm.so.6": LIBS + "libm.so.6",
        "libdl.so.2": LIBS + "libdl.so.2",
        "libpthread.so.0": LIBS + "libpthread.so.0",
    }),
    ("libgcc-s1_14.2.0-4ubuntu2~24.04.2_amd64.deb", "7f73898296df2842701361260233d9938c7d3b4a8bbdf358db315ad7f156f193", "gcc-14", {
        "libgcc_s.so.1": LIBS + "libgcc_s.so.1",
    }),
    ("libstdc++6_14.2.0-4ubuntu2~24.04.2_amd64.deb", "6bbdae98df0b6ecaa52f552a6c09669f9b36421fa7f1062b364b08eef4caf82d", "gcc-14", {
        "libstdc++.so.6": LIBS + "libstdc++.so.6.0.33",
    }),
]
# A newer update takes a package out of the archive. Launchpad keeps every one (that way was not tried).
ARCHIVES = ["http://archive.ubuntu.com/ubuntu/pool/main/g/{source}/{name}",
            "http://security.ubuntu.com/ubuntu/pool/main/g/{source}/{name}",
            "https://launchpad.net/ubuntu/+archive/primary/+files/{name}"]

# Our own files in seed/npm. They are in git. Everything else is made here.
OWN_FILES = ["root/.npmrc", "root/demo/package.json", "root/demo/test.js"]
# The loader's path is written into every program; the libraries lie where Ubuntu's loader looks first.
LOADER = "ld-linux-x86-64.so.2"
LOADER_FOLDER, LIBRARY_FOLDER = "lib64", "lib/x86_64-linux-gnu"
NPM_FOLDER = "usr/lib/node_modules/npm"
NPM_LINKS = {"usr/bin/npm": "../lib/node_modules/npm/bin/npm-cli.js", "usr/bin/npx": "../lib/node_modules/npm/bin/npx-cli.js"}


def die(message):
    sys.exit(f"fetch_npm.py: {message}")


def say(message):
    print(f"fetch_npm.py: {message}", flush=True)


def npm_sum(files):
    """One sum over the files of npm: {path: (bytes, may it run)}."""
    lines = [f"{'x' if runs else '-'} {fetch.sha256(data)} {path}\n" for path, (data, runs) in files.items()]
    return fetch.sha256("".join(sorted(lines)).encode())


def read_npm(folder):
    files = {}
    for path, _, names in os.walk(folder):
        for name in names:
            full = Path(path, name)
            if full.is_symlink() or not full.is_file():
                die(f"{full} is not a plain file: this is not npm as the package has it")
            files[str(full.relative_to(folder))] = (full.read_bytes(), bool(full.stat().st_mode & 0o100))
    return files


def node_from_folder(folder):
    """(the Node file, the files of npm) from an installed Node, or None if it is not one of the two that we know."""
    program = Path(folder, "bin", "node")
    if not program.is_file():
        return None
    data = program.read_bytes()
    if fetch.sha256(data) not in (NODE_CONTRACT, NODE_OFFICIAL):
        return None
    return data, read_npm(Path(folder, "lib", "node_modules", "npm"))


def node_from_package():
    """The same out of the package of nodejs.org."""
    packed = fetch.fetch_file(NODE_PACKAGE, NODE_PACKAGE_SHA256, NODE_URLS)
    program, npm = None, {}
    with tarfile.open(fileobj=io.BytesIO(packed), mode="r:xz") as tar:
        for member in tar:
            inside = member.name.split("/", 1)[-1]
            if inside == "bin/node":
                program = tar.extractfile(member).read()
            elif inside.startswith("lib/node_modules/npm/") and member.isfile():
                name = inside[len("lib/node_modules/npm/"):]
                npm[name] = (tar.extractfile(member).read(), bool(member.mode & 0o100))
    if program is None:
        die(f"{NODE_PACKAGE} holds no bin/node")
    return program, npm


def find_node(args):
    if args.node:
        found = node_from_folder(args.node)
        if found is None:
            die(f"{args.node}/bin/node is not one of the two files of Node {NODE_VERSION} that this tool knows")
        return found
    in_path = None if args.official else shutil.which("node")
    if in_path:
        found = node_from_folder(Path(in_path).resolve().parent.parent)
        if found and fetch.sha256(found[0]) == NODE_CONTRACT:
            return found
    return node_from_package()


def needed(program):
    """The names of the shared libraries that an ELF file asks for (DT_NEEDED), and its loader."""
    head = struct.unpack_from("<16xHHIQQQIHHHHHH", program)
    table, size, count = head[4], head[8], head[9]
    parts = [struct.unpack_from("<IIQQQQQQ", program, table + size * i) for i in range(count)]
    loads = [p for p in parts if p[0] == 1]
    where = lambda addr: next(p[2] + addr - p[3] for p in loads if p[3] <= addr < p[3] + p[5])
    text = lambda at: program[at:program.index(b"\0", at)].decode()
    loader = text(next(p[2] for p in parts if p[0] == 3))
    dynamic = next(p for p in parts if p[0] == 2)
    entries = [struct.unpack_from("<QQ", program, dynamic[2] + 16 * i) for i in range(dynamic[5] // 16)]
    strings = where(next(value for tag, value in entries if tag == 5))
    return [text(strings + value) for tag, value in entries if tag == 1], loader


def libraries(program):
    """{name: bytes} of every library that Node needs, also through other libraries."""
    names, loader = needed(program)
    if loader != f"/{LOADER_FOLDER}/{LOADER}":
        die(f"Node wants the loader {loader}, which this tool does not know")
    home = {name: package for package in PACKAGES for name in package[3]}
    todo, found, opened = names + [LOADER], {}, {}
    while todo:
        name = todo.pop()
        if name in found:
            continue
        if name not in home:
            die(f"Node needs the library {name}, and no package of this tool has it")
        deb, right_sha256, source, holds = home[name]
        if deb not in opened:
            urls = [url.format(source=source, name=deb) for url in ARCHIVES]
            data = fetch.fetch_file(deb, right_sha256, urls)
            opened[deb] = fetch.package_parts(data, ["./" + path for path in holds.values()])[1]
        found[name] = opened[deb]["./" + holds[name]]
        todo += needed_by_library(found[name])
    return found


def needed_by_library(data):
    """Like `needed`, for a library: it has no loader of its own."""
    head = struct.unpack_from("<16xHHIQQQIHHHHHH", data)
    parts = [struct.unpack_from("<IIQQQQQQ", data, head[4] + head[8] * i) for i in range(head[9])]
    if not any(p[0] == 3 for p in parts):
        loads = [p for p in parts if p[0] == 1]
        dynamic = next(p for p in parts if p[0] == 2)
        entries = [struct.unpack_from("<QQ", data, dynamic[2] + 16 * i) for i in range(dynamic[5] // 16)]
        base = next(value for tag, value in entries if tag == 5)
        strings = next(p[2] + base - p[3] for p in loads if p[3] <= base < p[3] + p[5])
        return [data[strings + v:data.index(b"\0", strings + v)].decode() for tag, v in entries if tag == 1]
    return needed(data)[0]


def put(inside, data, rights):
    """Writes a file of the seed, if it is not there already as it should be."""
    path = TREE / inside
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.is_symlink() or not path.is_file() or path.read_bytes() != data:
        if path.is_symlink() or path.exists():
            path.unlink()
        path.write_bytes(data)
    path.chmod(rights)


def build(args):
    for name in OWN_FILES:
        if not (TREE / name).is_file():
            die(f"seed/npm/{name} is missing. It is one of our own files and belongs to the repository.")
    wrong = fetch.check()
    if wrong:
        die("seed/busybox is not complete (" + wrong[0] + "): run python3 seed/fetch.py first")
    program, npm = find_node(args)
    which = {NODE_CONTRACT: "the file of appendix C of the contract", NODE_OFFICIAL: "the file of nodejs.org, NOT the one of appendix C"}
    chosen = which.get(fetch.sha256(program))
    if chosen is None:
        die(f"the Node file has SHA-256 {fetch.sha256(program)}, which this tool does not know. Refused.")
    if len(npm) != NPM_FILES or npm_sum(npm) != NPM_SUM:
        die(f"npm has {len(npm)} files with the sum {npm_sum(npm)}; the right one has {NPM_FILES} with {NPM_SUM}. Refused.")
    libs = libraries(program)

    # Start from nothing but our own files, so that nothing old stays.
    own = {name: (TREE / name).read_bytes() for name in OWN_FILES}
    for entry in TREE.iterdir():
        shutil.rmtree(entry) if entry.is_dir() and not entry.is_symlink() else entry.unlink()
    shutil.copytree(fetch.TREE, TREE, symlinks=True, dirs_exist_ok=True)
    for name, data in own.items():
        put(name, data, 0o644)
    put("usr/bin/node", program, 0o755)
    for path, (data, runs) in npm.items():
        put(f"{NPM_FOLDER}/{path}", data, 0o755 if runs else 0o644)
    for link, target in NPM_LINKS.items():
        os.symlink(target, TREE / link)
    for name, data in libs.items():
        put(f"{LOADER_FOLDER if name == LOADER else LIBRARY_FOLDER}/{name}", data, 0o755)
    # The same rights on every machine; the folders of seed/busybox have theirs already.
    for path, folders, _ in os.walk(TREE):
        for folder in folders:
            full = Path(path, folder)
            if not full.is_symlink() and not (fetch.TREE / full.relative_to(TREE)).is_dir():
                full.chmod(0o755)
    TREE.chmod(0o755)
    say(f"seed/npm is built: Node {NODE_VERSION} ({chosen}), npm with {NPM_FILES} files, {', '.join(sorted(libs))}")


def check():
    """Says what is wrong with seed/npm, without changing anything. Empty list = complete."""
    wrong = [f"{name} is missing" for name in OWN_FILES if not (TREE / name).is_file()]
    program = TREE / "usr/bin/node"
    if not program.is_file():
        return wrong + ["usr/bin/node is missing: run python3 seed/fetch_npm.py"]
    data = program.read_bytes()
    if fetch.sha256(data) not in (NODE_CONTRACT, NODE_OFFICIAL):
        wrong.append("usr/bin/node is not one of the two known files")
    if npm_sum(read_npm(TREE / NPM_FOLDER)) != NPM_SUM:
        wrong.append("npm is not the npm of the package")
    for name in needed(data)[0]:
        if not (TREE / LIBRARY_FOLDER / name).is_file() and name != LOADER:
            wrong.append(f"the library {name} is missing")
    if not (TREE / LOADER_FOLDER / LOADER).is_file():
        wrong.append("the loader is missing")
    for path, folders, files in os.walk(fetch.TREE):
        for name in folders + files:
            if not os.path.lexists(TREE / os.path.relpath(os.path.join(path, name), fetch.TREE)):
                wrong.append(f"{name} of seed/busybox is missing")
    for link, target in NPM_LINKS.items():
        if not (TREE / link).is_symlink() or os.readlink(TREE / link) != target:
            wrong.append(f"{link} is not the link to npm")
    if stat.S_IMODE((TREE / "tmp").stat().st_mode) != 0o1777:
        wrong.append("tmp has the wrong rights")
    return wrong


def main():
    parser = argparse.ArgumentParser(description="Builds seed/npm: BusyBox, Node, npm and the libraries they need.")
    parser.add_argument("--check", action="store_true", help="change nothing; say whether seed/npm is complete")
    parser.add_argument("--node", metavar="DIR", help="take Node and npm from this folder (bin/node, lib/node_modules/npm)")
    parser.add_argument("--official", action="store_true", help="take the package of nodejs.org in any case")
    args = parser.parse_args()
    if not args.check:
        build(args)
    wrong = check()
    for line in wrong:
        say(line)
    if wrong:
        die("seed/npm is not complete")
    if args.check:
        say("seed/npm is complete")


if __name__ == "__main__":
    main()
