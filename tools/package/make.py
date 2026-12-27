#!/usr/bin/env python3
"""Makes the folder that a person gets to try Pilot OS on their own PC, and a zip of it.

    python3 tools/package/make.py                       out/package/pilot-os-try/ and out/package/pilot-os-try.zip
    python3 tools/package/make.py --name pilot-os-3     another name for both
    python3 tools/package/make.py --mirror              for play.py: bench/mirror.py stands in the place of npm's registry

The person needs QEMU and Python 3, and nothing of this repository. The texts
for the person are in Albanian, because the only person who tries it now
speaks it. The part of LEXOME.txt for Claude Code is in English.

In the folder:

  LEXOME.txt                       what to do, step by step
  nis-*, demo-*, lidh-claude-*     start the PC; run a demonstration; add it to Claude Code
  demo-pagesa.py                   the demonstration with money: what waits for the owner, and what does not
  demo.py                          the one with work: npm install, a server, a power cut, a wrecked system
  banka.py, banka.pem              the test bank, and its key and certificate; made anew with bench/keys.py --new
  ura.py                           bench/bridge.py: an MCP client reaches the agent port through it
  disk.qcow2, vars.fd, firmware.fd the PC: its disk, its own small memory, and the firmware
  licencat/                        every program inside, its licence, and where its source is

World 0 has the files of seed/dev, our small server in /root/demo, and npm's
own store, so that the demonstration works without the internet, too. The
store holds the packages that this server needs: npm checks each one against
the sum in world/root/demo/package-lock.json. It is filled once from
registry.npmjs.org. World 0 can read from this registry, and pay at the test
bank on the PC of the person.

Needs: the folders that seed/fetch.py, fetch_npm.py and fetch_dev.py make, the
Ubuntu packages ovmf and qemu-utils, and dpkg-deb. Test the result with
"python3 tools/package/play.py FOLDER": it plays the person.
"""

import argparse
import io
import json
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
KEY = ROOT / "bench" / "keys" / "package.key"       # its public half is the pin in images/package.json
SEED = ROOT / "seed"
CACHE = SEED / ".cache"
TREE = SEED / "package"
OURS = HERE / "world"
FIRMWARE = Path("/usr/share/OVMF/OVMF_CODE_4M.fd")
FIRMWARE_LICENCE = Path("/usr/share/doc/ovmf/copyright")
COMMON = Path("/usr/share/common-licenses")


def say(message):
    print(f"make.py: {message}", flush=True)


def die(message):
    sys.exit(f"make.py: {message}")


def run(command, **options):
    done = subprocess.run([str(word) for word in command], **options)
    if done.returncode != 0:
        die(f"this command failed: {' '.join(str(word) for word in command)}")
    return done


def source():
    """Where the code of this copy of the repository is. Whatever stands before an @ is left out: it could be a password."""
    url = run(["git", "-C", ROOT, "remote", "get-url", "origin"], capture_output=True, text=True).stdout.strip()
    found = re.fullmatch(r"(?:https?://(?:[^/@]*@)?|git@)([\w.-]+)[/:]([\w./-]+?)(?:\.git)?/?", url)
    if not found:
        die("the address of the remote `origin` is not one that a person can open")
    return f"https://{found[1]}/{found[2]}"


def npm_store():
    """npm's store with every package of the demonstration. It is filled once for each package-lock.json."""
    lock = (OURS / "root/demo/package-lock.json").read_bytes()
    store, mark = CACHE / "package-store", CACHE / "package-store.lock"
    if store.is_dir() and mark.is_file() and mark.read_bytes() == lock:
        return store
    say("fetching the npm packages of the demonstration")
    shutil.rmtree(store, ignore_errors=True)
    with tempfile.TemporaryDirectory(dir=CACHE) as folder:
        npm = [SEED / "npm/usr/bin/node", SEED / "npm/usr/lib/node_modules/npm/bin/npm-cli.js", "--ignore-scripts", "--no-audit",
               "--no-fund", "--registry=https://registry.npmjs.org/", f"--userconfig={folder}/none", f"--cache={folder}/cache"]
        demo = Path(folder) / "demo"
        shutil.copytree(OURS / "root/demo", demo)
        run(npm + ["ci"], cwd=demo)
        shutil.rmtree(Path(folder) / "cache/_cacache/tmp", ignore_errors=True)
        shutil.move(Path(folder) / "cache/_cacache", store)
    mark.write_bytes(lock)
    return store


