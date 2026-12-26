# Contributing

Bug reports and reports from real consoles help as much as code: the issue forms ask for what is needed.

## Building

Rust 1.88 or newer.

To work on [vita-driver](https://github.com/MattFor/vita-driver) at the same time, clone it beside this repository and
build with `--config 'patch.crates-io.vita-link.path="../vita-driver/crates/vita-link"'`, one for each crate.

```sh
cargo build
cargo test
```

The tests run on the simulated console of vita-driver, so they need no hardware. `tests/snapshots/tools.json` pins the
tool list: after a deliberate change, review the diff and accept it with `UPDATE_SNAPSHOTS=1 cargo test`.

## Before a pull request

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
scripts=".github/bump-version .github/licenses"
shellcheck $scripts && shfmt -d -i 4 -ci -bn $scripts
npx prettier@3.9.6 --check .
cargo deny check
```

Commit messages: imperative, sentence case, no full stop, under 72 characters (`Refuse a download through a symbolic link`).
Put formatting-only changes in their own commit and user-visible changes under `## [Unreleased]` in `CHANGELOG.md`.

A new tool, or an argument that lifts a refusal, needs a reason in the pull request. The refusals of
[docs/usage.md](docs/usage.md#safety) stay.

## Hardware test

`VITA_HW=1 cargo test --test stdio -- --ignored` runs the real program against a connected console. It changes files only
in `ux0:data/vita-mcp-test`. Never add a test that probes limits on hardware: put such cases in the simulated console.

## Releasing

To rehearse a release, run `release.yml` by hand (Actions ▸ Release ▸ Run workflow): it builds every leg and publishes
nothing.
