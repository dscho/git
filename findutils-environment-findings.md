# Findutils environment-limit investigation

## Goal and scope

Find and xargs reject environments in which small MSYS and native children
can execute. The main goal is a proper source correction, not assertion
suppression or an arbitrary increase of `ARG_MAX`. A narrowly scoped,
one-off environment reduction may also be presented to unblock the
release, but must be labeled a workaround and evaluated separately.
No product fix has yet been selected.

Build findutils and the runtime with `MSYSTEM=MSYS` and `/usr/bin` before
`/ucrt64/bin`. Run the reproducer with `MSYSTEM=UCRT64` and the original
UCRT64 PATH ordering. An MSYS-only child is not a sufficient control.

The committed source checkouts are:

| Checkout | Commit |
| --- | --- |
| `sources/findutils` | `71d158fdd51b755fd85cc763435fb675b541acd9` |
| `sources/msys2-runtime` | `d25c02bd8bbfef7da4b42eab6f0834bcb9d9343e` |

GNU release v4.11.0 is commit
`66fc81d477f9e0e3dadeb80800c967d901f43ca7`. The runtime pin matches the
installed SDK's commit reported by uname. Fetch submodules recursively:
findutils also needs its pinned gnulib checkout.

The first public run, 46286438676, failed before Copilot because Savannah
repeatedly returned HTTP 500 while cloning gnulib. The exact gnulib pin
`a575239e473656fd0c055a228963bdb48bd0c2cb` was verified fetchable from
https://github.com/coreutils/gnulib
CI uses that mirror through a command-scoped URL rewrite. Canonical URLs,
source pins, and code are unchanged. The proposed findutils GitHub mirror
lacked its pinned commit and was not used.

## Release evidence

The diagnostic commit is:
https://github.com/microsoft/git/commit/a188f85508df12c63889836d7ad4294b076b7218

Signed release run 32805099 measured the following environment strings.
Only sizes, not credential values, were recorded.

| Packaging job | Entries | Total bytes | Cargo token value | System token value |
| --- | ---: | ---: | ---: | ---: |
| x64 | 479 | 31733 | 2667 | 2660 |
| ARM64 | 462 | 30637 | 2669 | 2662 |

Both jobs used xargs 4.11.0. Removing only
`CARGO_REGISTRIES_GITCLIENT_DEPENDENCIES_TOKEN` changed the environment
error into `bc_ctl.arg_max >= LINE_MAX` on both architectures.

At the same Microsoft Git commit,
`c5b509ff47e9c870c85fa2fc5ea16dd5e92764cd`, unsigned run 32804009
succeeded and signed run 32804319 failed. The unsigned run nevertheless
contained 32 xargs assertions and continued creating packages. A green
unsigned run is therefore not a clean baseline.

Both runs used Windows image 37.0.0. Their SDK revisions, `9ee1ecb` and
`cffcc27`, contained identical blobs:

| File | Blob |
| --- | --- |
| `usr/bin/find.exe` | `a6139d480be65c373e96e61319ec86b79fcf7d76` |
| `usr/bin/xargs.exe` | `ce9f8a8f44b64ca285b1dff224613d367cda28e2` |
| `usr/bin/msys-2.0.dll` | `a6764c24781e6f7856420b2f7d2b589829e64f93` |

The entire SDK difference was adding `/usr/bin/pacman-conf.exe` to the
makepkg-git sparse list. Package metadata was findutils 4.11.0-2 and
msys2-runtime 3.6.12-1.

Earlier signed run 32560074 succeeded at Microsoft Git commit
`26eface1e7f51ab39c04190a899358bf9fe33c6b`, using image 33.0.0.
Changes since then added CargoAuthenticate/CARGO_HOME and corrected
package archive selection. The ESRP scripts were unchanged.

The release YAML maps `SYSTEM_ACCESSTOKEN`, `ESRP_TOOL`, and `ESRP_AUTH`
into packaging only when ESRP is enabled. The latter two are paths.
The signing wrapper's additional exports occur in its subprocess; no
parent-environment leak was observed. The additional token is a plausible
threshold trigger, not proof of the sole cause or of the exact unsigned
environment size. Private Azure logs are not included in this branch or
the public Copilot job.

## Controlled reproduction

`.ci/diagnose-findutils-environment.pl` uses synthetic values and checks
actual child execution. It preserves the caller's MSYSTEM and PATH,
records byte counts, and captures each subprocess's complete output.
Timeouts apply only to children started by the harness.

There are 13 profiles and nine routes per profile: limits reporting;
direct MSYS/native execution; xargs with either child; and find's single
and batch execution with either child. The 479-entry, 16384-byte baseline
passes all nine routes. All 26 direct-child controls pass, including
40000-byte environments. Both MSYS and UCRT64 runs produce the same 43
failures.

