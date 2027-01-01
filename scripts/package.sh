#!/usr/bin/env bash
# Builds the program of this system with its licences, in out/. Argument: the name of the version.
set -euo pipefail
version=$1
target=${CARGO_TARGET_DIR:-target}
rm -rf program out
mkdir -p program out

case $(uname -s) in
Darwin)
  system=macos-arm64
  cargo build --release --locked -p local-assistant
  cp "$target/release/local-assistant" program/
  ;;
Linux)
  case $(uname -m) in aarch64) system=linux-arm64 ;; *) system=linux-x64 ;; esac
  # An RPATH, and not a RUNPATH: the libraries also find each other.
  RUSTFLAGS='-C link-arg=-Wl,--disable-new-dtags,-rpath,$ORIGIN/lib' \
    cargo build --release --locked -p local-assistant --features backends
  cp "$target/release/local-assistant" program/
  built=$(find "$target/release/build" -type d -path '*llama-cpp-sys-2*/backends' -print -quit)
  cp -r "$built" program/backends
  mkdir program/lib
  for library in "$built"/../lib*/lib{llama,ggml}*.so; do
    name=$(readelf -d "$library" | sed -n 's/.*soname: \[\(.*\)\]/\1/p')
    cp -L "$library" "program/lib/$name"
  done
  ;;
MINGW* | MSYS*)
  system=windows-x64
  # MSBuild starts the install step of the shader tool before its configure step is finished.
  ninja --version
  CMAKE_GENERATOR=Ninja \
    cargo build --release --locked -p local-assistant --features backends
  cp "$target/release/local-assistant.exe" program/
  built=$(find "$target/release/build" -type d -path '*llama-cpp-sys-2*/backends' -print -quit)
  cp -r "$built" program/backends
  cp "$built"/../bin/{llama,ggml}*.dll program/
  # The libraries of Visual C++ that the person may not have. Microsoft allows this copy.
  redist=$(ls -d "/c/Program Files/Microsoft Visual Studio"/*/*/VC/Redist/MSVC/14.*/x64/Microsoft.VC*.CRT | tail -1)
  cp "$redist"/{msvcp140,vcruntime140,vcruntime140_1}.dll program/
  ;;
esac

cp LICENSE program/
node scripts/licences.mjs "$system" > program/LICENCES.md
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" program/LICENCES-rust.html
find program -type f | sort
program/local-assistant --version
if [ $system = windows-x64 ]; then
  (cd program && 7z a -bso0 "../out/local-assistant-$version-$system.zip" .)
else
  tar -czf "out/local-assistant-$version-$system.tar.gz" -C program .
fi
