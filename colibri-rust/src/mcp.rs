mod schema;
use crate::messages::{ToolCall, ToolResult};
use crate::session::SessionToolExtension;
use crate::tools::ToolContext;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const VERSION: &str = "2025-06-18";
const MAX_MESSAGE: u64 = 4 * 1024 * 1024;

#[derive(Clone, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Server {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub url: Option<String>,
    pub command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default, rename = "type")]
    transport: Option<String>,
}

pub fn servers(value: &Value) -> Result<Vec<Server>, String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Document {
        #[serde(rename = "mcpServers")]
        servers: BTreeMap<String, Value>,
    }
    let document: Document = serde_json::from_value(value.clone()).map_err(|_| {
        "MCP 配置必须使用 {\"mcpServers\":{\"服务名\":{...}}}，不支持旧数组格式或未知顶层字段"
    })?;
    let mut entries = Vec::new();
    for (name, mut config) in document.servers {
        let fields = config.as_object_mut().ok_or("MCP 服务配置必须是对象")?;
        if fields.contains_key("name") {
            return Err("MCP 服务名应写在 mcpServers 的对象键中".into());
        }
        fields.insert("name".into(), json!(name));
        entries.push(serde_json::from_value::<Server>(config).map_err(|_| "MCP 服务字段或类型无效；支持 description/type/url/headers/command/args/env，不支持旧 token 字段或 OAuth 配置")?);
    }
    let mut names = BTreeSet::new();
    if entries.len() > 8 {
        return Err("最多配置 8 个 MCP 服务".into());
    }
    for server in &entries {
        let remote = server.url.is_some();
        if let Some(kind) = server.transport.as_deref() {
            if !matches!(
                (remote, kind),
                (true, "http" | "streamable-http" | "streamable_http") | (false, "stdio")
            ) {
                return Err(
                    "MCP type 与连接方式不符；支持 stdio 和 Streamable HTTP，不支持旧 SSE".into(),
                );
            }
        }
        if (remote && (!server.args.is_empty() || !server.env.is_empty()))
            || (!remote && !server.headers.is_empty())
        {
            return Err("MCP HTTP 使用 headers，本地 command 使用 args/env".into());
        }
        let mut header_names = BTreeSet::new();
        for (name, value) in &server.headers {
            let lower = name.to_ascii_lowercase();
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
                || value.bytes().any(|b| b < 32 || b == 127)
                || !header_names.insert(lower.clone())
                || matches!(
                    lower.as_str(),
                    "accept"
                        | "content-type"
                        | "content-length"
                        | "host"
                        | "connection"
                        | "transfer-encoding"
                        | "mcp-session-id"
                        | "mcp-protocol-version"
                )
            {
                return Err("MCP HTTP headers 无效、重复或覆盖了客户端管理的协议头".into());
            }
        }
        if server.name.is_empty()
            || !server
                .name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            || !names.insert(&server.name)
        {
            return Err("MCP 服务名称无效或重复".into());
        }
        match (&server.url, &server.command) {
            (Some(url), None) => {
                crate::http::http_endpoint(url)?;
            }
            (None, Some(command)) if !command.trim().is_empty() => (),
            _ => return Err("MCP 服务需配置一个 URL 或 command".into()),
        }
    }
    Ok(entries)
}

struct StdioConnection {
    child: Child,
    input: ChildStdin,
    messages: mpsc::Receiver<Value>,
}

// Linux parent-death signals follow the spawning thread. Keep that thread alive
// across short-lived App query threads, as long as the Colibri process itself.
fn spawn_child(server: &Server, command: &str) -> Result<Child, String> {
    type Request = (Server, String, mpsc::SyncSender<Result<Child, String>>);
    static SPAWNER: OnceLock<mpsc::Sender<Request>> = OnceLock::new();
    let sender = SPAWNER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Request>();
        std::thread::spawn(move || {
            for (server, command, reply) in rx {
                let mut process = Command::new(command);
                #[cfg(target_os = "linux")]
                unsafe {
                    let parent = libc::getpid();
                    process.pre_exec(move || {
                        if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                            return Err(std::io::Error::last_os_error());
                        }
                        if libc::getppid() != parent {
                            libc::_exit(1);
                        }
                        Ok(())
                    });
                }
                let child = process
                    .args(&server.args)
                    .envs(&server.env)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .process_group(0)
                    .spawn()
                    .map_err(|e| format!("无法启动 MCP 进程 ({})", e.kind()));
                if let Err(error) = reply.send(child) {
                    if let Ok(mut child) = error.0 {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                }
            }
        });
        tx
    });
    let (tx, rx) = mpsc::sync_channel(1);
    sender
        .send((server.clone(), command.to_owned(), tx))
        .map_err(|_| "MCP 启动线程已退出")?;
    rx.recv().map_err(|_| "MCP 启动线程已退出")?
}

