#!/usr/bin/env bash
# Linux host, Win32 target. Build both Go components in separate source trees.
set -euo pipefail

out="$(realpath -m "${1:?Usage: build-win32-go.sh OUTPUT_DIRECTORY}")"
mkdir -p "$out/pt" "$out/aether-licenses"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

fetch() {
    local repo="$1" commit="$2" tree="$3"
    git init -q "$tree"
    git -C "$tree" remote add origin "https://github.com/$repo.git"
    git -C "$tree" fetch -q --depth=1 origin "$commit"
    git -C "$tree" checkout -q --detach FETCH_HEAD
    test "$(git -C "$tree" rev-parse HEAD)" = "$commit"
}

# Hiddify v6.2.1, including the exact ray2sing and sing-box gitlinks.
fetch hiddify/hiddify-core bb574df75ae6f703420e1748657eecc2e9fff9ce "$work/hiddify"
(
    cd "$work/hiddify"
    git submodule update --init --recursive --depth=1 --jobs=4
    # cronet-go at the pinned revision has no Windows/386 library.
    tags="$(make -s NAIVE=0 print-TAGS),$(make -s print-WINDOWS_ADD_TAGS)"
    export GOOS=windows GOARCH=386 GO386=sse2 CGO_ENABLED=1
    export CC=i686-w64-mingw32-gcc CXX=i686-w64-mingw32-g++
    go build -mod=readonly -buildvcs=false -trimpath -buildmode=c-shared \
        -tags "$tags" \
        -ldflags="-w -checklinkname=0 -buildid= -extldflags=-Wl,--no-insert-timestamp -X github.com/hiddify/hiddify-core/v2/hcommon/constants.Version=v6.2.1" \
        -o "$work/hiddify-core.dll" ./platform/desktop
    git diff --exit-code -- go.mod go.sum
    i686-w64-mingw32-objdump -p "$work/hiddify-core.dll" > "$work/exports"
    grep -Eq '[[:space:]]parseCli$' "$work/exports"
    cp "$work/hiddify-core.dll" "$out/"
)

# Aether v2.5.0's build script pins the Psiphon fork and generates notices.
fetch CluvexStudio/Aether 88393a60b4976f334446ce59f125fa7426fa4ec7 "$work/aether"
bash "$work/aether/psiphon-build.sh" windows 386 "$out/pt" "" "$out/aether-licenses"
(
    cd "$out"
    sha256sum hiddify-core.dll pt/psiphon-tunnel-core.exe aether-licenses/*.txt > SHA256SUMS
    sha256sum --check SHA256SUMS
    if [[ -n "${GITHUB_OUTPUT:-}" ]]; then
        echo "hiddify=$(sha256sum hiddify-core.dll | cut -d' ' -f1)" >> "$GITHUB_OUTPUT"
        echo "manifest=$(sha256sum SHA256SUMS | cut -d' ' -f1)" >> "$GITHUB_OUTPUT"
    fi
)
