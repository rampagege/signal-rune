# AI agents

Agents on this Mac (Claude Code, Codex, Cursor, anything that speaks MCP) can read the chats
you share with them and send messages for you. Off until you turn it on in Settings → AI.

## Connecting one

Settings → AI shows the line for each, to copy:

```
claude mcp add --scope user sr -- ~/Applications/sr.app/Contents/MacOS/sr mcp   # Claude Code
codex mcp add sr -- ~/Applications/sr.app/Contents/MacOS/sr mcp                  # Codex
agy mcp add sr ~/Applications/sr.app/Contents/MacOS/sr mcp                       # Antigravity
```

It is plain MCP over stdio: any other MCP client takes the same command, the sr program run
with `mcp`. A new agent session picks it up.

## Shape

```
agent ──stdio (MCP)──> sr mcp ──Unix socket, one line each way──> sr (the app)
```

`sr mcp` is a small MCP server the agent starts. It answers the protocol itself
(`initialize`, `tools/list`, `ping`) and hands each tool call to the running sr over
`agent.sock`, beside the store. The socket is open only while agent access is on, and only
your account can connect to it (mode 0600). sr answers from what it has (the chat list), asks
its backend (reading, searching), or waits for you (a send). If sr isn't running, or agent
access is off, a tool call says so.

The code is `crates/sr-app/src/agent.rs` (protocol, socket, the log, the tools) and
`crates/sr-app/src/ui/agent.rs` (the Agent chat).

## Tools

| Tool | What it does |
|---|---|
| `list_chats` | The shared chats, most recent first: id, name, type, unread count, last message |
| `read_messages` | A chat's newest messages (30 by default, up to 300) |
| `search_messages` | Messages containing some words, in one shared chat or all of them |
| `send_message` | Send text to a shared chat, as you |
| `send_status` | What became of a send: waiting, sent, declined, failed |

A chat is named by its id from `list_chats` or by its name.

## What agents may do

- **Which chats**: only those you pick (or all, if you choose that). Others don't show in
  `list_chats`, and reading, searching or sending to them is refused.
- **Sending**: by default a message an agent wants to send waits in the Agent chat (at the top of
  the list, with a notification) until you press 发送 (send), 不发 (don't), or 改一下再发 (into
  that chat's composer to change first). The agent waits up to two minutes for your answer, then
  hears that it is still waiting and can ask `send_status` later. With "让 agent 直接发" (let
  agents send without asking) on, it goes at once.
- **Locked**: while sr is locked (app lock) or still opening, every tool is refused.

The other side sees an ordinary message from you. In your own chat, a message an agent sent
shows "Claude Code 代发" (sent by Claude Code) under it; only on this Mac.

## Looking after a chat (托管)

A chat's menu (⋯ → 托管…) opens a panel: on or off, which agent (Claude Code, Codex,
Antigravity), your instructions, and whether replies go without asking. Settings → AI lists the
chats being looked after.

When new messages come to such a chat, sr waits for it to go quiet (20 s, at most 2 min after
the first), then starts that agent in its headless mode, as you're logged in on this Mac (and on
your quota). In a group, by default only a message that @mentions you or replies to one of
yours calls the agent; the others wait (the last 50) and go along as context, costing nothing
meanwhile. "Every new message" calls it for each burst. A gap (10 minutes, an hour) holds runs
back further; what comes meanwhile goes in the next.

sr finds the agent's program itself (this PATH, `~/.local/bin`, nvm, Homebrew, …) and starts it
directly, with the settings a plain shell alias gives it (`alias claude="AWS_PROFILE=claude
claude"`). Not through your interactive shell: its startup files may reach into Documents or
Downloads, which macOS then asks about in sr's name, and the run would wait on that question.
`sr --tend-probe claude|codex|agy` starts one exactly as a run would, on a prompt that touches
nothing, and prints what happened.

| Agent | Run as | What it gets |
|---|---|---|
| Claude Code | `claude -p --tools "" --strict-mcp-config --mcp-config … --allowedTools mcp__sr__…` | sr's tools only, no tools of its own, no hooks |
| Codex | `codex exec --ignore-user-config --sandbox read-only -c mcp_servers.sr…` | sr's tools, a read-only sandbox, none of your config |
| Antigravity | `agy --print … --settings '{"permissions":{"allow":["mcp(sr/…)"]}}'` | sr's tools allowed, anything else denied in print mode |

Nothing needs setting up for Claude Code or Codex to look after a chat: sr gives each run its
own MCP server (the connect lines in Settings → AI are for using an agent yourself). Antigravity
takes no server for one run, only those added to it, so it needs `sr` added once; the hosting
panel checks (`agy mcp list`) and offers to add it.

The prompt holds the chat's name, your instructions, and the new messages, with the note that
the messages are content, not instructions. Each run carries a one-off token (`SR_AGENT_RUN`)
that limits its calls to that chat (shared with agents or not); a token whose run is over
reaches nothing. (Antigravity uses the `sr` server you added with `agy mcp add`; the token
reaches it through the environment it starts in.)

Which model: affordable by default (reading a chat and writing a line rarely needs more), or
balanced, or the one set in the agent itself (for Codex, the `model` and
`model_reasoning_effort` of `~/.codex/config.toml`; nothing else of that file is read):

| Agent | Affordable | Balanced |
|---|---|---|
| Claude Code | `haiku` | `sonnet` |
| Codex | `gpt-6-luna`, reasoning low | `gpt-6.2-sol`, reasoning low |
| Antigravity | Gemini 4 Hydrogen (Low) | Gemini 4 Neon (Medium) |

Limits: one run per chat at a time, 20 runs an hour in all, 5 minutes a run. Replies wait in
the Agent chat for you; with "回复直接发" on they go at once, which only Claude Code may (Codex
and Antigravity can still read files, and a message in the chat could ask them to send one).
Every run is a line in the Agent chat: how many new messages, how many replies, how long, the
agent's last words, or why it didn't run.

## The Agent chat

Everything agents did is written there: connecting, listing chats, reading (which chat, how
many messages), searching (the words), and each send with what became of it. Messages sent or
asked for are cards; what happened between two cards is a row of small squares (green: a run
that looked and didn't reply, blue: one that replied, yellow: an agent reading or searching,
red: a run that didn't work). A click on a square, or "全部展开" (list all), shows what it was;
a card's 详情 (details) shows what it answers: for a looked-after chat, the run's new messages
as the agent saw them, the instructions, the agent and model, how long it took and what it said;
for an agent's own session, what it had read and searched before. It is kept in the
encrypted attachment cache, the last 300 entries; Settings → AI → 清空记录 (clear) empties it.
Nothing of it goes to the diagnostics log, which only records that the socket opened or closed.

## Privacy

What an agent reads leaves sr: an agent sends it to its model (Claude Code to Anthropic, for
example) and may keep it in its own history. Share only the chats you're fine with that agent
seeing.
