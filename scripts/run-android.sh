#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

ANDROID_APP_DIR="$REPO_ROOT/apps/android"
APK_PATH="$ANDROID_APP_DIR/app/build/outputs/apk/debug/app-debug.apk"
APP_ID="com.supereditor.example"
MAIN_ACTIVITY="$APP_ID/.MainActivity"

# Resolve ANDROID_HOME
if [[ -z "${ANDROID_HOME:-}" ]]; then
    for candidate in \
        "${ANDROID_SDK_ROOT:-}" \
        "$HOME/Library/Android/sdk" \
        "/Volumes/Dock-Drive/Dev-Libs/Android/sdk"
    do
        if [[ -n "$candidate" && -d "$candidate" ]]; then
            export ANDROID_HOME="$candidate"
            break
        fi
    done
fi

if [[ -z "${ANDROID_HOME:-}" || ! -d "$ANDROID_HOME" ]]; then
    echo "Error: ANDROID_HOME is not set and Android SDK could not be found." >&2
    exit 1
fi

# Resolve JAVA_HOME (falling back to Android Studio / RustRover bundled JBR)
if [[ -z "${JAVA_HOME:-}" ]]; then
    if JAVA_FROM_SYS="$(/usr/libexec/java_home 2>/dev/null)"; then
        export JAVA_HOME="$JAVA_FROM_SYS"
    else
        for candidate in \
            "/Applications/Android Studio.app/Contents/jbr/Contents/Home" \
            "/Applications/RustRover.app/Contents/jbr/Contents/Home"
        do
            if [[ -x "$candidate/bin/java" ]]; then
                export JAVA_HOME="$candidate"
                break
            fi
        done
    fi
fi

if [[ -z "${JAVA_HOME:-}" || ! -x "$JAVA_HOME/bin/java" ]]; then
    echo "Error: Could not find a Java runtime (set JAVA_HOME or install Android Studio / JDK)." >&2
    exit 1
fi

ADB="$ANDROID_HOME/platform-tools/adb"
EMULATOR="$ANDROID_HOME/emulator/emulator"

if [[ ! -x "$ADB" ]]; then
    echo "Error: adb not found at $ADB" >&2
    exit 1
fi

echo "==> Building Android debug APK (JAVA_HOME=$JAVA_HOME)..."
(
    cd "$ANDROID_APP_DIR"
    ./gradlew :app:assembleDebug
)

find_online_device() {
    "$ADB" devices | awk 'NR > 1 && $2 == "device" { print $1; exit }'
}

SERIAL="${ANDROID_SERIAL:-$(find_online_device)}"

if [[ -z "$SERIAL" ]]; then
    if [[ ! -x "$EMULATOR" ]]; then
        echo "Error: No connected Android device and emulator binary not found at $EMULATOR." >&2
        exit 1
    fi

    AVD_NAME="${ANDROID_AVD:-$("$EMULATOR" -list-avds | head -n 1)}"
    if [[ -z "$AVD_NAME" ]]; then
        ARCH_ABI="arm64-v8a"
        if [[ "$(uname -m)" != "arm64" ]]; then
            ARCH_ABI="x86_64"
        fi
        cat >&2 <<EOF
Error: No Android device is connected and no Android Virtual Device (AVD) exists yet.

Create an emulator in Android Studio (Tools -> Device Manager -> Create Device), or run:
  JAVA_HOME="$JAVA_HOME" "$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" "system-images;android-36;google_apis;$ARCH_ABI"
  echo no | JAVA_HOME="$JAVA_HOME" "$ANDROID_HOME/cmdline-tools/latest/bin/avdmanager" create avd -n Pixel_API_36 -k "system-images;android-36;google_apis;$ARCH_ABI" -d pixel_8

Then re-run this configuration.
EOF
        exit 1
    fi

    echo "==> Booting Android emulator: $AVD_NAME..."
    nohup "$EMULATOR" -avd "$AVD_NAME" >/tmp/super_editor_android_emulator.log 2>&1 &

    echo "==> Waiting for emulator to connect..."
    "$ADB" wait-for-device
    SERIAL="$(find_online_device)"

    echo "==> Waiting for Android boot to complete on $SERIAL..."
    until [[ "$("$ADB" -s "$SERIAL" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == "1" ]]; do
        sleep 2
    done
    # Dismiss lock screen if present.
    "$ADB" -s "$SERIAL" shell input keyevent 82 >/dev/null 2>&1 || true
fi

echo "==> Installing APK onto $SERIAL..."
"$ADB" -s "$SERIAL" install -r "$APK_PATH"

echo "==> Launching $MAIN_ACTIVITY..."
"$ADB" -s "$SERIAL" shell am start -W -n "$MAIN_ACTIVITY"