| Synthetic profile | Bytes | Observed result |
| --- | ---: | --- |
| LINE_MAX boundary | 27904 | All routes pass |
| Below LINE_MAX allowance | 27905 | xargs asserts; direct children work |
| Headroom boundary | 29952 | find/xargs reject; direct children work |
| Large environment | 40000 | find/xargs reject; direct children work |
| x64 signed | 31733 | find/xargs reject |
| x64 without Cargo token | 29019 | xargs asserts |
| x64 without system token | 29053 | xargs asserts |
| x64 without either token | 26339 | All routes pass |
| ARM64 signed | 30637 | find/xargs reject |
| ARM64 without Cargo token | 27921 | xargs asserts |
| ARM64 without system token | 27955 | xargs asserts |
| ARM64 without either token | 25239 | All routes pass |

The ARM64-sized profiles ran on x64, not native ARM64 hardware.
Environment reduction in the last two successful profiles is a
**workaround**, not a product fix.

Two harness setup details matter: omitting MSYSTEM and WINDIR added two
strings and 31 bytes in children; localizing Perl STDOUT globs did not
redirect the child descriptors. The harness now uses fork/exec
redirection and checks markers and MSYS child counts/sizes, preventing
silent non-execution from passing.

## Source findings and constraints

The pinned runtime returns -1 without changing errno for `_SC_ARG_MAX`:
`sources/msys2-runtime/winsup/cygwin/sysconf.cc:488,637-651`.
Its `winsup/cygwin/include/cygwin/limits.h:18` defines `__ARG_MAX=32000`.
Findutils falls back to that constant, then subtracts environment bytes
and 2048 bytes of headroom. Xargs independently repeats the fallback.
Current source locations are `lib/buildcmd.c:414-446` and
`xargs/xargs.c:496-520` in the findutils checkout.

For release v4.11.0, the detailed source-derived ranges below assume
eight-byte pointers and LINE_MAX=2048. They are not measurements of every
byte value.

| Environment bytes E | Released behavior |
| --- | --- |
| E <= 27904 | LINE_MAX assertion passes |
| 27905 through 29928 | LINE_MAX assertion fails |
| 29929 through 29936 | max_arg_count assertion fails |
| 29937 through 29951 | Unsigned count subtraction wraps, then LINE_MAX fails |
| E >= 29952 | Initialization rejects environment/headroom |

Release references: `lib/buildcmd.c:472-532`,
`xargs/xargs.c:408-510,782-798`, and `find/parser.c:2926-2944`.
The `-s` option is parsed too late to prevent initialization assertions.
The limits display subtracts the environment again, allowing unsigned
wraparound; that is a diagnostic bug, not an actual execution budget.

POSIX distinguishes an indeterminate result from a query error: callers
should clear errno before sysconf and inspect it after a -1 result.
Indefinite limits do not imply infinite limits. The header constant
beside an indeterminate runtime query is a semantic tension, not proof
that every defined constant may safely be ignored.
https://pubs.opengroup.org/onlinepubs/9799919799/functions/sysconf.html
https://pubs.opengroup.org/onlinepubs/9799919799/basedefs/limits.h.html

An errno-aware correction is a candidate, not a verified fix. Both
fallback paths must remain consistent. A practical buffer and actual
execution-failure handling are still required. In particular, find's
callback does not currently propagate E2BIG to its batching controller:
`sources/findutils/find/exec.c:342-348,391-408`. Xargs has E2BIG retry
logic, with an existing open heuristic bug listed below.

The runtime guards constructed native command lines with E2BIG:
`sources/msys2-runtime/winsup/cygwin/spawn.cc:387-408` and
`winf.cc:66-120`. Quoting, path conversion, UTF-8/UTF-16 expansion,
interpreters, many short arguments, `-s`, and `-I` need real tests.
Oversized single arguments must fail clearly, not be silently lost.
Small-command success does not establish safety for arbitrary batches.

## Build setup

The committed `.build-msys2-runtime.sh` is the existing local recipe,
not a substitute implementation. It has successfully completed a full
runtime build when started from UCRT64 with `/ucrt64/bin` first:

```sh
cd sources/msys2-runtime
sh ../../.build-msys2-runtime.sh
```

It internally selects MSYS, clears ACLOCAL_PATH/MSYSTEM_PREFIX, puts
`/usr/bin` first, runs winsup/autogen.sh, configures for
`x86_64-pc-cygwin`, and runs make -j8. The resulting
`x86_64-pc-cygwin/winsup/cygwin/new-msys-2.0.dll` was 25232550 bytes.
A built DLL is not evidence that a reproducer loaded it.

The actual MSYS compiler is `/usr/bin/gcc`, targeting
`x86_64-pc-cygwin`; do not assume a `-msys` triplet. Local installed
versions included gcc 16.2.0-1, gettext-devel 0.22.5-1,
libiconv-devel 1.19.1-1, texinfo 7.2-3, zlib-devel 1.3.2-1,
and libzstd-devel 1.5.7-1.

