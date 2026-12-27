#!/usr/bin/env python3
"""Fetches BusyBox, checks it, and builds seed/busybox: the first files of a world.

    python3 seed/fetch.py            fetch, check, build the folder, prove appendix B
    python3 seed/fetch.py --check    change nothing; say whether the folder is complete
    python3 seed/fetch.py --no-prove build the folder, but do not run the shell test

What it does, in this order:

1. Fetches the Ubuntu package busybox-static 1:1.36.1-6ubuntu3.1 (contract,
   appendix C). The package must have the SHA-256 written below, and the
   program inside it must have the SHA-256 of the contract. Any other file is
   refused. The package is kept in seed/.cache/, which git ignores.
2. Builds seed/busybox, the root folder of a world's first files:
     bin/busybox                the program, unchanged
     bin/sh, usr/bin/awk, ...   one link to /bin/busybox for every applet,
                                at the place that `busybox --list-full` names
     tmp (rights 1777), var/pilot/out, dev, proc     empty folders
   Our own files are already there and are kept in git:
     root/shell-test.sh         appendix B of the contract, byte for byte
     etc/passwd, etc/group      one user: root
     etc/hosts                  localhost; the world kernel writes the places (8.6)
     etc/nsswitch.conf          "hosts: files" (8.6)
     etc/os-release             the name of the system (8.6)
   Rights are made the same on every machine: folders 755 (tmp 1777, root 700),
   files 644, bin/busybox 755.
3. Proves appendix B on real Linux: runs /bin/sh /root/shell-test.sh with the
   fetched BusyBox in a private copy of the folder (chroot) and compares the
   output with the 111 bytes of the contract.

Needs: python3, and dpkg-deb or zstd to open the package. Step 3 needs root:
it uses chroot, it makes /dev/null and the other devices of a world in the
private copy, and where it can it gives the command a /proc of its own
(`unshare`). Under sudo, all that it made then belongs to the person who called,
so that no later command needs root.
"""

import argparse
import hashlib
import io
import os
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
from pathlib import Path

SEED = Path(__file__).resolve().parent
ROOT = SEED.parent
TREE = SEED / "busybox"
CACHE = SEED / ".cache"

# Contract, appendix C.
PACKAGE = "busybox-static_1.36.1-6ubuntu3.1_amd64.deb"
PACKAGE_VERSION = "1:1.36.1-6ubuntu3.1"
PACKAGE_SHA256 = "944b2728f53ceb3916cec2c962873c9951e612408099601751db2a0a5d81e0ed"
BUSYBOX_SHA256 = "dbac288c29ba568459550a2da9e7ae0ded6b1fc728ee9fad3044c44e62d6ac14"
# The C library that is linked into this BusyBox (field Built-Using of the package).
BUILT_USING = "glibc (= 2.39-0ubuntu8.2)"
MIRRORS = [
    "http://archive.ubuntu.com/ubuntu/pool/main/b/busybox/",
    "http://security.ubuntu.com/ubuntu/pool/main/b/busybox/",
]

# Contract, appendix B: what shell-test.sh must print.
OUTPUT_LEN = 111
OUTPUT_SHA256 = "3482ae9b7bffff5dadec67e50e9352f5c555d83cbf4e8616da3b9210fec04e09"

# Our own files in seed/busybox. They are in git. Everything else is made here.
OWN_FILES = ["root/shell-test.sh", "etc/passwd", "etc/group", "etc/hosts", "etc/nsswitch.conf", "etc/os-release"]
# Folders that the links live in. fetch.py owns them completely.
LINK_FOLDERS = ["bin", "sbin", "usr/bin", "usr/sbin"]
# Empty folders, with their rights.
EMPTY_FOLDERS = {"tmp": 0o1777, "var/pilot/out": 0o755, "dev": 0o755, "proc": 0o755}
FOLDER_RIGHTS = {"root": 0o700, "tmp": 0o1777}
# The environment of a command, the same in a world (the hand) and on Linux (the tests).
ENV = {"PATH": "/usr/sbin:/usr/bin:/sbin:/bin", "HOME": "/root"}


def die(message):
    sys.exit(f"fetch.py: {message}")


def say(message):
    print(f"fetch.py: {message}", flush=True)


def sha256(data):
    return hashlib.sha256(data).hexdigest()