impl StdioConnection {
    fn start(server: &Server, command: &str) -> Result<Self, String> {
        let mut child = spawn_child(server, command)?;
        let input = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, messages) = mpsc::sync_channel(16);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            loop {
                line.clear();
                let Ok(size) = reader.by_ref().take(MAX_MESSAGE + 1).read_line(&mut line) else {
                    break;
                };
                if size == 0 || size as u64 > MAX_MESSAGE {
                    break;
                }
                let Ok(value) = serde_json::from_str(&line) else {
                    break;
                };
                if tx.send(value).is_err() {
                    break;
                }
            }
        });
        let peer = Self {
            child,
            input,
            messages,
        };
        let fd = peer.input.as_raw_fd();
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
            return Err("无法设置 MCP 进程管道".into());
        }
        Ok(peer)
    }

    fn send(&mut self, value: &Value, deadline: Instant) -> Result<(), String> {
        let mut bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
        if bytes.len() as u64 >= MAX_MESSAGE {
            return Err("MCP 请求超出大小上限".into());
        }
        bytes.push(b'\n');
        let mut remaining = &bytes[..];
        while !remaining.is_empty() {
            let wait = deadline.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                return Err("MCP 请求超时".into());
            }
            match self.input.write(remaining) {
                Ok(0) => return Err("MCP 进程无法接收消息".into()),
                Ok(written) => remaining = &remaining[written..],
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    let mut descriptor = libc::pollfd {
                        fd: self.input.as_raw_fd(),
                        events: libc::POLLOUT,
                        revents: 0,
                    };
                    let millis = wait.as_millis().max(1).min(i32::MAX as u128) as i32;
                    if unsafe { libc::poll(&mut descriptor, 1, millis) } < 0
                        && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted
                    {
                        return Err("MCP 进程管道异常".into());
                    }
                }
                Err(_) => return Err("MCP 进程无法接收消息".into()),
            }
        }
        Ok(())
    }

    fn receive(&mut self, id: u64, deadline: Instant) -> Result<Value, String> {
        loop {
            let value = self
                .messages
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|e| match e {
                    mpsc::RecvTimeoutError::Timeout => "MCP 响应超时",
                    mpsc::RecvTimeoutError::Disconnected => "MCP 进程提前退出",
                })?;
            if value["method"].is_string() {
                if let Some(request_id) = value.get("id") {
                    let reply = if value["method"] == "ping" {
                        json!({"jsonrpc":"2.0","id":request_id,"result":{}})
                    } else {
                        json!({"jsonrpc":"2.0","id":request_id,"error":{"code":-32601,"message":"Method not found"}})
                    };
                    self.send(&reply, deadline)?;
                }
                continue;
            }
            if value["id"].as_u64() == Some(id) {
                return rpc_result(value);
            }
        }
    }
}

impl Drop for StdioConnection {
    fn drop(&mut self) {
        unsafe {
            libc::kill(-(self.child.id() as i32), libc::SIGKILL);
        }
        let _ = self.child.wait();
    }
}

struct HttpConnection {
    agent: ureq::Agent,
    url: String,
    headers: BTreeMap<String, String>,
    session: Option<String>,
    version: Option<String>,
}

impl HttpConnection {
    fn request(&self, method: &str) -> ureq::Request {
        let mut request = self
            .agent
            .request(method, &self.url)
            .set("Accept", "application/json, text/event-stream");
        for (name, value) in &self.headers {
            request = request.set(name, value);
        }
        if let Some(session) = &self.session {
            request = request.set("Mcp-Session-Id", session);
        }
        if let Some(version) = &self.version {
            request = request.set("MCP-Protocol-Version", version);
        }
        request
    }

    fn post(&mut self, value: &Value, id: Option<u64>, deadline: Instant) -> Result<Value, String> {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("MCP 响应超时".into());
        }
        let response = self
            .request("POST")
            .set("Content-Type", "application/json")
            .timeout(remaining)
            .send_string(&value.to_string())
            .map_err(|e| match e {
                ureq::Error::Status(code, _) => format!("MCP HTTP {code}"),
                _ => "MCP HTTP 连接或响应失败".into(),
            })?;
        if let Some(session) = response.header("Mcp-Session-Id") {
            self.session = Some(session.to_owned());
        }
        let Some(id) = id else { return Ok(Value::Null) };
        let sse = response
            .header("Content-Type")
            .unwrap_or_default()
            .starts_with("text/event-stream");
        let mut reader = BufReader::new(response.into_reader().take(MAX_MESSAGE + 1));
        if !sse {
            let value: Value = serde_json::from_reader(reader).map_err(|_| "MCP JSON 响应无效")?;
            if value["id"].as_u64() != Some(id) {
                return Err("MCP 响应 ID 不匹配".into());
            }
            return rpc_result(value);
        }
        let mut data = String::new();
        let mut line = String::new();
        loop {
            line.clear();
            if reader
                .read_line(&mut line)
                .map_err(|_| "MCP SSE 响应中断")?
                == 0
            {
                break;
            }
            let line = line.trim_end_matches(['\r', '\n']);
            if let Some(value) = line.strip_prefix("data:") {
                data.push_str(value.strip_prefix(' ').unwrap_or(value));
                data.push('\n');
            } else if line.is_empty() && !data.is_empty() {
                let packet: Value = serde_json::from_str(&data).map_err(|_| "MCP SSE 数据无效")?;
                if packet["id"].as_u64() == Some(id) {
                    return rpc_result(packet);
                }
                data.clear();
            }
        }
        Err("MCP 响应缺少对应的结果".into())
    }
}

