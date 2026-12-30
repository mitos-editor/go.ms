# Go for Mitos

Install [Go](https://go.dev/dl/) and make sure `go` is on your `PATH`.

## Install

Check that `ms --health --summary` shows plugin API 0.4, then run

```fish
ms --install-plugin mitos-editor/go.ms
```

For older editors, pin a release in your [Mitos config](https://github.com/mitos-editor/mitos/blob/main/book/src/plugins.md#keep-your-plugin-list-in-configtoml).
Use [v0.3.0](https://github.com/mitos-editor/go.ms/releases/tag/v0.3.0) for API 0.3 and [v0.2.0](https://github.com/mitos-editor/go.ms/releases/tag/v0.2.0) for API 0.2.

## Run tests

Save your changes first. Go reads files from disk. Run `:workspace-trust`
if Mitos asks for permission to run external commands. Only trust projects
you have reviewed.

| Command | Action |
| --- | --- |
| `:go.test` | Run the current package's tests |
| `:go.test-nearest` | Run the test under the cursor in a `_test.go` file |
| `:go.test-results` | Preview the latest output, with failures first |
| `:go.test-last` | Repeat the last run in the same package |
| `:go.test-failed` | Rerun failing tests, including the parent of any failed subtest |
| `:go.clear-results` | Clear inline results in this file |

Press Ctrl-c to stop a run. In a saved test file, Mitos shows pass, fail
or skip beside each test and the time when available. Edit the file to
clear those labels. In the results picker, press Enter to jump to a known
location or Ctrl-q to send locations to the quicklist. Previews are short
and only kept for the current session.

Press `Space l` on a saved test function to run it. Each test command,
including a rerun, replaces the previous test diagnostics. Add `"plugins"`
to your status line to see the last result.

## Check coverage and speed

- In a saved Go source file outside the tests, run `:go.coverage` to
  highlight covered and missed statements. Run `:go.clear-coverage` to
  remove the highlights. Mitos cleans up the temporary coverage file.
- Run `:go.benchmark` twice in the same package to compare nanoseconds
  per operation. Lower is faster. Each result is a single measurement,
  so small differences can be noise.

## Edit JSON tags

Place the cursor inside a struct. Run `:go.add-tags` to add missing JSON
tags, e.g. `UserID` becomes `user_id`. Run `:go.remove-tags` to remove
JSON tags, including existing ones. Other tags stay in place. These commands
work on exported fields declared one per declaration. Use undo to revert the edit.

## Configure the test timeout

The plugin gives Go tests 90 seconds by default. To change the timeout,
add a Go duration to your Mitos `config.toml` and run `:config-reload`.

```toml
[plugins.go.config]
timeout = "45s"
```

Mitos limits the whole command, including compilation, to two minutes.

## Develop

Install [rustup](https://rustup.rs/) and run `cargo test --locked` in this
checkout. The toolchain file selects Rust and the WebAssembly target.
After reviewing the code, trust the checkout with `:workspace-trust`.
Run `:plugin-dev .` from its root in Mitos to try your changes for this session.
