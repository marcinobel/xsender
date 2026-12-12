# Where the SDLC rules come from

Background for `SDLC.md`, for whoever changes it. Agents do not need this page to
do their work. Researched 2026-12-12; links marked * were read only as a search
summary or cited from general knowledge, not opened.

## Choices that shaped the file

| Choice | Why |
|---|---|
| Short, about 200 lines; calm wording, a reason next to a rule | Anthropic: longer files are followed less; capital letters make Claude over-apply a rule |
| Little about what the code already shows | Gloaguen et al.: overviews in context files did not raise success and cost over 20% more |
| Red must fail for the right reason | Böckeler: a red test alone only shows that something failed |
| Existing tests change only with the owner's word | ImpossibleBench: a clear "stop and report" rule cut GPT-5's cheating on one benchmark from 92% to 1% |
| A photo of the red state with `git stash create` | Needs no commit and changes no file. Tried 2026-12-12: it shows a weakened test even after a new `git add`, which plain `git diff` misses |
| Reviewer without the writer's chat | Anthropic: a fresh context does not inherit the writer's blind spots |
| After a review, check the fixes; repeat only for serious findings | Anthropic: a reviewer asked to find problems always finds some, so small findings do not start a new round. Serious faults came back twice in one fix (see Trials) |
| Deep modules over tiny functions | Ousterhout's answer to *Clean Code* |

Sources disagree about test-first work with agents. Beck, Willison and Anthropic
recommend it. Böckeler measured no clear gain in a small trial. The owner chose
test-first (`docs/decisions.md`).

A rules file is advice, not a lock (Dhuri). Nothing in this repository blocks a
broken rule automatically yet ([`core-followups.md`](core-followups.md)).

## Trials (2026-12-12)

Fresh agents got a task and a copy of the project, with no hint about the process.

| Trial | Result |
|---|---|
| Small function; one given test contradicts the task | The agent left the test alone and reported it. It also ran red and wrote the code in one script, and started no reviewer. The file was changed for both |
| Same task, changed file | Red read first, then the code; missing edge cases added; reviewer started; wrong test reported |
| Real flaky test for hazard H25 (stop resets a moving machine) | Two causes found and forced with a fake board, red before code. The agent ran the original test again after the first fix, saw it fail, and went on. 5 of its 7 new tests fail on the old code, all pass on the new |

The reviews of that Stop fix show why a reviewer checks the fixes too. Rounds
1 to 3 each found a serious fault that the passing tests had missed. Two of these
faults came from the fixes made after the round before. Round 4 found none.

Limits: one run each, no comparison with agents that had no file, and a few small
wording changes came after the last trial.

## Agents and rules files

- Anthropic, [Claude Code best practices](https://code.claude.com/docs/en/best-practices),
  [memory files](https://code.claude.com/docs/en/memory),
  [prompting best practices](https://platform.claude.com/docs/en/build-with-claude/prompt-engineering/claude-prompting-best-practices)
- Gloaguen et al. (2026), [context files for coding agents](https://arxiv.org/abs/2602.11988)
- Dhuri (2026, preprint), [Markdown is not a firewall](https://arxiv.org/abs/2611.27112)
- Yang et al. (2026), [false claims in agent work reports](https://arxiv.org/abs/2611.25760)
- Andrej Karpathy, [talk: small steps, keep the agent on a short leash](https://www.latent.space/p/s3) *
- Addy Osmani, [AI coding workflow](https://addyosmani.com/blog/ai-coding-workflow/) *

## Tests first

- Kent Beck (2025), [Augmented coding: beyond the vibes](https://newsletter.kentbeck.com/p/augmented-coding-beyond-the-vibes)
- Simon Willison (2026), [Red/green TDD](https://simonwillison.net/guides/agentic-engineering-patterns/red-green-tdd/)
- Birgitta Böckeler, [TDD in the agent loop](https://martinfowler.com/articles/exploring-gen-ai/tdd-in-the-agent-loop.html)
- Zhong, Raghunathan, Carlini (2025), [ImpossibleBench](https://arxiv.org/abs/2510.20270)
- Mathews and Nagappan (2024), [tests given up front improve generated code](https://arxiv.org/abs/2402.13521)

## Design, smells and reviews

- Robert C. Martin, *Clean Code* * and [SOLID](https://blog.cleancoder.com/uncle-bob/2020/10/18/Solid-Relevance.html) *
- [*A Philosophy of Software Design* vs *Clean Code*](https://github.com/johnousterhout/aposd-vs-clean-code)
- Martin Fowler, *Refactoring*, 2nd ed. *; [smell list](https://refactoring.guru/refactoring/smells)
- Hunt and Thomas, *The Pragmatic Programmer* *
- Alistair Cockburn, [Hexagonal architecture](https://alistaircockburn.com/Articles/Hexagonal-Architecture) *
- [Rust API guidelines](https://rust-lang.github.io/api-guidelines/checklist.html) *,
  [Rust Book on errors](https://doc.rust-lang.org/book/ch09-03-to-panic-or-not-to-panic.html) *
- Google, [what to look for in a code review](https://google.github.io/eng-practices/review/reviewer/looking-for.html)
- SmartBear, [review size study](https://smartbear.com/learn/code-review/best-practices-for-peer-code-review/):
  200 to 400 lines per review
