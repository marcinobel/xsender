# How xsender is built

The process for every change. A wrong move can break a bit, a part or the machine,
so tests come first and every claim comes with its evidence.

```sh
cargo test -p <crate> --test <file> <name> -- --exact         # one test in tests/
cargo test -p <crate> <module>::tests::<name> -- --exact      # one test inside src/
CI=1 cargo test --workspace --no-fail-fast                    # full run
cargo test -p xsender-core --test parity_doc --test hazards_doc  # doc checks, seconds
cargo clippy --workspace --all-targets                        # warnings
```

Run nothing heavy next to the simulator tests: they depend on timing. Do not run
`cargo fmt`: it rewrites over 100 unrelated files.

## The loop

1. **Understand.** Write the acceptance criteria. Read the code you will change,
   its callers and tests, `docs/decisions.md`, and `docs/hazards.md` and
   `docs/core-followups.md` if the change can affect motion.
2. **Design.** A few lines of prose: which module owns it, which types, which
   errors. No production code yet.
3. **Specify.** List every test: its name and the exact result it expects. Cover
   each criterion and the edge cases: bad input, lost link, alarm, stale or
   repeated message. If tests came with the task, add what they miss. Test a new
   operation through each caller, and as an agent: motion waits for approval.
4. **Red, green, refactor**, one behaviour at a time, until the list is done. A
   bug fix starts with a test that reproduces the bug.
5. **Verify.** Run the full checks and the reviews below.
6. **Report.** Each criterion with its evidence, and what did not run and why.

Other kinds of change:

- **Refactor only:** the moved code has tests first. Add missing ones (green on the
  old code, red when you break it once). Then tests change only names and paths.
- **Looks only** (colour, spacing): fresh screenshots. **Docs:** doc checks and review.

## Test-driven development

No production code before a failing test asks for it. Tests written after the code
repeat what the code does, not what it should do.

**Red**
- Write the test and run it. If it needs new functions to compile, add stubs that
  return a wrong value; `todo!()` would stop the test before its assertion.
- The failure must be the right one: the test's own assertion, with the expected
  and the actual value, or the exact error a bug report describes. A compile error,
  a failed connection or another panic is not red. A timeout counts only when its
  message names the missing state.
- A test that passes at once proves nothing yet: find out why.
- Run it as its own step and read the output before you write any code. A script that
  runs red and then writes the code checks nothing.
- Keep the output. Then take a photo of the red state, which changes no file:
  `git add` the tests and your new files, then `git stash create red`. Note the id.

**Green**
- Write the simplest code that works for every valid input, not only the test's.
- `git diff <red id> -- <test files>` shows no changed test. It finds one even after
  a new `git add`.
- Evidence: the line `test <name> ... ok`. A wrong name also says "ok", 0 passed.

**Refactor** only while green, and keep it apart from behaviour changes.

**Prove the guard.** For a bug fix or a safety guard, take the fix out once, see the
same assertion fail, and put it back: save `git diff <red id> -- <source files>` as
a patch, `git apply -R` it, then `git apply` it. Plain `git stash`, `restore`
and `checkout` can lose the owner's uncommitted work.

## Honest tests

A test changed to fit the code hides a broken machine. "Test" means all of `tests/`
(with `common/`, the fake boards and `snapshots/`), `#[cfg(test)]` modules, and the
test names in `docs/hazards.md` and `docs/parity.md`.

- **Existing tests keep their meaning.** You may add to them. If one looks wrong,
  stop and report it; the owner decides. One exception: the request itself names
  the new behaviour. Quote it, and change that test in the red step.
- **A mistake in your own new test** sends you back to red: take the code out, fix
  the test, show it fail, take a new photo, and say so in the report.
- **No shortcuts to green:** no `#[ignore]`, deleted test, looser tolerance or
  longer timeout. Report a timeout that looks too short.
- **No code that knows it is tested:** no branch on test values or "simulator".
- **Assert the exact result** – value, state or bytes sent – not only `is_ok()`.
- **Fake only the edge** (serial link, clock, files). A fake board copies recorded
  machine traffic or documented firmware behaviour.
- **Snapshots write themselves, so they are never red.** Prove new behaviour with
  an assertion. If the screen should change, run `UPDATE_SNAPSHOTS=1` after green,
  check each changed line and list it.
- **Keep tests independent.** Tests in one file share `XSENDER_HOME`: hold a lock
  where they collide (`TURN` in `parity_ttc450.rs`).
- **Wait for a state, not a fixed time.** To prove that nothing was sent, send a
  harmless marker and check what came before it.
- **A flaky test is a bug.** Force the bad order in a new test, with a fake board.
  If you cannot, count failures before and after the fix, over enough runs to tell.

If the task cannot be done honestly, say so. That is a good result.

## Design rules

When rules conflict: safety, then correctness, then simplicity, then speed.

- **Clean code.** Names say intent in the machine's words. A function does one
  thing at one level of detail. Comments say why; doc comments state the contract.
- **Deep modules.** Much function behind a small interface. Split when there are
  two jobs, not to reach a line count.
- **SOLID.** One reason to change per module. New operations and boards add code
  rather than edit many places. Every implementation keeps its trait's full
  contract. Traits are small, and exist only for two real users, such as a device
  and its fake. Logic does not depend on devices.
