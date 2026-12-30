#!/usr/bin/env bash
# Build the Windows x86 ZIP and NSIS setup on a Linux host using MinGW.
# No publishing, signing, or modification of the native target's resources.
set -euo pipefail

cd "$(dirname "$0")/.."
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export WIN_TARGET=i686-pc-windows-gnu
export CARGO_TARGET_DIR="$(realpath -m "${CARGO_TARGET_DIR:-$PWD/src-tauri/target}")"
export OUT="${OUT:-$PWD/out}"
export CORE_DIR="$work/resources"
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_OPT_LEVEL=2
mkdir -p "$CORE_DIR"

rustup target add "$WIN_TARGET"
npm ci
npm test
npm run build
python3 -m unittest discover -s tests -p 'test_windows*.py'

bash scripts/build-win32-go.sh "$CORE_DIR"
export VELOCE_X86_CORE_SHA256
VELOCE_X86_CORE_SHA256="$(sha256sum "$CORE_DIR/hiddify-core.dll" | cut -d' ' -f1)"

aether="$work/aether"
commit=88393a60b4976f334446ce59f125fa7426fa4ec7
git init -q "$aether"
git -C "$aether" fetch -q --depth=1 https://github.com/CluvexStudio/Aether.git "$commit"
git -C "$aether" checkout -q --detach FETCH_HEAD
test "$(git -C "$aether" rev-parse HEAD)" = "$commit"

if [[ "${TOR_FROM_SOURCE:-0}" == 1 ]]; then
    bash scripts/build-win32-tor.sh "$CORE_DIR/tor" "$aether"
else
    PYTHONPATH=scripts python3 -c 'from pathlib import Path; import os, core; core.install_tor(Path(os.environ["CORE_DIR"]), "Windows-x86")'
fi

# Match the pinned BoringSSL cross-build to Rust's i686 ABI.
cat > "$work/target.cmake" <<'CMAKE'
set(CMAKE_SYSTEM_NAME Windows)
set(CMAKE_SYSTEM_PROCESSOR x86)
set(CMAKE_C_COMPILER i686-w64-mingw32-gcc)
set(CMAKE_CXX_COMPILER i686-w64-mingw32-g++)
set(CMAKE_RC_COMPILER i686-w64-mingw32-windres)
set(OPENSSL_NO_ASM YES CACHE BOOL "Disable cross assembly")
CMAKE

# Keep the C++ runtime in Aether instead of relying on MinGW on the user's PC.
cat > "$work/link-aether" <<'LINKER'
#!/usr/bin/env bash
args=()
for arg in "$@"; do
    case "$arg" in
        -lstdc++) args+=("-Wl,-Bstatic" -lstdc++ -lwinpthread "-Wl,-Bdynamic") ;;
        *) args+=("$arg") ;;
    esac
done
exec i686-w64-mingw32-gcc "${args[@]}"
LINKER
chmod +x "$work/link-aether"
(
    cd "$aether/aether"
    export CMAKE_TOOLCHAIN_FILE_i686_pc_windows_gnu="$work/target.cmake"
    export BINDGEN_EXTRA_CLANG_ARGS_i686_pc_windows_gnu="--target=i686-w64-windows-gnu -I/usr/i686-w64-mingw32/include"
    export CARGO_TARGET_I686_PC_WINDOWS_GNU_LINKER="$work/link-aether"
    export CARGO_TARGET_DIR="$work/aether-target" CARGO_PROFILE_RELEASE_LTO=false
    cargo build --locked --release --target "$WIN_TARGET" --features tor --bin aether
    cp "$CARGO_TARGET_DIR/$WIN_TARGET/release/aether.exe" "$CORE_DIR/"
    cp ../LICENSE "$CORE_DIR/aether-licenses/aether-LICENSE.txt"
    python3 ../third-party-notices.py --target "$WIN_TARGET" --features tor \
        --output "$CORE_DIR/aether-licenses/THIRD-PARTY-NOTICES.txt"
)
i686-w64-mingw32-objdump -p "$CORE_DIR/aether.exe" > "$work/imports"
if grep -iE 'DLL Name: (libstdc\+\+|libwinpthread|libgcc)' "$work/imports"; then
    echo "Aether depends on an external MinGW runtime" >&2
    exit 1
fi

cargo check --locked --target "$WIN_TARGET" --tests --manifest-path src-tauri/Cargo.toml
cargo build --locked --release --target "$WIN_TARGET" --manifest-path src-tauri/tor-launcher/Cargo.toml
cargo build --locked --release --target "$WIN_TARGET" --manifest-path src-tauri/Cargo.toml --features custom-protocol
python3 scripts/package.py windows --arch x86
python3 scripts/package.py nsis --arch x86
(
    cd "$OUT"
    sha256sum Veloce-windows-x86-setup.exe Veloce-windows-x86-portable.zip > SHA256SUMS-x86.txt
    sha256sum --check SHA256SUMS-x86.txt
)
