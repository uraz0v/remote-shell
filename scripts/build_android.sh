#!/usr/bin/env bash
# === START: [2026-12-01] Скрипт сборки и подписи Android APK (arm64-v8a) для Xiaomi Pad 5 ===
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT_DIR"

export PATH="$HOME/.cargo/bin:$PATH"

if [ -d "/Applications/Android Studio.app/Contents/jbr/Contents/Home" ]; then
    export JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home"
    export PATH="$JAVA_HOME/bin:$PATH"
fi

ANDROID_SDK_ROOT="${ANDROID_SDK_ROOT:-$HOME/Library/Android/sdk}"
if [ ! -d "$ANDROID_SDK_ROOT" ]; then
    echo "Android SDK не найден в $ANDROID_SDK_ROOT" >&2
    exit 1
fi

if [ -z "${ANDROID_NDK_HOME:-}" ]; then
    if [ -d "$ANDROID_SDK_ROOT/ndk" ] && [ -n "$(ls -A "$ANDROID_SDK_ROOT/ndk" 2>/dev/null)" ]; then
        ANDROID_NDK_HOME="$(ls -d "$ANDROID_SDK_ROOT/ndk/"* | sort -V | tail -n 1)"
    elif [ -d "/opt/homebrew/share/android-ndk" ]; then
        ANDROID_NDK_HOME="/opt/homebrew/share/android-ndk"
    fi
fi

if [ -z "${ANDROID_NDK_HOME:-}" ] || [ ! -d "$ANDROID_NDK_HOME" ]; then
    echo "Android NDK не найден. Установите android-ndk." >&2
    exit 1
fi
export ANDROID_NDK_HOME

BUILD_TOOLS_DIR=""
for ver in 35.0.0 36.1.0 37.0.0; do
    if [ -d "$ANDROID_SDK_ROOT/build-tools/$ver" ]; then
        BUILD_TOOLS_DIR="$ANDROID_SDK_ROOT/build-tools/$ver"
        break
    fi
done
if [ -z "$BUILD_TOOLS_DIR" ]; then
    BUILD_TOOLS_DIR="$(ls -d "$ANDROID_SDK_ROOT/build-tools/"* | sort -V | tail -n 1)"
fi

ANDROID_JAR="$ANDROID_SDK_ROOT/platforms/android-35/android.jar"
if [ ! -f "$ANDROID_JAR" ]; then
    ANDROID_JAR="$(ls "$ANDROID_SDK_ROOT/platforms/android-"*/android.jar | sort -V | tail -n 1)"
fi

echo "Using ANDROID_SDK_ROOT=$ANDROID_SDK_ROOT"
echo "Using ANDROID_NDK_HOME=$ANDROID_NDK_HOME"
echo "Using BUILD_TOOLS_DIR=$BUILD_TOOLS_DIR"
echo "Using ANDROID_JAR=$ANDROID_JAR"

# 1. Компиляция Rust-библиотеки под arm64-v8a
mkdir -p android/jniLibs
cargo ndk -t arm64-v8a -P 26 -o android/jniLibs build --release --lib

SO_PATH="android/jniLibs/arm64-v8a/libssh_client.so"
if [ ! -f "$SO_PATH" ]; then
    echo "Не найден $SO_PATH" >&2
    exit 1
fi

# 2. Сборка Java-обвязки MainActivity и ресурсов APK
OUT_DIR="target/android"
WORK_DIR="$OUT_DIR/work"
rm -rf "$WORK_DIR"
mkdir -p "$WORK_DIR/res_flat" "$WORK_DIR/apk_stage/lib/arm64-v8a" "$WORK_DIR/java_classes"
trap 'rm -f "$WORK_DIR/release.keystore"' EXIT

