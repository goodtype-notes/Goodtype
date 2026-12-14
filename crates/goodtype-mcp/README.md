# Goodtype MCP relay

`goodtype-mcp.exe` connects an assistant's stdio to the running Goodtype app. It does not implement MCP tools; the app does. Windows only.

## Security model

- Discovery is local: `%LOCALAPPDATA%\Goodtype\helper\instance.json`.
- The relay checks the app PID, creation FILETIME and named-pipe server PID before sending credentials.
- The instance-bound handshake authenticates with a per-launch token; no requests are replayed.
- Goodtype owns current-user ACLs, session approval, grants and all notebook access; the relay only pumps bounded bytes.
- Same-user malware can read the token: this does not protect against that threat or control the assistant's onward disclosures.

## Multiple page proposals

You can propose several pages in one request or terminal share. Each successful page insertion keeps sibling proposals valid. Other changes to notebook structure or shared inputs still trigger conflict checks. Each page keeps its own review and undo step.

## Codex setup

Enable Settings → AI helpers in Goodtype, then register the installed executable:

```powershell
codex mcp add goodtype -- "C:\Users\<user>\AppData\Local\Goodtype\bin\goodtype-mcp.exe"
```

General form: `codex mcp add goodtype -- "<path to goodtype-mcp.exe>"`.
Verified against [official MCP documentation](https://developers.openai.com/codex/mcp), which redirects to [MCP for CLI](https://learn.chatgpt.com/docs/extend/mcp?surface=cli). Keep Goodtype running when reconnecting.

Copy the bundled `skill/goodtype` folder to `~/.agents/skills/goodtype` (Windows: `%USERPROFILE%\.agents\skills\goodtype`). The resulting file is `~/.agents/skills/goodtype/SKILL.md`. The current [official skill documentation](https://developers.openai.com/codex/skills), redirecting to [Build skills](https://learn.chatgpt.com/docs/build-skills), specifies YAML frontmatter with `name` and `description`. The source comment follows the frontmatter so it remains parseable. The current documented user folder is `.agents/skills`, rather than the older `.codex/skills` example. Invoke `$goodtype` in Codex.

## Claude Code setup

Enable Settings → AI helpers in Goodtype, choose Claude Code as the assistant, then register the relay for your user:

```powershell
claude mcp add --scope user goodtype -- "C:\Users\<user>\AppData\Local\Goodtype\bin\goodtype-mcp.exe"
```

Copy the bundled `skill/goodtype` folder to `~/.claude/skills/goodtype` (Windows: `%USERPROFILE%\.claude\skills\goodtype`). Tested with Claude Code 2.1.336.

## Help tools

The skill starts with a short **Essentials** section and a **Guides** index. In-app assistants receive only those two sections as their system prompt (about 2.7 KB instead of the whole skill). The rest loads on demand:

- `get_tools {}`: tool names with one-word hints.
- `get_tool_info {"name":"read_pages"}`: one tool's full description and input schema.
- `get_guide {"topic":"python"}`: one skill section. Topics: workflow, pages, proposals, typst, recipes, packages, python, presets, images.

All three return static help and work before any notebook content is shared.

The assistant can read shared material, compile Typst and submit drafts for review in Goodtype. Review the destination, source and preview before accepting a change. Python cells run only when you choose Run. See the [bundled assistant skill](skill/goodtype/SKILL.md) for the available tools and their arguments.

## Exit codes

- `0`: stdin EOF or pipe close.
- `2`: unavailable app, invalid/stale discovery, identity or handshake refusal, unsupported platform, or other I/O failure. Details go to stderr.
- `3`: more than 16 MiB without a newline in either pump direction.

Stdout contains only post-handshake bytes. Handshake lines are at most 4096 bytes including their newline. The pumps preserve partial lines and arbitrary bytes. The first completed direction ends the process; it does not wait for the other thread blocked on stdin or the pipe.

## Windows duplex I/O

The client opens the pipe with `FILE_FLAG_OVERLAPPED`. Reader and writer halves share one
`Arc<OwnedHandle>`; each operation owns a separate manual-reset event and `OVERLAPPED`,
waiting for completion before releasing its buffer. `Write::write_all` retries partial writes.
A closed pipe is EOF for reads and `BrokenPipe` for writes. Process exit on either pump's
completion closes the connection, even when the other thread is blocked on stdin.

`real_named_pipe_reader_pending_two_requests` runs a real pipe exchange in a subprocess with
a 10-second timeout. It confirms `ReadFile` returned `ERROR_IO_PENDING` before writing two
requests; the server receives both before sending either reply. It also checks read EOF and
write `BrokenPipe`. Restoring the original synchronous client reproduces the timeout (2026-11-03).