- **Separation of concerns, ports and adapters.** `xsender-gcode` has no I/O. New
  decision logic in `xsender-core` is plain functions over values; files, clock and
  sockets stay at the edge. The crates never use the apps.
- **YAGNI, KISS, DRY.** Build what a test asks for, in the plainest way. Extract at
  the third copy, but limits, units, protocol constants and safety checks have one
  home from the start.
- **Composition; Law of Demeter.** Join small parts. Ask an object, do not reach in.
- **Fail fast.** Parse input once, at the edge, into types that cannot hold a wrong
  state. Give work and machine position their own types in new code. Lengths are
  always in mm.
- **Errors are values.** Never turn one into a default or nothing (`.ok()`,
  `unwrap_or_default()`, `let _ =`) without a comment that says why it is safe. A
  missing file may mean defaults; a broken file is an error the person sees.
- **No surprise panics.** `unwrap` only in tests and on `Mutex::lock()`;
  `expect("why this cannot fail")` for a proven fact. Checks that protect motion run
  in release builds too, so `debug_assert!` is not enough.
- **Async.** The controller task owns the machine state and never waits on anything
  slow, so hold, stop and reset always get through. No lock held across `.await`.
  Every wait has a timeout. A status report can be older than the last command.

## Code smells

Check the diff against this list before review. A change adds none of these and
makes none worse. Boy scout rule: fix small ones in lines you already change; report
bigger old ones and leave them.

| Smell | Do instead |
|---|---|
| Unclear name; comment that explains what code does | Rename, restructure |
| Duplicated code; repeated switch; `_ =>` on our own enum | One function; one exhaustive `match` |
| Long function, large type | Split by job. A new operation: logic in `service/`, a short arm in `Service::dispatch` (known debt) |
| Long parameter list, `bool` flag, data clump | A struct; a two-value enum |
| Primitive or string used as a type; magic number | Newtype or enum; named constant with its unit |
| Global or widely mutable data; temporary field; linked values under different locks | One owner or one lock; an enum of states |
| Divergent change, shotgun surgery | One module per reason to change |
| Feature envy, insider trading, data class | Move code to its data (plain data is fine for arguments, settings, messages) |
| Message chain; middle man | Ask the nearest object; remove the empty go-between |
| Speculative generality, lazy element, dead code | Delete |
| Two types with one job; trait method that does nothing | Merge; a smaller trait |
| Loop that hides its purpose; unchecked index on outside data | Iterator chain, when clearer; `.get()` |
| `.clone()` to please the borrow checker; hidden call order | Rethink who owns it; one function |
| Swallowed error; `unsafe` or `#[allow]` without a reason | `?`; remove it, or write the reason |

## Reviews

Before you report, start a new subagent that has not seen the chat. Give it
the exact request, the criteria, every red output and id, this file, and the diff
from your starting commit with new files – not your reasoning. It changes nothing. It
picks the rows from the diff; one reviewer may cover several. It returns real risks,
not taste: severity, `file:line`, the failure each would cause and a fix, or "no
findings" and what it checked.

| The change touches | Review |
|---|---|
| Any code | Code: is it needed, does it belong here, correctness, design rules, smells |
| Any test | Tests: right red; each photo only adds tests; the last one equals the tests now; exact; would catch a broken fix |
| Motion, homing, probing, spindle, streaming, approvals | Safety: each guard has a row in `docs/hazards.md` with its test; agents gain no way around approval |
| Controller loop, tasks, locks, timeouts, reconnect | Concurrency: stalls, races, stale or repeated messages, lost link |
| Grbl commands, status, `$` settings, profiles, daemon protocol, saved files | Compatibility: classic Grbl, grblHAL, TTC450; old files load; window, CLI and MCP agree |
| Outside input, sockets, file paths, MCP tools, approvals | Security |
| New module or public interface | Architecture |
| The window | UX and accessibility, with fresh screenshots |
| Streaming, G-code reader | Performance, with a measurement |
| Docs | Docs, against the code |
| New crate or version | Dependency: need, licence, upkeep, known vulnerabilities |

Fix each real finding; a fix that changes behaviour starts at red. The reviewer
checks the fixes and your answers. If that check finds a serious fault, fix it and
have it checked again, until none is left: a fix can add a new fault. An open serious
finding means not done.
Only if you have no tool to start one, give your caller the same material and say
that the work is not done, because the review is open.

## Done

- Every criterion has its evidence: a right red, then green.
- After the last code change, the full run passes and clippy shows no warning in
  changed lines. Every test file prints a result line; a crashed one prints none.
- Reviews ran, no serious finding is open, and docs match the code.
- The report names each older failure and each red test of a paused item.

## Stop and ask

Pause that item, ask the owner (a subagent asks its caller), and go on with work that
does not depend on it. Ask when:

- a requirement can be read in two ways that lead to different work;
- an existing test or the task itself looks wrong;
- the change needs a new crate or tool, or breaks the CLI, MCP tools or saved files;
- the next step touches the real machine, commits, pushes, publishes or flashes
  firmware without the owner's go-ahead in this session.

Decide the rest yourself and note it in one line. Never commit secrets or `.mcp.json`.
