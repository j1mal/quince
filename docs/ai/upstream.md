# Taking in a new Pomme

`upstream` is PommeMC/Client with pushing disabled; `master` follows it exactly.

```bash
git fetch upstream
git switch master && git merge --ff-only upstream/master && git push origin master
git switch -c chore/upstream-<date> main && git merge master
```

Then run every check in [testing.md](testing.md), including a join to a modded server, and merge into `main`.
Merge often: small merges are easy ones. Merge, don't rebase, since `main` is public.

Watch for:

- **`README.md` is ours**, written for Quince: on a conflict keep our version.
- **A new native version.** Check that nothing of ours names it, and that models older mods build on still
  exist (`renamed_model` in `world/block/model.rs`).
- **Block state ids** turned back into `u16`, and a changed terrain vertex (`renderer/chunk/mesher.rs`).
- **`EntityKind`, `open_registry!` and the registry tables**: our ids sit past the native end.
- **A fix of ours arriving from Pomme** (old versions' sky; Pomme's issues #1152, packets 1.20.1 lays out
  differently, and #1154, `grass` and `chain` models on older servers): drop ours for theirs.

On a fresh clone set the remote up with:

```bash
git remote add upstream https://github.com/PommeMC/Client.git
git remote set-url --push upstream DISABLED
```

Fixes that aren't about mods would help Pomme too, but offering them is the owner's call.
