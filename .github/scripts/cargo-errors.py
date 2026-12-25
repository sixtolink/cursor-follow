#!/usr/bin/env python3
"""把 cargo --message-format=short 的输出里的报错转成 GitHub ::error 注解（日志接口要登录，Hub 只能读注解）。
用法：python cargo-errors.py <log> [--tests]   --tests 同时把失败测试与 panic 位置发出来。"""
import re
import sys

path = sys.argv[1]
tests = "--tests" in sys.argv
sent = 0


def emit(message, file=None, line=None, col=None):
    global sent
    if sent >= 10:  # GitHub 每 step 只保留前 10 条同级别注解
        return
    sent += 1
    if file and line:
        print(f"::error file={file},line={line},col={col or 1}::{message[:300]}")
    else:
        print(f"::error::{message[:300]}")


for raw in open(path, encoding="utf-8", errors="replace"):
    line = raw.rstrip()
    m = re.match(r"^(.+?):(\d+):(\d+): error: (.*)$", line.strip())
    if m:
        emit(m.group(4), m.group(1), m.group(2), m.group(3))
        continue
    if line.startswith("error:") or line.startswith("error["):
        emit(line.strip())
    elif tests and line.startswith("test ") and line.endswith("FAILED"):
        emit(line.strip())
    elif tests and "panicked at" in line:
        emit(line.strip())
    elif tests and ("test result:" in line or "running " in line[:40] and line.endswith("tests")):
        print(f"::notice::{line.strip()[:300]}")

if sent == 0:
    # 没识别出报错行：把最后 20 行发出来，避免盲修。
    tail = open(path, encoding="utf-8", errors="replace").read().splitlines()[-20:]
    emit(" | ".join(t.rstrip() for t in tail) or "(empty log)")

sys.exit(0)