impl Drop for HttpConnection {
    fn drop(&mut self) {
        if self.session.is_some() {
            let _ = self
                .request("DELETE")
                .timeout(Duration::from_secs(1))
                .call();
        }
    }
}

enum Transport {
    Stdio(StdioConnection),
    Http(HttpConnection),
}

struct Connection {
    transport: Transport,
    next_id: u64,
    deadline: Instant,
}

impl Connection {
    fn connect(server: &Server) -> Result<Self, String> {
        let transport = if let Some(command) = &server.command {
            Transport::Stdio(StdioConnection::start(server, command)?)
        } else {
            Transport::Http(HttpConnection {
                agent: ureq::AgentBuilder::new().redirects(0).build(),
                url: server.url.clone().ok_or("缺少 MCP URL")?,
                headers: server.headers.clone(),
                session: None,
                version: None,
            })
        };
        let mut connection = Self {
            transport,
            next_id: 1,
            deadline: Instant::now() + Duration::from_secs(30),
        };
        let result = connection.call(
            "initialize",
            json!({
                "protocolVersion":VERSION,"capabilities":{},
                "clientInfo":{"name":"colibri","version":env!("CARGO_PKG_VERSION")}
            }),
        )?;
        let version = result["protocolVersion"]
            .as_str()
            .filter(|v| {
                matches!(
                    *v,
                    "2025-03-26" | "2025-06-18" | "2025-11-25" | "2024-11-05"
                )
            })
            .ok_or("MCP 协议版本不兼容")?;
        let notification = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        match &mut connection.transport {
            Transport::Stdio(peer) => peer.send(&notification, connection.deadline)?,
            Transport::Http(peer) => {
                peer.version = Some(version.into());
                peer.post(&notification, None, connection.deadline)?;
            }
        }
        Ok(connection)
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let packet = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        match &mut self.transport {
            Transport::Stdio(peer) => {
                peer.send(&packet, self.deadline)?;
                peer.receive(id, self.deadline)
            }
            Transport::Http(peer) => peer.post(&packet, Some(id), self.deadline),
        }
    }

    fn list(&mut self, method: &str, key: &str) -> Result<Value, String> {
        let mut items = Vec::new();
        let mut seen = BTreeSet::new();
        let mut params = json!({});
        loop {
            let result = self.call(method, params)?;
            items.extend(
                result[key]
                    .as_array()
                    .ok_or("MCP 列表响应无效")?
                    .iter()
                    .cloned(),
            );
            let Some(cursor) = result["nextCursor"].as_str() else {
                return Ok(Value::Array(items));
            };
            if seen.len() >= 128 || !seen.insert(cursor.to_owned()) {
                return Err("MCP 分页游标重复或页数超限".into());
            }
            params = json!({"cursor":cursor});
        }
    }
}

fn rpc_result(mut packet: Value) -> Result<Value, String> {
    if let Some(code) = packet["error"]["code"].as_i64() {
        return Err(format!("MCP JSON-RPC 错误 ({code})"));
    }
    packet
        .as_object_mut()
        .and_then(|value| value.remove("result"))
        .ok_or("MCP 响应缺少结果".into())
}

