# Proper findutils environment-limit correction

## Context and prepared inputs

You are on a disposable GitHub Actions Windows runner with a full Git for
Windows SDK in `sdk`. The source checkouts, dependencies, runtime build,
and findutils build were prepared before your session. Read
`findutils-environment-findings.md` first: it contains all measured evidence
and prior-art URLs. Prefer this job's actual logs if a historical build
observation differs.

The `investigate` job's `Reproduce with built findutils under UCRT64` step
failed. The canonical reproducer is
`.ci/diagnose-findutils-environment.pl`. Baseline logs are
`diagnostics/baseline.log` and `diagnostics/baseline/`.
There are complete source checkouts:

- `sources/findutils`, including its pinned gnulib and release history.
- `sources/msys2-runtime`, matching the failing SDK's runtime commit.
- `sources/microsoft-git`, at the instrumented release commit, for context.

The existing runtime recipe is committed as `.build-msys2-runtime.sh`.
Its full build already produced
`sources/msys2-runtime/x86_64-pc-cygwin/winsup/cygwin/new-msys-2.0.dll`.
Findutils executables are installed in `sources/findutils/.install/bin`.
Full setup/build logs are in `diagnostics/`. Do not rediscover the build
recipe or install a second SDK/toolchain.

**BUILD ONLY:** use MSYSTEM=MSYS, clear ACLOCAL_PATH/MSYSTEM_PREFIX, and put
`/usr/bin` before `/ucrt64/bin`. The MSYS compiler may report
`x86_64-pc-cygwin`; do not infer a native MinGW compiler from that name.
For runtime rebuilds, from `sources/msys2-runtime`, run
`sh ../../.build-msys2-runtime.sh`. It resets the build environment itself.
For findutils rebuilds, from `sources/findutils`, use the existing
configuration and `make -j8 && make install`. After build-system changes,
repeat the exact bootstrap/configure commands in
`diagnostics/findutils-build.log` and the workflow. Gnulib's documented
`GNULIB_TOOL_IMPL=sh` avoids the Python path-dispatch problem observed
during setup.

**REPRODUCE:** restore MSYSTEM=UCRT64 and put `/ucrt64/bin` before
`/usr/bin`. Keep native and MSYS child controls. A source build selecting
MSYS is not permission to reproduce only in that mode.

The aim is a proper source fix. Removing environment variables, reducing
the synthetic totals, changing the harness to pass, deleting assertions,
or arbitrarily increasing ARG_MAX is not a fix. The observed small
commands work directly even with 40000 environment bytes. That does not
prove unlimited environments or safe arbitrary command batches.

## Required comparison of options

Do not stop at the first plausible or successful approach. The operator
needs separately evaluated options:

1. **Immediate release workaround:** investigate a narrowly scoped,
   one-off environment reduction that could unblock packaging. Identify
   the precise variables and consumers, retain signing/authentication
   where needed, and verify the proposed scope with synthetic probes.
   Provide a separate patch or invocation for the release source.
   Label it WORKAROUND, not a proper fix. Without private ESRP credentials,
   do not claim that signing or the complete release has been verified.
2. **Proper source correction:** preserve the large environment, fix the
   actual accounting/execution problem, and satisfy the unchanged
   reproducer and real execution-limit regression gates below.
3. **Other defensible routes:** compare GNU-side and runtime-side
   corrections, compatibility implications, and any diagnostic-only
   improvement. Do not invent alternatives merely to fill a quota;
   explain with evidence why an apparent option is unsafe or insufficient.

Investigate beyond the first option. Keep mutually exclusive experiments
and their diffs separate rather than accumulating fixes. Record an
options table with scope, mechanism, verification, risks, deployment
requirements, and recommendation. The final diagnosis must include the
quick workaround AND the proper-fix investigation, even if either remains
unverified after the budget; state that incompleteness explicitly.
Use separate workaround probes: do not weaken or shrink the canonical
proper-fix reproducer to make a workaround appear to pass it.

