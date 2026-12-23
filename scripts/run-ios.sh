#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

PROJECT_PATH="$REPO_ROOT/apps/ios/SuperEditoriOSExample.xcodeproj"
BUILD_DIR="$REPO_ROOT/apps/ios/.build"
APP_BUNDLE="$BUILD_DIR/Debug-iphonesimulator/SuperEditoriOSExample.app"
BUNDLE_ID="com.supereditor.example.ios"
ARCH="$(uname -m)"

select_simulator_udid() {
    if [[ -n "${IOS_SIMULATOR_UDID:-}" ]]; then
        echo "$IOS_SIMULATOR_UDID"
        return 0
    fi

    /usr/bin/ruby -rjson -e '
        data = JSON.parse(`xcrun simctl list devices available -j`)
        ios_devices = data.fetch("devices", {})
            .select { |runtime, _| runtime.include?("SimRuntime.iOS") }
            .sort_by { |runtime, _| runtime }
            .reverse
            .flat_map { |_, list| list }
            .select { |d| d["isAvailable"] }

        booted = ios_devices.find { |d| d["state"] == "Booted" }
        iphone = ios_devices.find { |d| d["name"].start_with?("iPhone") }
        chosen = booted || iphone || ios_devices.first
        if chosen
            puts "#{chosen["udid"]}|#{chosen["name"]}|#{chosen["state"]}"
        end
    '
}

SIM_INFO="$(select_simulator_udid)"
if [[ -z "$SIM_INFO" ]]; then
    echo "Error: No available iOS Simulator devices found." >&2
    echo "Open Xcode -> Settings -> Components and install an iOS Simulator runtime." >&2
    exit 1
fi

if [[ "$SIM_INFO" == *"|"* ]]; then
    IFS='|' read -r SIM_UDID SIM_NAME SIM_STATE <<< "$SIM_INFO"
else
    SIM_UDID="$SIM_INFO"
    SIM_NAME="$SIM_INFO"
    SIM_STATE="Unknown"
fi

echo "==> Using iOS Simulator: $SIM_NAME ($SIM_UDID)"

if [[ "$SIM_STATE" != "Booted" ]]; then
    echo "==> Booting simulator..."
    xcrun simctl boot "$SIM_UDID" 2>/dev/null || true
fi

open -a Simulator --args -CurrentDeviceUDID "$SIM_UDID" >/dev/null 2>&1 || open -a Simulator
xcrun simctl bootstatus "$SIM_UDID" -b

echo "==> Building SuperEditoriOSExample ($ARCH simulator)..."
xcodebuild \
    -project "$PROJECT_PATH" \
    -target SuperEditoriOSExample \
    -configuration Debug \
    -sdk iphonesimulator \
    -arch "$ARCH" \
    ONLY_ACTIVE_ARCH=YES \
    CODE_SIGNING_ALLOWED=NO \
    SYMROOT="$BUILD_DIR" \
    OBJROOT="$BUILD_DIR/Intermediates" \
    build

echo "==> Installing onto $SIM_NAME..."
xcrun simctl install "$SIM_UDID" "$APP_BUNDLE"

echo "==> Launching $BUNDLE_ID..."
exec xcrun simctl launch --terminate-running-process --console "$SIM_UDID" "$BUNDLE_ID"
