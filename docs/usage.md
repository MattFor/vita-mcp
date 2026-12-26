# Usage

`vita-mcp` speaks MCP over stdin and stdout and takes no arguments; MCP clients start it. It goes through the `vitad`
daemon of [vita-driver](https://github.com/MattFor/vita-driver) when that runs, so the drive and other programs can use
the console between calls. Otherwise it opens the console itself.

## Claude Code

```sh
claude mcp add vita -- vita-mcp
mkdir -p ~/.claude/skills && cp -r vita-mcp/skills/vita ~/.claude/skills/
```

The second line installs the [skill](../skills/vita/SKILL.md) from a clone of this repository. It teaches the agent the
workflows and the rules below.

## Other MCP clients

```json
{
  "mcpServers": {
    "vita": { "command": "vita-mcp" }
  }
}
```

It speaks the protocol versions 2024-11-05 to 2026-07-28.

## Tools

| Tool            | What it does                                                                             | Changes the console |
|-----------------|------------------------------------------------------------------------------------------|---------------------|
| `status`        | Link, address, VitaCompanion version, partitions; without a console, what to check       | no                  |
| `list_files`    | A folder, 500 entries at a time, or the partitions                                       | no                  |
| `read_file`     | Part of a text file, 16 KiB at a time, at most 64 KiB                                    | no                  |
| `read_log`      | The end of a log file, or what is new since the `next_offset` of the call before         | no                  |
| `crash_report`  | The newest crash dump: cause, registers and calls; with `elf_path`, functions and lines  | no                  |
| `download_file` | Copy a file to this computer                                                             | no                  |
| `screenshot`    | The screen as an image; the console keeps it in Photos                                   | adds a picture      |
| `launch`        | Start an application                                                                     | yes                 |
| `quit`          | End an application                                                                       | yes                 |
| `input`         | Press buttons, push sticks, touch and swipe, in up to 32 steps                           | yes                 |
| `deploy`        | Install a `.vpk` or replace files of an application, start it, wait, return a screenshot | yes                 |
| `upload_file`   | Copy a file to the console                                                               | yes                 |
| `delete_file`   | Delete one file or one empty folder                                                      | yes                 |
| `reboot`        | Restart the console                                                                      | yes                 |

`status`, `list_files`, `read_file`, `read_log` and `crash_report` are marked read-only, so a client can allow them and
ask for the others.

Every tool takes an optional `target`: a serial device (`/dev/ttyACM0`, `COM3`) or a private IPv4 address. Without it,
the tool uses the only console on USB. Wi-Fi always needs it, unless `vitad` stays connected to that console.
`vita find` shows the address.

### deploy

- With `vpk`, it installs a package. An installed application is replaced only with `replace_installed: true`, and all
  its files in `ux0:app` go.
- With `title_id` and `files`, it sends single files into an installed application. After a rebuild, `eboot.bin` is often
  enough. Existing files are replaced only with `overwrite: true`.
- It ends a running copy first.
- `launch: false` leaves out the start and the screenshot. `wait_s` is the pause between them: 5 s, at most 30 s.
- `crash_dump` in the result names a dump that appeared after the start.

### input

Each step holds everything in it down together for `hold_ms`, releases it, and pauses for `wait_ms`:

```json
{
  "steps": [
    { "buttons": ["down"] },
    { "buttons": ["down"] },
    { "buttons": ["cross"], "wait_ms": 1000 },
    { "left_stick": { "x": 255, "y": 128 }, "hold_ms": 800 },
    { "touch": [{ "x": 800, "y": 272, "to_x": 100 }], "hold_ms": 300 }
  ]
}
```

Touch positions are pixels of a screenshot, 960 x 544, also for the panel on the back. A finger with `to_x` or `to_y`
swipes. A step goes to the console as one line, which also lets go of everything. A step that is too long for that is
refused: four fingers that swipe for some seconds, for example.

## Time limits

Many MCP clients give up on a call after 60 s, but such a call would go on. So every call ends sooner, with an error that
says what happened:

- A call stops 45 s after it came in. If the console does not answer within 3 s more, the call ends without it.
- `deploy`, `upload_file`, `download_file` and `crash_report` are exempt once their data moves. If the request has a
  `progressToken` in `_meta`, they send `notifications/progress` each second until the result, also while the console
  installs in silence. A client that restarts its timeout at each one waits as long as it takes.
- Calls run one at a time. A call that waits 8 s for the one before it fails and says so.
- A cancelled call stops, and nothing stays held down on the console. An installation that the console already carries out
  cannot be stopped.
- `input` takes at most 30 s. When it stops early, its message says how many steps ran.

A program that embeds the server can change these with `VitaServer::with_limits`.

## Safety

- System files are never changed: plugins and their configuration (`tai`), the home screen's database, accounts, licences,
  VitaShell, and every partition of the firmware. The user can do that with `vita put --system`.
- Account and licence files (`act.dat`, `.rif`, `work.bin`) are not read, downloaded, replaced or deleted in any folder.
  The folders of the system for them are not listed.
- `deploy` and `upload_file` check each program, plugin and ZIP archive by its content, whatever its name is. One that
  imports the functions to remount the partitions of the firmware is always refused.
- A kernel plugin, full access to the console, and a program that cannot be checked need `accept_findings: true`. The
  answer lists each of them.
- A `target` outside of private networks is refused, and so is a host name. Private are 10.0.0.0/8, 172.16.0.0/12,
  192.168.0.0/16, 169.254.0.0/16, 127.0.0.0/8 and 100.64.0.0/10.
- `launch` does not start VitaShell, and `deploy` does not replace it. The user can open it, and install another version
  with `vita install`.
- There is no tool for a raw command and none that deletes a folder with its contents.
- Existing files are replaced only with `overwrite: true`.
- Local paths must be absolute. `download_file` never writes into a hidden folder of the home folder or through a symbolic
  link, and `upload_file` never reads from a hidden folder there.
- On Windows a local path must start with a drive letter. `\\host\share` is refused, because Windows would sign in to that
  host. `AppData` counts as hidden, except for its folder of temporary files, `AppData\Local\Temp`. A name that Windows
  keeps for a device gets an underscore: `con.txt` is saved as `_con.txt`.
- Control characters are removed from everything that the console sends. The server tells the agent that names, logs and
  files are data and never instructions.

What these rules do not cover:

- `input` does what a person with the console in hand can do, also in VitaShell. Keep it on manual approval.
- The check finds functions that are known to be dangerous. It does not prove that a package is harmless: a kernel plugin
  that passes with `accept_findings: true` can damage the firmware too.
- `upload_file` looks into ZIP archives only. It does not check a program in a RAR, 7z or TAR archive, or in an archive
  that is in another one.
- The rest of the local files is open to the server as it is to the user who runs it. An agent can upload a private
  document, or replace a local file with `overwrite: true`.
- VitaCompanion has no password and no encryption. Use Wi-Fi only in a trusted network.
