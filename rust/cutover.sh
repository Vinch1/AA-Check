#!/bin/sh
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/.." && pwd)
FRONT_DOOR="$REPO/rust/android/app"
JNI_SRC="$FRONT_DOOR/jniLibs"
JNI_DST="$REPO/android/app/src/main/jniLibs"
NDK=/Users/leo/Library/Android/sdk/ndk/26.1.10909125
ADB=/Users/leo/Library/Android/sdk/platform-tools/adb
ABIS="arm64-v8a armeabi-v7a x86_64"

checklist() {
    cat <<'CHECK'
User-only cutover checklist:
1. Set ServerConfig.baseUrl in android/app/src/main/kotlin/com/aacheck/app/core/AppContainer.kt
   to http://10.0.2.2:8080/ for an emulator or your Mac's LAN URL for a physical device.
2. Start the backend you want to talk to; use `rust/backend/start.sh` for the pure Rust backend
   (or the original `backend/./gradlew bootRun`). Do not run both on port 8080.
3. Log in, open a travel card and confirm image URLs and WebSocket refresh still work.
   Check logcat for FATAL EXCEPTION.
4. Keep the WsClient.kt WebSocket URL fix. Do not revert it to ServerConfig.wsUrl.toHttpUrlOrNull().
5. Do not delete or replace android/ or backend/ originals, and do not switch live traffic.
6. Scope: only ServerConfig.absoluteUrl/wsUrl are live Rust callers. Compose,
   lifecycle, live HTTP/WS and ViewModels remain Kotlin; runTheme/runUi stay available in
   the front door but are not live callers yet.
CHECK
}

if [ "${1:-}" = "--checklist" ]; then
    checklist
    exit 0
fi

if [ "$#" -ne 0 ]; then
    echo "usage: $0 [--checklist]" >&2
    exit 2
fi

command -v rust-anything >/dev/null 2>&1 || {
    echo "rust-anything is not on PATH; install it and run 'rust-anything setup'." >&2
    exit 1
}
[ -d "$NDK" ] || { echo "Android NDK not found: $NDK" >&2; exit 1; }
[ -f "$REPO/android/gradlew" ] || { echo "gradlew not found in $REPO/android" >&2; exit 1; }

echo "Building libapp.so for $ABIS ..."
rust-anything build "$FRONT_DOOR" --profile android --ndk "$NDK"

mkdir -p "$JNI_DST"
for abi in $ABIS; do
    src="$JNI_SRC/$abi/libapp.so"
    dst="$JNI_DST/$abi/libapp.so"
    [ -f "$src" ] || { echo "missing native library: $src" >&2; exit 1; }
    mkdir -p "$(dirname "$dst")"
    if ! cmp -s "$src" "$dst"; then
        cp "$src" "$dst"
        echo "installed $dst"
    fi
done

echo "Installing the debug APK ..."
(cd "$REPO/android" && ./gradlew :app:installDebug)

if [ -x "$ADB" ]; then
    if "$ADB" shell am start -n com.aacheck.app/.MainActivity >/dev/null 2>&1; then
        echo "Launched com.aacheck.app/.MainActivity"
    else
        echo "No device available for launch; install succeeded on the build host." >&2
    fi
else
    echo "adb not executable at $ADB; skipped launch check." >&2
fi

checklist
