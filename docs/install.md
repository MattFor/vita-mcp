# Installing, building and testing

## From a release

Each [release](https://github.com/MattFor/vita-mcp/releases) has a static `vita-mcp` for Linux on x86_64 and aarch64,
with `SHA256SUMS` and build provenance. Download `vita-mcp-x86_64-unknown-linux-musl-v*.tgz`, then:

```sh
tar -xzf vita-mcp-x86_64-unknown-linux-musl-v*.tgz
install -Dm755 vita-mcp-x86_64-unknown-linux-musl-v*/vita-mcp ~/.local/bin/vita-mcp
```

Check a download with `sha256sum -c SHA256SUMS --ignore-missing` and
`gh attestation verify FILE --repo MattFor/vita-mcp`.

## The console

The console needs VitaCompanion 1.13 or newer. For USB, its USB mode must be on, and Linux needs a udev rule. The steps
are in the [install page of vita-driver](https://github.com/MattFor/vita-driver/blob/master/docs/install.md). `vita doctor`
checks each of them.

`vita-mcp` goes through the `vitad` daemon when it runs, and opens the console itself when it does not. On Windows there
is no daemon.

## Building and testing

Build with Rust 1.88 or newer. The crates of [vita-driver](https://github.com/MattFor/vita-driver) are not on crates.io
yet, so clone it beside this repository:

```sh
git clone https://github.com/MattFor/vita-driver
git clone https://github.com/MattFor/vita-mcp
cd vita-mcp
cargo build --release
cargo test
```

The tests need no console. They drive every tool through an in-memory MCP client over the simulated console of
vita-driver: also with a pulled cable, a silent console, a cancel and a full card. Others start the real program, with and
without the daemon. The tests also pass on macOS 15 and on Windows 11, there without the daemon.

`tests/snapshots/tools.json` pins the tool list. After a deliberate change, review the diff and accept it with
`UPDATE_SNAPSHOTS=1 cargo test`.

The hardware session needs a console. It changes files only in `ux0:data/vita-mcp-test` and leaves one screenshot in the
Photos application:

```sh
VITA_HW=1 cargo test --test stdio -- --ignored             # on USB
VITA_HW=192.168.1.20 cargo test --test stdio -- --ignored  # on Wi-Fi
```
