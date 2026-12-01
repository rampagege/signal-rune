//! AI agents on this Mac (Claude Code, Codex, …) reach sr over MCP.
//!
//! An agent starts `sr mcp`: an MCP server on stdin and stdout that answers the protocol
//! itself and hands each tool call to the running sr over a Unix socket beside the store,
//! one line each way. sr answers from what it has, asks the backend, or, for a message the
//! person hasn't let agents send on their own, waits for their answer in the Agent chat.
//!
//! What an agent may see is the person's choice (Settings → AI): agent access is off until
//! turned on, and then only the chats they picked (or all). Everything agents do is written
//! in the Agent chat, kept in the encrypted cache; nothing of it goes to the diagnostics log.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use rune::Waker;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::model::{self, Msg, Status};
use crate::{Outgoing, State, prefs};

/// The Agent chat's key in the list (no Signal chat has one like it).
pub const KEY: &str = "agent";

/// How long a send waits for the person before the agent hears "not yet".
pub const WAIT: Duration = Duration::from_secs(120);

/// The Agent chat keeps this many entries.
const KEEP: usize = 300;

/// Where the log is kept in the encrypted cache.
const LOG_KEY: &str = "agent-log";

const NOT_RUNNING: &str = "sr isn't running, or agent access is off. Open sr and turn on Settings → AI → \"Allow AI agents\".";

/// One tool call as sr gets it from `sr mcp`: who (the agent's own name for itself), which
/// tool, its arguments.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub client: String,
    pub tool: String,
    #[serde(default)]
    pub args: Value,
    /// The run of a looked-after chat this call belongs to (`SR_AGENT_RUN`, which sr gives
    /// the agent it starts); none for an agent the person runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
}

/// sr's answer: the text the agent reads, and whether it is an error.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    pub ok: bool,
    pub text: String,
}

impl Reply {
    fn ok(text: impl Into<String>) -> Reply {
        Reply { ok: true, text: text.into() }
    }

    fn err(text: impl Into<String>) -> Reply {
        Reply { ok: false, text: text.into() }
    }
}

/// The lines that add this sr to the agents people use, by agent: Claude Code (for every
/// project), Codex, Antigravity (`agy`). Any other MCP client runs the same program with `mcp`.
pub fn connect_commands() -> Vec<(&'static str, String)> {
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "sr".into());
    let exe = if exe.contains(' ') { format!("'{exe}'") } else { exe };
    vec![
        ("Claude Code", format!("claude mcp add --scope user sr -- {exe} mcp")),
        ("Codex", format!("codex mcp add sr -- {exe} mcp")),
        ("Antigravity", format!("agy mcp add sr {exe} mcp")),
        (if crate::i18n::en() { "Others" } else { "其他" }, format!("{exe} mcp")),
    ]
}

/// The agents sr knows how to connect itself to (others take the command by hand).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cli {
    Claude,
    Codex,
    Agy,
}

impl Cli {
    pub const ALL: [Cli; 3] = [Cli::Claude, Cli::Codex, Cli::Agy];

    pub fn name(self) -> &'static str {
        match self {
            Cli::Claude => "Claude Code",
            Cli::Codex => "Codex",
            Cli::Agy => "Antigravity",
        }
    }

    fn program(self) -> &'static str {
        match self {
            Cli::Claude => "claude",
            Cli::Codex => "codex",
            Cli::Agy => "agy",
        }
    }
}

/// An agent on this Mac: there or not, and whether sr is among its MCP servers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CliState {
    pub installed: bool,
    pub connected: bool,
}

/// Look: the program, and sr in its config (Claude Code's `~/.claude.json` for every project,
/// Codex's `~/.codex/config.toml`, Antigravity's own list).
pub fn cli_state(c: Cli) -> CliState {
    let installed = crate::tend::find_program(c.program()).is_some();
    let home = directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf()).unwrap_or_default();
    let connected = installed && match c {
        Cli::Claude => std::fs::read(home.join(".claude.json")).ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .is_some_and(|v| v.pointer("/mcpServers/sr").is_some()),
        Cli::Codex => std::fs::read_to_string(std::env::var("CODEX_HOME").map(PathBuf::from).unwrap_or_else(|_| home.join(".codex")).join("config.toml"))
            .is_ok_and(|t| t.lines().any(|l| l.trim() == "[mcp_servers.sr]")),
        Cli::Agy => crate::tend::agy_has_sr().unwrap_or(false),
    };
    CliState { installed, connected }
}

/// Add sr to an agent's MCP servers, as its own command line does it (for every project).
pub fn connect_cli(c: Cli) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.display().to_string();
    let mut cmd = crate::tend::agent_cli(c.program())?;
    match c {
        Cli::Claude => cmd.args(["mcp", "add", "--scope", "user", "sr", "--", &exe, "mcp"]),
        Cli::Codex => cmd.args(["mcp", "add", "sr", "--", &exe, "mcp"]),
        Cli::Agy => cmd.args(["mcp", "add", "sr", &exe, "mcp"]),
    };
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let why = String::from_utf8_lossy(&out.stderr);
        Err(why.trim().lines().last().unwrap_or("failed").to_string())
    }
}

/// The socket beside the store.
pub fn socket_path() -> PathBuf {
    crate::backend::store_path().with_file_name("agent.sock")
}

// ---------------------------------------------------------------------------------------------
// sr's end: the socket.

/// A call that came in, with where its answer goes.
pub struct Incoming {
    pub call: Call,
    pub reply: mpsc::Sender<Reply>,
}

/// The socket agents reach sr through, open while agent access is on.
pub struct Server {
    path: PathBuf,
    rx: mpsc::Receiver<Incoming>,
    stop: Arc<AtomicBool>,
}

impl Server {
    /// Listen at `path` (only this user can connect). A socket left by an sr that quit is
    /// replaced; one that answers belongs to a running sr, and is left alone.
    pub fn start(path: &Path, waker: Waker) -> std::io::Result<Server> {
        use std::os::unix::fs::PermissionsExt as _;
        if path.exists() {
            if UnixStream::connect(path).is_ok() {
                return Err(std::io::Error::new(std::io::ErrorKind::AddrInUse, "another sr is listening"));
            }
            let _ = std::fs::remove_file(path);
        }
        let listener = UnixListener::bind(path)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        std::thread::Builder::new().name("agent-socket".into()).spawn(move || {
            for stream in listener.incoming() {
                if stopped.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let (tx, waker) = (tx.clone(), waker.clone());
                let _ = std::thread::Builder::new().name("agent-call".into()).spawn(move || serve(stream, tx, waker));
            }
        })?;
        Ok(Server { path: path.to_path_buf(), rx, stop })
    }

    /// The calls that came in since last asked.
    pub fn take(&self) -> Vec<Incoming> {
        self.rx.try_iter().collect()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wakes the accept loop, which sees it should stop.
        let _ = UnixStream::connect(&self.path);
        let _ = std::fs::remove_file(&self.path);
    }
}

