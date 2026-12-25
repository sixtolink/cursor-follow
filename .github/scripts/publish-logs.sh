#!/usr/bin/env bash
# 失败时把本 job 的 cargo 日志提交到 ci-logs 分支（Actions 日志接口要登录；分支文件可匿名读）。
# 读取：https://raw.githubusercontent.com/sixtolink/cursor-follow/ci-logs/logs/<sha7>-<RUNNER_OS>-cargo-test.log
set -u
sha7="${GITHUB_SHA::7}"; os="${RUNNER_OS:-unknown}"
# 先把日志挪到工作树之外，再清工作树（否则会连日志一起删掉）
tmp=$(mktemp -d); n=0
for f in cargo-test.log cargo-build.log; do if [ -s "$f" ]; then cp "$f" "$tmp/${sha7}-${os}-${f}"; n=$((n+1)); fi; done
if [ "$n" = 0 ]; then echo "no logs to publish"; rm -rf "$tmp"; exit 0; fi
git config user.name ci-log; git config user.email ci-log@users.noreply.github.com
git fetch --depth=1 origin ci-logs || true
git checkout -q -B ci-logs FETCH_HEAD 2>/dev/null || git checkout -q --orphan ci-logs
git ls-files -z | xargs -0 -r git rm -q --cached
find . -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf {} +
mkdir -p logs; cp "$tmp"/* logs/; rm -rf "$tmp"
(cd logs && ls -t | tail -n +41 | xargs -r rm -f)
git add logs; git commit -q -m "log ${sha7} ${os}" || { echo "nothing to commit"; exit 0; }
for i in 1 2 3; do if git push -q origin HEAD:ci-logs; then echo "published logs/${sha7}-${os}-*.log to ci-logs"; exit 0; fi
  git fetch -q origin ci-logs && git reset -q --soft FETCH_HEAD && git add logs && git commit -q -m "log ${sha7} ${os}"; done
echo 'publish failed'; exit 0
