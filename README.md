# Vita MCP

[![CI](https://github.com/MattFor/vita-mcp/actions/workflows/ci.yml/badge.svg)](https://github.com/MattFor/vita-mcp/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/vita-mcp.svg)](https://crates.io/crates/vita-mcp)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![MCP Registry](https://img.shields.io/badge/MCP%20Registry-vita--mcp-blue)](https://registry.modelcontextprotocol.io/?q=io.github.MattFor/vita-mcp)
![|](https://img.shields.io/badge/-6e7681?style=flat)
[![Discord](https://img.shields.io/badge/Discord-5865F2?logo=discord&logoColor=white)](https://discord.gg/T2yNra8A9x)
[![Ko-fi](https://img.shields.io/badge/Ko--fi-FF5E5B?logo=kofi&logoColor=white)](https://ko-fi.com/mattfor)

MCP server that lets AI agents use a PlayStation Vita: deploy homebrew, screenshots, input, logs, crash dumps and files.

![An AI agent solves a level of Baba Is You on a real PS Vita: it looks at a screenshot, plans, and presses the buttons with the tools of Vita MCP](docs/images/agent-solves-a-level.webp)

[vita.mattfor.com](https://vita.mattfor.com/ai-agents/) shows how to connect an agent.

## Features

- `deploy` installs a `.vpk`, or replaces single files such as `eboot.bin`. It starts the application, waits, and returns
  a screenshot, all in one call.
- Crash dumps come back as the cause, the registers and the calls, with source lines from the application's ELF file.
- Buttons, sticks and touch, with holds and swipes. Nothing stays held down when a call ends early.
- Logs and text files in parts: the next call goes on where the last one ended.
- System files, licences and packages that remount the partitions of the firmware are refused. No argument lifts that.
  Kernel plugins pass only with `accept_findings`, and the answer names them.
- USB or Wi-Fi, shared with the drive and the other programs of vita-driver.

PlayStation and PS Vita are trademarks of [Sony Interactive Entertainment](https://sonyinteractive.com/en/). This project is not affiliated with or endorsed
by Sony.

### What does not work yet

- Nine of the 14 tools ran with a real console, from Linux over Wi-Fi. The others and USB ran only with a simulated one.
- On macOS and Windows everything ran only with the simulated console.

## Requirements

- A PS Vita or PS TV with [VitaCompanion](https://github.com/devnoname120/vitacompanion) 1.13 or newer.
- Rust 1.88 or newer. On Linux, the udev rule of [vita-driver](https://github.com/MattFor/vita-driver) for USB.

## Install

```sh
cargo install --locked vita-mcp
```

Each release also has a static program for Linux on x86_64 and aarch64: [docs/install.md](docs/install.md).

MCP Registry name: `mcp-name: io.github.MattFor/vita-mcp`

## Usage

MCP clients start `vita-mcp` over stdin and stdout. In Claude Code, with the [skill](skills/vita/SKILL.md) from a clone
of this repository:

```sh
claude mcp add vita -- vita-mcp
mkdir -p ~/.claude/skills && cp -r vita-mcp/skills/vita ~/.claude/skills/
```

Keep `input` on manual approval: it can do what a person with the console in hand can do, also in VitaShell.

Other clients, every tool, the time limits and the safety rules: [docs/usage.md](docs/usage.md).

## Building

`cargo build --release`, then `cargo test`. The tests and the hardware session: [docs/install.md](docs/install.md).

## Contributing

Issues and pull requests are welcome; see [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT, see [LICENSE](LICENSE). By [MattFor](https://github.com/MattFor).