/// One connection: a call in, its answer out.
fn serve(stream: UnixStream, tx: mpsc::Sender<Incoming>, waker: Waker) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut line = String::new();
    let read = BufReader::new((&stream).take(1 << 20)).read_line(&mut line);
    let reply = match read.ok().and_then(|_| serde_json::from_str::<Call>(&line).ok()) {
        Some(call) => {
            let (reply_tx, reply_rx) = mpsc::channel();
            if tx.send(Incoming { call, reply: reply_tx }).is_err() {
                Reply::err(NOT_RUNNING)
            } else {
                waker();
                reply_rx.recv_timeout(WAIT + Duration::from_secs(20)).unwrap_or_else(|_| Reply::err("sr didn't answer in time."))
            }
        }
        None => Reply::err("sr couldn't read the call."),
    };
    let mut stream = stream;
    if let Ok(mut out) = serde_json::to_vec(&reply) {
        out.push(b'\n');
        let _ = stream.write_all(&out);
    }
}

/// Make a call to the sr listening at `path` and wait for its answer.
pub fn ask(path: &Path, call: &Call) -> Result<Reply, String> {
    let mut stream = UnixStream::connect(path).map_err(|_| NOT_RUNNING.to_string())?;
    let _ = stream.set_read_timeout(Some(WAIT + Duration::from_secs(30)));
    let mut line = serde_json::to_vec(call).map_err(|e| e.to_string())?;
    line.push(b'\n');
    stream.write_all(&line).map_err(|_| NOT_RUNNING.to_string())?;
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer).map_err(|_| "sr didn't answer in time.".to_string())?;
    serde_json::from_str(&answer).map_err(|_| NOT_RUNNING.to_string())
}

// ---------------------------------------------------------------------------------------------
// The agent's end: `sr mcp`, an MCP server on stdin and stdout.

/// Protocol versions this server speaks, newest first.
const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// What to do with one message from the agent.
#[derive(Debug, PartialEq)]
pub enum Answer {
    /// Write this back.
    Now(Value),
    /// The agent introduced itself: write this back, and tell sr (`Call` "hello").
    Hello(Value, Call),
    /// A tool call for sr; its result goes back under this id.
    Tool(Value, Call),
    /// A notification: nothing to say.
    Nothing,
}

/// The answer to one JSON-RPC message from the agent; `client` is its name once known.
pub fn answer(msg: &Value, client: &mut String) -> Answer {
    let Some(method) = msg.get("method").and_then(Value::as_str) else { return Answer::Nothing };
    let Some(id) = msg.get("id").cloned() else { return Answer::Nothing };
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let result = |r: Value| json!({ "jsonrpc": "2.0", "id": id, "result": r });
    match method {
        "initialize" => {
            if let Some(name) = params.pointer("/clientInfo/name").and_then(Value::as_str) {
                *client = name.to_string();
            }
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or(VERSIONS[1]);
            let version = if VERSIONS.contains(&asked) { asked } else { VERSIONS[1] };
            let reply = result(json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "sr", "title": "sr (Signal)", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "sr is the user's Signal client on this Mac. Their messages are private: read only what the task needs, and don't repeat them where they don't belong. You see only the chats the user shared with agents. send_message usually waits for the user to confirm in sr.",
            }));
            Answer::Hello(reply, Call { client: client.clone(), tool: "hello".into(), args: Value::Null, run: None })
        }
        "ping" => Answer::Now(result(json!({}))),
        "tools/list" => Answer::Now(result(json!({ "tools": tools() }))),
        "tools/call" => {
            let tool = params.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            Answer::Tool(id, Call { client: client.clone(), tool, args, run: None })
        }
        _ => Answer::Now(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("Method not found: {method}") } })),
    }
}

/// A tool's result as MCP sends it.
pub fn tool_result(id: Value, reply: Reply) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": { "content": [{ "type": "text", "text": reply.text }], "isError": !reply.ok } })
}

/// The tools, as `tools/list` gives them.
pub fn tools() -> Value {
    json!([
        {
            "name": "list_chats",
            "title": "List chats",
            "description": "The Signal chats the user shared with agents, most recent first: id, name, type (person, group, note_to_self), unread count, time and preview of the last message.",
            "inputSchema": { "type": "object", "properties": {
                "limit": { "type": "integer", "description": "At most this many (default 50)." },
                "unread_only": { "type": "boolean", "description": "Only chats with unread messages." }
            } },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "read_messages",
            "title": "Read messages",
            "description": "A chat's newest messages, oldest first: id, time, sender, text, attachments, what it replies to, reactions.",
            "inputSchema": { "type": "object", "properties": {
                "chat": { "type": "string", "description": "The chat's id from list_chats, or its exact name." },
                "limit": { "type": "integer", "description": "How many messages (default 30, at most 300)." }
            }, "required": ["chat"] },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "search_messages",
            "title": "Search messages",
            "description": "Messages containing the words (any case), newest first, in one chat or in all shared chats.",
            "inputSchema": { "type": "object", "properties": {
                "query": { "type": "string" },
                "chat": { "type": "string", "description": "Only this chat (id or exact name)." },
                "limit": { "type": "integer", "description": "At most this many (default 20, at most 100)." }
            }, "required": ["query"] },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "send_message",
            "title": "Send a message",
            "description": "Send a text message to a chat as the user. Unless the user let agents send on their own, sr asks them first and this waits up to two minutes for their answer; if they haven't answered by then, ask send_status later. The other side sees an ordinary message from the user.",
            "inputSchema": { "type": "object", "properties": {
                "chat": { "type": "string", "description": "The chat's id from list_chats, or its exact name." },
                "text": { "type": "string", "description": "The message (plain text, up to 2000 characters)." }
            }, "required": ["chat", "text"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": true }
        },
        {
            "name": "send_status",
            "title": "Send status",
            "description": "What became of a message send_message asked for: waiting for the user, sent, declined, or failed.",
            "inputSchema": { "type": "object", "properties": {
                "request": { "type": "integer", "description": "The request number send_message gave." }
            }, "required": ["request"] },
            "annotations": { "readOnlyHint": true }
        }
    ])
}

/// `sr mcp`: serve MCP on stdin and stdout until the agent closes stdin.
pub fn serve_stdio() -> anyhow::Result<()> {
    let path = socket_path();
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let write = |out: &Mutex<std::io::Stdout>, v: &Value| {
        if let Ok(mut o) = out.lock() {
            let _ = writeln!(o, "{v}");
            let _ = o.flush();
        }
    };
    let mut client = String::from("agent");
    // Started by sr to look after a chat: every call says so.
    let run = std::env::var("SR_AGENT_RUN").ok().filter(|t| !t.is_empty());
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            write(&out, &json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "Parse error" } }));
            continue;
        };
        match answer(&msg, &mut client) {
            Answer::Now(v) => write(&out, &v),
            // A run's server says nothing of itself: the run ends when it does.
            Answer::Hello(v, _) if run.is_some() => write(&out, &v),
            Answer::Hello(v, call) => {
                write(&out, &v);
                let path = path.clone();
                std::thread::spawn(move || ask(&path, &call));
            }
            Answer::Tool(id, mut call) => {
                call.run.clone_from(&run);
                let (out, path) = (out.clone(), path.clone());
                // Each in its own thread: a send waiting for the person holds up nothing else.
                std::thread::spawn(move || {
                    let reply = ask(&path, &call).unwrap_or_else(Reply::err);
                    write(&out, &tool_result(id, reply));
                });
            }
            Answer::Nothing => {}
        }
    }
    if run.is_none() {
        let _ = ask(&path, &Call { client, tool: "bye".into(), args: Value::Null, run: None });
    }
    Ok(())
}

