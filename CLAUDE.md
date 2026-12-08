# xsender – agent notes

Build, test and layout: @README.md

- Rust comes from Homebrew rustup and is not on `PATH` by default. Run
  `export PATH=/opt/homebrew/opt/rustup/bin:$PATH` before `cargo`.
- All machine testing runs on the grblHAL simulator. No CNC is connected: never
  connect to a real machine, push, publish or flash firmware without asking the
  owner.
- A parity row is `done` only with a test that proves it. Change statuses with
  `scripts/parity.py set`, then run
  `cargo test -p xsender-core --test parity_doc --test hazards_doc`.
- A new safety guard gets a row in `docs/hazards.md` with its simulator test.
- UI changes need fresh screenshots (`scripts/ui-screenshots.sh`).