const IDLE: Duration = Duration::from_secs(120);
#[derive(Default)]
struct Peer {
    connection: Option<Connection>,
    tools: Option<Value>,
    error: Option<String>,
    failures: u32,
    retry_at: Option<Instant>,
    used: Option<Instant>,
}
fn release_idle(peer: &mut Peer) {
    if peer.used.is_some_and(|t| t.elapsed() >= IDLE) {
        peer.connection = None;
    }
}
type Pool = Mutex<BTreeMap<String, Arc<Mutex<Peer>>>>;
fn pool() -> &'static Pool {
    static POOL: OnceLock<Pool> = OnceLock::new();
    POOL.get_or_init(|| {
        extern "C" fn cleanup() {
            if let Some(pool) = POOL.get() {
                let peers = pool
                    .lock()
                    .map(|mut peers| std::mem::take(&mut *peers))
                    .unwrap_or_default();
                for peer in peers.into_values() {
                    if let Ok(mut peer) = peer.lock() {
                        peer.connection = None;
                    }
                }
            }
        }
        unsafe {
            libc::atexit(cleanup);
        }

        std::thread::spawn(|| loop {
            std::thread::sleep(Duration::from_secs(5));
            let peers: Vec<_> = pool().lock().unwrap().values().cloned().collect();
            for peer in peers {
                if let Ok(mut peer) = peer.try_lock() {
                    release_idle(&mut peer);
                }
            }
        });
        Mutex::new(BTreeMap::new())
    })
}
fn peer(server: &Server) -> Arc<Mutex<Peer>> {
    let key = serde_json::to_string(server).unwrap();
    pool().lock().unwrap().entry(key).or_default().clone()
}
pub fn configure(servers: &[Server]) {
    let keys: BTreeSet<_> = servers
        .iter()
        .map(|s| serde_json::to_string(s).unwrap())
        .collect();
    pool().lock().unwrap().retain(|key, _| keys.contains(key));
}
fn perform(
    server: &Server,
    operation: &str,
    name: &str,
    arguments: Value,
    cached: bool,
) -> Result<Value, String> {
    if !matches!(operation, "list_tools" | "call_tool") {
        return Err("MCP 操作无效".into());
    }
    let slot = peer(server);
    let mut peer = slot.lock().map_err(|_| "MCP 连接锁异常")?;
    let deadline = Instant::now() + Duration::from_secs(30);
    if cached {
        if let Some(tools) = &peer.tools {
            return Ok(tools.clone());
        }
        if peer.retry_at.is_some_and(|t| Instant::now() < t) {
            return Err(peer.error.clone().unwrap_or_default());
        }
    }
    let result = (|| {
        if peer.connection.is_none() {
            peer.connection = Some(Connection::connect(server)?);
        }
        let connection = peer.connection.as_mut().unwrap();
        connection.deadline = deadline;
        match operation {
            "list_tools" => connection.list("tools/list", "tools"),
            "call_tool" => {
                connection.call("tools/call", json!({"name":name,"arguments":arguments}))
            }
            _ => Err("MCP 操作无效".into()),
        }
    })();
    peer.used = Some(Instant::now());
    match &result {
        Ok(value) => {
            peer.error = None;
            peer.failures = 0;
            peer.retry_at = None;
            if operation == "list_tools" {
                peer.tools = Some(value.clone());
            }
        }
        Err(error) => {
            peer.connection = None;
            peer.error = Some(error.clone());
            peer.failures = peer.failures.saturating_add(1);
            peer.retry_at = Some(
                Instant::now()
                    + Duration::from_secs((5u64 << peer.failures.min(5).saturating_sub(1)).min(60)),
            );
        }
    }
    result
}
pub fn operation(
    server: &Server,
    operation: &str,
    name: &str,
    arguments: Value,
) -> Result<Value, String> {
    perform(server, operation, name, arguments, false)
}
pub(crate) fn reset(server: &Server) {
    *peer(server).lock().unwrap() = Peer::default();
}

pub(crate) fn read_config(path: &std::path::Path) -> Result<Value, String> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(json!({"mcpServers":{}})),
        Err(_) => return Err("无法读取 MCP 配置文件".into()),
    };
    let mut bytes = Vec::new();
    file.take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "无法读取 MCP 配置文件")?;
    if bytes.len() > 1024 * 1024 {
        return Err("MCP 配置文件超过 1 MiB".into());
    }
    let value = serde_json::from_slice(&bytes).map_err(|_| "MCP JSON 配置无效")?;
    servers(&value)?;
    Ok(value)
}