/// An agent's name as people know it ("claude-code" → "Claude Code").
pub fn display_name(client: &str) -> String {
    let c = client.trim().to_lowercase();
    let known = [("claude-code", "Claude Code"), ("codex", "Codex"), ("antigravity", "Antigravity"), ("agy", "Antigravity"), ("cursor", "Cursor"), ("gemini", "Gemini CLI"), ("claude", "Claude"), ("goose", "Goose"), ("zed", "Zed")];
    if let Some((_, name)) = known.iter().find(|(k, _)| c.contains(k)) {
        return (*name).to_string();
    }
    let name: String = client.trim().chars().take(40).collect();
    if name.is_empty() { "Agent".into() } else { name }
}

// ---------------------------------------------------------------------------------------------
// The Agent chat: what agents did and asked.

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    /// When, ms since the epoch.
    pub at: u64,
    /// The agent, by its shown name.
    pub client: String,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum What {
    Connected,
    Listed,
    Read { chat: String, title: String, count: usize },
    Searched { query: String, hits: usize },
    /// `tended`: asked for by an agent looking after the chat, in the run `run` (its entry).
    Send {
        chat: String,
        title: String,
        text: String,
        state: SendState,
        #[serde(default)]
        tended: bool,
        #[serde(default)]
        run: Option<u64>,
    },
    /// An agent looked after a chat: how many new messages, how many replies it sent (or
    /// asked to), how long it took, its last words, or why it failed; and what it was given
    /// (the messages as its prompt had them, the person's instructions, the model), for the
    /// Agent chat's details. Written when the run starts (`running`), completed when it ends.
    Tended {
        chat: String,
        title: String,
        new: usize,
        sent: usize,
        secs: u64,
        said: String,
        error: Option<String>,
        #[serde(default)]
        seen: Vec<String>,
        #[serde(default)]
        note: String,
        #[serde(default)]
        model: String,
        #[serde(default)]
        running: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SendState {
    /// Waiting for the person.
    Waiting,
    /// On its way; `auto`: without asking.
    Sending { auto: bool },
    /// Sent at `ts` (its time in the chat).
    Sent { auto: bool, ts: u64 },
    Declined,
    /// Put in the composer for the person to change and send.
    Editing,
    Failed(String),
    /// sr quit before the person answered.
    Dropped,
}

/// What an agent is owed an answer for.
enum Owed {
    /// `quiet`: a looked-after chat's run (its line in the Agent chat says it all).
    Read { chat: String, title: String, limit: usize, quiet: bool },
    Search { limit: usize, quiet: bool },
    Send,
}

struct Waiting {
    reply: mpsc::Sender<Reply>,
    client: String,
    until: Option<Instant>,
    what: Owed,
}

/// Agent access as the app keeps it.
#[derive(Default)]
pub struct Agent {
    server: Option<Server>,
    pub log: Vec<Entry>,
    next: u64,
    /// Answers owed, by backend request or (sends) log entry.
    owed: HashMap<u64, Waiting>,
    /// Our sends on their way, by local id → log entry.
    sending: HashMap<String, u64>,
    /// Agents connected now, by name → how many of their servers.
    pub connected: HashMap<String, u32>,
    /// Why the socket didn't open.
    pub error: Option<String>,
    dirty: bool,
}

impl Agent {
    fn id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    pub(crate) fn push(&mut self, client: &str, what: What) -> u64 {
        let id = self.id();
        self.log.push(Entry { id, at: model::now_millis(), client: client.to_string(), what });
        if self.log.len() > KEEP {
            let cut = self.log.len() - KEEP;
            self.log.drain(..cut);
        }
        self.dirty = true;
        id
    }

    pub(crate) fn entry(&mut self, id: u64) -> Option<&mut Entry> {
        self.log.iter_mut().find(|e| e.id == id)
    }

    fn set_state(&mut self, id: u64, state: SendState) {
        if let Some(Entry { what: What::Send { state: s, .. }, .. }) = self.entry(id) {
            *s = state;
            self.dirty = true;
        }
    }

    /// Sends waiting for the person.
    /// Something changed in place: to be saved.
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    /// An entry by its id.
    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.log.iter().find(|e| e.id == id)
    }

    pub fn waiting(&self) -> u32 {
        self.log.iter().filter(|e| matches!(e.what, What::Send { state: SendState::Waiting, .. })).count() as u32
    }

    /// The agent that sent our message at `ts` in `chat`, if one did.
    pub fn sent_by(&self, chat: &str, ts: u64) -> Option<&str> {
        self.log.iter().rev().find_map(|e| match &e.what {
            What::Send { chat: c, state: SendState::Sent { ts: t, .. }, .. } if c == chat && *t == ts => Some(e.client.as_str()),
            _ => None,
        })
    }

    pub fn listening(&self) -> bool {
        self.server.is_some()
    }

    /// The log from the encrypted cache; what was waiting when sr quit can't be answered now.
    pub fn load(&mut self, disk: Option<&crate::cache::Cache>) {
        let Some(bytes) = disk.and_then(|d| d.get(LOG_KEY)) else { return };
        let mut log: Vec<Entry> = serde_json::from_slice(&bytes).unwrap_or_default();
        for e in &mut log {
            if let What::Send { state, .. } = &mut e.what
                && matches!(state, SendState::Waiting | SendState::Sending { .. })
            {
                *state = SendState::Dropped;
            }
        }
        self.next = log.iter().map(|e| e.id).max().unwrap_or(0);
        self.log = log;
    }

    fn save(&mut self, disk: Option<&crate::cache::Cache>) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        if let (Some(d), Ok(bytes)) = (disk, serde_json::to_vec(&self.log)) {
            d.put(LOG_KEY, &bytes);
        }
    }

    /// Forget everything agents did (the Agent chat empties).
    pub fn clear(&mut self) {
        self.log.retain(|e| matches!(e.what, What::Send { state: SendState::Waiting | SendState::Sending { .. }, .. }));
        self.dirty = true;
    }
}

/// A chat for agents: its id, name, kind.
fn chat_kind(t: &model::ThreadRow) -> &'static str {
    if t.is_self {
        "note_to_self"
    } else if t.is_group {
        "group"
    } else {
        "person"
    }
}

