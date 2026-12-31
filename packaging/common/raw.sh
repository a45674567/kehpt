#!/usr/bin/env bash
# Ship upstream source, the C interface extension and build scripts with LibRaw.
set -euo pipefail
mkdir -p build/raw build/notices
cp packaging/common/{camera-wb.inc,raw.sh} packaging/windows/windows.ps1 build/notices/
cd build
src=notices/LibRaw-0.22.0.tar.gz
curl -fsSL --retry 3 https://codeload.github.com/LibRaw/LibRaw/tar.gz/refs/tags/0.22.0 -o "$src"
expected=5a11327a9cef2496d6a4335e8da30a1604460b6c545a30fe7588cf4c00a0fcae
if command -v sha256sum >/dev/null; then
  echo "$expected  $src" | sha256sum -c -
else
  echo "$expected  $src" | shasum -a 256 -c -
fi
tar -xzf "$src" -C raw --strip-components=1
cd raw
cat ../notices/camera-wb.inc >> src/libraw_c_api.cpp
cp COPYRIGHT ../notices/LibRaw-COPYRIGHT.txt
cp LICENSE.LGPL ../notices/LibRaw-LICENSE.txt
mkdir -p bin lib object
case "$(uname -s)" in
  MINGW*|MSYS*) exit 0 ;; # The next step uses the VS developer shell.
  Darwin) compiler=clang++ ;;
  Linux) compiler=g++ ;;
esac
make -f Makefile.devel -j 3 CXX="$compiler" CFLAGS="-O2 -I. -w -DUSE_X3FTOOLS -DUSE_ZLIB -fPIC -std=c++17" lib/libraw_r.a
if [[ $(uname -s) == Darwin ]]; then
  clang++ -dynamiclib -Wl,-all_load lib/libraw_r.a -lz -install_name @rpath/libraw_r.dylib -o ../libraw_r.dylib
else
  g++ -shared -Wl,--whole-archive lib/libraw_r.a -Wl,--no-whole-archive -lz -o ../libraw_r.so
fi