pub fn is_command(text: &str) -> bool {
    text.split_whitespace().next() == Some("/mcp")
}
pub fn catalog(servers: &[Server]) -> Vec<Value> {
    servers.iter().map(|server| {
        let slot = peer(server);
        let row = match slot.try_lock() {
            Ok(peer) => {
                let status = if peer.connection.is_some() { "已连接" } else if peer.error.is_some() { "连接失败" } else { "未连接" };
                json!({"name":server.name,"description":format!("{} · {}", status, server.description),"status":status,"error":peer.error})
            }
            Err(_) => json!({"name":server.name,"description":format!("处理中 · {}",server.description),"status":"处理中"}),
        };
        row
    }).collect()
}
pub fn command(config: &Value, text: &str) -> Option<Result<String, String>> {
    if !is_command(text) {
        return None;
    }
    Some((|| {
        let servers = servers(config)?;
        configure(&servers);
        let args: Vec<_> = text.split_whitespace().skip(1).collect();
        if args.is_empty() {
            let rows = catalog(&servers);
            return Ok(if rows.is_empty() {
                "未配置 MCP。".into()
            } else {
                rows.iter()
                    .map(|s| {
                        format!(
                            "{}：{}",
                            s["name"].as_str().unwrap(),
                            s["status"].as_str().unwrap()
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            });
        }
        let (name, reconnect) = match crate::slash::parse(text) {
            Some(crate::slash::Command::Mcp(crate::slash::Mcp::Tools(name))) => (name, false),
            Some(crate::slash::Command::Mcp(crate::slash::Mcp::Reconnect(name))) => (name, true),
            _ => return Err("用法：/mcp | /mcp tools 服务名 | /mcp reconnect 服务名".into()),
        };
        let server = servers
            .iter()
            .find(|s| s.name == name)
            .ok_or("未找到 MCP 服务")?;
        if reconnect {
            reset(server);
        }
        let value = operation(server, "list_tools", "", json!({}))?;
        if reconnect {
            return Ok(format!(
                "已重新连接 {}，发现 {} 个工具。",
                server.name,
                value.as_array().map_or(0, Vec::len)
            ));
        }
        let tools = value.as_array().ok_or("MCP 工具列表无效")?;
        let mut text = format!("{}：{} 个工具", server.name, tools.len());
        for tool in tools {
            let name = tool["name"].as_str().unwrap_or("?");
            let description = tool["description"]
                .as_str()
                .unwrap_or("未提供说明")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let description = crate::memory::truncate(description, 180).0;
            text.push_str(&format!(
                "\n\nmcp.{}.{}\n{}",
                server.name, name, description
            ));
        }
        Ok(text)
    })())
}

#[derive(Default)]
pub struct Extensions {
    servers: Vec<Server>,
    tools: Vec<(Server, String, Value)>,
    validators: schema::Validators,
}

impl Extensions {
    pub fn discover(servers: &[Server], notice: impl Fn(String)) -> Self {
        let mut extensions = Self {
            servers: servers.to_vec(),
            ..Self::default()
        };
        for server in servers {
            match perform(server, "list_tools", "", json!({}), true) {
                Ok(tools) => {
                    for tool in tools.as_array().into_iter().flatten() {
                        if let Some(name) = tool["name"].as_str() {
                            let full_name = format!("mcp.{}.{name}", server.name);
                            let spec = json!({"type":"function","function":{
                                "name":full_name,"description":tool["description"].as_str().unwrap_or(name),
                                "parameters":tool["inputSchema"]
                            }});
                            extensions.tools.push((server.clone(), name.into(), spec));
                        }
                    }
                }
                Err(error) => notice(format!("MCP {} 连接失败 ({error})", server.name)),
            }
        }
        extensions.tools.sort_by(|a, b| {
            a.2["function"]["name"]
                .as_str()
                .cmp(&b.2["function"]["name"].as_str())
        });
        extensions
    }
}

impl SessionToolExtension for Extensions {
    fn refresh(&mut self) {
        if self.servers.is_empty() {
            return;
        }
        let fresh = Self::discover(&self.servers, |_| {});
        self.tools = fresh.tools;
        self.validators.retain(
            self.tools
                .iter()
                .map(|(_, _, spec)| spec["function"]["parameters"].clone()),
        );
    }

    fn specs(&self) -> Vec<Value> {
        vec![
            json!({"type":"function","function":{
                "name":"mcp.search",
                "description":"Find configured MCP tools by name or description. Returns server, tool, description and inputSchema. Use mcp.call with the exact server and tool and arguments matching inputSchema. Search results do not add new top-level tools.",
                "parameters":{"type":"object","properties":{"query":{"type":"string","minLength":1},"max_results":{"type":"integer","minimum":1,"maximum":5}},"required":["query"],"additionalProperties":false}
            }}),
            json!({"type":"function","function":{
                "name":"mcp.call",
                "description":"Call a configured MCP tool using its exact server and tool names and arguments matching the inputSchema returned by mcp.search. Search first unless that schema is already known. Failed calls are not automatically replayed.",
                "parameters":{"type":"object","properties":{"server":{"type":"string"},"tool":{"type":"string"},"arguments":{"type":"object"}},"required":["server","tool","arguments"],"additionalProperties":false}
            }}),
        ]
    }

    fn run(&self, call: &ToolCall, context: &ToolContext) -> Option<ToolResult> {
        if call.name == "mcp.search" {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Search {
                query: String,
                max_results: Option<usize>,
            }
            let input: Search = match serde_json::from_value(json!(call.arguments)) {
                Ok(input) => input,
                Err(_) => {
                    return Some(ToolResult::error(
                        "invalid_arguments",
                        "Provide query (string) and optional max_results (integer, 1–5)",
                    ))
                }
            };
            let query = input.query.trim().to_lowercase();
            let limit = input.max_results.unwrap_or(5);
            if query.is_empty() || !(1..=5).contains(&limit) {
                return Some(ToolResult::error(
                    "invalid_arguments",
                    "Provide a nonempty query and max_results between 1 and 5",
                ));
            }
            let mut matches = self
                .tools
                .iter()
                .enumerate()
                .filter_map(|(i, (_, _, s))| {
                    let name = s["function"]["name"].as_str().unwrap_or("").to_lowercase();
                    let description = s["function"]["description"]
                        .as_str()
                        .unwrap_or("")
                        .to_lowercase();
                    let score = query
                        .split_whitespace()
                        .filter(|q| name.contains(q) || description.contains(q))
                        .count();
                    (score > 0).then_some((i, score))
                })
                .collect::<Vec<_>>();
            matches.sort_by(|(a, sa), (b, sb)| {
                sb.cmp(sa).then_with(|| {
                    self.tools[*a].2["function"]["name"]
                        .as_str()
                        .cmp(&self.tools[*b].2["function"]["name"].as_str())
                })
            });
            matches.truncate(limit);
            let tools = matches.into_iter().map(|(i,_)| {
                let (server, tool, spec) = &self.tools[i];
                json!({"server":server.name,"tool":tool,"description":spec["function"]["description"],"inputSchema":spec["function"]["parameters"]})
            }).collect::<Vec<_>>();
            let result = json!({"tools":tools,"note":"Call these tools via mcp.call with server, tool and arguments. The top-level tool set stays unchanged."});
            let (text, projected) = crate::tool_archive::project(&result, "mcp_discovery", context);
            let mut output = ToolResult::ok(text);
            output.truncated = projected;
            return Some(output);
        }
        if !call.name.starts_with("mcp.") {
            return None;
        }
        let (server, name, spec, arguments) = if call.name == "mcp.call" {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Call {
                server: String,
                tool: String,
                arguments: serde_json::Map<String, Value>,
            }
            let input: Call = match serde_json::from_value(json!(call.arguments)) {
                Ok(input) => input,
                Err(_) => {
                    return Some(ToolResult::error(
                        "invalid_arguments",
                        "Provide server, tool and an arguments object",
                    ))
                }
            };
            let Some((server, name, spec)) = self
                .tools
                .iter()
                .find(|(s, t, _)| s.name == input.server && *t == input.tool)
            else {
                return Some(ToolResult::error(
                    "unknown_tool",
                    "未发现此 MCP 服务或工具；请使用 mcp.search 查询可用工具。",
                ));
            };
            (server, name, spec, Value::Object(input.arguments))
        } else {
            return Some(ToolResult::error(
                "unknown_tool",
                "旧 MCP 直接工具名已停用，请使用 mcp.search 和 mcp.call。",
            ));
        };
        if let Err(error) = self
            .validators
            .check(&spec["function"]["parameters"], &arguments)
        {
            return Some(error);
        }
        let result = match operation(server, "call_tool", name, arguments) {
            Ok(result) => result,
            Err(error) => return Some(ToolResult::error("mcp_error", error)),
        };
        let (text, projected) = crate::tool_archive::project_mcp(&result, context);
        let mut output = if result["isError"] == true {
            ToolResult::error("mcp_error", text.clone())
        } else {
            ToolResult::ok(text.clone())
        };
        output.truncated = projected;
        Some(output)
    }
}

#[cfg(test)]
mod discovery_tests {
    use super::*;
    fn extension(count: usize) -> Extensions {
        let server: Server =
            serde_json::from_value(json!({"name":"test","command":"unused"})).unwrap();
        Extensions {tools:(0..count).map(|i|(server.clone(),format!("tool{i}"),json!({"type":"function","function":{"name":format!("mcp.test.tool{i}"),"description":format!("unique_{i}_ operation"),"parameters":{"type":"object"}}}))).collect(),..Default::default()}
    }
    #[test]
    fn search_order_is_stable_and_invalid_calls_are_rejected_before_spawn() {
        let mut e = extension(8);
        let context = ToolContext::new(crate::config::AgentConfig::default(), std::env::temp_dir());
        let search = ToolCall {
            id: "search".into(),
            name: "mcp.search".into(),
            arguments: serde_json::from_value(json!({"query":"operation"})).unwrap(),
        };
        let first = e.run(&search, &context).unwrap().text;
        e.tools.reverse();
        assert_eq!(first, e.run(&search, &context).unwrap().text);
        let spec = &mut e.tools[0].2;
        spec["function"]["parameters"] = json!({"type":"object","required":["text"],"properties":{"text":{"type":"string"}},"additionalProperties":false});
        let name = e.tools[0].1.clone();
        for (arguments, expected) in [
            (
                json!({"server":"missing","tool":name,"arguments":{}}),
                "unknown_tool",
            ),
            (
                json!({"server":"test","tool":"missing","arguments":{}}),
                "unknown_tool",
            ),
            (
                json!({"server":"test","tool":name,"arguments":{}}),
                "invalid_arguments",
            ),
            (
                json!({"server":"test","tool":name,"arguments":42}),
                "invalid_arguments",
            ),
            (
                json!({"server":"test","tool":name,"arguments":{"text":9}}),
                "invalid_arguments",
            ),
            (
                json!({"server":"test","tool":name,"arguments":{"text":"ok"},"unexpected":true}),
                "invalid_arguments",
            ),
        ] {
            let call = ToolCall {
                id: "call".into(),
                name: "mcp.call".into(),
                arguments: serde_json::from_value(arguments).unwrap(),
            };
            // The configured command is intentionally nonexistent. A transport
            // error here would prove invalid input reached the process layer.
            assert_eq!(
                e.run(&call, &context).unwrap().error_type.as_deref(),
                Some(expected)
            );
        }
        let old = ToolCall {
            id: "old".into(),
            name: format!("mcp.test.{name}"),
            arguments: Default::default(),
        };
        assert_eq!(
            e.run(&old, &context).unwrap().error_type.as_deref(),
            Some("unknown_tool")
        );
    }

    #[test]
    fn entry_points_stay_identical_for_empty_small_large_and_searched_catalogs() {
        let baseline = extension(0).specs();
        assert_eq!(baseline.len(), 2);
        for count in [1, 20, 30] {
            let e = extension(count);
            assert_eq!(e.specs(), baseline);
            let context =
                ToolContext::new(crate::config::AgentConfig::default(), std::env::temp_dir());
            for i in 0..count {
                let call = ToolCall {
                    id: "search".into(),
                    name: "mcp.search".into(),
                    arguments: serde_json::from_value(json!({"query":format!("unique_{i}_")}))
                        .unwrap(),
                };
                let result = e.run(&call, &context).unwrap();
                assert!(result.ok);
                let value: Value = serde_json::from_str(&result.text).unwrap();
                assert_eq!(value["tools"][0]["server"], "test");
                assert_eq!(value["tools"][0]["tool"], format!("tool{i}"));
                assert_eq!(e.specs(), baseline);
            }
        }
    }
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    #[test]
    fn reuse_refresh_idle_failure_and_commands() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let initialize = Arc::new(AtomicUsize::new(0));
        let calls = Arc::new(AtomicUsize::new(0));
        let fail = Arc::new(AtomicBool::new(false));
        let thread = {
            let stop = stop.clone();
            let initialize = initialize.clone();
            let calls = calls.clone();
            let fail = fail.clone();
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    let Ok((mut socket, _)) = listener.accept() else {
                        std::thread::sleep(Duration::from_millis(2));
                        continue;
                    };
                    socket
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    let mut reader = BufReader::new(socket.try_clone().unwrap());
                    let mut length = 0;
                    loop {
                        let mut line = String::new();
                        reader.read_line(&mut line).unwrap();
                        if line == "\r\n" {
                            break;
                        }
                        if let Some((key, value)) = line.split_once(':') {
                            if key.eq_ignore_ascii_case("content-length") {
                                length = value.trim().parse().unwrap();
                            }
                        }
                    }
                    let mut body = vec![0; length];
                    reader.read_exact(&mut body).unwrap();
                    let request: Value = serde_json::from_slice(&body).unwrap();
                    let method = request["method"].as_str().unwrap();
                    let result = match method {
                        "initialize" => {
                            initialize.fetch_add(1, Ordering::SeqCst);
                            json!({"protocolVersion":VERSION,"capabilities":{}})
                        }
                        "tools/list" => {
                            json!({"tools":[{"name":"echo","description":"Echo text","inputSchema":{"type":"object"}}]})
                        }
                        "tools/call" => {
                            calls.fetch_add(1, Ordering::SeqCst);
                            if fail.load(Ordering::SeqCst) {
                                continue;
                            }
                            json!({"content":[{"type":"text","text":"done"}]})
                        }
                        _ => json!({}),
                    };
                    if request.get("id").is_none() {
                        let _ = socket.write_all(b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    } else {
                        let body =
                            json!({"jsonrpc":"2.0","id":request["id"],"result":result}).to_string();
                        let response = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body);
                        let _ = socket.write_all(response.as_bytes());
                    }
                }
            })
        };
        let config = json!({"mcpServers":{"fixture":{"url":format!("http://{address}")}}});
        let server = servers(&config).unwrap().remove(0);
        configure(std::slice::from_ref(&server));
        assert_eq!(
            catalog(std::slice::from_ref(&server))[0]["status"],
            "未连接"
        );
        let first = Extensions::discover(std::slice::from_ref(&server), |_| {});
        let second = Extensions::discover(std::slice::from_ref(&server), |_| {});
        assert_eq!(first.specs(), second.specs());
        assert_eq!(initialize.load(Ordering::SeqCst), 1);
        operation(&server, "call_tool", "echo", json!({})).unwrap();
        assert_eq!(initialize.load(Ordering::SeqCst), 1);
        // Simulate the reaper's idle deadline without a two-minute test sleep.
        {
            let slot = peer(&server);
            let mut state = slot.lock().unwrap();
            state.used = Some(Instant::now() - IDLE);
            release_idle(&mut state);
        }
        assert_eq!(
            catalog(std::slice::from_ref(&server))[0]["status"],
            "未连接"
        );
        operation(&server, "call_tool", "echo", json!({})).unwrap();
        assert_eq!(initialize.load(Ordering::SeqCst), 2);
        fail.store(true, Ordering::SeqCst);
        let before = calls.load(Ordering::SeqCst);
        assert!(operation(&server, "call_tool", "echo", json!({})).is_err());
        assert_eq!(calls.load(Ordering::SeqCst), before + 1); // Never replay a call.
        assert_eq!(
            catalog(std::slice::from_ref(&server))[0]["status"],
            "连接失败"
        );
        fail.store(false, Ordering::SeqCst);
        assert!(command(&config, "/mcp reconnect fixture").unwrap().is_ok());
        assert!(command(&config, "/mcp tools fixture")
            .unwrap()
            .unwrap()
            .contains("echo"));
        assert!(command(&config, " /mcp ")
            .unwrap()
            .unwrap()
            .contains("已连接"));
        assert!(command(&config, "/mcp fixture list_tools")
            .unwrap()
            .is_err());
        assert!(command(&config, "/mcp tools missing").unwrap().is_err());
        assert!(command(&config, "/mcpx").is_none());
        let mut extension = Extensions::discover(std::slice::from_ref(&server), |_| {});
        peer(&server).lock().unwrap().tools = Some(json!([]));
        extension.refresh();
        assert!(extension.tools.is_empty());
        assert_eq!(extension.specs(), Extensions::default().specs());
        let slot = peer(&server);
        {
            let mut state = slot.lock().unwrap();
            state.tools = None;
            state.error = Some("retry later".into());
            state.retry_at = Some(Instant::now() + Duration::from_secs(60));
        }
        let before = initialize.load(Ordering::SeqCst);
        assert!(perform(&server, "list_tools", "", json!({}), true).is_err());
        assert_eq!(initialize.load(Ordering::SeqCst), before);
        let scratch = crate::config_io::Scratch::new(&std::env::temp_dir()).unwrap();
        let config_path = scratch.0.join("services.json");
        std::fs::write(&config_path, config.to_string()).unwrap();
        let mut agent_config = crate::config::AgentConfig::default();
        agent_config.mcp_config_path = config_path;
        let context = ToolContext::new(agent_config, scratch.0.clone());
        let before_calls = calls.load(Ordering::SeqCst);
        let before_initializes = initialize.load(Ordering::SeqCst);
        let args = BTreeMap::from([
            ("section".into(), "mcp".into()),
            ("server".into(), "fixture".into()),
        ]);
        let result = crate::config_tools::run("config.check", &args, &context);
        assert!(result.ok, "{}", result.text);
        assert!(result.text.contains("echo"));
        assert_eq!(calls.load(Ordering::SeqCst), before_calls);
        assert_eq!(initialize.load(Ordering::SeqCst), before_initializes + 1);
        configure(&[]);
        assert!(pool().lock().unwrap().is_empty());
        stop.store(true, Ordering::SeqCst);
        thread.join().unwrap();
    }
}