# ---------------------------------------------------------------------------
# 1. The package
# ---------------------------------------------------------------------------

def fetch_file(name, right_sha256, urls):
    """The bytes of a file: from seed/.cache if it is the right one, else from the first address that has it."""
    kept = CACHE / name
    if kept.is_file():
        data = kept.read_bytes()
        if sha256(data) == right_sha256:
            say(f"using the kept file seed/.cache/{name}")
            return data
        say(f"the kept file {name} is not the right one; fetching it again")
    problems = []
    for url in urls:
        try:
            with urllib.request.urlopen(url, timeout=60) as answer:
                data = answer.read()
        except OSError as e:
            problems.append(f"{url}: {e}")
            continue
        if sha256(data) != right_sha256:
            problems.append(f"{url}: SHA-256 is {sha256(data)}, not {right_sha256}. Refused.")
            continue
        CACHE.mkdir(exist_ok=True)
        kept.write_bytes(data)
        say(f"fetched {url} ({len(data)} bytes)")
        return data
    die(f"could not fetch {name}:\n  " + "\n  ".join(problems))


def fetch_package():
    """The bytes of the BusyBox package."""
    return fetch_file(PACKAGE, PACKAGE_SHA256, [mirror + PACKAGE for mirror in MIRRORS])


def ar_members(data):
    """The files inside a Debian package, which is an `ar` archive."""
    if data[:8] != b"!<arch>\n":
        die("the package is not an ar archive")
    at, members = 8, {}
    while at + 60 <= len(data):
        head = data[at:at + 60]
        name = head[:16].decode("ascii").strip().rstrip("/")
        size = int(head[48:58].decode("ascii").strip())
        members[name] = data[at + 60:at + 60 + size]
        at += 60 + size + (size & 1)
    return members


def unpacked(name, packed):
    """A tar file of the package, unpacked. Ubuntu packs with zstd."""
    if name.endswith(".tar"):
        return packed
    if name.endswith(".gz"):
        import gzip
        return gzip.decompress(packed)
    if name.endswith(".xz"):
        import lzma
        return lzma.decompress(packed)
    if name.endswith(".zst"):
        try:
            from compression import zstd  # Python 3.14 and later
            return zstd.decompress(packed)
        except ImportError:
            pass
        for tool in (["zstd", "-dc"], ["unzstd", "-c"]):
            if shutil.which(tool[0]):
                return subprocess.run(tool, input=packed, capture_output=True, check=True).stdout
        die("cannot open the package: install zstd or dpkg, or use Python 3.14")
    die(f"cannot open the package: unknown packing {name}")


def opened_package(deb):
    """(control text, the files of a package as one tar). Nothing is written to disk but a temporary copy."""
    members = ar_members(deb)
    control = data_tar = None
    if shutil.which("dpkg-deb"):
        with tempfile.NamedTemporaryFile(dir=CACHE if CACHE.is_dir() else None, suffix=".deb") as f:
            f.write(deb)
            f.flush()
            control = subprocess.run(["dpkg-deb", "-f", f.name], capture_output=True, check=True).stdout.decode()
            data_tar = subprocess.run(["dpkg-deb", "--fsys-tarfile", f.name], capture_output=True, check=True).stdout
    else:
        for name, packed in members.items():
            if name.startswith("control.tar"):
                with tarfile.open(fileobj=io.BytesIO(unpacked(name, packed))) as tar:
                    control = tar.extractfile("./control").read().decode()
            if name.startswith("data.tar"):
                data_tar = unpacked(name, packed)
    if control is None or data_tar is None:
        die("the package has no control or data part")
    return control, data_tar


def package_parts(deb, paths):
    """Gives (control text, {path: bytes}) for the files of a package that we need."""
    wanted = {path: None for path in paths}
    control, data_tar = opened_package(deb)
    with tarfile.open(fileobj=io.BytesIO(data_tar)) as tar:
        for member in tar:
            if member.name in wanted and member.isfile():
                wanted[member.name] = tar.extractfile(member).read()
    for path, data in wanted.items():
        if data is None:
            die(f"the package does not hold {path}")
    return control, wanted


