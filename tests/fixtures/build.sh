#!/bin/sh
# Builds the test apps; see README.md.
set -eu
cd "$(dirname "$0")"
tools=${ANDROID_BUILD_TOOLS:?} platform=${ANDROID_PLATFORM:?}/android.jar
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

keytool -genkeypair -keystore "$work/key" -storepass password -alias test \
    -keyalg RSA -keysize 2048 -validity 10000 -dname CN=Test 2>/dev/null
keytool -genkeypair -keystore "$work/other" -storepass password -alias test \
    -keyalg EC -groupname secp256r1 -validity 10000 -dname CN=Other 2>/dev/null
sign() { "$tools/apksigner" sign --ks "$work/key" --ks-pass pass:password --v1-signing-enabled false --v4-signing-enabled false "$1"; }

javac --release 11 -cp "$platform" -d "$work/classes" src/base/java/Hello.java
"$tools/d8" --release --min-api 26 --lib "$platform" --output "$work" "$work"/classes/org/example/hello/*.class
"$tools/aapt2" compile --dir src/base/res -o "$work/res.zip"

# base NAME MIN-SDK OPTION... : the app without native code
base() {
    name=$1
    sed "s/@MIN_SDK@/$2/" src/base/AndroidManifest.xml >"$work/AndroidManifest.xml"
    shift 2
    "$tools/aapt2" link -I "$platform" --manifest "$work/AndroidManifest.xml" -o "$work/$name" "$@" "$work/res.zip"
    (cd "$work" && zip -q "$name" classes.dex)
}
# library APK ABI: adds a native library, which the app never loads
library() {
    mkdir -p "$work/lib/$2" && echo "not real code" >"$work/lib/$2/libhello.so"
    (cd "$work" && zip -q "$1" "lib/$2/libhello.so")
}
# split NAME ABI
split() {
    sed "s/@SPLIT@/$1/" src/split/AndroidManifest.xml >"$work/AndroidManifest.xml"
    "$tools/aapt2" link -I "$platform" --manifest "$work/AndroidManifest.xml" -o "$work/$1.apk"
    [ -z "${2:-}" ] || library "$1.apk" "$2"
    sign "$work/$1.apk"
}

base hello.apk 26 && sign "$work/hello.apk"
# the same app from someone else, and with the oldest kind of signature only
"$tools/apksigner" sign --ks "$work/other" --ks-pass pass:password --v1-signing-enabled false --v4-signing-enabled false \
    --out "$work/other-signer.apk" "$work/hello.apk"
"$tools/apksigner" sign --ks "$work/key" --ks-pass pass:password --min-sdk-version 21 --v1-signing-enabled true \
    --v2-signing-enabled false --v3-signing-enabled false --v4-signing-enabled false --out "$work/jar-signed.apk" "$work/hello.apk"
# Android 16 and later read shorter tables
base compact.apk 36 --enable-sparse-encoding --enable-compact-entries && sign "$work/compact.apk"
base arm32.apk 26 && library arm32.apk armeabi-v7a && sign "$work/arm32.apk"
# without a window to start
sed '/<intent-filter>/,/<\/intent-filter>/d;s/@MIN_SDK@/26/' src/base/AndroidManifest.xml >"$work/AndroidManifest.xml"
"$tools/aapt2" link -I "$platform" --manifest "$work/AndroidManifest.xml" -o "$work/add-on.apk" "$work/res.zip"
(cd "$work" && zip -q add-on.apk classes.dex) && sign "$work/add-on.apk"
split config.x86_64 x86_64
split config.arm64_v8a arm64-v8a
split config.fr

cp "$work/hello.apk" "$work/base.apk"
rm -f hello.apks hello.xapk
(cd "$work" && zip -q -0 hello.apks base.apk config.x86_64.apk config.arm64_v8a.apk config.fr.apk)
mkdir -p "$work/Android/obb/org.example.hello"
echo "game data" >"$work/Android/obb/org.example.hello/main.7.org.example.hello.obb"
echo '{"xapk_version": 2}' >"$work/manifest.json"
(cd "$work" && zip -q -0 -r hello.xapk manifest.json base.apk Android)
cp "$work"/hello.apk "$work"/compact.apk "$work"/arm32.apk "$work"/other-signer.apk "$work"/jar-signed.apk "$work"/add-on.apk "$work"/config.fr.apk "$work"/hello.apks "$work"/hello.xapk .
