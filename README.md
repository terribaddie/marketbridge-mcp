# MarketBridge MCP

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE) [![Language: Rust](https://img.shields.io/badge/language-Rust-orange.svg)](Cargo.toml) [![MCP transports: stdio and HTTP](https://img.shields.io/badge/MCP-stdio%20%7C%20Streamable%20HTTP-635BFF.svg)](#choose-your-setup)

**The Model Context Protocol (MCP) server that enables AI assistants to search Facebook Marketplace listings.** Search from Codex, Claude, or another MCP client. Find listings by keyword, location, radius, and price, then open promising listings for details and photos.

The server is self-hosted and read-only. Local use takes a single Rust executable and requires no Facebook login, Facebook API key, or subscription. The server imposes no search quota. Facebook can still throttle requests or change what its logged-out interface returns.

[Quick Start](#quick-start) · [Install](#install) · [Local clients](#local-clients) · [HTTP and Docker](#streamable-http) · [Cloud clients](#cloud-clients) · [Usage and tools](#usage) · [Troubleshooting](#troubleshooting) · [Why Rust?](#why-rust)

## Quick Start

### 1. Download and extract

Get the [latest release](https://github.com/terribaddie/marketbridge-mcp/releases/latest) and extract the [archive for your platform](#download-a-github-release) to a folder where you’ll keep it. The executable is `marketbridge-mcp.exe` on Windows and `marketbridge-mcp` on macOS and Linux.

### 2. Connect Codex Desktop or Claude Desktop

**Codex Desktop.** Open **Settings → MCP servers → Add server**. Select **STDIO**, name it `marketbridge-mcp`, and paste the full path to the extracted executable in **Command**. Leave the arguments empty, save, and select **Restart**. In a local chat, type `/mcp` to check the connection.

**Claude Desktop.** Open [your Claude Desktop config file](#claude-desktop). Add this entry inside your existing `mcpServers` object, or use the full example if the file is empty. Replace the example command with the full path to your extracted executable, then quit and reopen Claude Desktop.

```json
{
  "mcpServers": {
    "marketbridge-mcp": {
      "command": "C:\\Tools\\marketbridge-mcp.exe"
    }
  }
}
```

### 3. Run your first search

> Use MarketBridge MCP to find five used KitchenAid stand mixers under $150 within 25 miles of Chicago, IL. Include prices, towns, and direct listing links.

For another MCP client or ChatGPT web, see [Choose your setup](#choose-your-setup).

## Choose your setup

| Where you want to search | Transport | Setup |
| --- | --- | --- |
| Codex Desktop, CLI, or IDE extension | Local stdio | [Codex](#codex-desktop-cli-and-ide) |
| Claude Desktop or Claude Code | Local stdio | [Claude Desktop](#claude-desktop) · [Claude Code](#claude-code) |
| Cursor, Grok Build, or VS Code | Local stdio | [Cursor and Grok Build](#cursor-and-grok-build) · [VS Code](#vs-code) |
| A local or remote client that takes an MCP URL | Streamable HTTP | [Run the binary or Docker image](#streamable-http) |
| ChatGPT web | Secure MCP Tunnel or HTTPS | [ChatGPT web](#chatgpt-web) |
| Claude web or remote Claude connectors | HTTPS | [Remote Claude](#remote-claude) |
| A custom integration or the OpenAI Responses API | Stdio, Streamable HTTP, or a supported tunnel | [Other clients and APIs](#other-clients-and-apis) |

## Install

### Download a GitHub Release

After a build is published, download the archive for your platform from **Assets** on the [latest GitHub release](https://github.com/terribaddie/marketbridge-mcp/releases/latest). Extract it and use the executable's absolute path in your [MCP client configuration](#local-clients). You can also [build from source](#build-from-source).

| Platform | Release asset |
| --- | --- |
| Windows x64 | `marketbridge-mcp-x86_64-pc-windows-msvc.zip` |
| macOS Apple Silicon | `marketbridge-mcp-aarch64-apple-darwin.tar.gz` |
| macOS Intel | `marketbridge-mcp-x86_64-apple-darwin.tar.gz` |
| Linux x64 | `marketbridge-mcp-x86_64-unknown-linux-gnu.tar.gz` |

Each release includes `SHA256SUMS.txt` for verifying the archives. On Windows, run `Get-FileHash <archive> -Algorithm SHA256` and compare the result with the matching line. On macOS or Linux, check your downloaded archive with `shasum -a 256 <archive>` or `sha256sum <archive>`.

### Build from source

Clone this repository using GitHub’s **Code** menu, or download and extract the source. Open a terminal in the folder containing `Cargo.toml`.

Install current stable [Rust and Cargo](https://rustup.rs/), then build the release binary:

```sh
cargo build --locked --release
```

| Platform | Executable from the project folder |
| --- | --- |
| Windows | `target\release\marketbridge-mcp.exe` |
| macOS or Linux | `target/release/marketbridge-mcp` |

On Windows, the [PowerShell helper](scripts/install.ps1) builds the executable and prints a ready-to-paste Claude Desktop configuration.

```powershell
.\scripts\install.ps1
```

To install the command into Cargo’s binary directory instead, run `cargo install --path . --locked`. Use `marketbridge-mcp` as the launch command if your client can see that directory on `PATH`. An absolute path also works for GUI clients with a different `PATH`.

To run in a container, see [Docker](#docker).

## Local clients

The client launches the executable over stdio when needed. Use its absolute path when configuring it. `stdio` is the default transport, so arguments are optional.

If you downloaded a release, substitute the path to the extracted executable wherever an example uses a path under `target/release`.

### Codex Desktop, CLI, and IDE

Register the server once for Codex clients on the same local host.

**Windows (PowerShell)**

```powershell
$MarketplaceExe = (Resolve-Path ".\target\release\marketbridge-mcp.exe").Path
codex mcp add marketbridge-mcp -- $MarketplaceExe
codex mcp get marketbridge-mcp
```

**macOS or Linux**

```sh
codex mcp add marketbridge-mcp -- "$PWD/target/release/marketbridge-mcp"
codex mcp get marketbridge-mcp
```

**Desktop UI:** Open **Settings → MCP servers → Add server**. Name it `marketbridge-mcp`, select **STDIO**, paste the absolute path in **Command**, save, and select **Restart**. In a local chat, type `/mcp` in the composer to check the connection.

<details>
<summary>Manual TOML configuration</summary>

Add this table to `~/.codex/config.toml` for your account or `.codex/config.toml` for a trusted project. Replace the example path with your own.

```toml
[mcp_servers.marketbridge-mcp]
command = 'C:\Tools\marketbridge-mcp.exe'
```

</details>

[Official Codex MCP guide](https://learn.chatgpt.com/docs/extend/mcp?surface=app#connect-codex-to-an-mcp-server)

### Claude Desktop

Open `claude_desktop_config.json` for your operating system:

- Windows: `%APPDATA%\Claude\claude_desktop_config.json`
- macOS: `~/Library/Application Support/Claude/claude_desktop_config.json`
- Linux (if your Claude Desktop build is installed there): `~/.config/Claude/claude_desktop_config.json`

Replace the example command with the actual path. If the file already has an `mcpServers` object, add the `marketbridge-mcp` entry inside it.

```json
{
  "mcpServers": {
    "marketbridge-mcp": {
      "command": "C:\\Tools\\marketbridge-mcp.exe",
      "args": ["--transport", "stdio"]
    }
  }
}
```

Quit Claude Desktop completely, reopen it, and try a [search prompt](#usage). [Local MCP configuration guide](https://modelcontextprotocol.io/docs/develop/connect-local-servers)

### Claude Code

Use the absolute path for your platform. In PowerShell, you can pass the `$MarketplaceExe` variable from the [Codex example](#codex-desktop-cli-and-ide) in place of the example path.

```sh
claude mcp add --transport stdio --scope user marketbridge-mcp -- "/absolute/path/to/marketbridge-mcp"
claude mcp list
```

`--scope user` makes the server available across projects. Use `--scope local` for the current project under your account or `--scope project` to store a shared entry in `.mcp.json`. Open a Claude Code session and run `/mcp` to check the connection. [Claude Code MCP guide](https://code.claude.com/docs/en/mcp)

### Cursor and Grok Build

Use the same `mcpServers` JSON object as in [Claude Desktop](#claude-desktop). Put it in `~/.cursor/mcp.json` for all projects or `.cursor/mcp.json` in the project folder. In the Agents Window, you can also add the executable as a stdio server from **Customize**. [Grok Build MCP guide](https://docs.grok.com/build/agents-window/mcp)

### VS Code

Open **Chat: Open Customizations** from the Command Palette. Under **MCP Servers**, choose **Add Server** in the user or workspace group, select **stdio**, and give it the absolute executable path.

If you use the editor-managed `.vscode/mcp.json` format, its top-level key is `servers`:

```json
{
  "servers": {
    "marketbridge-mcp": {
      "type": "stdio",
      "command": "C:\\Tools\\marketbridge-mcp.exe"
    }
  }
}
```

[VS Code agent setup](https://code.visualstudio.com/docs/agent-customization/overview) · [MCP configuration reference](https://code.visualstudio.com/docs/agents/reference/mcp-configuration)

## Streamable HTTP

Use HTTP when the client expects a URL or several clients should share a running instance. For a test on your machine, keep the default loopback address.

```powershell
.\target\release\marketbridge-mcp.exe --transport http
```

```sh
./target/release/marketbridge-mcp --transport http
```

| Endpoint | Purpose |
| --- | --- |
| `http://127.0.0.1:8787/mcp` | URL to enter in a Streamable HTTP MCP client |
| `http://127.0.0.1:8787/health` | Unauthenticated liveness check that returns `ok` |

Set `MCP_API_KEY` in the server’s environment before starting it to require `Authorization: Bearer <your-token>` on `/mcp`. Use a long random token and configure the client to send the same value. The token authenticates access to your MCP server. Facebook credentials are unnecessary.

For example, with `MCP_API_KEY` already available in the **client’s** environment, configure Codex as follows. Choose a distinct name if you also use the stdio connection.

```sh
codex mcp add marketbridge-mcp-http --url http://127.0.0.1:8787/mcp --bearer-token-env-var MCP_API_KEY
```

For remote access, place the server behind an HTTPS reverse proxy or an authenticated tunnel. Forward `/mcp` and preserve Streamable HTTP requests and responses. Keep the origin private if the proxy handles authentication. Use the public HTTPS `/mcp` URL in your remote client and keep the host running while you use it.

### Docker

Build the image from the repository. The container listens on port `8787` and starts in HTTP mode by default.

```sh
docker build -t marketbridge-mcp .
docker run --rm -p 127.0.0.1:8787:8787 marketbridge-mcp
```

To run with bearer authentication, set `MCP_API_KEY` in your shell and add `-e MCP_API_KEY` before the image name. For containerized stdio, configure the client to run `docker` with these arguments:

```text
run --rm -i --entrypoint marketbridge-mcp marketbridge-mcp --transport stdio
```

## Cloud clients

### ChatGPT web

Custom MCP availability depends on your plan and workspace permissions. A supported workspace can use an [OpenAI Secure MCP Tunnel](https://developers.openai.com/api/docs/guides/secure-mcp-tunnels) pointed at the local executable in stdio mode, or a hosted HTTPS `/mcp` endpoint with authentication supported by ChatGPT.

1. Open [ChatGPT Plugins](https://chatgpt.com/plugins) and choose **Add custom MCP server**.
2. Enter the hosted HTTPS URL or select **Tunnel** and choose your registered tunnel.
3. Configure sign-in, create the plugin, and check that the Marketplace tools are discovered.
4. Install the plugin and select it with `@` in a new chat.

For a hosted connection that requires OAuth, use an OAuth-capable MCP gateway. The binary implements a static bearer key, while ChatGPT’s documented custom plugin sign-in options use OAuth or no authentication. The Secure MCP Tunnel route can reach the server over stdio without opening an inbound port.

[ChatGPT custom MCP setup and permissions](https://help.openai.com/en/articles/12584461-connecting-custom-mcp-servers-in-chatgpt) · [Supported ChatGPT authentication options](https://developers.openai.com/api/docs/guides/custom-mcp-server)

### Remote Claude

Host the [Streamable HTTP endpoint](#streamable-http) where Claude can reach it. On the Claude connectors page, add a custom connector with the full HTTPS `/mcp` URL. If the server uses `MCP_API_KEY`, select **API key** as the sign-in method and **Authorization: Bearer** as the delivery method. Enable the connector in your conversation before searching. [Claude remote connector guide](https://support.claude.com/en/articles/11175166-get-started-with-custom-connectors-using-remote-mcp)

### Other clients and APIs

For an MCP client or SDK with local stdio support, set the command to the absolute executable path and use no arguments. For Streamable HTTP, use the full `/mcp` URL and configure a bearer header if you enabled `MCP_API_KEY`.

In the OpenAI Responses API, declare a tool with `type: "mcp"`, a `server_label` such as `marketbridge`, and the hosted `server_url` or a registered `tunnel_id`. OpenAI API credentials and usage are separate from this project's search quota. [Responses API MCP guide](https://developers.openai.com/api/docs/guides/tools-connectors-mcp)

## Usage

Include the item name, city and state, budget, and radius. Follow up with a request for details or comparisons.

- “Use MarketBridge MCP to find Marketplace dining tables from $50 to $250 within 20 miles of Austin, TX. Return up to eight listings with links.”
- “Find a used Herman Miller Aeron under $400 near Seattle, WA. Get the condition and available photos for the three most promising listings.”
- “Look up this Facebook Marketplace item URL and summarize the description, condition, and pickup options.”

### Tool reference

| Tool | Input | Returns |
| --- | --- | --- |
| `search_marketplace` | `query` and optional filters below | Listings with IDs, prices, locations, links, and thumbnail URLs when available |
| `get_listing_details` | `listing_id` as a string or a Marketplace item URL | Listing details such as description, condition, availability, photos, and delivery options when exposed by Facebook |
| `search` | `query` in a compact form such as `Aeron chair under $400 near Seattle, WA` | Research-style results with `facebook:<id>` identifiers |
| `fetch` | `id` from `search` | A research-style document for one listing |

Use `search_marketplace` when you need explicit filters. Copy listing IDs as strings to preserve every digit.

| Search argument | Type | Default |
| --- | --- | --- |
| `query` | String | Required |
| `location` | City name or numeric Marketplace city page ID | `San Francisco, CA` |
| `radius_miles` | Integer, 1–500 | `25` |
| `min_price` | Number in dollars | No minimum filter |
| `max_price` | Number in dollars | No maximum filter |
| `limit` | Integer, 1–24 | `20` |
| `include_sold` | Boolean | `false`. Set `true` to also keep sold, pending, or unavailable records returned by Facebook. |

### Test with MCP Inspector

[MCP Inspector](https://github.com/modelcontextprotocol/inspector) lets you test the tool catalog and run a real search without an AI client. It requires Node.js and npm.

```powershell
$MarketplaceExe = (Resolve-Path ".\target\release\marketbridge-mcp.exe").Path
npx -y @modelcontextprotocol/inspector --cli $MarketplaceExe --method tools/list
npx -y @modelcontextprotocol/inspector --cli $MarketplaceExe --method tools/call --tool-name search_marketplace --tool-arg "query=KitchenAid mixer" --tool-arg "location=Chicago, IL" --tool-arg max_price=150 --tool-arg limit=5
```

On macOS or Linux, set `MarketplaceExe="$PWD/target/release/marketbridge-mcp"` and use `"$MarketplaceExe"` in the commands above.

## Configuration

| Setting | Default | Effect |
| --- | --- | --- |
| `--transport` | `stdio` | Set to `http` to serve Streamable HTTP. |
| `--bind` or `MCP_BIND` | `127.0.0.1:8787` | Listen address in HTTP mode. `--bind` takes precedence. The Docker image sets `MCP_BIND=0.0.0.0:8787` inside the container. |
| `MCP_API_KEY` | Unset | A non-empty value requires a matching bearer token on `/mcp` in HTTP mode. |
| `FACEBOOK_TIMEOUT_SECONDS` | `15` | Timeout per upstream request attempt. |
| `FACEBOOK_MIN_INTERVAL_MS` | `750` | Minimum interval between upstream request starts. |
| `RUST_LOG` | `marketbridge_mcp=info` | Log filter. In stdio mode, the server sends logs to stderr. |

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| Client shows zero tools | Check the full executable path, including `.exe` on Windows. Validate your JSON or TOML, restart the client, and try `tools/list` with Inspector. |
| Running the executable appears to hang | The default stdio mode waits for MCP messages from a client. Run `--help` for CLI options, or launch it through Inspector. |
| Search is empty or Facebook can’t find the location | Try a nearby city with a public Marketplace page, or supply the numeric city page ID from its Facebook Marketplace URL. Check `resolved_location` and try broader keywords or looser filters. |
| Facebook responds with `429` | Pause searches and increase `FACEBOOK_MIN_INTERVAL_MS` before retrying. Identical searches can be cached for 90 seconds. |
| HTTP client receives `401` | Check that the client sends the same bearer token as the server’s `MCP_API_KEY`. |
| `/health` works but the connector fails | Test `/mcp` with an MCP client. Confirm the HTTPS URL, authentication, and any tunnel or workspace settings. `/health` checks the process only. |
| Search or details suddenly stop returning usable data | Facebook’s undocumented interface can change. Verify with Inspector and capture the error (`RUST_LOG=marketbridge_mcp=debug`) along with the tool arguments and version. |

Facebook controls which listings and fields it exposes. Searches can return fewer results than requested, and listings may change after the search. The current adapter requests a single page, with up to 24 results per call. Open the listing on Facebook to confirm price, availability, and pickup details.

## Why Rust?

- **Native builds for each platform.** Rust compiles the server to machine code for each supported operating system and processor. The release workflow builds for Windows x64, Intel and Apple Silicon Macs, and Linux x64.
- **Download, extract, and run.** The prebuilt executable runs without installing Rust, Cargo, or Node.js. You can use the same executable with a local MCP client or run it as an HTTP server.
- **Automatic memory cleanup.** Rust checks ownership at compile time and typically frees memory when its owner goes out of scope, without a background garbage collector.

## License

Released under the [MIT License](LICENSE).
