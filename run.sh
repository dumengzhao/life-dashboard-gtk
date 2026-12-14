#!/bin/sh
# Life Dashboard（GTK3 版）启动脚本
# 用法：./run.sh            普通窗口
#       ./run.sh --full     全屏常驻（面板用法）
set -e
cd "$(dirname "$0")"
BIN=./target/release/life-panel
[ -x "$BIN" ] || cargo build --release
if [ "$1" = "--full" ]; then
    exec "$BIN" --full
fi
exec "$BIN"
