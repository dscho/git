#!/bin/sh
# Build msys-2.0.dll in the current msys2-runtime checkout, following
# .AGENTS.md; optionally copy it to the given directory.
#
# Usage: cd <msys2-runtime checkout> && sh .build-msys2-runtime.sh [<dest-dir>]

set -e

# Without these, a build started from PowerShell or cmd inherits the
# MinGW environment: /etc/config.site then makes configure target MinGW,
# and aclocal chokes on the Windows-style ACLOCAL_PATH.
export MSYSTEM=MSYS
unset ACLOCAL_PATH MSYSTEM_PREFIX
export PATH=/usr/bin:/opt/bin:/mingw64/bin:/mingw32/bin:$PATH

cd "$(git rev-parse --show-toplevel)"

(cd winsup && ./autogen.sh)
./configure --disable-dependency-tracking \
	--build=x86_64-pc-cygwin \
	--with-msys2-runtime-commit="$(git rev-parse HEAD)"
make -j8

dll=x86_64-pc-cygwin/winsup/cygwin/new-msys-2.0.dll
ls -l "$dll"
test -z "$1" || cp "$dll" "$1/msys-2.0.dll"
