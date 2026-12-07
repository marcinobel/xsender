#!/usr/bin/env python3
"""Maintains docs/parity.md.

  scripts/parity.py init                       build parity.md from docs/gsender-inventory.md (keeps existing statuses)
  scripts/parity.py set ID[,ID...] STATUS PROOF   STATUS: done | open | out-of-scope ; PROOF: path::test (';' separated)
  scripts/parity.py stats                      counts per status
"""
import re, sys, os

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
INV = os.path.join(ROOT, "docs", "gsender-inventory.md")
PAR = os.path.join(ROOT, "docs", "parity.md")
HEADER = """# gSender feature parity

Every user-facing gSender feature (v1.6.6, commit 19b19e3), found by reading the
gSender source (`src/`, `packages/`); the raw inventory with gSender file paths is
`docs/gsender-inventory.md`.

Status:
- **done** – xsender has it, and the named test proves it.
- **open** – not built yet.
- **out of scope** – the owner decided xsender will not do it (reason given).

Proof names a test as `path::test_name`. `cargo test -p xsender-core --test parity_doc`
fails if a done row has no proof or names a test that does not exist.
Simulator tests need `scripts/fetch-refs.sh sim`.

"""

def read_existing():
    st = {}
    if os.path.exists(PAR):
        for line in open(PAR):
            m = re.match(r"\| (`[^`]+`|[a-z0-9-]+) \| (.*?) \| (done|open|out of scope) \| (.*?) \|\s*$", line.strip())
            if m:
                st[m.group(1).strip("`")] = (m.group(3), m.group(4))
    return st

def init():
    st = read_existing()
    out = [HEADER, "SUMMARY\n"]
    for line in open(INV):
        if line.startswith("## "):
            out.append("\n" + line.rstrip() + "\n\n| ID | Feature | Status | Proof / reason |\n|---|---|---|---|\n")
        m = re.match(r"\| ([a-z0-9-]+) \| (.*?) \| .*? \| (.*?) \|\s*$", line.strip())
        if m and m.group(1) != "ID":
            fid, feat = m.group(1), m.group(2).replace("|", "/")
            s, p = st.get(fid, ("open", ""))
            out.append(f"| {fid} | {feat} | {s} | {p} |\n")
    write("".join(out))

def write(text):
    rows = re.findall(r"^\| [a-z0-9-]+ \| .*? \| (done|open|out of scope) \|", text, re.M)
    c = {k: rows.count(k) for k in ("done", "open", "out of scope")}
    summary = f"**Total {len(rows)} · done {c['done']} · open {c['open']} · out of scope {c['out of scope']}**\n"
    text = re.sub(r"^(SUMMARY|\*\*Total .*\*\*)\n", summary, text, count=1, flags=re.M)
    open(PAR, "w").write(text)
    print(summary.strip())

def set_rows(ids, status, proof):
    status = {"out-of-scope": "out of scope"}.get(status, status)
    text = open(PAR).read()
    for fid in ids.split(","):
        pat = re.compile(r"^\| " + re.escape(fid) + r" \| (.*?) \| (done|open|out of scope) \| (.*?) \|$", re.M)
        if not pat.search(text):
            sys.exit(f"no row {fid}")
        text = pat.sub(lambda m: f"| {fid} | {m.group(1)} | {status} | {proof} |", text)
    write(text)

if __name__ == "__main__":
    a = sys.argv[1:]
    if not a or a[0] == "init": init()
    elif a[0] == "set": set_rows(a[1], a[2], a[3] if len(a) > 3 else "")
    elif a[0] == "stats": write(open(PAR).read())
