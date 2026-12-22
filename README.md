# Go tests for Mitos

Install [Go](https://go.dev/dl/) and make sure `go` is on your `PATH`.

## Install

Plugin support in [Mitos](https://mitos.computer/) is experimental.
If your build supports GitHub installs, run

```sh
ms --install-plugin mitos-editor/go.ms
```

On builds that only accept local archives, download
[`go.tar.gz`](https://github.com/mitos-editor/go.ms/releases/latest/download/go.tar.gz)
and run `ms --install-plugin go.tar.gz` in the download directory.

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
Trust the checkout in Mitos and run `:plugin-dev .` to load your changes
for this session. On builds that require an explicit name, use
`:plugin-dev . go`.