#[cfg(test)]
mod configuration_tests {
    use super::*;
    #[test]
    fn only_named_mcp_servers_document_is_accepted() {
        let valid = json!({"mcpServers":{"weather":{"type":"http","url":"https://example.com/mcp","headers":{"Authorization":"Bearer example"}},"local":{"type":"stdio","command":"server","args":[],"env":{}}}});
        let entries = servers(&valid).unwrap();
        assert_eq!(entries[0].name, "local");
        for invalid in [
            json!([]),
            json!({}),
            json!({"mcpServers":[]}),
            json!({"mcpServers":{"x":{"name":"x","url":"https://example.com"}}}),
            json!({"mcpServers":{"x":{"url":"https://example.com","token":"secret"}}}),
            json!({"mcpServers":{"x":{"url":"https://example.com","type":"sse"}}}),
            json!({"mcpServers":{"x":{"url":"https://example.com","command":"server"}}}),
            json!({"mcpServers":{"x":{"command":"server","headers":{"Authorization":"secret"}}}}),
            json!({"mcpServers":{"x":{"url":"https://example.com","headers":{"X-Test":"secret\r\nmalformed"}}}}),
            json!({"mcpServers":{"x":{"url":"https://example.com","headers":{"MCP-Session-Id":"spoof"}}}}),
            json!({"mcpServers":{"x":{"url":"https://example.com","headers":{"X-Test":"a","x-test":"b"}}}}),
            json!({"mcpServers":{"x":{"url":"https://example.com","unknown":true}}}),
        ] {
            let error = servers(&invalid).err().expect("must reject invalid config");
            assert!(!error.contains("secret"));
        }
    }
}