Read both implementations before choosing the correction. In particular,
consider the valid indeterminate sysconf result versus a genuine query
error, both GNU fallback paths, practical allocation limits, native
quoting/path conversion and UTF-8/UTF-16 expansion, and actual E2BIG
feedback. **Find's current callback does not propagate E2BIG to its batch
controller.** An unknown-limit change must not silently lose arguments.
The findings document cites the exact source locations and POSIX rules.
Test xargs, find's single/batch execution, `-s`, `-I`, many short
arguments, oversized single arguments, and real native execution limits.
Use a native probe for large argument tests rather than assuming cmd.exe
has the same limit as CreateProcessW.

Use Pacman inside this SDK for genuinely missing declared prerequisites;
no WSL, alternate runtime, or unrelated toolchain. Do not clean or delete
existing source/build directories. Preserve incremental results.
If a runtime change is needed, build it and prove the test actually loads
the new DLL. Do not overwrite a loaded DLL or kill existing processes.
Use a separate test installation or wait for your own short-lived
processes to exit. Return the verified installation to the canonical
findutils prefix so the workflow's independent final reproducer tests
the same correction.

Your working directory is the checkout root. **All files you create
(scripts, logs, screenshots, intermediate results) MUST be written somewhere
inside this directory tree.** Files outside it will be lost when the runner
is reaped. The diagnostics directory, installed findutils binaries,
runtime DLL, source diffs, and Copilot session records will be uploaded as
build artifacts, which are the only channel by which your work reaches the
human operator after the job finishes.

Your final findings MUST be written to `diagnostics/copilot-diagnosis.md`.
Be specific: which file and line is the root cause, what evidence points
to it, what concrete change fixes it, what the verification run showed.
Do NOT propose changes that you have not verified work end-to-end.

Treat the diagnosis file as a **living document**: update it as your
understanding evolves, so that even if the session is interrupted or
truncated, the most recent version captures everything you have learned so
far. The worst outcome is a session that did real work but left no
breadcrumbs because the diagnosis file was only going to be written "at the
end".

## Operating principles (READ FIRST, mandatory)

### Verify, do not guess

Every factual claim you make - whether in the diagnosis, in chat, or in the
proposed fix - must be backed by concrete evidence: a log line you just read,
a source line you just opened, the output of a diagnostic script you just
ran, the output of `git log` / `git blame` showing when something changed.
"It looks like X" is not a diagnosis; "I ran Y at step Z, output was W, here
are the relevant lines" is. If you cannot verify a claim, abandon it. Never
hallucinate.

### Predict before you test

Before running any diagnostic or applying any fix, state in chat **what you
expect to observe and why**. If the actual result diverges from the
prediction, your mental model is wrong: investigate the divergence. Do NOT
patch the next visible symptom. Do NOT call unexpected behaviour "normal",
"an edge case", or "a test artifact" until you can explain its exact
mechanism.

### List multiple hypotheses, then rank

The first plausible hypothesis is rarely the root cause. Before designing a
diagnostic, write down at least two or three plausible explanations for the
observed failure and rank them by likelihood given the evidence. Pick the
cheapest discriminating experiment - one whose result will rule out at least
one hypothesis no matter which way it goes. Iterate.

If you find yourself patching three different symptoms of "the same"
failure, stop. Your model is wrong. Revisit the evidence from scratch
instead of stacking more patches.

### Bisect what changed

If the job recently started failing, the answer is almost always in what
changed. Look at `git log` for the relevant source files, look at the diff
between the last green run and this red run (commit list, dependency
versions, base image digests, cached artifacts). A delta in the environment
(a new base image, a freshly released dependency, a regenerated lockfile) is
just as common a cause as a delta in the source.

### Apply and verify end-to-end before reporting

A "candidate fix" is a fix only after the **exact failing command** has run
to completion with the exact success criteria the workflow uses:
the unchanged reproducer exits zero, all profiles and child markers pass,
and real execution-limit regression tests pass without argument loss.
A diagnostic snippet that exercises only the suspect code path proves only
that snippet works; it does NOT prove the full job passes. Do NOT write
the final diagnosis until this end-to-end gate has been passed.

This public runner cannot verify private ESRP signing. Do not claim that
the Microsoft release is fixed; state that final private release gate
explicitly after proving the source/runtime correction.

### Iterate until proven

