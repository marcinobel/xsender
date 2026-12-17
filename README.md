# xsender

xsender is a G-code sender for Grbl and grblHAL CNC routers, written in Rust. It
aims at feature parity with gSender, and it is CLI- and MCP-native: AI agents
such as Claude Code can drive the machine through the same operations as the
desktop window.

xsender works in millimetres only. It refuses programs and commands in inches
(G20), and it does not move a machine that reports in inches (`$13=1`). Export
programs in mm, and set `$13=0` on such a machine.

## Layout

| Path | What it is |
|---|---|
| `crates/xsender-gcode` | G-code reader: parsing, modal state, toolpath, bounds, time estimate |
| `crates/xsender-core` | Controller (Grbl/grblHAL link), job streaming, safety guards, every operation, simulator harness |
| `apps/xsender` | `xsender` binary: daemon, CLI, MCP server (`xsender mcp`), simulator launcher (`xsender sim`) |
| `apps/xsender-ui` | `xsender-ui` desktop window (egui + wgpu); talks to the daemon |
| `sim/patches/` | Patch for the grblHAL simulator (virtual switches and probe) |
| `scripts/` | Reference fetch, parity table tool, screenshot scripts, gSender reader oracle |
| `docs/` | Parity, hazards, licenses, TwoTrees machines, UI plan, core follow-ups, screenshots |

The daemon owns the machine connection. The window, the CLI and MCP agents all
talk to it over a local socket (`$XSENDER_SOCKET`, default
`~/.xsender/xsender.sock`). Settings live in `$XSENDER_HOME` (default
`~/.xsender`).

## Build and test

Needs a Rust toolchain (edition 2024, Rust 1.85 or newer), plus git, cmake and a
C compiler for the simulator.

Platforms:

- macOS: supported and tested.
- Linux: type-checks (`cargo check --target x86_64-unknown-linux-gnu`), not yet
  built or run.
- Windows: does not build (the daemon socket is a Unix socket, in
  `crates/xsender-core/src/rpc.rs`; the scripts need a Unix shell).

```sh
scripts/fetch-refs.sh            # simulator (3- and 4-axis) + gSender checkout into .refs/; both are needed for the full test run
cargo build --workspace
CI=1 cargo test --workspace --no-fail-fast
```

- `scripts/fetch-refs.sh sim` builds only the simulator. That is enough for the
  `xsender-core` and `xsender-ui` tests, but
  `crates/xsender-gcode/tests/gsender_oracle.rs` needs `.refs/gsender` too.
- No CNC is needed: every machine test runs on the grblHAL simulator
  (`.refs/Simulator/build/grblHAL_sim`, and `build4/` for the A axis). Set
  `XSENDER_SIM` or `XSENDER_SIM4` to use another binary.
- The simulator is slow. A full run takes about 20 minutes, and up to 50 on a busy
  computer; the slowest single test files take two to three minutes. Run a full run
  in the background, with its output in a file. Other heavy work, such as the tests
  of another project, can make it fail: see "Weak spots in tests and tooling" in
  `docs/core-followups.md`. Run one file with
  `cargo test -p xsender-core --test parity_rotary`.
- The grblHAL simulator is not a classic Grbl board. Behaviour seen only on a
  real TwoTrees TTC450 Ultra (silent while homing, no homed flag, machine name
  in `$I`) is tested against a fake board built from that machine's recorded
  traffic: `crates/xsender-core/tests/common/fake_ttc450.rs`, tests in
  `parity_ttc450.rs` and `homing_count.rs`.
- Timing faults, such as a status report older than the last command, are forced
  with a fake board that acts late:
  `crates/xsender-core/tests/common/fake_late_grbl.rs`, tests in
  `stop_late_reports.rs`.
- Stops, holds, lost links, millimetres only, tool changes and homing counts are tested on a fake classic Grbl 1.1 board, built
  from the rules in its source: `crates/xsender-core/tests/common/fake_grbl11.rs`,
  tests in `stop_ends_work.rs`, `lost_link.rs`, `metric_only.rs`,
  `tool_change_modes.rs`, `daemon_end.rs`, `homing_count.rs` and `apps/xsender-ui/tests/ui_daemon_link.rs`.
- To check a test against code that is already committed, use a copy, so that your
  working tree stays as it is:

  ```sh
  mkdir <folder>
  git archive <commit> | tar -x -C <folder>
  ln -s "$PWD/.refs" <folder>/.refs       # the simulator
  # copy the test file and its tests/common/ into <folder>, then run cargo test there
  ```
  Keep the copy's build apart: if `CARGO_TARGET_DIR` is set, set it to
  `<folder>/target` for the copy. A target folder shared with the working tree
  makes cargo trust stale builds in both.
- Unit tests in the window crate run with `--lib`, and `--exact` needs the
  module path from the crate root (most sit under `app::`, others under
  `backend::`, `ui_kit::` and so on), for example
  `cargo test -p xsender-ui --lib app::trust::tests::only_x_and_y_go_sideways -- --exact`.
  List the names with `cargo test -p xsender-ui --lib -- --list`.
- Tests in one test file share one temporary `XSENDER_HOME`, so they share the
  settings file. A test that depends on a setting must set it first (see
  `fresh_rotary` in `crates/xsender-core/tests/parity_rotary.rs`).