def package_tree(deb):
    """All files and links of a package: {path: (bytes, may it run) or the target of the link}."""
    found = {}
    with tarfile.open(fileobj=io.BytesIO(opened_package(deb)[1])) as tar:
        for member in tar:
            path = member.name.removeprefix("./")
            if member.isfile():
                found[path] = (tar.extractfile(member).read(), bool(member.mode & 0o100))
            elif member.issym():
                found[path] = member.linkname
            elif member.islnk():
                found[path] = found[member.linkname.removeprefix("./")]  # one more name of a file before it
    return found


def checked_busybox():
    """The BusyBox program of the contract, or the tool stops."""
    control, parts = package_parts(fetch_package(), ["./usr/bin/busybox", "./usr/share/doc/busybox-static/copyright"])
    fields = dict(line.split(": ", 1) for line in control.splitlines() if ": " in line and not line.startswith(" "))
    if fields.get("Version") != PACKAGE_VERSION:
        die(f"the package has version {fields.get('Version')}, not {PACKAGE_VERSION}. Refused.")
    if fields.get("Built-Using") != BUILT_USING:
        die(f"the package was built with {fields.get('Built-Using')}, not {BUILT_USING}. seed/LICENCES would be wrong. Refused.")
    program = parts["./usr/bin/busybox"]
    if sha256(program) != BUSYBOX_SHA256:
        die(f"the program has SHA-256 {sha256(program)}, not {BUSYBOX_SHA256}. Refused.")
    CACHE.mkdir(exist_ok=True)
    (CACHE / "busybox-static.copyright").write_bytes(parts["./usr/share/doc/busybox-static/copyright"])
    return program


# ---------------------------------------------------------------------------
# 2. The folder
# ---------------------------------------------------------------------------

def contract_text(what):
    """A code block of appendix B in the contract, or None if the contract is not there."""
    contract = ROOT / "docs" / "first-version.md"
    if not contract.is_file():
        return None
    found = re.search(what + r".*?```(?:sh)?\n(.*?)```", contract.read_text(), re.S)
    return found.group(1).encode() if found else None


def check_own_files():
    for name in OWN_FILES:
        if not (TREE / name).is_file():
            die(f"seed/busybox/{name} is missing. It is one of our own files and belongs to the repository.")
    script = contract_text(r"\*\*B\. `shell-test\.sh`\*\*")
    if script is None:
        say("docs/first-version.md not found: cannot compare shell-test.sh with appendix B")
    elif script != (TREE / "root/shell-test.sh").read_bytes():
        die("seed/busybox/root/shell-test.sh is not the text of appendix B of the contract")
    printed = contract_text(r"It must print \(111 bytes")
    if printed is not None and (len(printed) != OUTPUT_LEN or sha256(printed) != OUTPUT_SHA256):
        die("the output in appendix B of the contract is not the one this tool expects")


def applets(program_path):
    """The places of all applets, as `busybox --list-full` prints them, without the program itself."""
    done = subprocess.run([str(program_path), "--list-full"], capture_output=True, stdin=subprocess.PIPE, check=True)
    names = [line for line in done.stdout.decode().splitlines() if line and line != "bin/busybox"]
    for name in names:
        if name.startswith("/") or ".." in name.split("/"):
            die(f"odd applet place {name!r}")
    return sorted(names)


def build(program):
    check_own_files()
    for folder in LINK_FOLDERS:
        (TREE / folder).mkdir(parents=True, exist_ok=True)
    target = TREE / "bin/busybox"
    if not target.is_file() or target.is_symlink() or target.read_bytes() != program:
        if target.is_symlink() or target.exists():
            target.unlink()
        target.write_bytes(program)
    target.chmod(0o755)
    names = applets(target)
    wanted = set(names)
    # Take away what does not belong into the folders of the links.
    for folder in LINK_FOLDERS:
        for entry in (TREE / folder).iterdir():
            inside = str(entry.relative_to(TREE))
            if inside in wanted or inside == "bin/busybox" or inside == "usr/bin" or inside == "usr/sbin":
                continue
            if entry.is_dir() and not entry.is_symlink():
                shutil.rmtree(entry)
            else:
                entry.unlink()
    for name in names:
        link = TREE / name
        link.parent.mkdir(parents=True, exist_ok=True)
        if link.is_symlink() and os.readlink(link) == "/bin/busybox":
            continue
        if link.is_symlink() or link.exists():
            link.unlink()
        os.symlink("/bin/busybox", link)
    for folder, rights in EMPTY_FOLDERS.items():
        (TREE / folder).mkdir(parents=True, exist_ok=True)
    # The same rights on every machine.
    for path, folders, files in os.walk(TREE):
        inside = os.path.relpath(path, TREE)
        os.chmod(path, FOLDER_RIGHTS.get(inside, EMPTY_FOLDERS.get(inside, 0o755)))
        for name in files:
            full = os.path.join(path, name)
            if not os.path.islink(full):
                os.chmod(full, 0o755 if os.path.relpath(full, TREE) == "bin/busybox" else 0o644)
    say(f"seed/busybox is built: bin/busybox, {len(names)} links, {len(OWN_FILES)} own files")
    return names