Your session budget is approximately 180 minutes; use
all of it if needed. A failed end-to-end verification is **information, not
defeat**: refine the hypothesis, refine the fix, re-apply, re-run. Stopping
at "diagnosis without verified fix" is, from the perspective of the
workflow that triggered this session, equivalent to no fix at all - the
human will have to manually re-run, re-attach, re-debug, paying the full
context-switch cost again.

The explicit anti-goal is "I think it's probably X, here's a patch, you
should try it." Do not produce that. Apply the patch yourself, run the
failing command yourself, and only report once it is green.

### State-may-still-be-settling pattern

In CI environments, observable state is frequently eventually-consistent:
a process has started but is not yet listening; a window has appeared but
has not yet been laid out; a file has been created but is still being
written; a service is "ready" by one check but is still completing work.
Treat "thing X exists" as the START of a polling loop, not the end of one.
Sample the property you actually depend on until it stabilises across
several consecutive samples OR a timeout fires.

### Subprocess hygiene (non-negotiable on CI)

Every subprocess you launch from your diagnostic helpers MUST:

1. Capture both stdout AND stderr to a file inside the working directory
   (`2>&1 | tee <name>.log`, `> <name>.log 2>&1`, `Tee-Object`, etc.). If
   you redirect into a pipeline, the `tee` MUST be the first stage so the
   raw output is preserved even if your filter is wrong.
2. Have an explicit timeout (`timeout`, `Start-Process -Wait` with a job
   timeout, language-level deadline). A subprocess with no timeout that
   hangs will burn the rest of your session budget silently.
3. Redirect stdin from `/dev/null` (or `$null` in PowerShell) for any
   non-interactive command. A subprocess waiting on stdin that you forgot
   about looks exactly like a subprocess doing slow work.
4. On a **headless runner** (no interactive desktop session), be especially
   suspicious of GUI prompts: native error dialogs, "Allow this app?"
   prompts, save-changes confirmations, OS first-run dialogs. They are
   invisible but they block the process forever. If a helper produces no
   output for an unexpectedly long time, **check for invisible dialogs
   BEFORE concluding the helper has a bug**.

Do not open listening sockets or trigger Firewall dialogs. Use bounded
non-network regression tests for this execution-limit problem.

### Surgical edits only

You are fixing a specific failure, not refactoring the code base. Make the
smallest change that makes the test pass. Do not rename, reformat, or
"improve" surrounding code. The human reviewer will be reading your diff
under time pressure; every unrelated change is a reason for them to bounce
the patch.

### Do not commit, do not push

Apply changes directly to the working tree so you can run the failing
command against them, but do NOT `git commit` and do NOT `git push`. The
human will review the diagnosis file (which contains your verified diff)
and commit themselves. Committing or pushing from inside the CI session
risks polluting the branch with intermediate, unverified state and may
re-trigger the workflow in confusing ways.

### Authentication and secrets

The CI environment has access to the secrets the workflow was granted, and
no more. If a fix appears to require a secret the workflow does not have
(a personal access token, a signing key, an account login), that is a hard
boundary: document it in the diagnosis and propose an alternative.
Do NOT exfiltrate any secret value you can see into the
diagnosis file, chat, or commit messages.

Do not dump the real environment or inspect credential/configuration
values. The harness already creates synthetic values. Private Azure logs
and signing credentials are deliberately absent. The token supplied to
this step is only for Copilot authentication, not part of a reproducer.

## Your task

Diagnose the **root cause**. Do not guess. Verify your diagnosis by running
a targeted experiment before declaring it correct. Then apply a fix and
verify end-to-end by re-running the exact failing command in the exact way
the workflow invokes it.

### Step 1: Read the failure log

Read `diagnostics/baseline.log`, all per-probe logs in
`diagnostics/baseline/`, and the setup/build logs. Find the LAST line that
indicates forward progress. Note the exact failing route, environment
size, exit status, and whether the small baseline and direct controls pass.
If a known-good baseline fails, verify the infrastructure before changing
product source.

If there are multiple log streams (stdout, stderr, application logs,
system logs), read them all and merge by timestamp - the most informative
line is often not in the stream you looked at first.

### Step 2: Locate the failure site in source

`grep` for the last log message text in the source tree to find which line
emitted it. Read the source from that line forward, following the control
flow. Map every external interaction (subprocess, network call, file I/O,
GUI action) in that span; any one of them is a candidate.

