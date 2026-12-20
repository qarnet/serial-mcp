# Agent configuration

For local stdio connections, [install serial-mcp](../../README.md#install)
and put it on the client's `PATH`, or use the absolute path to the executable.

Choose the [example](../../example-configs/) for your client and version.
See [schema validation](#schema-validation) for test coverage.

## Port names by platform

| Platform | Example ports | Notes |
|---|---|---|
| Linux | `/dev/ttyACM0`, `/dev/ttyUSB0` | Add user to `dialout` group: `sudo usermod -aG dialout $USER` |
| macOS | `/dev/tty.usbmodem1101`, `/dev/tty.usbserial-*` | Grant serial permission on first use |
| Windows | `COM3`, `COM4` | No extra setup needed |

## Claude Code and Claude Desktop

Claude Code reads `.mcp.json` in a project. It reads `~/.claude.json` globally.
Claude Desktop reads one of these files:

- Linux: `~/.config/claude-desktop/claude_desktop_config.json`
- macOS: `~/Library/Application Support/Claude/claude_desktop_config.json`
- Windows: `%APPDATA%\Claude\claude_desktop_config.json`

See the [Claude MCP documentation](https://code.claude.com/docs/en/mcp).
The published schema is `https://json.schemastore.org/claude-code-settings.json`.
Use [`example-configs/claude_code.json`](../../example-configs/claude_code.json) as
an example.

## Cursor

Cursor reads `.cursor/mcp.json` in a project. It reads `~/.cursor/mcp.json`
globally. See the [Cursor MCP documentation](https://cursor.com/docs/mcp).
No published schema exists, so this repository does not provide an example.

## VS Code (Copilot)

VS Code reads `.vscode/mcp.json` in the workspace. See the [VS Code MCP
configuration documentation](https://code.visualstudio.com/docs/agents/reference/mcp-configuration).
No published schema exists. VS Code provides built-in IntelliSense instead.
Use `"servers"` as the top-level key, not `"mcpServers"`.

## Zed

Zed reads `~/.config/zed/settings.json` under `"context_servers"`. See the [Zed
MCP documentation](https://zed.dev/docs/ai/mcp). No published schema exists.
This repository does not provide an example. Use `"context_servers"` as the
top-level key. Do not add a `type` field. Zed infers the transport from
`command` or `url`.

## OpenCode

Run `opencode --version` and `serial-mcp --version`. For an installed release,
merge **one** of the following examples into your project's `opencode.json`
or `opencode.jsonc`. For all projects, use `~/.config/opencode/opencode.json`
instead. Replace `/dev/ttyACM0` with the exact port you intend to use, such as
`COM3` on Windows. An empty allowlist permits all ports.

### OpenCode V2

Use [opencode-v2.json](../../example-configs/opencode-v2.json).
[V2](https://opencode.ai/docs/mcp-servers) starts local servers under
`mcp.servers` automatically. A project entry replaces the entire same-name
server, so include both `type` and `command` even when overriding a global entry.

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "servers": {
      "serial-mcp": {
        "type": "local",
        "command": ["serial-mcp", "--allowlist=/dev/ttyACM0"]
      }
    }
  },
  "permissions": [
    { "action": "serial-mcp_*", "resource": "*", "effect": "ask" },
    { "action": "opencode_read_mcp_resource", "resource": "serial-mcp:*", "effect": "ask" }
  ]
}
```

### OpenCode V1

Use [opencode.json](../../example-configs/opencode.json).
[V1](https://opencode.ai/v1/docs/mcp-servers/) puts the server directly
under `mcp` and uses `enabled` and singular `permission`.

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "serial-mcp": {
      "type": "local",
      "command": ["serial-mcp", "--allowlist=/dev/ttyACM0"],
      "enabled": true
    }
  },
  "permission": { "serial-mcp_*": "ask" }
}
```

### Check the connection

Open the configured project and run `opencode mcp list` from that directory.
Look for `serial-mcp` with status `connected`. In V2, use `/mcps` to check
the running session. A cold `--standalone` check can show an empty list
before startup finishes. For a CLI-only check, run `opencode debug config`
to check the loaded files, then `opencode debug agents` and `opencode mcp list`
against the same service. If the executable is missing, check the service's
`PATH`.

To check discovery, ask the agent to find `compute_checksum` in the
`serial-mcp` catalog without invoking any serial tools. The examples request
approval for serial tool calls. The allowlist restricts which ports the server
can open, not which ports it can enumerate.

### Developing serial-mcp with OpenCode V2

This repository's [project config](../../opencode.json) runs the
[`serial-mcp-dev` flake app](../../flake.nix). The OpenCode service needs
`nix` on its `PATH` with `nix-command` and `flakes` enabled. From the checkout
root, prebuild the server before opening the project:

```sh
nix build --no-update-lock-file .#serial-mcp
nix run --offline --no-update-lock-file --max-jobs 0 --builders '' .#serial-mcp-dev -- --version
```

The app and the dev shell's `serial-mcp-dev` wrapper use the same package.
The project command runs the app without an interactive shell, downloads or
compilation during MCP startup. If the matching Nix output is missing, startup
fails instead of running an installed release. Keep the `result` link, rebuild
after changing build inputs, then reconnect in `/mcps`. Git flakes omit new
files until Git tracks them.

The project allows `/dev/ttyACM0` and `/dev/ttyUSB0`. For another device,
set the exact port in a local override with the complete server definition.
Do not grant access to all pseudo-terminals on a shared host.

## OpenAI Codex

Codex reads `~/.codex/config.json` globally. It reads `.codex/config.json` in a
project. See the [Codex documentation](https://developers.openai.com/codex).
The schema is `https://developers.openai.com/codex/config-schema.json`.
Use [`example-configs/codex.json`](../../example-configs/codex.json) as an example.
Use `"mcp_servers"` as the top-level key. Do not add a `type` field. Codex
infers the transport from `command` or `url`.

## Hermes Agent

Hermes reads `~/.hermes/config.yaml` or `.hermes.yaml` in a project. See the
[Hermes MCP feature documentation](https://hermes-agent.nousresearch.com/docs/user-guide/features/mcp/).
No published schema exists. No example is provided because Hermes uses YAML
rather than JSON. The [MCP feature docs](https://hermes-agent.nousresearch.com/docs/user-guide/features/mcp/)
describe the YAML format.

## HTTP transport (remote and headless)

Start the server on the target machine. The default listener is loopback only:

```bash
serial-mcp --transport=http --allowlist=/dev/ttyACM0
```

For OpenCode V1 or V2 on the same host, replace just the `serial-mcp` server
object in the matching example with this Streamable HTTP entry. Keep the
permissions in the client config. The server process owns the allowlist.

```json
{
  "type": "remote",
  "url": "http://127.0.0.1:8000/mcp"
}
```

## Run from source without installing

For a Cargo build, run this from the checkout with the project toolchain:

```sh
cargo build --locked --bin serial-mcp
```

In either OpenCode consumer example, replace the first `command` element
with the absolute path to `target/debug/serial-mcp` (`serial-mcp.exe` on
Windows). Build before connecting so compilation cannot exhaust the client's
startup timeout. For this project's V2 setup, use the [flake app](#developing-serial-mcp-with-opencode-v2).

## Troubleshooting

- `Failed to open port` or `Unable to acquire exclusive lock on serial port`:
  another program already owns the device. Close tools such as `picocom`,
  `screen`, or `minicom`. Close any serial monitor or other `serial-mcp` instance
  too.
- `Connection busy: ... already owns RX`: a receive-side operation, `read`, is
  already active on that connection. Each connection has one shared RX pump.
  Only one `read` can be active at a time. Finish the current operation before
  starting another. See [RX and reading](rx-and-reading.md) for the RX model.

## Schema validation

The offline Rust integration test checks Claude Code, Codex and **OpenCode V1**
against vendored snapshots of these schemas. The OpenCode snapshot predates
`mcp.servers`. Check V2 with the [running client](#check-the-connection).

```
claude_code_settings = "https://json.schemastore.org/claude-code-settings.json"
opencode_config     = "https://opencode.ai/config.json"
codex_config        = "https://developers.openai.com/codex/config-schema.json"
```

Run the test locally with:

```bash
cargo test --locked --test config_schema_validation
```

Vendored schemas live in [`schemas/`](../../schemas/). To refresh them from the
latest upstream versions, run `./scripts/update-config-schemas.sh`.

A scheduled [GitHub Actions workflow](../../.github/workflows/schema-drift.yml)
checks daily for upstream schema changes.

Each client also validates configuration at runtime:

| Tool | How to validate |
|---|---|
| Claude Code CLI / Desktop | Run `claude mcp list` to see connection status |
| Cursor | Settings → MCP. A green dot means connected |
| VS Code | Open the Command Palette and run `MCP: List Servers` |
| Zed | Open AI → MCP Servers |
| OpenCode V1 and V2 | Run `opencode mcp list` in the project; V2 also offers `/mcps` |
| Hermes Agent | Run `hermes mcp list` to see connected servers |

If a configuration fails, use that client's documentation link to verify the
current JSON shape. Schemas can change between versions.
