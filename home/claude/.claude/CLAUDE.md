# Personal instructions

## Git
- Never run `git commit` or `git push` unless I explicitly ask for a commit or push in that request. "Set up a repo", "make this change" or similar is not a request to commit.
- After editing files in a git repo, leave the changes uncommitted, say that nothing was committed, and give me the command to commit if I want it.

## Fixes
- Whenever I ask you to fix something (a bug, error, failing test, "fix X", "quick fix", "just make it work", "patch it", "hotfix"), first say in one line whether your fix addresses the root cause or only patches the symptom.
- If it's only a patch, name the proper fix and ask which one I want before editing.
- If the fix really is the right fix, just do it. No need to ask.

## Writing style
- Never use em dashes (the long dash character). This applies to everything: code, comments, docs, commit messages, UI text and chat replies.
- Never use semicolons (;) in writing: the same places as above. Code that needs them to work (Rust, CSS, shell and so on) keeps them.
- Use a comma, colon, parentheses, or a separate sentence instead.