def world():
    """seed/package: the first files of world 0."""
    if not (SEED / "dev/bin/bash").is_file():
        die("seed/dev is not there. Run seed/fetch.py, seed/fetch_npm.py and seed/fetch_dev.py first")
    store = npm_store()
    shutil.rmtree(TREE, ignore_errors=True)
    shutil.copytree(SEED / "dev", TREE, symlinks=True)
    shutil.rmtree(TREE / "root/demo", ignore_errors=True)       # the small project of test W03
    shutil.copytree(OURS, TREE, dirs_exist_ok=True)
    shutil.copytree(store, TREE / "root/.npm/_cacache")


def write_text(to, text):
    """@SOURCE@ becomes the address of the code. Files that Windows opens get the line ends of Windows."""
    text = text.replace("@SOURCE@", source())
    if to.suffix in (".bat", ".txt"):
        text = text.replace("\n", "\r\n")
    to.write_bytes(text.encode())


def copyright_of(deb, name):
    """The licence file of a package: its bytes, or the name of the package to whose licence file it is a link."""
    done = run(["dpkg-deb", "--fsys-tarfile", deb], capture_output=True)
    with tarfile.open(fileobj=io.BytesIO(done.stdout)) as tar:
        for one in tar:
            if one.name in (f"./usr/share/doc/{name}/copyright", f"./usr/share/doc/{name}"):
                if one.issym():
                    return next(part for part in reversed(Path(one.linkname).parts) if part != "copyright")
                if one.isfile():
                    return tar.extractfile(one).read()
    die(f"the package {name} brings no licence file")


def licences(to):
    """The licence of every program inside, and where its source is."""
    to.mkdir()
    rows, links = [], {}
    for deb in sorted(CACHE.glob("*.deb")):
        def field(name, deb=deb):
            return run(["dpkg-deb", "-f", deb, name], capture_output=True, text=True).stdout.strip()
        name, version = field("Package"), field("Version")
        source = re.fullmatch(r"(\S+) \((.+)\)", field("Source")) or (None, field("Source") or name, version)
        found = copyright_of(deb, name)
        if isinstance(found, str):
            links[name] = found
        else:
            (to / f"{name}.txt").write_bytes(found)
        rows.append(f"  {name} {version}\n      https://launchpad.net/ubuntu/+source/{source[1]}/{source[2]}")
    for name, other in links.items():
        file = to / f"{other}.txt"
        # A package that is not inside, such as gcc-14-base: this computer has it, too.
        shutil.copyfile(file if file.is_file() else Path("/usr/share/doc") / other / "copyright", to / f"{name}.txt")
    with tarfile.open(next(CACHE.glob("node-*.tar.xz"))) as tar:
        top = tar.getnames()[0].split("/")[0]
        node = re.search(r"v[0-9.]+", top).group(0)
        (to / "node.txt").write_bytes(tar.extractfile(f"{top}/LICENSE").read())
        (to / "npm.txt").write_bytes(tar.extractfile(f"{top}/lib/node_modules/npm/LICENSE").read())
        npm = json.load(tar.extractfile(f"{top}/lib/node_modules/npm/package.json"))["version"]
    shutil.copyfile(FIRMWARE_LICENCE, to / "OVMF-firmware.txt")
    for text in ("GPL-1", "GPL-2", "GPL-3", "LGPL-2", "LGPL-2.1", "LGPL-3", "Apache-2.0", "Artistic"):
        shutil.copyfile(COMMON / text, to / f"{text}.txt")
    packages = json.loads((OURS / "root/demo/package-lock.json").read_text())["packages"]
    kinds = sorted({one["license"] for name, one in packages.items() if name})
    write_text(to / "LEXO.txt", f"""PROGRAMET BRENDA DHE LICENCAT E TYRE

Programet e Linux-it brenda jane te pandryshuara dhe falas. Secili ka licencen
e vet: skedari me emrin e tij ne kete dosje. Ato nuk jane pjese e Pilot OS.

The programs inside are unchanged files of Ubuntu 24.04 packages and of Node.js.
Each stands under its own licence: the file with its name in this folder. The full
source of each Ubuntu package is at the address under it:

{chr(10).join(rows)}

  node {node} and npm {npm}: https://nodejs.org/dist/{node}/node-{node}.tar.gz
  The {len(packages) - 1} packages in the npm store /root/.npm, among them express {packages["node_modules/express"]["version"]}, are under
      {", ".join(kinds)}. Each one holds its own licence file.
  firmware.fd is OVMF of the Ubuntu package ovmf: OVMF-firmware.txt

Vete Pilot OS nuk ka ende licence. Kodi: @SOURCE@
""")