def check():
    """Says what is wrong with seed/busybox, without changing anything. Empty list = complete."""
    wrong = []
    for name in OWN_FILES:
        if not (TREE / name).is_file():
            wrong.append(f"{name} is missing")
    program = TREE / "bin/busybox"
    if not program.is_file() or program.is_symlink():
        return wrong + ["bin/busybox is missing: run python3 seed/fetch.py"]
    if sha256(program.read_bytes()) != BUSYBOX_SHA256:
        return wrong + ["bin/busybox is not the file of the contract"]
    for name in applets(program):
        link = TREE / name
        if not link.is_symlink() or os.readlink(link) != "/bin/busybox":
            wrong.append(f"{name} is not a link to /bin/busybox")
    for folder, rights in EMPTY_FOLDERS.items():
        path = TREE / folder
        if not path.is_dir():
            wrong.append(f"the folder {folder} is missing")
        elif any(path.iterdir()):
            wrong.append(f"the folder {folder} is not empty")
        elif stat.S_IMODE(path.stat().st_mode) != rights:
            wrong.append(f"the folder {folder} has rights {stat.S_IMODE(path.stat().st_mode):o}, not {rights:o}")
    return wrong


# ---------------------------------------------------------------------------
# 3. Appendix B on real Linux
# ---------------------------------------------------------------------------

def has_namespaces(tree):
    """True if this machine lets us give a command its own list of processes and its own /proc."""
    if has_namespaces.answer is None:
        try:
            probe = subprocess.run(["unshare", "--mount", "--pid", "--fork", f"--mount-proc={tree}/proc", "chroot", tree, "/bin/true"],
                                   env=ENV, stdin=subprocess.PIPE, capture_output=True, timeout=20)
            has_namespaces.answer = probe.returncode == 0
        except (OSError, subprocess.TimeoutExpired):
            has_namespaces.answer = False
        if not has_namespaces.answer:
            say("note: no private process list on this machine (unshare failed); commands on Linux run without /proc")
    return has_namespaces.answer


has_namespaces.answer = None


