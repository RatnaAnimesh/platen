# Taking part

## Telling us what you think

Press **Feedback** at the top of Platen. It opens a form here with your version filled in, or copies your words so that you can
send them in a chat. You can also [open the form yourself](https://github.com/RatnaAnimesh/platen/issues/new?template=feedback.yml).
Opinions count as much as bugs: “I could not find how to…” is exactly what helps.

## Changing Platen

Nobody works on `main` directly. What lands there reaches every installed copy within minutes of being released.

1. Get the latest: `git switch main`, then `git pull`.
2. Start a branch named after the change: `git switch -c colour-wheel`.
3. Commit in small steps. `cargo test`, `cargo fmt` and `cargo clippy --all-targets -- -D warnings` should pass.
4. `git push -u origin colour-wheel`, and open a pull request. Say what changes for the people who use Platen. Its title ends up in
   the release notes.
5. GitHub tries it on macOS, Windows and Linux. If `main` has moved on meanwhile, `git merge origin/main` into your branch.
6. When everything passes and somebody has read it, merge it and delete the branch. The release follows by itself.

Something went out broken? Do not repair it in place: `git revert` it on a branch and merge that. The revert is a release too.

[How it works](docs/how-it-works.md) explains the code.