Use Pacman inside the Git SDK for missing build prerequisites, not a
different Windows/WSL toolchain. Bootstrap additionally required
texinfo-tex and wget; generated thread-creators.h additionally needed
gperf. DejaGnu is needed for the GNU test suite.
Gnulib's Python path handling failed locally; its documented shell
implementation is selected for bootstrap (`gnulib/gnulib-tool:19-31`).

Findutils build sequence, from `sources/findutils`, in MSYS mode:

```sh
unset ACLOCAL_PATH MSYSTEM_PREFIX
export PATH=/usr/bin:/ucrt64/bin:$PATH
GNULIB_TOOL_IMPL=sh ./bootstrap \
  --gnulib-srcdir=gnulib --no-git --skip-po --no-bootstrap-sync
./configure \
  --build="$(gcc -dumpmachine)" \
  --prefix="$PWD/.install" \
  --without-libiconv-prefix --without-libintl-prefix \
  DEFAULT_ARG_SIZE='(32u*1024)'
make -j8
make install
```

This sequence completed successfully locally. Both installed programs
ran under UCRT64 and reported `4.11.0.30-71d15`. The xargs PE import table
contains `msys-2.0.dll` and `msys-intl-8.dll`, confirming an MSYS program,
not a native MinGW build. Complete logs were retained for bootstrap,
configure, make, installation, and binary/import proof.

The local installation emitted install-info documentation-registration
warnings for the Windows-form prefix, but returned success and installed
working binaries. That is not an execution-limit fix or a reason to
weaken the reproducer.

## Prior art

Research covered GNU/gnulib, Cygwin, MSYS2, GitHub issues, and web/mailing
archives. No verified general GNU/MSYS2 accounting patch was found.
This is a bounded search result, not proof that no patch exists.

| Source | Classification |
| --- | --- |
| https://github.com/git-for-windows/build-extra/commit/388534632d16003aaa39cec8152290835743b562 | Stackdump cleanup workaround, 2017 |
| https://github.com/git-for-windows/build-extra/commit/6c1d9188336ab2a8cfcf771629c952c346ea518b | Repackaging workaround, 2017 |
| https://lore.kernel.org/git/20260302-pks-msvc-meson-xargs-v1-1-8e42abd879ce@pks.im/ | Git MSYS2 CI: remove GITLAB_FEATURES; workaround |
| https://inbox.sourceware.org/cygwin/alpine.LFD.2.21.2003041219240.2186@sb/T/ | Cygwin/GitLab report of both diagnostics, 2020 |
| https://github.com/yarnpkg/yarn/issues/8465 | Git Bash report |
| https://github.com/eclipse-openj9/openj9/issues/19077 | OpenJ9 report |
| https://github.com/just-buildit/just-buildit.github.io/issues/198 | MSYS build report |
| https://savannah.gnu.org/bugs/?14550 | Help/version handling fixed, not general accounting |
| https://savannah.gnu.org/bugs/?62621 | Open pointer-accounting bug |
| https://savannah.gnu.org/bugs/?62622 | Open E2BIG retry-heuristic bug |
| https://github.com/hroptatyr/dateutils/issues/179 | Confirmed environment-reduction workaround |
| https://github.com/hroptatyr/dateutils/commit/05956300215fdd03aec70852e5bf32334d5cdf58 | Merged Dateutils workaround |
| https://inbox.sourceware.org/cygwin/091620051636.3255.432AF47000065F0D00000CB722007456720A050E040D0C079D0A@comcast.net/ | Eric Blake, 2005: >32KB environment works; separate storage |
| https://github.com/conda-forge/autotools_clang_conda-feedstock/issues/21 | Conda/MSYS build report |
| https://github.com/bthos/talaka/issues/68 | Git Bash report |
| https://github.com/rocq-prover/rocq/issues/4951 | Cygwin report |
| https://inbox.sourceware.org/cygwin-patches/20230829095726.207922-1-corinna-cygwin@cygwin.com/ | Runtime's 2023 indeterminate ARG_MAX change; heap rationale |
| https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-createprocessw | Separate Unicode command line/environment; 32767-character command line |

## Verification boundary

A candidate must rebuild affected components and pass the unchanged
reproducer under UCRT64 using the actual new binaries/DLL, without
shrinking the environment. Verify real batching and execution limits,
not just assertion removal. Preserve complete logs and source diffs.

The final release gate remains the original private packaging command
with signing enabled:

```sh
sh -x /usr/src/build-extra/please.sh \
  build-mingw-w64-git --only-x64 -o artifacts HEAD
```

The public workflow cannot claim to verify that private signing pipeline.
Its job is a source-backed correction with repeatable runtime evidence,
not publication, signing, committing, or pushing a product fix.