def run_in_private_root(tree, argv, cwd="/root", seconds=60):
    """Runs a command with `tree` as its whole file system. Gives (exit code, output).

    The command gets an empty input, and its output and errors in one stream,
    as the `run` tool of a world gives them (contract, 8.8). Where the machine
    allows it, the command also gets what it has in a world: a /proc of its
    own, in which only its own processes are, and a parent with process id 1.
    For that it runs in a mount and a process namespace of its own
    (`unshare`); both end with the command, and nothing is mounted outside.
    A signal that ends the command shows as 128 + its number, as in a world.
    """
    if has_namespaces(tree):
        # Process 1 in there is a small shell that starts the command and passes its exit code on.
        # It leaves no trace in the environment of the command (OLDPWD, and SHLVL counts from 0).
        inside = ["/bin/sh", "-c", 'cd "$0" || exit 126; unset OLDPWD; SHLVL=0 "$@"; exit $?', cwd] + argv
        command = ["unshare", "--mount", "--pid", "--fork", "--kill-child", f"--mount-proc={tree}/proc", "chroot", tree] + inside
        child = subprocess.Popen(command, env=ENV, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    else:
        def enter():
            os.chroot(tree)
            os.chdir(cwd)

        child = subprocess.Popen(argv, preexec_fn=enter, env=ENV, stdin=subprocess.PIPE,
                                 stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    try:
        output, _ = child.communicate(b"", timeout=seconds)
    except subprocess.TimeoutExpired:
        child.kill()  # the process we started; --kill-child takes the command with it
        child.communicate()
        die(f"{' '.join(argv)} did not end within {seconds} s")
    code = child.returncode
    return (128 - code if code < 0 else code), output


# The devices that a world kernel gives in /dev (contract, 8.6) and that Linux
# has too: name, major, minor. /dev/world exists only in a world.
DEVICES = [("null", 1, 3), ("zero", 1, 5), ("full", 1, 7), ("random", 1, 8), ("urandom", 1, 9), ("tty", 5, 0)]
DEVICE_LINKS = {"fd": "/proc/self/fd", "stdin": "/proc/self/fd/0", "stdout": "/proc/self/fd/1", "stderr": "/proc/self/fd/2"}


def private_root(to, tree=TREE):
    """Makes a private copy of a seed folder at `to`, with the devices of a world in /dev.

    The shell needs /dev/null: it gives it as input to every command that it
    starts in the background. Making a device needs root (CAP_MKNOD).
    Big files (the Node program) are not copied: the copy has one more name
    for them. So a command that changes a big file in place would change the seed.
    """
    def copy(source, target, **_):
        if os.path.getsize(source) > 16 << 20:
            os.link(source, target)
        else:
            shutil.copy2(source, target)

    shutil.copytree(tree, to, symlinks=True, copy_function=copy)
    for name, major, minor in DEVICES:
        os.mknod(os.path.join(to, "dev", name), stat.S_IFCHR | 0o666, os.makedev(major, minor))
        os.chmod(os.path.join(to, "dev", name), 0o666)
    for name, target in DEVICE_LINKS.items():
        os.symlink(target, os.path.join(to, "dev", name))
    os.mkdir(os.path.join(to, "dev", "shm"))
    os.chmod(os.path.join(to, "dev", "shm"), 0o1777)
    return to


def prove():
    """Runs shell-test.sh with the fetched BusyBox on this Linux, in a private copy of the folder."""
    work = ROOT / "out" / "world"
    work.mkdir(parents=True, exist_ok=True)
    private = Path(tempfile.mkdtemp(prefix="prove-", dir=work))
    try:
        try:
            tree = private_root(str(private / "root"))
            code, output = run_in_private_root(tree, ["/bin/sh", "/root/shell-test.sh"])
        except PermissionError:
            die("cannot prove appendix B here: no right to chroot or to make /dev/null. Run as root, or use --no-prove and say so.")
    finally:
        shutil.rmtree(private, ignore_errors=True)
    if code != 0 or len(output) != OUTPUT_LEN or sha256(output) != OUTPUT_SHA256:
        sys.stdout.write(output.decode(errors="replace"))
        die(f"appendix B FAILED on this Linux: exit code {code}, {len(output)} bytes, SHA-256 {sha256(output)}")
    say(f"appendix B on this Linux: exit code 0, {len(output)} bytes, SHA-256 {sha256(output)}: as the contract says")


def give_back(*folders):
    """Under sudo: these folders, with all in them, belong to the person who called. Else nothing."""
    user, group = os.environ.get("SUDO_UID"), os.environ.get("SUDO_GID")
    if os.geteuid() != 0 or user is None or group is None:
        return
    for folder in folders:
        for path in [folder, *folder.rglob("*")]:
            os.chown(path, int(user), int(group), follow_symlinks=False)


def main():
    parser = argparse.ArgumentParser(description="Fetches BusyBox and builds seed/busybox.")
    parser.add_argument("--check", action="store_true", help="change nothing; say whether seed/busybox is complete")
    parser.add_argument("--no-prove", action="store_true", help="do not run the shell test on this Linux")
    args = parser.parse_args()
    if args.check:
        wrong = check()
        for line in wrong:
            say(line)
        if wrong:
            die("seed/busybox is not complete")
        say("seed/busybox is complete")
        return
    try:
        build(checked_busybox())
        wrong = check()
        if wrong:
            die("seed/busybox is wrong after building it: " + "; ".join(wrong))
        if not args.no_prove:
            prove()
    finally:
        give_back(*(folder for folder in (CACHE, TREE, ROOT / "out") if folder.is_dir()))


if __name__ == "__main__":
    main()
