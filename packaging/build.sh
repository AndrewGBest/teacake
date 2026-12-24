#!/bin/sh
# Builds static programs and packages for x86-64 and 64-bit ARM into dist/.
# Needs rustup's two musl targets and nfpm (https://nfpm.goreleaser.com).
set -eu
cd "$(dirname "$0")/.."
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
export VERSION
rm -rf dist
mkdir dist

for machine in x86_64 aarch64; do
    target=$machine-unknown-linux-musl
    # The checksum of the engine that belongs to this version, for a release.
    eval "TEACAKE_ENGINE_SHA256=\${ENGINE_SHA256_$machine:-}"
    export TEACAKE_ENGINE_SHA256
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
