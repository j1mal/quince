# Quince: guide for AI agents

Quince is a public soft fork of [Pomme](https://github.com/PommeMC/Client), a Minecraft Java client in
Rust and Vulkan. The fork adds one thing: joining **Forge 1.20.1** modpack servers. Pomme's native
version is 26.3; older servers are translated to it.

**Start with [docs/ai/status.md](docs/ai/status.md)**: what works, what's in progress, what's next.

| Read | When |
|---|---|
| [docs/ai/status.md](docs/ai/status.md) | Always, first |
| [docs/ai/architecture.md](docs/ai/architecture.md) | Before changing code: how a modded join works and where our code hooks in |
| [docs/ai/testing.md](docs/ai/testing.md) | Building, tests, local Forge servers, screenshots |
| [docs/ai/decisions.md](docs/ai/decisions.md) | Before reopening a design question |
| [docs/ai/upstream.md](docs/ai/upstream.md) | Merging a new Pomme |
| [docs/modded/](docs/modded/) | Technical notes per area, and the pack export format |
| [CONTRIBUTING.md](CONTRIBUTING.md), [BUILDING.md](BUILDING.md) | Pomme's own rules and build setup; they apply here too |

## Rules

1. **Parity.** The target is what a real Forge 1.20.1 client with the same mods shows and does. Check
   against the reference (vanilla or the mod) and write down anything you had to guess.
2. **Stay mergeable.** Put new logic in our own files (`modded.rs`, `pomme-forge`, `pomme-modpack`) and
   keep hooks in Pomme's files to a line or two. With no `--mod-pack`, behaviour stays Pomme's, apart
   from fixes that would suit Pomme too.
3. **General before specific.** Get facts from the exporter if the server knows them, then from a small
   data file per mod in `modded/compat/`. Mod names in Rust code are the last resort.
4. **Nobody else's work.** Never commit pack exports, mod jars, Mojang or mod assets, or code copied from
   a mod. Looking up facts is fine.
5. **Server data is untrusted.** No panics, unbounded allocation or unbounded recursion on it. No
   `unwrap()` outside tests.
6. **Honest reports.** Say what was seen working, what was only tested in code, and what is a guess.

## Workflow

- `main` is ours and the default branch. `master` mirrors Pomme: never commit to it.
- Work on `feat/`, `fix/`, `docs/` or `chore/` branches and merge into `main` once the checks in
  testing.md pass. Docs-only changes may go straight to `main`.
- Several agents at once: one `git worktree`, server port and export copy each.
- Commit with the repository's configured no-reply address; never put a personal one in commits or files.
- Never push to `upstream` or open issues and pull requests there unless the owner asks.
- **Before you finish**, update `docs/ai/status.md` in the same change. Add to decisions.md if you made a
  choice someone might later question, and to architecture.md if a hook or crate changed.

## Working with the owner

They want short, plain-English updates and long stretches of independent work. Pick sensible defaults, run
things in parallel, and ask only about what can't be undone or is truly their call. Their PC should stay
usable while you work.