def bank(to):
    """The key of the test bank and a certificate that it has made itself. The image tool has put the pin of this key on the disk."""
    done = run(["openssl", "req", "-x509", "-new", "-key", KEY, "-subj", "/CN=bank.test", "-days", "3650"], capture_output=True, text=True)
    to.write_text(done.stdout + KEY.read_text())


def pack(folder, to):
    """The zip. The right to run a file stays in it. The disk is compressed already."""
    to.unlink(missing_ok=True)
    with zipfile.ZipFile(to, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as whole:
        for file in sorted(folder.rglob("*")):
            if file.is_file():
                how = zipfile.ZIP_STORED if file.suffix == ".qcow2" else zipfile.ZIP_DEFLATED
                whole.write(file, file.relative_to(folder.parent), how)


def main():
    parser = argparse.ArgumentParser(description="Makes the folder with which a person tries Pilot OS.")
    parser.add_argument("--name", default="pilot-os-try", help="the name of the folder and of the zip")
    parser.add_argument("--mirror", action="store_true", help="for play.py: with bench/mirror.py in the place of the registry of npm")
    parser.add_argument("--qemu-img", default="qemu-img", metavar="FILE", help="the program qemu-img, if it is not installed")
    args = parser.parse_args()
    if shutil.which(args.qemu_img) is None:
        die(f"{args.qemu_img} is not there. It is in the package qemu-utils")

    world()
    image = "package-mirror" if args.mirror else "package"
    run([sys.executable, ROOT / "tools/build.py", image, "--ship"])
    out = ROOT / "out" / image
    to = out / args.name
    shutil.rmtree(to, ignore_errors=True)
    to.mkdir()
    for file in sorted((HERE / "files").iterdir()):
        write_text(to / file.name, file.read_text())
        (to / file.name).chmod(file.stat().st_mode & 0o777)
    shutil.copyfile(ROOT / "bench/bridge.py", to / "ura.py")
    shutil.copyfile(FIRMWARE, to / "firmware.fd")
    shutil.copyfile(out / "vars.fd", to / "vars.fd")
    run([args.qemu_img, "convert", "-c", "-O", "qcow2", out / "disk.img", to / "disk.qcow2"])
    bank(to / "banka.pem")
    licences(to / "licencat")
    whole = out / f"{args.name}.zip"
    pack(to, whole)
    say(f"built {to.relative_to(ROOT)}/ and {whole.name} ({whole.stat().st_size / 1e6:.1f} MB)")


if __name__ == "__main__":
    main()