# === START: [2026-12-08] Компиляция Java-классов Remote Shell (com.remoteshell.app) -> classes.dex (javac + d8) ===
javac --release 11 -classpath "$ANDROID_JAR" -d "$WORK_DIR/java_classes" \
    android/src/com/remoteshell/app/*.java
"$BUILD_TOOLS_DIR/d8" --min-api 26 --lib "$ANDROID_JAR" \
    --output "$WORK_DIR/apk_stage" \
    $(find "$WORK_DIR/java_classes" -name '*.class')
# === END: [2026-12-08] Компиляция Java-классов Remote Shell (com.remoteshell.app) -> classes.dex (javac + d8) ===

"$BUILD_TOOLS_DIR/aapt2" compile --dir android/res -o "$WORK_DIR/res_flat.zip"
# === START: [2026-12-18] Автоматические versionCode и versionName из Cargo.toml ===
VERSION_NAME="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
VERSION_NAME="${VERSION_NAME:-0.2.9}"
IFS='.' read -r V_MAJ V_MIN V_PAT <<< "${VERSION_NAME%%-*}"
VERSION_CODE=$(( ${V_MAJ:-0} * 10000 + ${V_MIN:-0} * 100 + ${V_PAT:-0} ))
if [ "$VERSION_CODE" -lt 10 ]; then VERSION_CODE=10; fi
# === END: [2026-12-18] Автоматические versionCode и versionName из Cargo.toml ===
"$BUILD_TOOLS_DIR/aapt2" link \
    -o "$WORK_DIR/unsigned.apk" \
    -I "$ANDROID_JAR" \
    --manifest android/AndroidManifest.xml \
    --replace-version \
    --version-code "$VERSION_CODE" \
    --version-name "$VERSION_NAME" \
    -R "$WORK_DIR/res_flat.zip" \
    --auto-add-overlay

cp "$SO_PATH" "$WORK_DIR/apk_stage/lib/arm64-v8a/libssh_client.so"
(cd "$WORK_DIR/apk_stage" && zip -q -r "$ROOT_DIR/$WORK_DIR/unsigned.apk" lib classes.dex)

"$BUILD_TOOLS_DIR/zipalign" -f -p 4 "$WORK_DIR/unsigned.apk" "$WORK_DIR/aligned.apk"

# === START: [2026-12-18] Подпись APK постоянным ключом из ANDROID_KEYSTORE_BASE64 (CI) или локальным debug.keystore ===
FINAL_APK="$OUT_DIR/Remote-Shell-arm64.apk"
if [ -n "${ANDROID_KEYSTORE_BASE64:-}" ]; then
    KEYSTORE="$WORK_DIR/release.keystore"
    python3 -c "import os,base64,sys; open(sys.argv[1],'wb').write(base64.b64decode(os.environ['ANDROID_KEYSTORE_BASE64']))" "$KEYSTORE"
    KS_PASS="${ANDROID_KEYSTORE_PASS:-android}"
    KEY_ALIAS="${ANDROID_KEY_ALIAS:-androiddebugkey}"
    KEY_PASS="${ANDROID_KEY_PASS:-$KS_PASS}"
else
    if [ "${REQUIRE_RELEASE_KEYSTORE:-}" = "1" ]; then
        echo "Отсутствует ANDROID_KEYSTORE_BASE64 при REQUIRE_RELEASE_KEYSTORE=1." >&2
        exit 1
    elif [ "${GITHUB_ACTIONS:-}" = "true" ]; then
        echo "::warning::ANDROID_KEYSTORE_BASE64 не задан — используется временный debug.keystore" >&2
    fi
    KEYSTORE="$HOME/.android/debug.keystore"
    if [ ! -f "$KEYSTORE" ]; then
        mkdir -p "$HOME/.android"
        keytool -genkeypair -v -keystore "$KEYSTORE" \
            -storepass android -alias androiddebugkey -keypass android \
            -keyalg RSA -keysize 2048 -validity 10000 \
            -dname "CN=Android Debug,O=Android,C=US"
    fi
    KS_PASS="android"
    KEY_ALIAS="androiddebugkey"
    KEY_PASS="android"
fi

export KS_PASS KEY_PASS
"$BUILD_TOOLS_DIR/apksigner" sign \
    --ks "$KEYSTORE" \
    --ks-pass env:KS_PASS \
    --key-pass env:KEY_PASS \
    --ks-key-alias "$KEY_ALIAS" \
    --out "$FINAL_APK" \
    "$WORK_DIR/aligned.apk"
rm -f "$WORK_DIR/release.keystore"
# === END: [2026-12-18] Подпись APK постоянным ключом из ANDROID_KEYSTORE_BASE64 (CI) или локальным debug.keystore ===

echo "Built APK: $ROOT_DIR/$FINAL_APK"
# === END: [2026-12-01] Скрипт сборки и подписи Android APK (arm64-v8a) для Xiaomi Pad 5 ===
