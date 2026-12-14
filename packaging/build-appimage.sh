#!/usr/bin/env bash
# 打 Linux AppImage：dist/LifeDashboard-x86_64.AppImage
# 依赖：cargo、curl、系统 GTK3（AppImage 内不打包 GTK，体积 ~2 MB）
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release
VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
APP=dist/AppDir
OUT=dist/LifeDashboard-x86_64.AppImage

rm -rf "$APP"
mkdir -p "$APP/usr/bin" "$APP/usr/share/applications" \
         "$APP/usr/share/icons/hicolor/256x256/apps" "$APP/usr/share/metainfo"
install -m755 target/release/life-panel "$APP/usr/bin/life-panel"
strip "$APP/usr/bin/life-panel" 2>/dev/null || true

cat > "$APP/life-panel.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Life Dashboard
Comment=时钟 / 农历 / 天气 / 温湿度 桌面面板
Exec=life-panel
Icon=life-panel
Terminal=false
Categories=Utility;
Keywords=clock;calendar;weather;dashboard;
EOF
cp "$APP/life-panel.desktop" "$APP/usr/share/applications/"

cat > "$APP/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
PATH="$HERE/usr/bin:$PATH"
export PATH
exec "$HERE/usr/bin/life-panel" "$@"
EOF
chmod +x "$APP/AppRun"

cp assets/icon.png "$APP/life-panel.png"
cp assets/icon.png "$APP/usr/share/icons/hicolor/256x256/apps/life-panel.png"

cat > "$APP/usr/share/metainfo/life-panel.appdata.xml" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<component type="desktop-application">
  <id>com.life.webapp.panel</id>
  <name>Life Dashboard</name>
  <summary>时钟 / 农历 / 天气 / 温湿度桌面面板</summary>
  <metadata_license>CC0-1.0</metadata_license>
  <project_license>MIT</project_license>
  <description>
    <p>常驻桌面的信息面板：实时时钟、农历节气节日、月历、当前天气、7 日预报、12 小时走势、室内温湿度与十二生肖。</p>
  </description>
  <launchable type="desktop-id">life-panel.desktop</launchable>
  <releases><release version="$VERSION" date="$(date +%Y-%m-%d)"/></releases>
</component>
EOF

TOOL="${XDG_CACHE_HOME:-$HOME/.cache}/appimagetool-x86_64.AppImage"
if [ ! -x "$TOOL" ]; then
    mkdir -p "$(dirname "$TOOL")"
    curl -fsSL -o "$TOOL" \
        https://github.com/AppImage/AppImageKit/releases/download/continuous/appimagetool-x86_64.AppImage
    chmod +x "$TOOL"
fi

rm -f "$OUT"
# 无 FUSE 的机器用 EXTRACT_AND_RUN 也能打包
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$TOOL" --no-appstream "$APP" "$OUT"
rm -rf "$APP"   # 中间产物不留在 dist 里

ls -lh "$OUT"
