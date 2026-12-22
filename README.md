# Go tests for Mitos

Install [Go](https://go.dev/dl/) and make sure `go` is on your `PATH`.

## Install

This version requires the experimental Mitos plugin API 0.2. Check
`ms --health --summary` before installing. The v0.1.0 release uses the
older API.

Download the `plugin` artifact from a successful [CI run](https://github.com/mitos-editor/go.ms/actions/workflows/ci.yml)
for this revision. Unzip it and run this command in the directory
containing `go.tar.gz`.

```sh
ms --install-plugin go.tar.gz
```

If Mitos is open, run `:plugin-reload go`. Repeat the installation to update.

## Use

Open a saved Go file in a project you trust. Choose a test from the code
actions menu or run a command. Press Ctrl-c to stop a run.

- Run `:go.test` to test the package in the current file's directory.
- In a `_test.go` file, place the cursor inside a test function and run
  `:go.test-nearest` to run just that test.

Mitos shows failures as diagnostics. Running the same command again replaces
its diagnostics. A passing run clears them. Save changes before running tests,
since Go reads files from disk.

Run `:workspace-trust` if Mitos asks for permission to run external commands.
Only trust projects you have reviewed.

## Configure the test timeout

Both commands give Go tests 90 seconds by default. To change the timeout,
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
