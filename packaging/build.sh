#!/bin/sh
# Builds static programs and packages for x86-64 and 64-bit ARM into dist/.
# Needs rustup's two musl targets and nfpm (https://nfpm.goreleaser.com).
# For a release, ENGINES is a folder with teacake-engine-MACHINE.flatpak for both:
# the program then takes only these, and they go into dist/ too. Needs flatpak.
set -eu
cd "$(dirname "$0")/.."
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
export VERSION
rm -rf dist
mkdir dist
[ -z "${ENGINES:-}" ] || ENGINES=$(realpath "$ENGINES")

# The commit by which Flatpak will know an engine once it is installed.
commit() {
    imported=$(mktemp -d)
    mkdir -p "$imported/objects" "$imported/tmp" "$imported/refs/heads" "$imported/refs/mirrors" "$imported/refs/remotes"
    printf '[core]\nrepo_version=1\nmode=archive-z2\n' >"$imported/config"
    flatpak build-import-bundle "$imported" "$1" >/dev/null
    cat "$imported/refs/heads/app/io.github.Jimbambuli.ApkStarter/$2/teacake"
    rm -rf "$imported"
}

for machine in x86_64 aarch64; do
    target=$machine-unknown-linux-musl
    TEACAKE_ENGINE_SHA256='' TEACAKE_ENGINE_COMMIT=''
    if [ -n "${ENGINES:-}" ]; then
        engine=teacake-engine-$machine.flatpak
        cp "$ENGINES/$engine" dist/
        TEACAKE_ENGINE_SHA256=$(sha256sum "dist/$engine" | cut -d ' ' -f 1)
        TEACAKE_ENGINE_COMMIT=$(commit "dist/$engine" "$machine")
    fi
    export TEACAKE_ENGINE_SHA256 TEACAKE_ENGINE_COMMIT
    # All dependencies are Rust, so Rust's own linker is enough for both.
    RUSTFLAGS="-C linker=rust-lld" cargo build --locked --release --target "$target"
    BINARY=target/$target/release/teacake
    case $machine in x86_64) ARCH=amd64 ;; aarch64) ARCH=arm64 ;; esac
    export BINARY ARCH
    for format in deb rpm archlinux; do
        nfpm package --config packaging/nfpm.yaml --packager "$format" --target dist/
    done
    folder=teacake-$VERSION-$machine
    mkdir "dist/$folder"
    cp "$BINARY" data/teacake.* packaging/install.sh LICENSE README.md "dist/$folder"
    tar -C dist -czf "dist/$folder.tar.gz" "$folder"
    rm -r "dist/${folder:?}"
done
(cd dist && sha256sum -- * >SHA256SUMS)
