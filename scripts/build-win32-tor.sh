#!/usr/bin/env bash
# Optional GNU cross-build for hosts without access to the expert bundle.
# The normal Windows release job uses core.py and the official i686 archive.
set -euo pipefail

dest="$(realpath -m "${1:?Usage: build-win32-tor.sh DEST AETHER_SOURCE}")"
aether="$(realpath "${2:?Missing Aether checkout}")"
test "$(git -C "$aether" rev-parse HEAD)" = 88393a60b4976f334446ce59f125fa7426fa4ec7
git -C "$aether" diff --exit-code HEAD -- pt-build.sh
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cd "$work"
prefix="$work/sys"
jobs="${JOBS:-4}"
mkdir -p "$prefix/include" "$prefix/lib" "$dest/docs" "$dest/pluggable_transports"

source_archive() {
    local package="$1" path="$2" hash="$3"
    curl -fsSL --retry 3 "https://deb.debian.org/debian/pool/main/$path" -o "$package.tar.gz"
    echo "$hash  $package.tar.gz" | sha256sum --check -
    mkdir "$package"
    tar xzf "$package.tar.gz" -C "$package" --strip-components=1
}

source_archive tor t/tor/tor_0.4.9.18.orig.tar.gz \
    d40321e3b9fadd8783e2c9d1606586592f2c65184b1c6e81d1fbe3fd586cdc59
source_archive openssl o/openssl/openssl_3.5.10.orig.tar.gz \
    809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03
source_archive event libe/libevent/libevent_2.1.13-stable.orig.tar.gz \
    f7e9383b8c0baa81b687e5b5eecc01beefaf1b19b64151d95ed61647fe7a315c
source_archive zlib z/zlib/zlib_1.3.dfsg+really1.3.2.orig.tar.gz \
    7b6903eb019983987b7112eccf90f1703f1c6c0e0cede36564bf611d19ca579d

(
    cd openssl
    perl Configure mingw --cross-compile-prefix=i686-w64-mingw32- --prefix=C:/OpenSSL \
        --openssldir=ssl no-shared no-tests no-module
    make -j"$jobs" build_libs
    cp libcrypto.a libssl.a "$prefix/lib/"
    cp -R include/openssl "$prefix/include/"
)
(
    cd event
    # i686 MinGW uses 32-bit time_t. Select libevent's time_t-aware gmtime fallback.
    ac_cv_func__gmtime64_s=no ac_cv_func__gmtime64=no ./configure --disable-samples \
        --disable-openssl --disable-libevent-regress --disable-shared --enable-static \
        --host=i686-w64-mingw32 --prefix="$prefix" CFLAGS="-O2 -g0"
    make -j"$jobs"
    make install
)
(
    cd zlib
    i686-w64-mingw32-gcc -O2 -c adler32.c compress.c crc32.c deflate.c gzclose.c \
        gzlib.c gzread.c gzwrite.c infback.c inffast.c inflate.c inftrees.c \
        trees.c uncompr.c zutil.c
    i686-w64-mingw32-ar rcs "$prefix/lib/libz.a" ./*.o
    cp zlib.h zconf.h "$prefix/include/"
)
(
    cd tor
    export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig" PKG_CONFIG_PATH=
    export PKG_CONFIG="$(command -v pkg-config)"
    export CPPFLAGS="-I$prefix/include" LDFLAGS="-L$prefix/lib -static -Wl,--no-insert-timestamp"
    export CFLAGS="-O2 -g0" LIBS="-lcrypt32 -lws2_32 -ladvapi32 -lbcrypt -liphlpapi"
    ./configure --host=i686-w64-mingw32 --disable-asciidoc --disable-unittests \
        --enable-static-tor --with-openssl-dir="$prefix" --with-libevent-dir="$prefix" \
        --with-zlib-dir="$prefix" --disable-lzma --disable-zstd --disable-libscrypt \
        --disable-system-torrc --disable-seccomp
    make -j"$jobs" src/app/tor.exe
    i686-w64-mingw32-strip -o "$dest/tor.exe" src/app/tor.exe
    cp src/config/geoip src/config/geoip6 "$dest/"
)
cp tor/LICENSE "$dest/docs/Tor-LICENSE.txt"
cp event/LICENSE "$dest/docs/libevent-LICENSE.txt"
cp openssl/LICENSE.txt "$dest/docs/OpenSSL-LICENSE.txt"
cp zlib/LICENSE "$dest/docs/zlib-LICENSE.txt"
bash "$aether/pt-build.sh" windows 386 "$dest/pluggable_transports" "" "$dest/docs"
