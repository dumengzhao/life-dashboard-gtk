#!/usr/bin/env bash
# 打 Debian/Ubuntu 安装包：dist/life-panel_<版本>_<架构>.deb
# 依赖：cargo、dpkg-deb（Ubuntu/Debian 自带），无需额外工具
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release
VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
ARCH=$(dpkg --print-architecture)
ROOT=dist/deb-root
OUT="dist/life-panel_${VERSION}_${ARCH}.deb"

rm -rf "$ROOT" "$OUT"
mkdir -p "$ROOT/DEBIAN" \
         "$ROOT/usr/bin" \
         "$ROOT/usr/lib/life-panel" \
         "$ROOT/usr/share/applications" \
         "$ROOT/usr/share/icons/hicolor/256x256/apps" \
         "$ROOT/usr/share/doc/life-panel" \
         "$ROOT/usr/lib/systemd/user"

install -m755 target/release/life-panel "$ROOT/usr/lib/life-panel/life-panel"
strip "$ROOT/usr/lib/life-panel/life-panel" 2>/dev/null || true

# 启动器：优先执行应用内更新写入的用户副本（无需 root 即可自更新）
cat > "$ROOT/usr/bin/life-panel" <<'WRAP'
#!/bin/sh
if [ -x "$HOME/.local/bin/life-panel" ]; then
    exec "$HOME/.local/bin/life-panel" "$@"
fi
SELF=$(readlink -f "$0" 2>/dev/null || echo "$0")
BIN="$(dirname "$SELF")/../lib/life-panel/life-panel"
if [ -x "$BIN" ]; then
    exec "$BIN" "$@"
fi
exec /usr/lib/life-panel/life-panel "$@"
WRAP
chmod 755 "$ROOT/usr/bin/life-panel"
cp packaging/life-panel.desktop "$ROOT/usr/share/applications/life-panel.desktop"
cp assets/icon.png "$ROOT/usr/share/icons/hicolor/256x256/apps/life-panel.png"
cp LICENSE "$ROOT/usr/share/doc/life-panel/copyright"
cp README.md "$ROOT/usr/share/doc/life-panel/README.md"

# 用户级 systemd 单元（systemctl --user enable life-panel 即可自启）
cat > "$ROOT/usr/lib/systemd/user/life-panel.service" <<'EOF'
[Unit]
Description=Life Dashboard 面板（GTK3）
After=graphical-session.target
PartOf=graphical-session.target

[Service]
ExecStart=/usr/bin/life-panel
Restart=always
RestartSec=3

[Install]
WantedBy=graphical-session.target
EOF

cat > "$ROOT/DEBIAN/control" <<EOF
Package: life-panel
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${ARCH}
Maintainer: dumengzhao <43394482+dumengzhao@users.noreply.github.com>
Depends: libgtk-3-0, libpango-1.0-0, libcairo2, libgdk-pixbuf-2.0-0, libfontconfig1
Recommends: fonts-noto-cjk
Homepage: https://github.com/dumengzhao/life-dashboard-gtk
Description: GTK3 原生桌面信息面板
 时钟、农历节气节日、月历、天气、7 日预报、12 小时走势、室内温湿度与十二生肖。
  天气数据源通过 ~/.config/life-panel/network.conf 配置，Home Assistant 通过 ha_api.conf 配置。
EOF

dpkg-deb --root-owner-group --build "$ROOT" "$OUT"
rm -rf "$ROOT"
ls -lh "$OUT"