/// A time as agents read it, in this Mac's time zone.
fn local_time(ms: u64) -> String {
    use chrono::TimeZone as _;
    chrono::Local.timestamp_millis_opt(ms as i64).single().map(|d| d.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}

/// An attachment named for agents.
fn att_label(a: &model::Att) -> String {
    match a.kind {
        model::AttKind::Image => "photo".into(),
        model::AttKind::Sticker => "sticker".into(),
        model::AttKind::Voice => "voice message".into(),
        model::AttKind::Video => "video".into(),
        model::AttKind::File => format!("file: {}", a.name.as_deref().unwrap_or("unnamed")),
    }
}

/// A message for agents (a voice message with its words, once known).
fn message_json(m: &Msg, texts: &HashMap<String, String>) -> Value {
    let mut v = json!({ "id": m.ts, "at": local_time(m.ts), "from": if m.mine { "me".to_string() } else { m.sender.clone() } });
    if m.deleted {
        v["text"] = json!("(deleted)");
    } else if !m.body.is_empty() {
        v["text"] = json!(m.body);
    }
    if m.notice {
        v["event"] = json!(true);
    }
    if !m.atts.is_empty() {
        v["attachments"] = json!(m.atts.iter().map(att_label).collect::<Vec<_>>());
        if let Some(t) = m.atts.iter().filter(|a| a.kind == model::AttKind::Voice).find_map(|a| texts.get(&a.key)) {
            v["voice_text"] = json!(t);
        }
    }
    if let Some(q) = &m.quote {
        v["reply_to"] = json!({ "from": q.author, "text": q.text });
    }
    if !m.reactions.is_empty() {
        v["reactions"] = json!(m.reactions.iter().map(|r| format!("{} {}", r.emoji, r.reactor)).collect::<Vec<_>>());
    }
    if m.edited {
        v["edited"] = json!(true);
    }
    v
}

/// Read a whole number argument, kept within `1..=most`.
fn number(args: &Value, name: &str, default: usize, most: usize) -> usize {
    args.get(name).and_then(Value::as_u64).map_or(default, |n| (n as usize).clamp(1, most))
}

fn string<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    args.get(name).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

impl State {
    /// Agent access turned on or off (or sr starting): the socket opens or closes.
    pub fn agent_listen(&mut self) {
        if !self.prefs.agent_on || cfg!(test) || rune::tooling::headless_run().is_some() {
            if self.agent.server.take().is_some() {
                prefs::diag("agent: socket closed");
            }
            self.agent.connected.clear();
            return;
        }
        if self.agent.server.is_some() {
            return;
        }
        let Some(waker) = self.waker.clone() else { return };
        match Server::start(&socket_path(), waker) {
            Ok(server) => {
                self.agent.server = Some(server);
                self.agent.error = None;
                prefs::diag("agent: socket open");
            }
            Err(e) => {
                prefs::diag(&format!("agent: socket didn't open: {e}"));
                self.agent.error = Some(e.to_string());
            }
        }
    }

    /// Calls that came in, and sends that waited long enough. Says whether the screen changed
    /// and when to look again.
    pub fn poll_agent(&mut self) -> (bool, Option<Duration>) {
        let incoming = self.agent.server.as_ref().map(Server::take).unwrap_or_default();
        let mut changed = false;
        for Incoming { call, reply } in incoming {
            changed |= self.agent_call(call, reply);
        }
        // A send still waiting: the agent hears so, and can ask again later.
        let now = Instant::now();
        let late: Vec<u64> = self.agent.owed.iter().filter(|(_, w)| w.until.is_some_and(|t| t <= now)).map(|(id, _)| *id).collect();
        for id in late {
            if let Some(w) = self.agent.owed.remove(&id) {
                let _ = w.reply.send(Reply::ok(format!("The user hasn't answered yet (request {id}). The message waits in sr's Agent chat; ask send_status later.")));
            }
        }
        self.agent.save(self.disk.as_ref());
        let next = self.agent.owed.values().filter_map(|w| w.until).min().map(|t| t.saturating_duration_since(now));
        (changed, next)
    }

    /// Whether agents may see this chat.
    pub fn agent_may(&self, key: &str) -> bool {
        self.prefs.agent_all || self.prefs.agent_chats.iter().any(|k| k == key)
    }

    /// The chat an agent named (by id or name), among those it may see: the shared ones, or
    /// (`only`) the one chat a run looks after.
    fn agent_chat(&self, named: &str, only: Option<&str>) -> Result<(String, String), String> {
        let shared: Vec<&model::ThreadRow> = self.threads.iter().filter(|t| only.map_or_else(|| self.agent_may(&t.key), |c| t.key == c)).collect();
        if let Some(t) = shared.iter().find(|t| t.key == named) {
            return Ok((t.key.clone(), self.title_of(&t.key, &t.title)));
        }
        let lower = named.to_lowercase();
        let exact: Vec<&&model::ThreadRow> = shared.iter().filter(|t| self.title_of(&t.key, &t.title).to_lowercase() == lower).collect();
        let found = if exact.is_empty() { shared.iter().filter(|t| self.title_of(&t.key, &t.title).to_lowercase().contains(&lower)).collect() } else { exact };
        match found.as_slice() {
            [t] => Ok((t.key.clone(), self.title_of(&t.key, &t.title))),
            [] if only.is_some() => Err(format!("This run looks after one chat only: {}.", shared.first().map(|t| self.title_of(&t.key, &t.title)).unwrap_or_default())),
            [] if self.threads.iter().any(|t| t.key == named || self.title_of(&t.key, &t.title).to_lowercase() == lower) => {
                Err(format!("The user hasn't shared \"{named}\" with agents (sr → Settings → AI)."))
            }
            [] => Err(format!("No shared chat is called \"{named}\"; list_chats shows them.")),
            many => Err(format!("\"{named}\" could be {}; use the id from list_chats.", many.iter().map(|t| format!("{} ({})", self.title_of(&t.key, &t.title), t.key)).collect::<Vec<_>>().join(", "))),
        }
    }

    /// One call from an agent; says whether the screen changed.
    pub fn agent_call(&mut self, call: Call, reply: mpsc::Sender<Reply>) -> bool {
        let client = display_name(&call.client);
        let args = &call.args;
        // A run sr started to look after a chat reaches that chat only.
        let scope: Option<(String, String)> = call.run.as_ref().and_then(|t| self.tender.chat_of(t).map(|c| (t.clone(), c.to_string())));
        let only = scope.as_ref().map(|(_, c)| c.clone());
        let quiet = scope.is_some();
        match call.tool.as_str() {
            "hello" => {
                *self.agent.connected.entry(client.clone()).or_default() += 1;
                // Once, not on every start of the same agent's session.
                let recent = self.agent.log.iter().rev().any(|e| e.client == client && e.what == What::Connected && model::now_millis().saturating_sub(e.at) < 30 * 60_000);
                if !recent {
                    self.agent.push(&client, What::Connected);
                }
                let _ = reply.send(Reply::ok("hello"));
                true
            }
            "bye" => {
                if let Some(n) = self.agent.connected.get_mut(&client) {
                    *n = n.saturating_sub(1);
                    if *n == 0 {
                        self.agent.connected.remove(&client);
                    }
                }
                let _ = reply.send(Reply::ok("bye"));
                true
            }
            _ if !self.prefs.agent_on => {
                let _ = reply.send(Reply::err(NOT_RUNNING));
                false
            }
            // Locked (app lock), or not open yet: nothing to read until the person unlocks it.
            _ if self.screen != crate::Screen::Main || self.locked => {
                let _ = reply.send(Reply::err("sr is locked or still opening. Ask the user to unlock it, then try again."));
                false
            }
            _ if call.run.is_some() && scope.is_none() => {
                let _ = reply.send(Reply::err("This run is over."));
                false
            }
            "list_chats" => {
                let limit = number(args, "limit", 50, 500);
                let unread_only = args.get("unread_only").and_then(Value::as_bool).unwrap_or(false);
                let chats: Vec<Value> = self.threads.iter()
                    .filter(|t| only.as_deref().map_or_else(|| self.agent_may(&t.key), |c| t.key == c) && (!unread_only || t.unread > 0))
                    .take(limit)
                    .map(|t| {
                        let mut v = json!({ "id": t.key, "name": self.title_of(&t.key, &t.title), "type": chat_kind(t), "unread": t.unread });
                        if t.last_ts > 0 {
                            v["last_at"] = json!(local_time(t.last_ts));
                        }
                        if !t.preview.is_empty() {
                            v["last_message"] = json!(if t.last_mine { format!("me: {}", t.preview) } else { t.preview.clone() });
                        }
                        if self.is_archived(t) {
                            v["archived"] = json!(true);
                        }
                        v
                    })
                    .collect();
                let text = if chats.is_empty() {
                    "No chats are shared with agents yet. The user picks them in sr → Settings → AI.".to_string()
                } else {
                    Value::Array(chats).to_string()
                };
                let coalesce = self.agent.log.last().is_some_and(|e| e.client == client && e.what == What::Listed && model::now_millis().saturating_sub(e.at) < 5 * 60_000);
                if quiet {
                } else if coalesce {
                    if let Some(e) = self.agent.log.last_mut() {
                        e.at = model::now_millis();
                        self.agent.dirty = true;
                    }
                } else {
                    self.agent.push(&client, What::Listed);
                }
                let _ = reply.send(Reply::ok(text));
                true
            }
            "read_messages" => {
                let Some(named) = string(args, "chat") else {
                    let _ = reply.send(Reply::err("Say which chat (\"chat\")."));
                    return false;
                };
                match self.agent_chat(named, only.as_deref()) {
                    Ok((key, title)) => {
                        let limit = number(args, "limit", 30, 300);
                        let req = self.agent.id();
                        self.agent.owed.insert(req, Waiting { reply, client, until: None, what: Owed::Read { chat: key.clone(), title, limit, quiet } });
                        self.cmd(crate::Cmd::AgentRead { req, thread: key, limit });
                    }
                    Err(e) => {
                        let _ = reply.send(Reply::err(e));
                    }
                }
                false
            }
            "search_messages" => {
                let Some(query) = string(args, "query") else {
                    let _ = reply.send(Reply::err("Say what to look for (\"query\")."));
                    return false;
                };
                let threads = match string(args, "chat") {
                    Some(named) => match self.agent_chat(named, only.as_deref()) {
                        Ok((key, _)) => vec![key],
                        Err(e) => {
                            let _ = reply.send(Reply::err(e));
                            return false;
                        }
                    },
                    None => match &only {
                        Some(c) => vec![c.clone()],
                        None => self.threads.iter().filter(|t| self.agent_may(&t.key)).map(|t| t.key.clone()).collect(),
                    },
                };
                let limit = number(args, "limit", 20, 100);
                let req = self.agent.id();
                let query = query.to_string();
                self.agent.owed.insert(req, Waiting { reply, client: client.clone(), until: None, what: Owed::Search { limit, quiet } });
                if !quiet {
                    self.agent.push(&client, What::Searched { query: query.clone(), hits: 0 });
                }
                self.cmd(crate::Cmd::AgentSearch { req, query, threads });
                true
            }
            "send_message" => {
                let (Some(named), Some(text)) = (string(args, "chat"), args.get("text").and_then(Value::as_str).map(str::trim_end).filter(|t| !t.trim().is_empty())) else {
                    let _ = reply.send(Reply::err("Say which chat (\"chat\") and what to send (\"text\")."));
                    return false;
                };
                if text.chars().count() > 2000 {
                    let _ = reply.send(Reply::err("That's over 2000 characters; send it in parts."));
                    return false;
                }
                let (key, title) = match self.agent_chat(named, only.as_deref()) {
                    Ok(found) => found,
                    Err(e) => {
                        let _ = reply.send(Reply::err(e));
                        return false;
                    }
                };
                let text = text.to_string();
                // A looked-after chat's replies go alone only where the person let them, and
                // only from an agent with no tools of its own.
                let auto = match &only {
                    Some(c) => self.tend_of(c).is_some_and(|t| t.auto_send && t.engine.may_send_alone()),
                    None => self.prefs.agent_auto_send,
                };
                if let Some((token, _)) = &scope {
                    self.tender.sent(token);
                }
                let run = scope.as_ref().and_then(|(token, _)| self.tender.entry_of(token));
                if auto {
                    let entry = self.agent.push(&client, What::Send { chat: key.clone(), title, text: text.clone(), state: SendState::Sending { auto: true }, tended: quiet, run });
                    self.agent.owed.insert(entry, Waiting { reply, client, until: None, what: Owed::Send });
                    let local = self.send_text_to(&key, &text);
                    self.agent.sending.insert(local, entry);
                } else {
                    let entry = self.agent.push(&client, What::Send { chat: key, title: title.clone(), text: text.clone(), state: SendState::Waiting, tended: quiet, run });
                    self.agent.owed.insert(entry, Waiting { reply, client: client.clone(), until: Some(Instant::now() + WAIT), what: Owed::Send });
                    self.agent_notify(entry, &client, &title, &text);
                }
                true
            }
            "send_status" => {
                let id = args.get("request").and_then(Value::as_u64).unwrap_or(0);
                let text = match self.agent.log.iter().find(|e| e.id == id).map(|e| &e.what) {
                    Some(What::Send { title, state, .. }) => match state {
                        SendState::Waiting => format!("Still waiting for the user to answer (to {title})."),
                        SendState::Sending { .. } => format!("Sending to {title} now."),
                        SendState::Sent { ts, .. } => format!("Sent to {title} at {}.", local_time(*ts)),
                        SendState::Declined => "The user declined; it wasn't sent.".into(),
                        SendState::Editing => "The user took it to change it before sending; it may go out changed, or not at all.".into(),
                        SendState::Failed(e) => format!("It didn't go: {e}"),
                        SendState::Dropped => "sr quit before the user answered; it wasn't sent.".into(),
                    },
                    _ => format!("There's no request {id}."),
                };
                let _ = reply.send(Reply::ok(text));
                false
            }
            other => {
                let _ = reply.send(Reply::err(format!("sr has no tool \"{other}\".")));
                false
            }
        }
    }

    /// A message agents asked for, sent: shown in its chat if open, kept in the outbox.
    fn send_text_to(&mut self, thread: &str, text: &str) -> String {
        self.next_local += 1;
        let local_id = format!("local-{}", self.next_local);
        let now = model::now_millis();
        if self.selected.as_deref() == Some(thread) {
            self.msgs.push(Msg {
                id: local_id.clone(),
                ts: now,
                sender: tr!("我", "Me").into(),
                sender_aci: self.account.aci.clone(),
                mine: true,
                body: text.to_string(),
                atts: Vec::new(),
                quote: None,
                preview: None,
                reactions: Vec::new(),
                status: Status::Sending,
                expire_secs: 0,
                notice: false,
                ranges: Vec::new(),
                edited: false,
                deleted: false,
                extra: model::Extra::None,
            });
        }
        if let Some(i) = self.threads.iter().position(|t| t.key == thread) {
            let mut row = self.threads.remove(i);
            row.preview = text.lines().next().unwrap_or_default().to_string();
            row.last_ts = now;
            row.last_mine = true;
            row.last_status = Status::Sending;
            self.threads.insert(0, row);
        }
        self.send_out_as(thread.to_string(), local_id.clone(), Outgoing::Text { text: text.to_string(), ranges: Vec::new(), quote: None }, false);
        local_id
    }

    /// A send waits for the person: a notification unless they are looking at the Agent chat.
    fn agent_notify(&mut self, entry: u64, client: &str, title: &str, text: &str) {
        if !self.prefs.notify || (self.focused && self.selected.as_deref() == Some(KEY)) {
            return;
        }
        let head = trf!("{client} 想给 {title} 发消息", "{client} wants to message {title}");
        let body = match self.prefs.notify_preview {
            prefs::Preview::NameAndText => text.lines().next().unwrap_or_default().to_string(),
            _ => tr!("等你确认", "Waiting for you to confirm").to_string(),
        };
        crate::shell::notify(&format!("agent-{entry}"), KEY, &head, &body, self.prefs.notify_sound);
    }

    /// The backend read a chat for an agent.
    pub fn agent_read(&mut self, req: u64, msgs: Vec<Msg>) -> bool {
        let Some(Waiting { reply, client, what: Owed::Read { chat, title, limit, quiet }, .. }) = self.agent.owed.remove(&req) else { return false };
        let now = model::now_millis();
        let shown: Vec<&Msg> = msgs.iter().filter(|m| !model::expired(m, self.expiry.get(&m.id).copied(), now)).collect();
        let shown = &shown[shown.len().saturating_sub(limit)..];
        let out = json!({ "chat": { "id": chat, "name": title }, "messages": shown.iter().map(|m| message_json(m, &self.ai.texts)).collect::<Vec<_>>() });
        let _ = reply.send(Reply::ok(out.to_string()));
        let count = shown.len();
        if quiet {
            return false;
        }
        // Reading a chat again soon after is the same read.
        if let Some(Entry { at, what: What::Read { chat: c, count: n, .. }, client: who, .. }) = self.agent.log.last_mut()
            && *c == chat
            && *who == client
            && now.saturating_sub(*at) < 5 * 60_000
        {
            *n = (*n).max(count);
            *at = now;
            self.agent.dirty = true;
        } else {
            self.agent.push(&client, What::Read { chat, title, count });
        }
        true
    }

    /// The backend searched for an agent.
    pub fn agent_hits(&mut self, req: u64, hits: Vec<model::SearchHit>) -> bool {
        let Some(Waiting { reply, client, what: Owed::Search { limit, quiet }, .. }) = self.agent.owed.remove(&req) else { return false };
        let found: Vec<Value> = hits.iter().take(limit).map(|h| {
            let name = self.threads.iter().find(|t| t.key == h.thread).map(|t| self.title_of(&t.key, &t.title)).unwrap_or_default();
            json!({ "chat": name, "chat_id": h.thread, "id": h.ts, "at": local_time(h.ts), "from": if h.mine { "me".to_string() } else { h.sender.clone() }, "text": h.body })
        }).collect();
        let n = found.len();
        let text = if found.is_empty() { "Nothing found.".to_string() } else { Value::Array(found).to_string() };
        let _ = reply.send(Reply::ok(text));
        if quiet {
            return false;
        }
        if let Some(Entry { what: What::Searched { hits, .. }, .. }) = self.agent.log.iter_mut().rev().find(|e| e.client == client && matches!(e.what, What::Searched { hits: 0, .. })) {
            *hits = n;
            self.agent.dirty = true;
        }
        true
    }

    /// The person answered a send in the Agent chat.
    pub fn agent_answer(&mut self, entry: u64, send: Option<bool>) {
        let Some(Entry { client, what: What::Send { chat, text, state, .. }, .. }) = self.agent.log.iter().find(|e| e.id == entry).cloned() else { return };
        if !matches!(state, SendState::Waiting | SendState::Dropped) {
            return;
        }
        self.clear_notified(KEY);
        match send {
            // Send it as it is.
            Some(true) => {
                self.agent.set_state(entry, SendState::Sending { auto: false });
                let local = self.send_text_to(&chat, &text);
                self.agent.sending.insert(local, entry);
            }
            // Not sent.
            Some(false) => {
                self.agent.set_state(entry, SendState::Declined);
                self.agent_reply(entry, Reply::err("Not sent: the user declined it in sr."));
            }
            // Into that chat's composer, to change and send.
            None => {
                self.agent.set_state(entry, SendState::Editing);
                self.agent_reply(entry, Reply::ok("The user took the message into the chat to change it before sending; it may go out changed, or not at all."));
                self.select(&chat);
                self.composer = crate::composer_edit(text);
                let end = self.composer.text.len();
                self.composer.set_caret(end);
                self.composer.focused = true;
            }
        }
        let _ = client;
    }

    fn agent_reply(&mut self, entry: u64, reply: Reply) {
        if let Some(w) = self.agent.owed.remove(&entry) {
            let _ = w.reply.send(reply);
        }
    }

    /// One of our sends went (`error` none) or failed for good: if an agent asked for it, it
    /// hears how it went.
    pub fn agent_send_result(&mut self, local_id: &str, ts: u64, error: Option<&str>) {
        let Some(entry) = self.agent.sending.remove(local_id) else { return };
        let (auto, title) = match self.agent.log.iter().find(|e| e.id == entry).map(|e| &e.what) {
            Some(What::Send { state: SendState::Sending { auto }, title, .. }) => (*auto, title.clone()),
            _ => (false, String::new()),
        };
        match error {
            None => {
                self.agent.set_state(entry, SendState::Sent { auto, ts });
                let how = if auto { "" } else { " (the user confirmed it)" };
                self.agent_reply(entry, Reply::ok(format!("Sent to {title} at {}{how}.", local_time(ts))));
            }
            Some(e) => {
                self.agent.set_state(entry, SendState::Failed(e.to_string()));
                self.agent_reply(entry, Reply::err(format!("It didn't go: {e}")));
            }
        }
    }

    /// Settings → AI: which agents are on this Mac and connected.
    pub fn check_clis(&mut self) {
        if cfg!(test) || rune::tooling::headless_run().is_some() {
            return;
        }
        self.clis = Cli::ALL.iter().map(|c| (*c, cli_state(*c))).collect();
    }

    /// "连接": sr added to that agent, then looked at again.
    pub fn connect(&mut self, c: Cli) {
        self.cli_note = connect_cli(c).err().map(|e| trf!("没连上 {}：{e}", "Couldn't connect {}: {e}", c.name()));
        self.check_clis();
    }

    /// Settings, at this page.
    pub fn open_settings_page(&mut self, page: crate::SettingsPage) {
        self.settings_open = true;
        self.settings_page = page;
        self.settings_menu = false;
        self.settings_note.clear();
        if page == crate::SettingsPage::Ai {
            self.load_ai_edits();
        }
    }

    /// The Agent chat opened: what waits there has been seen.
    pub fn agent_seen(&mut self) {
        self.clear_notified(KEY);
    }

    /// Settings → AI: agent access on or off.
    pub fn set_agent_on(&mut self, on: bool) {
        self.set_prefs(|p| p.agent_on = on);
        self.agent_listen();
        if !on && self.selected.as_deref() == Some(KEY) {
            self.selected = None;
        }
    }

    /// Settings → AI: share a chat with agents, or stop.
    pub fn set_agent_chat(&mut self, key: &str, shared: bool) {
        let key = key.to_string();
        self.set_prefs(|p| {
            p.agent_chats.retain(|k| *k != key);
            if shared {
                p.agent_chats.push(key);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: &str, title: &str) -> model::ThreadRow {
        model::ThreadRow { key: key.into(), title: title.into(), is_group: key.starts_with("g:"), is_self: false, subtitle: String::new(), last_ts: 1_700_000_000_000, preview: "hi".into(), last_mine: false, last_status: Status::Received, unread: 2, left: false }
    }

    fn msg(ts: u64, from: &str, body: &str) -> Msg {
        Msg { id: format!("m{ts}"), ts, sender: from.into(), sender_aci: from.into(), mine: false, body: body.into(), atts: Vec::new(), quote: None, preview: None, reactions: Vec::new(), status: Status::Received, expire_secs: 0, notice: false, ranges: Vec::new(), edited: false, deleted: false, extra: model::Extra::None }
    }

    /// Alice's and the hiking group's chats, only Alice's shared; agent access on.
    fn state() -> State {
        let prefs = prefs::Prefs { agent_on: true, agent_chats: vec!["c:alice".into()], ..Default::default() };
        State { prefs, screen: crate::Screen::Main, threads: vec![row("c:alice", "Alice Wang"), row("g:hike", "Weekend Hike")], ..Default::default() }
    }

    fn call(s: &mut State, tool: &str, args: Value) -> mpsc::Receiver<Reply> {
        let (tx, rx) = mpsc::channel();
        s.agent_call(Call { client: "claude-code".into(), tool: tool.into(), args, run: None }, tx);
        rx
    }

    fn now(rx: &mpsc::Receiver<Reply>) -> Reply {
        rx.try_recv().expect("answered at once")
    }

    #[test]
    fn the_protocol_is_answered_by_sr_mcp_itself() {
        let mut client = String::new();
        let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "clientInfo": { "name": "claude-code", "version": "2" }, "capabilities": {} } });
        let Answer::Hello(reply, hello) = answer(&init, &mut client) else { panic!("initialize") };
        assert_eq!(reply["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(reply["result"]["serverInfo"]["name"], "sr");
        assert!(reply["result"]["capabilities"]["tools"].is_object());
        assert_eq!((client.as_str(), hello.tool.as_str()), ("claude-code", "hello"));
        // An unknown version gets one sr speaks.
        let old = json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize", "params": { "protocolVersion": "1999-01-01" } });
        let Answer::Hello(reply, _) = answer(&old, &mut client) else { panic!() };
        assert!(VERSIONS.contains(&reply["result"]["protocolVersion"].as_str().unwrap()));

        let list = answer(&json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }), &mut client);
        let Answer::Now(list) = list else { panic!() };
        let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["list_chats", "read_messages", "search_messages", "send_message", "send_status"]);
        assert_eq!(answer(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), &mut client), Answer::Nothing);
        assert_eq!(answer(&json!({ "jsonrpc": "2.0", "id": 4, "method": "ping" }), &mut client), Answer::Now(json!({ "jsonrpc": "2.0", "id": 4, "result": {} })));
        let Answer::Now(err) = answer(&json!({ "jsonrpc": "2.0", "id": 5, "method": "resources/list" }), &mut client) else { panic!() };
        assert_eq!(err["error"]["code"], -32601);

        let Answer::Tool(id, c) = answer(&json!({ "jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": { "name": "list_chats", "arguments": { "limit": 5 } } }), &mut client) else { panic!() };
        assert_eq!((id, c.client.as_str(), c.tool.as_str(), &c.args), (json!(6), "claude-code", "list_chats", &json!({ "limit": 5 })));
        let r = tool_result(json!(6), Reply::err("no"));
        assert_eq!((r["result"]["isError"].as_bool(), r["result"]["content"][0]["text"].as_str()), (Some(true), Some("no")));
    }

    /// A call goes over the socket and its answer comes back; only this user can connect,
    /// and the socket goes with the server.
    #[test]
    fn a_call_crosses_the_socket() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("sr-agent-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.sock");
        let server = Server::start(&path, Arc::new(|| {})).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(Server::start(&path, Arc::new(|| {})).is_err(), "a second one leaves the first alone");
        let asking = {
            let path = path.clone();
            std::thread::spawn(move || ask(&path, &Call { client: "x".into(), tool: "list_chats".into(), args: json!({}), run: None }))
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        let incoming = loop {
            if let Some(i) = server.take().pop() {
                break i;
            }
            assert!(Instant::now() < deadline, "the call arrives");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(incoming.call.tool, "list_chats");
        incoming.reply.send(Reply::ok("[]")).unwrap();
        assert_eq!(asking.join().unwrap(), Ok(Reply::ok("[]")));
        drop(server);
        assert!(!path.exists());
        assert_eq!(ask(&path, &Call { client: "x".into(), tool: "list_chats".into(), args: json!({}), run: None }), Err(NOT_RUNNING.to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn agents_see_only_the_chats_shared_with_them() {
        let mut s = state();
        let r = now(&call(&mut s, "list_chats", json!({})));
        let chats: Value = serde_json::from_str(&r.text).unwrap();
        assert_eq!(chats.as_array().unwrap().len(), 1);
        assert_eq!((chats[0]["id"].as_str(), chats[0]["name"].as_str(), chats[0]["type"].as_str()), (Some("c:alice"), Some("Alice Wang"), Some("person")));

        let r = now(&call(&mut s, "read_messages", json!({ "chat": "Weekend Hike" })));
        assert!(!r.ok && r.text.contains("hasn't shared"), "{}", r.text);
        let r = now(&call(&mut s, "send_message", json!({ "chat": "g:hike", "text": "hi" })));
        assert!(!r.ok);
        let r = now(&call(&mut s, "read_messages", json!({ "chat": "Nobody" })));
        assert!(!r.ok && r.text.contains("list_chats"));

        s.prefs.agent_all = true;
        let r = now(&call(&mut s, "list_chats", json!({ "unread_only": true, "limit": 1 })));
        assert_eq!(serde_json::from_str::<Value>(&r.text).unwrap().as_array().unwrap().len(), 1);

        s.locked = true;
        assert!(now(&call(&mut s, "list_chats", json!({}))).text.contains("locked"), "locked: nothing");
        s.locked = false;
        s.prefs.agent_on = false;
        assert!(!now(&call(&mut s, "list_chats", json!({}))).ok, "off: nothing");
    }

    #[test]
    fn a_read_is_answered_and_written_down() {
        let mut s = state();
        let rx = call(&mut s, "read_messages", json!({ "chat": "alice", "limit": 2 }));
        assert!(rx.try_recv().is_err(), "waits for the backend");
        let req = *s.agent.owed.keys().next().unwrap();
        s.agent_read(req, vec![msg(1, "Alice", "one"), msg(2, "Alice", "two"), msg(3, "Alice", "three")]);
        let r = now(&rx);
        let v: Value = serde_json::from_str(&r.text).unwrap();
        let texts: Vec<&str> = v["messages"].as_array().unwrap().iter().map(|m| m["text"].as_str().unwrap()).collect();
        assert_eq!(texts, ["two", "three"]);
        assert_eq!(v["messages"][0]["from"], "Alice");
        assert!(matches!(&s.agent.log.last().unwrap().what, What::Read { count: 2, title, .. } if title == "Alice Wang"));
        // Reading it again at once is the same line.
        let rx = call(&mut s, "read_messages", json!({ "chat": "c:alice" }));
        let req = *s.agent.owed.keys().next().unwrap();
        s.agent_read(req, vec![msg(1, "Alice", "one")]);
        assert!(now(&rx).ok);
        assert_eq!(s.agent.log.iter().filter(|e| matches!(e.what, What::Read { .. })).count(), 1);
    }

    /// Without the person's leave a send waits for them: sent, declined, or not answered in
    /// time (the agent hears so and asks again).
    #[test]
    fn a_send_waits_for_the_person() {
        let mut s = state();
        let rx = call(&mut s, "send_message", json!({ "chat": "Alice Wang", "text": "See you at 8" }));
        assert!(rx.try_recv().is_err());
        assert!(s.outbox.is_empty(), "nothing goes before the person says so");
        assert_eq!(s.agent.waiting(), 1);
        let entry = s.agent.log.last().unwrap().id;

        s.agent_answer(entry, Some(true));
        assert_eq!(s.outbox.len(), 1);
        let local = s.outbox.keys().next().unwrap().clone();
        assert_eq!(s.threads[0].preview, "See you at 8");
        s.agent_send_result(&local, 42, None);
        let r = now(&rx);
        assert!(r.ok && r.text.contains("Sent to Alice Wang") && r.text.contains("confirmed"), "{}", r.text);
        assert_eq!(s.agent.sent_by("c:alice", 42), Some("Claude Code"));
        assert_eq!(s.agent.waiting(), 0);

        let rx = call(&mut s, "send_message", json!({ "chat": "c:alice", "text": "no" }));
        let entry = s.agent.log.last().unwrap().id;
        s.agent_answer(entry, Some(false));
        let r = now(&rx);
        assert!(!r.ok && r.text.contains("declined"));
        let status = now(&call(&mut s, "send_status", json!({ "request": entry })));
        assert!(status.text.contains("declined"));

        let rx = call(&mut s, "send_message", json!({ "chat": "c:alice", "text": "later" }));
        let entry = s.agent.log.last().unwrap().id;
        s.agent.owed.get_mut(&entry).unwrap().until = Some(Instant::now());
        s.poll_agent();
        let r = now(&rx);
        assert!(r.ok && r.text.contains(&format!("request {entry}")));
        assert_eq!(s.agent.waiting(), 1, "still there for the person");
        assert!(now(&call(&mut s, "send_status", json!({ "request": entry }))).text.contains("waiting"));
    }

    #[test]
    fn with_leave_a_send_goes_at_once() {
        let mut s = state();
        s.prefs.agent_auto_send = true;
        let rx = call(&mut s, "send_message", json!({ "chat": "c:alice", "text": "On my way" }));
        assert_eq!(s.outbox.len(), 1);
        let local = s.outbox.keys().next().unwrap().clone();
        s.agent_send_result(&local, 7, Some("no network"));
        let r = now(&rx);
        assert!(!r.ok && r.text.contains("no network"));
        assert!(matches!(&s.agent.log.last().unwrap().what, What::Send { state: SendState::Failed(_), .. }));
        let r = now(&call(&mut s, "send_message", json!({ "chat": "c:alice", "text": &"x".repeat(2001) })));
        assert!(!r.ok);
    }

    /// A run sr started for a looked-after chat reaches that chat only (shared or not), its
    /// reply waits for the person unless that chat lets Claude Code's go alone, and a token
    /// whose run is over reaches nothing.
    #[test]
    fn a_run_reaches_its_chat_only() {
        let mut s = state();
        s.prefs.tended.insert("g:hike".into(), crate::tend::Tend { on: true, ..Default::default() });
        s.tender.fake_run("tok", "g:hike");
        let run = |s: &mut State, tool: &str, args: Value, token: &str| {
            let (tx, rx) = mpsc::channel();
            s.agent_call(Call { client: "claude-code".into(), tool: tool.into(), args, run: Some(token.into()) }, tx);
            rx
        };
        let chats: Value = serde_json::from_str(&now(&run(&mut s, "list_chats", json!({}), "tok")).text).unwrap();
        assert_eq!(chats.as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect::<Vec<_>>(), ["g:hike"]);
        let r = now(&run(&mut s, "read_messages", json!({ "chat": "Alice Wang" }), "tok"));
        assert!(!r.ok && r.text.contains("one chat only"), "{}", r.text);
        let rx = run(&mut s, "read_messages", json!({ "chat": "Weekend Hike" }), "tok");
        assert!(rx.try_recv().is_err(), "its own chat: asked of the backend");
        let before = s.agent.log.len();
        let req = *s.agent.owed.keys().next().unwrap();
        s.agent_read(req, vec![msg(1, "Chen", "hi")]);
        assert!(now(&rx).ok);
        assert_eq!(s.agent.log.len(), before, "a run's reads aren't lines of their own");

        let rx = run(&mut s, "send_message", json!({ "chat": "g:hike", "text": "8:00" }), "tok");
        assert!(rx.try_recv().is_err() && s.outbox.is_empty(), "waits for the person");
        assert!(matches!(&s.agent.log.last().unwrap().what, What::Send { tended: true, state: SendState::Waiting, .. }));
        s.prefs.tended.get_mut("g:hike").unwrap().auto_send = true;
        let _rx = run(&mut s, "send_message", json!({ "chat": "g:hike", "text": "8:00" }), "tok");
        assert_eq!(s.outbox.len(), 1, "this chat lets Claude Code's replies go");
        assert!(!now(&run(&mut s, "list_chats", json!({}), "old")).ok);
    }

    #[test]
    fn the_log_outlives_sr_but_its_questions_dont() {
        let mut a = Agent::default();
        a.push("Claude Code", What::Send { chat: "c:a".into(), title: "A".into(), text: "t".into(), state: SendState::Waiting, tended: false, run: None });
        let bytes = serde_json::to_vec(&a.log).unwrap();
        let mut log: Vec<Entry> = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(log.len(), 1);
        // As `load` leaves it.
        for e in &mut log {
            if let What::Send { state, .. } = &mut e.what {
                *state = SendState::Dropped;
            }
        }
        assert!(matches!(log[0].what, What::Send { state: SendState::Dropped, .. }));
        assert_eq!(display_name("claude-code"), "Claude Code");
        assert_eq!(display_name("codex-mcp-client"), "Codex");
        assert_eq!(display_name("antigravity-cli"), "Antigravity");
        let lines = connect_commands();
        assert_eq!(lines.iter().map(|(a, _)| *a).take(3).collect::<Vec<_>>(), ["Claude Code", "Codex", "Antigravity"]);
        assert!(lines.iter().all(|(_, l)| l.ends_with(" mcp")));
        assert_eq!(display_name(""), "Agent");
    }
}
