#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

PROJECT_PATH="$REPO_ROOT/apps/macos/SuperEditorMacOSExample.xcodeproj"
BUILD_DIR="$REPO_ROOT/apps/macos/.build"
APP_BUNDLE="$BUILD_DIR/Debug/SuperEditorMacOSExample.app"
APP_BINARY="$APP_BUNDLE/Contents/MacOS/SuperEditorMacOSExample"
ARCH="$(uname -m)"

echo "==> Building SuperEditorMacOSExample ($ARCH)..."
xcodebuild \
    -project "$PROJECT_PATH" \
    -target SuperEditorMacOSExample \
    -configuration Debug \
    -sdk macosx \
    -arch "$ARCH" \
    ONLY_ACTIVE_ARCH=YES \
    CODE_SIGNING_ALLOWED=NO \
    SYMROOT="$BUILD_DIR" \
    OBJROOT="$BUILD_DIR/Intermediates" \
    build

echo "==> Launching SuperEditorMacOSExample..."
exec "$APP_BINARY"