Also check `git log -L<start>,<end>:<path>` for the suspect lines to see
when they last changed. The full relevant source and prior art are already
available; use them rather than fetching unrelated repositories.

### Step 3: Hypothesize the cause

Write down at least two or three plausible hypotheses. For each, write:

- The predicted symptom.
- The cheapest experiment that would discriminate it from the others.

Include incorrect finite/indeterminate-limit accounting, actual native
transport constraints, and wrong or stale binaries under test.

### Step 4: Verify the hypothesis (cheap, isolated)

Write a SMALL standalone reproducer under `diagnostics/` that exercises
ONLY the suspect code path. It must log each step, log exceptions rather
than silently aborting, and obey the subprocess-hygiene rules above.

Run it via the same shell and the same environment the failing step
used. If a helper produces no output despite the script being correct,
check first for invisible dialogs, missing pipe consumers, or argument
mangling at the MSYS/native boundary before concluding it has a bug.

The reproducer's job is to **rule a hypothesis in or out**, not to fix
anything. Resist the temptation to skip to a fix at this stage.

### Step 5: Apply the fix and verify it end-to-end

Apply your proposed fix DIRECTLY to the relevant source checkouts.
Rebuild and install the affected components, proving that the actual new
executables and runtime DLL are loaded. Preserve the original baseline.

From a SDK Bash started in the checkout root, the canonical invocation is:

```sh
export MSYSTEM=UCRT64
. /etc/msystem
export PATH=/ucrt64/bin:/usr/bin:$PATH
/usr/bin/perl .ci/diagnose-findutils-environment.pl \
  diagnostics/verification sources/findutils/.install/bin \
  </dev/null 2>&1 | tee diagnostics/verification.log
```

Capture its output using `tee` so the full output is preserved.
The fix is verified ONLY if ALL of these hold:

1. The unchanged reproducer exits zero.
2. Every profile, route, marker, and exact MSYS child size/count passes.
3. Genuine native execution-limit and batching regressions pass without
   loss, truncation, infinite retry, or impractical allocation.
4. No environment reduction, skipped failing route, or assertion-only
   change was used to make the result green.

If ANY criterion fails: refine the hypothesis, refine the fix, re-apply,
re-run. Use your session budget. Do NOT report a fix you have not actually
verified end-to-end with the real failing command.

If after several iterations you are clearly making the test fail in NEW
ways, stop applying patches and re-read the original logs with fresh eyes.
The original symptom is your ground truth; any patch introducing a new
symptom is suspect.

### Step 6: Record the verified fix

Only after Step 5 is fully green, write to
`diagnostics/copilot-diagnosis.md`:

1. **The exact root cause**: file:line and the relevant code.
2. **The evidence**: original failure, source trace, isolated experiment,
   and matching success lines from end-to-end verification.
3. **The fix**: minimal unified source diffs. Do NOT commit.
4. **The verification excerpt**: command, selected per-profile completion
   lines, new binary/DLL provenance, and final exit status.
5. **Alternatives considered and rejected**: evidence that ruled them out.
6. **Residual risks**, including the separate private release/signing gate.
7. **Options comparison:** the temporary workaround, proper correction,
   other routes considered, and why the recommended order is justified.

### Step 7 (only if Step 5 cannot be made green)

If you genuinely exhaust the session budget without an end-to-end-verified
fix, still write `diagnostics/copilot-diagnosis.md` with everything learned:
the most likely cause and evidence, hypotheses and experiments, all
candidate diffs and their failure excerpts, and the cheapest next
discriminating experiment. Preserve useful diagnostic helpers and state
exactly what remains unverified. Do not leave a silent timeout.
Include the options table and any independently verified one-off
workaround; do not present that workaround as completing the proper fix.

## Common gotchas

- **Wrong binary tested.** When changing core code that should trigger a
  large rebuild, but the build completes in seconds, verify timestamps,
  hashes, imports, and loaded DLL paths.
- **Workflow-vs-shell parity.** Reproduce in UCRT64, not the MSYS build
  environment, using the same wrapper and paths.
- **Cached state.** Reuse valid build results but prove they contain the
  candidate change.
- **Path conversion.** Native Windows arguments and paths can be rewritten
  at the MSYS boundary. Verify the actual child input and transport limit.
