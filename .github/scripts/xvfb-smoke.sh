#!/usr/bin/env bash
# Xvfb + xcompmgr 冒烟（docs/架构/平台抽象层.md §8 任务 8）：猫必须活过 3 秒；第二实例（单实例守卫）必须以 0 退出。
# 用法：xvfb-run -a -s "-screen 0 1280x1024x24+32" bash .github/scripts/xvfb-smoke.sh <binary>
set -u
bin=$1
log="$(dirname "$bin")/smoke-cat.log"
xcompmgr >/dev/null 2>&1 & cm=$!
sleep 1
"$bin" >"$log" 2>&1 & pid=$!
sleep 3
if ! kill -0 "$pid" 2>/dev/null; then
  echo 'cat exited within 3s:'; cat "$log"; kill "$cm" 2>/dev/null; exit 1
fi
"$bin" >/dev/null 2>&1; second=$?
kill "$pid" 2>/dev/null; wait "$pid" 2>/dev/null
kill "$cm" 2>/dev/null
echo "first instance alive after 3s; second instance exit=$second; stderr of first instance:"; cat "$log"
[ "$second" = "0" ]
