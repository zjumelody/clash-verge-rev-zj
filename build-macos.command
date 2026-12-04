#!/bin/bash
# ZJ 定制：macOS 双击打包脚本。
# 本地没有 updater 签名私钥，所以这里关闭 updater 产物；支持完整打包或仅打包 .app，并备份当前已安装版本。
set -euo pipefail

cd "$(dirname "$0")"

# Finder 双击时 PATH 通常比终端里短，补齐常见安装位置。
export PATH="$HOME/.asdf/shims:$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$HOME/.cargo/bin:$PATH"
export NODE_OPTIONS="--max-old-space-size=4096"

pause() {
  echo
  read -r -n 1 -s -p "按任意键关闭窗口…" || true
  echo
}

on_exit() {
  status=$?
  if [ "$status" -ne 0 ]; then
    echo
    echo "打包失败（退出码 ${status}）。请查看上面的错误信息。"
    pause
  fi
}
trap on_exit EXIT

backup_installed_app() {
  local installed_app="/Applications/Clash Verge.app"
  local backup_root="$1"

  if [ ! -d "$installed_app" ]; then
    echo "未在 /Applications 中发现 Clash Verge.app，跳过备份。"
    return 0
  fi

  local app_version=""
  if [ -f "$installed_app/Contents/Info.plist" ]; then
    app_version="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$installed_app/Contents/Info.plist" 2>/dev/null || true)"
    app_version="$(printf '%s' "$app_version" | tr -cd 'A-Za-z0-9._-')"
  fi

  local timestamp
  timestamp="$(date '+%Y%m%d-%H%M%S')"
  local backup_name="${timestamp}${app_version:+-v${app_version}}"
  local backup_dest="$backup_root/$backup_name"

  echo "检测到已安装版本：${installed_app}${app_version:+ (v${app_version})}"
  echo "正在备份到：${backup_dest}/Clash Verge.app"
  mkdir -p "$backup_dest"
  if ditto "$installed_app" "$backup_dest/Clash Verge.app"; then
    echo "备份完成：${backup_dest}/Clash Verge.app"
  else
    echo "警告：备份 /Applications/Clash Verge.app 失败，请手动确认权限或磁盘空间。"
  fi
}

BUILD_MODE=""
while true; do
  echo "请选择打包方式："
  echo "  1) 完整打包（.app + .dmg）"
  echo "  2) 仅打包 .app（完成后打开输出目录，方便手动拖拽替换）"
  read -r -p "请输入选项 [1/2]: " choice || exit 1
  case "$choice" in
    1)
      BUILD_MODE="all"
      break
      ;;
    2)
      BUILD_MODE="app"
      break
      ;;
    *)
      echo "无效输入，请输入 1 或 2。"
      echo
      ;;
  esac
done
echo

if ! command -v pnpm >/dev/null 2>&1; then
  echo "找不到 pnpm。请先安装 Node.js 和 pnpm，然后重新双击本脚本。"
  exit 1
fi

if [ ! -d node_modules ] || [ ! -f node_modules/.modules.yaml ] || [ pnpm-lock.yaml -nt node_modules/.modules.yaml ]; then
  echo "正在安装/同步前端依赖…"
  pnpm install --frozen-lockfile
fi

# 系统服务是独立版本：拉取上游代码后 Cargo.toml 里的 clash_verge_service_ipc
# 版本可能已经升级，但 src-tauri/resources 下的服务二进制不会随 git 更新
# （该目录被 .gitignore 忽略）。继续用旧二进制安装，会一直提示
# "Service helper version or protocol mismatch"。
SERVICE_VERSION="$(sed -nE 's/^clash_verge_service_ipc[[:space:]]*=.*version[[:space:]]*=[[:space:]]*"([^"]+)".*/\1/p' src-tauri/Cargo.toml Cargo.toml | head -n 1)"
SERVICE_STAMP="node_modules/.verge/.zj-service-version"
NEED_PREBUILD=0

if [ -z "$(find src-tauri/sidecar -maxdepth 1 -name 'verge-mihomo-*' -print -quit 2>/dev/null)" ] ||
  [ ! -x src-tauri/resources/clash-verge-service ] ||
  [ ! -f src-tauri/resources/Country.mmdb ] ||
  [ ! -f src-tauri/resources/set_dns.sh ] ||
  [ ! -f src-tauri/resources/unset_dns.sh ]; then
  NEED_PREBUILD=1
elif [ -n "$SERVICE_VERSION" ] && {
  [ ! -f "$SERVICE_STAMP" ] ||
    [ "$(cat "$SERVICE_STAMP")" != "$SERVICE_VERSION" ]
}; then
  NEED_PREBUILD=1
fi

if [ "$NEED_PREBUILD" -eq 1 ]; then
  echo "正在准备平台资源（Mihomo 核心 / 系统服务 ${SERVICE_VERSION:-未知版本}）…"
  pnpm prebuild
  if [ -n "$SERVICE_VERSION" ]; then
    mkdir -p "$(dirname "$SERVICE_STAMP")"
    printf '%s\n' "$SERVICE_VERSION" > "$SERVICE_STAMP"
  fi
fi

# 上游有时只升级 Rust 侧 tauri-plugin-* 而未同步升级前端 @tauri-apps/plugin-*，
# 加上 --ignore-version-mismatches 避免为解决打包检查而改动上游依赖文件。
TAURI_BUILD_ARGS=(
  --ignore-version-mismatches
  --config '{"bundle":{"createUpdaterArtifacts":false}}'
)

if [ "$BUILD_MODE" = "app" ]; then
  echo "开始打包 Clash Verge（仅 .app，首次编译可能需要较长时间）…"
  echo
  pnpm tauri build --bundles app "${TAURI_BUILD_ARGS[@]}"
else
  echo "开始打包 Clash Verge（.app + .dmg，首次编译可能需要较长时间）…"
  echo
  pnpm tauri build "${TAURI_BUILD_ARGS[@]}"
fi

BUNDLE_DIR="$(pwd)/target/release/bundle"
APP_DIR="$BUNDLE_DIR/macos"
DMG_DIR="$BUNDLE_DIR/dmg"
BACKUP_DIR="$BUNDLE_DIR/backup"

echo
backup_installed_app "$BACKUP_DIR"

echo
echo "打包完成。产物："
find "$APP_DIR" -maxdepth 1 -name '*.app' -print 2>/dev/null || true
if [ "$BUILD_MODE" = "all" ]; then
  find "$DMG_DIR" -maxdepth 1 -name '*.dmg' -print 2>/dev/null || true
fi

open "$APP_DIR" 2>/dev/null || true
if [ "$BUILD_MODE" = "all" ] && [ -d "$DMG_DIR" ]; then
  open "$DMG_DIR" 2>/dev/null || true
fi
pause