- The doc checks run in seconds, without the simulator:
  `cargo test -p xsender-core --test parity_doc --test hazards_doc`.
  - `parity_doc`: `docs/parity.md` and `docs/gsender-inventory.md` have the
    same row IDs, every gSender feature folder is named in the inventory, and
    every done row names a test (`path::test`) that exists.
  - `hazards_doc`: every test named in `docs/hazards.md` (`module::test`) exists.

## Try it on the simulator

After `cargo build`, the binaries are in `target/debug/` (they are not on
`PATH`). Use separate terminals, and run the `export` line in each one first.
Without it the commands use the normal socket, and can move a real machine that
a running daemon is connected to:

```sh
export XSENDER_HOME=~/.xsender-sim XSENDER_SOCKET=~/.xsender-sim/xsender.sock
target/debug/xsender sim --port 23456                 # grblHAL simulator on TCP (3-axis only)
target/debug/xsender daemon --connect 127.0.0.1:23456 # the daemon owns the connection
target/debug/xsender status                           # any operation: xsender <op> key=value ...
target/debug/xsender ops                              # list operations; `xsender ops <name>` shows arguments
target/debug/xsender-ui                               # desktop window
```

- The CLI starts a daemon itself when none is running, but not for a stop
  (`soft_reset`, `feed_hold`, `jog_stop`, `job_stop`, `job_pause`): a new daemon
  has no link to the machine, so the stop is an error instead.
- `xsender sim` has no 4-axis option. For the A axis, run
  `.refs/Simulator/build4/grblHAL_sim` directly.

Stop the simulator: `grblHAL_sim` ignores SIGTERM, so a plain `kill` leaves it
running. `pkill -KILL -f grblHAL_sim` stops every simulator on the machine,
including ones a test run is using, so run it only when no tests run.

For an agent, register `xsender mcp` as a stdio MCP server (MCP – Model Context
Protocol, the standard way AI agents call tools). Agent motion waits for a
person's approval by default. Agents cannot approve: the xsender window comes
to the front with an Allow box, or a person runs `xsender approvals` and
`xsender approve <id>`. The agent tools link up again by themselves after a
daemon restart. After the first link of a
session they never start a daemon themselves: one that a person stopped stays
stopped until a person, or a new agent session, starts it. See
`docs/hazards.md`.

## Docs

| Page | What it holds |
|---|---|
| [`docs/parity.md`](docs/parity.md) | Every gSender feature, its status and the test that proves it. Edit with `scripts/parity.py`: `set ID STATUS PROOF` (STATUS is `done`, `open` or `out-of-scope`), `stats`. Add a new row to the inventory first, then by hand to the table. `init` rebuilds the table from the inventory: it keeps statuses, but it deletes the "xsender: …" notes in the feature column |
| [`docs/gsender-inventory.md`](docs/gsender-inventory.md) | Raw feature list with gSender source paths (commit 19b19e3) |
| [`docs/hazards.md`](docs/hazards.md) | What can go wrong on a real machine, the guard, and its test |
| [`docs/stop-hunt.md`](docs/stop-hunt.md) | What each way to stop does in each machine state, the dangers found, and which are fixed |
| [`docs/licenses.md`](docs/licenses.md) | gSender, SolidCraft and grblHAL license check and how each is used |
| [`docs/twotrees.md`](docs/twotrees.md) | TwoTrees machine profiles and the TTC450 Ultra rotary |
| [`docs/real-machine-tests.md`](docs/real-machine-tests.md) | The plan of the next tests on the owner's TTC450 Ultra: setup, steps, expected result, risk |
| [`SDLC.md`](SDLC.md) | How every change is built: test-first loop, honest tests, design rules, code smells, reviews, definition of done. Its sources: [`docs/sdlc-sources.md`](docs/sdlc-sources.md) |
| [`docs/decisions.md`](docs/decisions.md) | Owner decisions on scope and way of working, newest first |
| [`docs/core-followups.md`](docs/core-followups.md) | Core and window changes still waiting for the owner, and known weak spots in tests and tooling; read before changing stop, homing, probing, pause and resume, rotary, tool-change, zeroing or `set_position` code |
| [`docs/ui-enhancement-plan.md`](docs/ui-enhancement-plan.md) | UI redesign plan (PR #1) and the status of every review finding |
| [`docs/ui-audit-2026-12-16.md`](docs/ui-audit-2026-12-16.md) | Full UI audit from the `scripts/ui-tour.sh` shots, compared with other senders: ranked changes, information hierarchy, owner decisions (taken 2026-12-16), status of each change |
| [`docs/ui-plan-2026-12-16.md`](docs/ui-plan-2026-12-16.md) | Plan to fix every audit finding with parallel worker agents (file-exclusive streams), then a fresh review swarm – done 2026-12-17; open items in `docs/core-followups.md` |
| [`docs/screenshots/`](docs/screenshots/) | Window screenshots, made with `scripts/ui-screenshots.sh` on the simulator. For every tab and page, and the dialogs, menus and machine states listed in `apps/xsender-ui/tests/ui_tour.rs` (about 180 shots, made-up data, no simulator, about 40 s), run `scripts/ui-tour.sh` (writes `target/ui-tour/`) |

## License

MIT or Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`), except `sim/patches/`,
which patches GPL-3.0 grblHAL code and is GPL-3.0. gSender is GPL-3.0 and is used only as a
reference and test oracle; none of its code or assets are in this repository
(`docs/licenses.md`).
