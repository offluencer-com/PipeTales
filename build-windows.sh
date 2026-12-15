#!/bin/sh
# Builds the Windows .exe on Linux.
# Needs (once): rustup with the Windows target, and cargo-xwin:
#   rustup target add x86_64-pc-windows-msvc
#   cargo install cargo-xwin
# clang and lld must be installed (Arch: pacman -S clang lld).
set -e
cd "$(dirname "$0")"
PATH="$HOME/.cargo/bin:$PATH" cargo xwin build --release --target x86_64-pc-windows-msvc
mkdir -p dist
cp target/x86_64-pc-windows-msvc/release/pipetales.exe dist/pipetales.exe
echo "dist/pipetales.exe"
