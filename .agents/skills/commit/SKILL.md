---
name: commit
description: Commit the working tree's changes (modified, new and deleted files), split into several commits when they hold separate changes. Run with /commit.
disable-model-invocation: true
---

# Commit the changes

Commit every change in the working tree: modified, deleted and untracked files, staged or not. Whatever is staged
already has no special meaning; regroup it like the rest.

## 1. Look

- `git status` and `git diff HEAD` (with `--stat` first if it is large), and read each untracked file. If there are no
  changes, say so and stop.
- Leave out, and mention at the end, anything that shouldn't be committed: secrets or `.env` files, build output, logs,
  scratch files. If unsure about a file, ask before committing it.
- `git log --oneline -15` for the subject style in use; match it. Read a few full messages (`git log -5`) for the body
  style.
- If on `main`, stop and ask for a branch name before committing.

## 2. Group

Split the changes into commits that each do one thing a reviewer would name on its own (a feature, a fix, a restyle, a
refactor). Keep together what belongs together: a feature with its strings in every translation catalog, its
migration, its tests and its docs. Don't split for the sake of it; one
commit is right when the changes are one change.

A file can hold hunks for different commits. Stage them without interactive git: write the hunks for one commit as a
patch in the scratchpad directory and `git apply --cached` it, or ask when a split is ambiguous.

Order the commits so each one builds on its own (a helper before the code that uses it).

## 3. Commit

Start with `git reset` (unstages only; the files keep their changes). For each group: stage exactly its changes
(`git add <paths>`, or a patch as above), check `git diff --cached`, then `git commit` with a message in the repo's
style:

- Subject: what changes for the player or developer, in the style of the recent log.
- Body: why, and anything a reviewer wouldn't see from the diff (a migration to apply, a choice made over an obvious
  alternative, what was or wasn't tested). Wrap at 120 columns. Skip the body when the subject says it all.
- End with the attribution lines from the system reminder, if there are any.

If the repo has a pre-commit hook that checks the whole working tree, a later group's files can fail an earlier
commit's check; that's fine to fix wherever the cause is. If the repo pins its Node version (`.nvmrc`, `.node-version`,
`package.json` `engines`) and the package manager refuses the engine, run the commit under that version with whichever
version manager is installed (`command -v mise fnm volta asdf`, or nvm through `source ~/.nvm/nvm.sh && nvm exec -- git commit …`), e.g. `mise exec node@<version> -- git commit …`.
If none is installed, stop and ask rather than skip the hook. If the hook fails, fix the cause, restage, and commit
again; never `--no-verify`.

## 4. Report

List the commits (`git log --oneline <start>..HEAD`) with a line each on what went where, and name anything left
uncommitted and why. `git status` should show nothing else. Don't push.
