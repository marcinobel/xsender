# xsender – agent notes

**Read `SDLC.md` first and follow it for every change.** It is the standard way of
working here: tests are specified and written first, shown failing for the right
reason, and only then is the code written.

@SDLC.md

Build, test and layout: @README.md

- Rust comes from Homebrew rustup and is not on `PATH` by default. Run
  `export PATH=/opt/homebrew/opt/rustup/bin:$PATH` before `cargo`.
- Machine testing runs on the grblHAL simulator. The owner's TTC450 Ultra is
  sometimes connected (`docs/twotrees.md`): never connect to it, move it, push,
  publish or flash firmware without the owner's go-ahead for that session.
- Move the real machine only through the MCP tools. A shell command such as
  `xsender jog` counts as a person and skips the owner's approval.
- Project knowledge lives in the repository, mostly in `docs/` – owner decisions
  in `docs/decisions.md`. Do not keep project notes in agent memory files.
- Screenshots come from `scripts/ui-screenshots.sh` (simulator, key screens) and
  `scripts/ui-tour.sh` (every tab and page, plus the dialogs and states listed in
  `apps/xsender-ui/tests/ui_tour.rs`, made-up data).
- A parity row is `done` only with a test that proves it. Change statuses with
  `scripts/parity.py set`, then run
  `cargo test -p xsender-core --test parity_doc --test hazards_doc`.
