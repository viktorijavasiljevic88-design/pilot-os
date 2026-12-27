#!/bin/bash
# git: a project from init to gc, with branches, a conflict, a clone and a bare server folder.
export HOME=/tmp/home GIT_AUTHOR_NAME=Someone GIT_AUTHOR_EMAIL=some@example.com GIT_COMMITTER_NAME=Someone GIT_COMMITTER_EMAIL=some@example.com
export GIT_AUTHOR_DATE='2026-01-02T03:04:05+0000' GIT_COMMITTER_DATE='2026-01-02T03:04:05+0000' GIT_PAGER=cat TZ=UTC
mkdir -p $HOME /tmp/p && cd /tmp/p
git config --global init.defaultBranch main; git config --global advice.detachedHead false; git config --global gc.auto 0
git init; git status --short --branch
printf 'one\ntwo\nthree\n' > a.txt; mkdir -p src; i=0; while [ $i -lt 60 ]; do echo "line $i" > src/f$i.txt; i=$((i+1)); done
ln -s a.txt link; printf '#!/bin/sh\necho hi\n' > run.sh; chmod +x run.sh; echo '*.tmp' > .gitignore; echo x > no.tmp
git add .; git commit -q -m 'first'; git log --oneline; git ls-files -s | head -4
printf 'one\nTWO\nthree\n' > a.txt; git diff; git commit -qam 'second'; git show --stat --format=%s
git switch -q -c side HEAD~1; printf 'one\n2\nthree\n' > a.txt; git commit -qam 'on the side'; git switch -q main
git merge side; echo "merge gives $?"; cat a.txt; printf 'one\nTWO 2\nthree\n' > a.txt; git add a.txt; git commit -qm 'merged'; git log --graph --oneline --all
git tag -a v1 -m 'version 1'; git describe; git rm -q src/f1.txt; git mv src/f2.txt src/moved.txt; git status --short; git stash -q; git status --short; git stash pop -q --index; git commit -qm 'third'
git switch -q -c feature HEAD~1; echo new > new.txt; git add new.txt; git commit -qm 'new file'; git rebase -q main; git log --oneline | head -3; git switch -q main; git merge -q feature; git branch -d feature
git clone -q --bare . /tmp/server.git; git clone -q /tmp/server.git /tmp/q; cd /tmp/q; echo more >> a.txt; git commit -qam 'from the clone'; git push -q origin main; echo "push gives $?"
cd /tmp/p; git remote add origin /tmp/server.git; git fetch -q origin; git merge -q --ff-only origin/main; git log -1 --format='%s %h'
git blame -s a.txt; git grep -n 'line 1' | head -3; git archive --format=tar HEAD | tar t | wc -l; git bundle create -q /tmp/b HEAD; git bundle verify -q /tmp/b; echo "bundle gives $?"
git worktree add -q /tmp/w HEAD~2; ls /tmp/w | head -3; git worktree list | sed 's/ .*//'; git worktree remove /tmp/w
git gc -q; git count-objects -v | grep -E 'count|packs'; git fsck --full; echo "fsck gives $?"; git rev-parse HEAD; git status --short
git cherry-pick HEAD~20 2>&1 | head -2; git reset -q --hard HEAD~1; git reflog | head -2; git clean -fdxq; ls; git config --list --show-origin | head -3
printf '#!/bin/sh\necho "the hook runs"\n' > .git/hooks/pre-commit; chmod +x .git/hooks/pre-commit; echo z > z; git add z; git commit -m 'with a hook'
rm -rf /tmp/p /tmp/q /tmp/server.git /tmp/home /tmp/b
