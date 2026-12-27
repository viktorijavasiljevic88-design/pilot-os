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
  usr/bin/{curl,jq,make,rg,sqlite3,openssl,file,tree,less,zip,unzip,lsof}
                                     and what else an agent likes to have
  usr/bin/perl                       Perl 5.38 with its smallest library
  usr/bin/*, usr/sbin/*              the usual commands of GNU (ls, cp, grep, sed,
                                     find, awk, tar, ...) and of procps (ps, pgrep, ...)
  bin/sh                             dash, as on Ubuntu
  lib/x86_64-linux-gnu/*             the shared libraries that these programs name

BusyBox stays for the commands that are not in this list. Where it has a name
that a program here has, too, the program here wins, in every folder: scripts
that call /bin/ls get the same one as those that call ls.

All of it comes from packages of Ubuntu 24.04, unchanged. Each package has its
SHA-256 written below, as the signed list of the archive gives it, and any
other file is refused. The packages are kept in seed/.cache/, and so is the
copyright file of each one. Git ignores that folder and everything made here;
seed/LICENCES names every file with its licence.

Left out, because a library or a program for it is not here:
  - git's programs for http:// and https:// (they need another build of
    libcurl; the way out of a world comes first), and gitweb, which is Perl;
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
    ("curl_8.5.0-2ubuntu10.17_amd64.deb", "b981dd27b940902363c8d29a508971b0158e910c80600fed8b4067bad7c52faa", "main/c/curl",
     {"usr/bin/curl": "usr/bin/curl"}),
    ("jq_1.7.1-3ubuntu0.24.04.4_amd64.deb", "afa803034086dfc969acde018c61c1962e01d699be180bb15a1c9bf01348a190", "main/j/jq",
     {"usr/bin/jq": "usr/bin/jq"}),
    ("make_4.3-4.1build2_amd64.deb", "1fe6a815b56c7b6e9ce4086a363f09444bbd0a0d30e230c453d0b78e44b57a99", "main/m/make-dfsg",
     {"usr/bin/make": "usr/bin/make"}),
    # The usual commands, as the GNU project and others make them. BusyBox has only the small forms.
    ("dash_0.5.12-6ubuntu5_amd64.deb", "e97728d8deaa51300255f0572bbd68b9549e0894a184c056dc420fc4e0ba0781", "main/d/dash",
     {"usr/bin/dash": "usr/bin/dash"}),
    ("coreutils_9.4-3ubuntu6.3_amd64.deb", "e1e9a17892be0cc83b7cea747edf331ffeb6d6c010b4db296e60d888e8e9274c", "main/c/coreutils",
     {"usr/bin/": "usr/bin/", "usr/sbin/": "usr/sbin/", "usr/libexec/coreutils/": "usr/libexec/coreutils/"}),
    ("findutils_4.9.0-5build1_amd64.deb", "96490acdee09245bb47ff4684dc59a7ac3b29619da868ef3e9d8323c61a02ac4", "main/f/findutils",
     {"usr/bin/": "usr/bin/"}),
    ("grep_3.11-4build1_amd64.deb", "fc0fdc5983ea3d3579ccf335e51dec69684a0dd9bb915734999c5733add9507a", "main/g/grep",
     {"usr/bin/": "usr/bin/"}),
    ("sed_4.9-2ubuntu0.24.04.1_amd64.deb", "5406c0950df2653be3d4acaf9f169c51d30cf4a617b63423e64d2853b0d72b5c", "main/s/sed",
     {"usr/bin/": "usr/bin/"}),
    ("gawk_5.2.1-2ubuntu0.1_amd64.deb", "baaf6853bea746485bff4ae0e506599b3c5093ebe6ec9b9584e4272f94f75b93", "main/g/gawk",
     {"usr/bin/gawk": "usr/bin/gawk"}),
    ("diffutils_3.10-1ubuntu0.1_amd64.deb", "c2acc7889f1d75986c40bee57c0875c02146a9c8833980abfb0a6c62c52301d3", "main/d/diffutils",
     {"usr/bin/": "usr/bin/"}),
    ("patch_2.7.6-7ubuntu0.24.04.2_amd64.deb", "a8741fed962a5999e88e93d41710c750efbca63ff2f47ee5e032bbbd8d526cf9", "main/p/patch",
     {"usr/bin/": "usr/bin/"}),
    ("tar_1.35+dfsg-3ubuntu0.5_amd64.deb", "179af9f65a1823b510bd298b4007b7948b339c939e5e2bd48c1d441051c4d8ef", "main/t/tar",
     {"usr/bin/": "usr/bin/"}),
    ("gzip_1.12-1ubuntu3.2_amd64.deb", "4067522fbffe22672e4cf683bfc32e4a304bc872cf76f10049ab36d1a9eedb91", "main/g/gzip",
     {"usr/bin/": "usr/bin/"}),
    ("bzip2_1.0.8-5.1ubuntu0.1_amd64.deb", "60fb79214dd8366fa39d7e69911294e72b9f1a4425a3d22f211359c8626e4b9e", "main/b/bzip2",
     {"usr/bin/": "usr/bin/"}),
    ("xz-utils_5.6.1+really5.4.5-1ubuntu0.4_amd64.deb", "18ef3c30308990626cfbda8b6336ef6ef5a412d1991bdad0cdaa226fd2041ffe", "main/x/xz-utils",
     {"usr/bin/": "usr/bin/"}),
    ("zip_3.0-13ubuntu0.3_amd64.deb", "f4a0f2b04dc371f4a0177ffabcbbcf4b5043a60b28a51419e80fabf2707361be", "main/z/zip",
     {"usr/bin/": "usr/bin/"}),
    ("unzip_6.0-28ubuntu4.1_amd64.deb", "a505b9d491386167bd8e14e3383315a4a7d6539e4406745901ccf009a7988271", "main/u/unzip",
     {"usr/bin/": "usr/bin/"}),
    ("procps_4.0.4-4ubuntu3.3_amd64.deb", "08d7baeff0285804178a8ed99b49514f210d38881bd118157cd9e222646c17a5", "main/p/procps",
     {"usr/bin/": "usr/bin/", "usr/sbin/": "usr/sbin/"}),
    ("psmisc_23.7-1build1_amd64.deb", "ae75f0d70fe6a6a9fe614aa2c90324e79866de14120cd7580a578eb3fac2079e", "main/p/psmisc",
     {"usr/bin/": "usr/bin/"}),
    ("lsof_4.95.0-1build3_amd64.deb", "46165f06b9568f9e2718f1fdd3d3a8db46aa597f5ff163c1d21c0d1daa12191d", "main/l/lsof",
     {"usr/bin/": "usr/bin/"}),
    ("file_5.45-3build1_amd64.deb", "17dae1d6e803d0304e318f451c8abf62cbd5bb2a0068300cdeea77c62075b895", "main/f/file",
     {"usr/bin/": "usr/bin/"}),
    ("libmagic-mgc_5.45-3build1_amd64.deb", "f0ed0e314a63ae1b7e5403d7e43a26c6e0c0ee69e9a305babcf9c6775607377a", "main/f/file",
     {"usr/lib/file/": "usr/lib/file/", "usr/share/misc/": "usr/share/misc/"}),
    ("tree_2.1.1-2ubuntu3.24.04.2_amd64.deb", "56edc302c11b1d35975ded0a38d52e98e82280b12a7a1c7a1b03e4772061731e", "universe/t/tree",
     {"usr/bin/": "usr/bin/"}),
    ("less_590-2ubuntu2.1_amd64.deb", "f26481c7f5e492e7536f9e75a9aa237f4772b637cdc933f356bc567e180b8a39", "main/l/less",
     {"usr/bin/less": "usr/bin/less"}),
    ("ripgrep_14.1.0-1_amd64.deb", "c5ae63c7bee915b1cfc9f0bd07c55b4ce7f2bcd1133cba4da56719aac26101a4", "universe/r/rust-ripgrep",
     {"usr/bin/": "usr/bin/"}),
    ("sqlite3_3.45.1-1ubuntu2.12_amd64.deb", "43a01e0e48a0bf999c608dacfe45470ae20b5460b07dd090ddc9a30d6f61daf0", "main/s/sqlite3",
     {"usr/bin/sqlite3": "usr/bin/sqlite3"}),
    ("openssl_3.0.13-0ubuntu3.18_amd64.deb", "613feb6d98ad1d1b11738063dd075c4d1695295f4fe62e6b28ea020bedb534cd", "main/o/openssl",
     {"usr/bin/openssl": "usr/bin/openssl", "etc/ssl/openssl.cnf": "etc/ssl/openssl.cnf", "usr/lib/ssl/openssl.cnf": "usr/lib/ssl/openssl.cnf"}),
    ("perl-base_5.38.2-3.2ubuntu0.9_amd64.deb", "ce5c683479917ff4b70b0b2f772820a80cbe4ac6860a84091d05a4cf5921eba7", "main/p/perl",
     {"usr/bin/perl": "usr/bin/perl", "usr/lib/x86_64-linux-gnu/perl-base/": "usr/lib/x86_64-linux-gnu/perl-base/"}),
    ("bsdextrautils_2.39.3-9ubuntu6.7_amd64.deb", "20cb0872c46d8d77ec3fca74fe1abfe92d9faf265b6484dd737d18021fc34eb2", "main/u/util-linux",
     {"usr/bin/": "usr/bin/"}),
    ("util-linux_2.39.3-9ubuntu6.7_amd64.deb", "87935e6e31f3619836c2976dfd3febf4c0f9a4a5b9c63a40adc77934f2ad5086", "main/u/util-linux",
     {"usr/bin/flock": "usr/bin/flock"}),
    ("libc-bin_2.39-0ubuntu8.14_amd64.deb", "0e0338d2f768c6956f36de80d2687a78f383039aed87858460480026529e712b", "main/g/glibc",
     {"usr/bin/ldd": "usr/bin/ldd", "usr/bin/getent": "usr/bin/getent", "usr/bin/getconf": "usr/bin/getconf"}),
    ("net-tools_2.10-0.1ubuntu4.4_amd64.deb", "548d7a207200d6712c9b8d0525d5eace23ef8b36415b0fe6522cfe890bc817e5", "main/n/net-tools",
     {"bin/netstat": "usr/bin/netstat"}),
    ("iproute2_6.1.0-1ubuntu6.4_amd64.deb", "f6c91ec6dba02f8965c88f901205c7db72bc8bf38ef1fdfaaee51030dfa145ea", "main/i/iproute2",
     {"bin/ss": "usr/bin/ss"}),
    # What the terminals can do. `top` and `less` do not start without it.
    ("ncurses-base_6.4+20240113-1ubuntu2.2_all.deb", "7a00fc1174fbc32ce68bfd2038ca4b8275dc2851f78e911180c0928534682b05", "main/n/ncurses",
     {"usr/share/terminfo/": "usr/share/terminfo/"}),
    ("ncurses-bin_6.4+20240113-1ubuntu2.2_amd64.deb", "897a9d87aebfd92ed47223faef6ce40fa19196309ee98cfd8479ed38e5f75773", "main/n/ncurses",
     {"usr/bin/tput": "usr/bin/tput"}),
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
    # For curl, and then for jq:
    ("libcurl4t64_8.5.0-2ubuntu10.17_amd64.deb", "02325919a8fcfda5f0cd5de7516409530adad2ef7e11cf1b7cf78afd33121c2c", "main/c/curl"),
    ("libbrotli1_1.1.0-2ubuntu0.1_amd64.deb", "70b188a86d81f30d7510aab30e25d638ed5037dded6691af1533952b71ac61de", "main/b/brotli"),
    ("libgssapi-krb5-2_1.20.1-6ubuntu2.13_amd64.deb", "5bb38941ee96cc3436a763375dfe68110fe82e22c7224c90c022a1e91d3bd70b", "main/k/krb5"),
    ("libkrb5-3_1.20.1-6ubuntu2.13_amd64.deb", "cea3315c6ad2ccc23082884a023cf6163a37ff6181521754238d6af14d18ff38", "main/k/krb5"),
    ("libk5crypto3_1.20.1-6ubuntu2.13_amd64.deb", "2abb8d4aefdb50dae8a0015ee982622e175532ccb02ea25ac8b966b6aadb0f4e", "main/k/krb5"),
    ("libkrb5support0_1.20.1-6ubuntu2.13_amd64.deb", "1e5bf53c5190b1074fe447d8fa2a8f2fffb2e0b625d55faf8ea76e2fa99f005a", "main/k/krb5"),
    ("libcom-err2_1.47.0-2.4~exp1ubuntu4.1_amd64.deb", "7ab24d3057dabf86db8f771ad6e43f073ed86b6b950d6e8ba22cb9fe6707bbc9", "main/e/e2fsprogs"),
    ("libkeyutils1_1.6.3-3build1_amd64.deb", "0679f198b0128179e46cdf956fb2022c23c758664c00bc8efa0382d509683a8a", "main/k/keyutils"),
    ("libidn2-0_2.3.7-2build1.1_amd64.deb", "46bfd10df095a23b65f58115de47a547c9a2d14627749bd0423ae78c14be77d3", "main/libi/libidn2"),
    ("libunistring5_1.1-2build1.1_amd64.deb", "203d7657b5f54633fba1a9c9b784d556ef83c9f6787b3185ba55a88e07b865a3", "main/libu/libunistring"),
    ("libldap2_2.6.10+dfsg-0ubuntu0.24.04.1_amd64.deb", "7f3f8e565401256f21d5aa562c9f92dbb63537b73aaea6283e4db5264f1598f4", "main/o/openldap"),
    ("libsasl2-2_2.1.28+dfsg1-5ubuntu3.2_amd64.deb", "6e9e95a9ff7b71109f059d0521663b6057e588409d76953e964276a82e06c8cb", "main/c/cyrus-sasl2"),
    ("libnghttp2-14_1.59.0-1ubuntu0.5_amd64.deb", "6df9ad33bf0962b5a1c290cf463920e5f1ca99a127e0084611faf8ddfa31d3c9", "main/n/nghttp2"),
    ("libpsl5t64_0.21.2-1.1build1_amd64.deb", "a6c85d1303ae90b6a3209d73c4f047f82c27cdc963c48adfd95dd7abca64f039", "main/libp/libpsl"),
    ("librtmp1_2.4+20151223.gitfa8646d.1-2build7_amd64.deb", "967a39dbc14236d1580ede01d80fd78444668572e716734e1ac66c175052594e", "main/r/rtmpdump"),
    ("libgnutls30t64_3.8.3-1.1ubuntu3.6_amd64.deb", "b8944756260c5ea6b7fac019745f931f905aa7a4df0763676b1b25c911b692e2", "main/g/gnutls28"),
    ("libhogweed6t64_3.9.1-2.2build1.1_amd64.deb", "a9b5f7e9d49ba9060e1c933567046fbc6feab6096799cbf550b7214dc9b0f49b", "main/n/nettle"),
    ("libnettle8t64_3.9.1-2.2build1.1_amd64.deb", "6d97fbc1972633083f08f51ccab433606c97bbceb897c631c66495117ca3406f", "main/n/nettle"),
    ("libgmp10_6.3.0+dfsg-2ubuntu6.1_amd64.deb", "285f8a505dfa8e1b33f357a9d8d3477ad35bf18c0b34771a6df4c25923f3ae0d", "main/g/gmp"),
    ("libp11-kit0_0.25.3-4ubuntu2.2_amd64.deb", "e7c58aeac19d89f5f1492dfaa52b8623bcd56edc40983f5243ad56d94f477bf2", "main/p/p11-kit"),
    ("libtasn1-6_4.19.0-3ubuntu0.24.04.2_amd64.deb", "f82c9ad142f952ea523bda5bfca7bb0802af3a50b8c0f0dd9ec18cdfa104bde7", "main/libt/libtasn1-6"),
    ("libssh-4_0.10.6-2ubuntu0.6_amd64.deb", "f9b019abe7ccae2d618108305f2f14eec8e52377623cbee1bcb11494a93156e2", "main/libs/libssh"),
    ("libzstd1_1.5.5+dfsg2-2ubuntu0.1_amd64.deb", "e1fde746dfc7e66f0606c2d4e2c55c8f1f430f37ac3a634680ba77e73c114bdb", "main/libz/libzstd"),
    ("libjq1_1.7.1-3ubuntu0.24.04.4_amd64.deb", "12ac7f0f3e8bc0a284c4be21d6f7f1e69e06f998e1988119a7c03262ae561be6", "main/j/jq"),
    ("libonig5_6.9.9-1build1_amd64.deb", "605f42287d2bcb6c84f5a02377c7cd777090c5e857259a4030a571989f19dde2", "main/libo/libonig"),
    # For the GNU tools and what stands beside them:
    ("libacl1_2.3.2-1build1.1_amd64.deb", "f2bfd3f8f00413d5f1f04fc723063803c56ac0f1e0efae3bc41f2d7276972ec3", "main/a/acl"),
    ("libattr1_2.5.2-1ubuntu0.1_amd64.deb", "a99e2e2dfcefbc0e9c99fdc0b284c8b35eaa58744163aaed476de1c93d3c4ef4", "main/a/attr"),
    ("libselinux1_3.5-2ubuntu2.1_amd64.deb", "6abaa6c26f46ef17764c4a753e0e84de1cdadde5634fd2987621fdc617988d19", "main/libs/libselinux"),
    ("libmpfr6_4.2.1-1build1.1_amd64.deb", "aebc1c8b69a1f98bb43dfc268daecd181116dbf40b13ee4e822eb4bdd52b493a", "main/m/mpfr4"),
    ("libsigsegv2_2.14-1ubuntu2_amd64.deb", "889f338bea4ebfd999939d946da4ac0a45668264a5aae78e023feeb0529505b8", "main/libs/libsigsegv"),
    ("libproc2-0_4.0.4-4ubuntu3.3_amd64.deb", "8a73e2656ddcdb078e06e20abb5a92b182145e12376a9a9282db8374da34d228", "main/p/procps"),
    ("libsystemd0_255.4-1ubuntu8.19_amd64.deb", "341983d7034366a9c2f34c2288805404802f2011032ffcdbcadb3194edbf161e", "main/s/systemd"),
    ("libcap2_2.66-5ubuntu2.4_amd64.deb", "23c627c77c66552a658e62852f244f4946dc543898e0ec5428d5dc6bffde2d6a", "main/libc/libcap2"),
    ("libgcrypt20_1.10.3-2ubuntu0.2_amd64.deb", "957b9eeaa83cf6f2d5d5d76dbb8aa31d3297e6781d8a02fa08dcc897ae650a0b", "main/libg/libgcrypt20"),
    ("libgpg-error0_1.47-3build2.1_amd64.deb", "93654ee8180a73a0363f25c51dc673d67cbabcbecd164187b8a2deb54d007aef", "main/libg/libgpg-error"),
    ("liblz4-1_1.9.4-1build1.1_amd64.deb", "319331270d5cc52d5ebffe51c941d7b01b432bc402c2924b557209a64d4ecbad", "main/l/lz4"),
    ("libmagic1t64_5.45-3build1_amd64.deb", "fc2319f342c437e044ccf854e0c95bd472a7eb0b9363e1f76ad1524ab04df68e", "main/f/file"),
    ("libsmartcols1_2.39.3-9ubuntu6.7_amd64.deb", "d14cc8058ed0a3722294ea14019ac079b7040ab9e160bd67cb5cd04f2fd7d3ad", "main/u/util-linux"),
    ("libtirpc3t64_1.3.4+ds-1.1build1_amd64.deb", "3a3cd37160399ab235fdf2f13159fd288940abb9660e0ed1afb418b44c73d43a", "main/libt/libtirpc"),
    ("libmnl0_1.0.5-2build1_amd64.deb", "5170658bf0eaf54a8c7d53061ca6b47a6cf33a83543a75fa521de7046cb7197a", "main/libm/libmnl"),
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
    # The shell of BusyBox runs its own commands, whatever PATH says. This one looks in PATH, as scripts expect.
    "bin/sh": "../usr/bin/dash",
    "usr/bin/awk": "gawk",
}
# How many files and links this tool adds to seed/npm, and one sum over all of them (see `sum_of`).
ADDED = 1758
ADDED_SUM = "d708275f0d341ea18071b147e28d48d70fc73d157304a64eb6b093d17f28b2ae"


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
    added.update(over_busybox(added))
    return added | libraries([what[0] for what in added.values() if isinstance(what, tuple)])


def over_busybox(added):
    """Links for the names that BusyBox has in another folder: its /bin/ls becomes the new /usr/bin/ls."""
    new = {path.rsplit("/", 1)[1]: path for path in added if path.startswith(("usr/bin/", "usr/sbin/"))}
    links = {}
    for folder in ("bin", "sbin", "usr/bin", "usr/sbin"):
        for old in (fetch_npm.TREE / folder).iterdir():
            place = f"{folder}/{old.name}"
            if old.name in new and place not in added and old.is_symlink() and os.readlink(old) == "/bin/busybox":
                links[place] = f"/{new[old.name]}"
    return links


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
        there = fetch_npm.TREE / place
        if name not in home:
            if there.is_file():
                continue  # one that only seed/npm brings, such as libgcc_s.so.1
            die(f"the library {name} is needed, and no package of this tool has it")
        todo += fetch_npm.needed_by_library(home[name])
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
    say(f"seed/dev is built: seed/npm with the tools of an agent, {len(added)} files and links more")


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
    parser = argparse.ArgumentParser(description="Builds seed/dev: seed/npm with bash, git, Python and the other tools of an agent.")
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
