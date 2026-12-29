//! Private, bounded context line followed by raw stdio on Unix or
//! length-prefixed input on Windows, where a pipe has no half-close.
#[cfg(any(windows, test))]
mod frames;
use super::{Config, Error, Host, Result, ToolDetail, valid_name};
use crate::{MAX_GATEWAY_MESSAGE, ServerInfo, line, server::serve_with_limit};
use sheprd_client::private_endpoint::{self, Connection, Listener};
use std::{
    collections::BTreeMap,
    io::{self, BufReader, Write},
    path::PathBuf,
    sync::Arc,
    thread,
    time::Duration,
};

fn address(config: &Config) -> Result<PathBuf> {
    #[cfg(unix)]
    {
        Ok(config.directory.join("mcp-runtime/gateway.sock"))
    }
    #[cfg(windows)]
    {
        // Named before other apps had gateways of their own.
        let app = if config.owner == &crate::client::SHEPRD {
            "sheprd-mcp"
        } else {
            config.owner.gateway
        };
        Ok(PathBuf::from(format!(
            r"\\.\pipe\{app}-{}",
            private_endpoint::user_sid()?
        )))
    }
}
fn info(config: &Config) -> ServerInfo {
    ServerInfo {
        name: config.owner.gateway.into(),
        title: Some(format!("{} MCP gateway", config.owner.name)),
        version: env!("CARGO_PKG_VERSION").into(),
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Context {
    Chat(String, PathBuf),
    #[cfg(any(windows, test))]
    FramedChat(String, PathBuf),
    Probe(String, String),
    /// Like `Probe`, answered with the tools rather than their number.
    Inspect(String, String),
    /// The tools of every connected server.
    Tools,
    Reconnect(String, String),
    Connections,
    Review(super::review::Decision),
}
/// A snapshot of initialized local sessions and recent successful peer
/// connections. No arguments, access grants or tool results cross this API.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Connections {
    #[serde(default)]
    pub management: bool,
    #[serde(default)]
    pub inventory: Vec<Inventory>,
    pub local: BTreeMap<String, usize>,
    pub peers: BTreeMap<String, Vec<String>>,
}
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Inventory {
    pub revision: String,
    pub folder: Option<String>,
    pub agent: String,
    pub tools: Vec<String>,
    pub partial: bool,
}
/// What a connection test found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    pub count: usize,
    /// Empty if the running gateway is too old to describe them.
    pub tools: Vec<ToolDetail>,
}
pub fn connections(config: &Config) -> Result<Connections> {
    request(config, Context::Connections)
}
/// The tools of every server the running gateway is connected to.
pub fn tools(config: &Config) -> Result<BTreeMap<uuid::Uuid, Vec<ToolDetail>>> {
    request(config, Context::Tools)
}
pub(super) fn review(
    config: &Config,
    decision: super::review::Decision,
) -> Result<Option<super::review::Review>> {
    request(config, Context::Review(decision))
}
fn request<T: serde::de::DeserializeOwned>(config: &Config, context: Context) -> Result<T> {
    let timeout = if matches!(
        context,
        Context::Reconnect(..) | Context::Inspect(..) | Context::Probe(..)
    ) {
        75
    } else {
        2
    };
    let limit = if matches!(context, Context::Inspect(..) | Context::Tools) {
        MAX_GATEWAY_MESSAGE
    } else {
        crate::MAX_MESSAGE
    };
    let connection = Connection::connect(&address(config)?, Duration::from_secs(1))?;
    let (mut reader, mut writer, _closer) = connection.split()?;
    reader.set_timeout(Some(Duration::from_secs(timeout)))?;
    serde_json::to_writer(&mut writer, &context)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    let mut bytes = Vec::new();
    if line::read(&mut BufReader::new(reader), &mut bytes, limit)? != line::Line::Read {
        return Err(Error::Remote);
    }
    Ok(serde_json::from_slice(&bytes)?)
}
pub fn reconnect(config: &Config, name: String, revision: String) -> Result<usize> {
    request::<Option<usize>>(config, Context::Reconnect(name, revision))?.ok_or(Error::Remote)
}
/// Whether no gateway can be running there: none listens, or the folder's path
/// is longer than a socket's may be, so none ever could.
fn nothing_there(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused | io::ErrorKind::InvalidInput
    )
}
/// Test the saved endpoint in the running gateway, with its own credentials.
pub fn probe(config: &Config, r: &super::Record) -> Result<Probe> {
    let key = r.key()?;
    let name = &r.server.name;
    let found = |tools: Vec<ToolDetail>| Probe {
        count: tools.len(),
        tools,
    };
    match request::<Option<_>>(config, Context::Inspect(name.clone(), key.clone())) {
        Ok(tools) => tools.map(found).ok_or(Error::Remote),
        Err(Error::Io(e)) if nothing_there(&e) => {
            Host::new(config.clone()).probe(name, &key).map(found)
        }
        // A gateway from before `Inspect` hangs up without an answer.
        Err(Error::Remote) => count_only(config, name, key),
        Err(Error::Io(e))
            if matches!(
                e.kind(),
                io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset
            ) =>
        {
            count_only(config, name, key)
        }
        Err(e) => Err(e),
    }
}
fn count_only(config: &Config, name: &str, key: String) -> Result<Probe> {
    let count: Option<usize> = request(config, Context::Probe(name.to_owned(), key))?;
    Ok(Probe {
        count: count.ok_or(Error::Remote)?,
        tools: Vec::new(),
    })
}
/// Serves `agent` on stdio, through the running gateway of Sheprd's list.
pub fn forward(agent: String) -> Result<()> {
    forward_to(Config::local()?, agent)
}
/// The same, for the list in `config`.
pub fn forward_to(config: Config, agent: String) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let input = BufReader::new(io::stdin());
    let connection = match Connection::connect(&address(&config)?, Duration::from_secs(2)) {
        Ok(c) => c,
        Err(e) if nothing_there(&e) => {
            return Ok(serve_with_limit(
                info(&config),
                input,
                io::stdout(),
                Host::new(config).handler(agent, cwd),
                MAX_GATEWAY_MESSAGE,
            )?);
        }
        Err(e) => return Err(e.into()),
    };
    let (mut reader, mut writer, closer) = connection.split()?;
    #[cfg(unix)]
    let context = Context::Chat(agent, cwd);
    #[cfg(windows)]
    let context = Context::FramedChat(agent, cwd);
    let header = serde_json::to_vec(&context)?;
    if header.len() > 8192 {
        return Err(Error::Limit);
    }
    writer.write_all(&header)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    thread::Builder::new()
        .name("mcp-forward".into())
        .spawn(move || {
            #[cfg(unix)]
            {
                let _ = io::copy(&mut io::stdin(), &mut writer);
                closer.finish_writing();
            }
            #[cfg(windows)]
            if frames::send(io::stdin(), writer).is_err() {
                closer.close();
            }
        })?;
    io::copy(&mut reader, &mut io::stdout())?;
    Ok(())
}
fn session(host: Host, c: Connection) -> Result<()> {
    let (mut reader, mut writer, _closer) = c.split()?;
    reader.set_timeout(Some(Duration::from_secs(5)))?;
    let mut input = BufReader::new(reader);
    let mut bytes = Vec::new();
    if line::read(&mut input, &mut bytes, 8192)? != line::Line::Read {
        return Err(Error::Invalid);
    }
    let (agent, cwd, _framed) = match serde_json::from_slice(&bytes)? {
        Context::Chat(agent, cwd) => (agent, cwd, false),
        #[cfg(any(windows, test))]
        Context::FramedChat(agent, cwd) => (agent, cwd, true),
        Context::Review(decision) => {
            let response = super::review::decide(decision)?;
            serde_json::to_writer(&mut writer, &response)?;
            writer.write_all(b"\n")?;
            writer.flush()?;
            return Ok(());
        }
        Context::Connections => {
            serde_json::to_writer(&mut writer, &host.recent()?)?;
            writer.write_all(b"\n")?;
            writer.flush()?;
            return Ok(());
        }
        Context::Reconnect(name, revision) => {
            let count = host.reconnect(&name, &revision).ok();
            serde_json::to_writer(&mut writer, &count)?;
            writer.write_all(b"\n")?;
            writer.flush()?;
            return Ok(());
        }
        Context::Inspect(name, key) => {
            let tools = host.probe(&name, &key).ok();
            serde_json::to_writer(&mut writer, &tools)?;
            writer.write_all(b"\n")?;
            writer.flush()?;
            return Ok(());
        }
        Context::Tools => {
            serde_json::to_writer(&mut writer, &host.tools()?)?;
            writer.write_all(b"\n")?;
            writer.flush()?;
            return Ok(());
        }
        Context::Probe(name, key) => {
            let count = host.probe(&name, &key).ok().map(|tools| tools.len());
            serde_json::to_writer(&mut writer, &count)?;
            writer.write_all(b"\n")?;
            writer.flush()?;
            return Ok(());
        }
    };
    if !valid_name(&agent) || !cwd.is_absolute() {
        return Err(Error::Invalid);
    }
    input.get_mut().set_timeout(None)?;
    let server = info(&host.config);
    let handler = host.handler(agent, cwd);
    #[cfg(any(windows, test))]
    if _framed {
        return Ok(serve_with_limit(
            server,
            BufReader::new(frames::Input::new(input)),
            writer,
            handler,
            MAX_GATEWAY_MESSAGE,
        )?);
    }
    serve_with_limit(server, input, writer, handler, MAX_GATEWAY_MESSAGE)?;
    Ok(())
}
/// Start in the daemon's background. Lock ownership protects stale socket cleanup.
pub fn listen(config: Config) -> Result<()> {
    let path = address(&config)?;
    sheprd_client::config_migration::create_config_dir(&config.directory)?;
    let lock = sheprd_client::settings_files::open_lock(&config.directory.join("mcp-host.lock"))?;
    lock.try_lock().map_err(io::Error::from)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        if let Ok(meta) = std::fs::symlink_metadata(&path) {
            if !meta.file_type().is_socket() {
                return Err(Error::Invalid);
            }
            private_endpoint::release(&path);
        }
    }
    let listener = Listener::bind(&path)?;
    let host = Host::new(config);
    let cleaner = host.clone();
    let alive = Arc::new(());
    let running = Arc::downgrade(&alive);
    thread::Builder::new()
        .name("mcp-cleanup".into())
        .spawn(move || {
            while running.upgrade().is_some() {
                thread::sleep(Duration::from_secs(10));
                cleaner.prune();
            }
        })?;
    thread::Builder::new()
        .name("mcp-host".into())
        .spawn(move || {
            let _alive = alive;
            let _lock = lock;
            let active = Arc::new(());
            while let Ok(c) = listener.accept() {
                if Arc::strong_count(&active) > 64 {
                    continue;
                }
                let permit = active.clone();
                let host = host.clone();
                let _ = thread::Builder::new()
                    .name("mcp-client".into())
                    .spawn(move || {
                        let _permit = permit;
                        let _ = session(host, c);
                    });
            }
            private_endpoint::release(&path);
        })?;
    Ok(())
}

#[cfg(all(test, unix))]
#[test]
#[allow(clippy::unwrap_used)]
fn private_chat_receives_changes_and_drains_the_last_request() {
    use serde_json::{Value, json};
    use std::io::BufRead;
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let config = Config::at(dir.path().to_owned());
    let addr = address(&config).unwrap();
    let listener = Listener::bind(&addr).unwrap();
    assert_eq!(
        std::fs::metadata(&addr).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let host = Host::new(config.clone());
    let worker = thread::spawn(move || session(host, listener.accept().unwrap()).unwrap());
    let (mut rx, mut tx, closer) = Connection::connect(&addr, Duration::from_secs(1))
        .unwrap()
        .split()
        .unwrap();
    rx.set_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut lines = BufReader::new(rx).lines();
    let mut receive = || serde_json::from_str::<Value>(&lines.next().unwrap().unwrap()).unwrap();
    serde_json::to_writer(&mut tx, &Context::Chat("codex".into(), dir.path().into())).unwrap();
    writeln!(tx).unwrap();
    writeln!(tx,"{}",json!({"jsonrpc":"2.0","method":"initialize","id":1,"params":{"protocolVersion":"2025-06-18"}})).unwrap();
    assert_eq!(receive()["result"]["serverInfo"]["name"], "sheprd-gateway");
    config
        .edit(|s| {
            s.sync = true;
            Ok(())
        })
        .unwrap();
    assert_eq!(receive()["method"], "notifications/tools/list_changed");
    writeln!(
        tx,
        "{}",
        json!({"jsonrpc":"2.0","method":"tools/list","id":2})
    )
    .unwrap();
    closer.finish_writing();
    assert_eq!(receive()["result"]["tools"], json!([]));
    worker.join().unwrap();
}

#[cfg(test)]
#[test]
#[allow(clippy::unwrap_used)]
fn framed_stdin_eof_drains_responses_while_the_pipe_is_still_open() {
    use serde_json::{Value, json};
    use std::io::BufRead;
    let dir = tempfile::tempdir().unwrap();
    let config = Config::at(dir.path().to_owned());
    #[cfg(unix)]
    let addr = address(&config).unwrap();
    #[cfg(windows)]
    let addr = PathBuf::from(format!(
        r"\\.\pipe\sheprd-mcp-test-{}",
        uuid::Uuid::new_v4()
    ));
    let listener = Listener::bind(&addr).unwrap();
    let worker =
        thread::spawn(move || session(Host::new(config), listener.accept().unwrap()).unwrap());
    let (mut rx, mut tx, _closer) = Connection::connect(&addr, Duration::from_secs(3))
        .unwrap()
        .split()
        .unwrap();
    rx.set_timeout(Some(Duration::from_secs(5))).unwrap();
    serde_json::to_writer(
        &mut tx,
        &Context::FramedChat("codex".into(), dir.path().into()),
    )
    .unwrap();
    writeln!(tx).unwrap();
    let requests = concat!(
        r#"{"jsonrpc":"2.0","method":"initialize","id":1,"params":{"protocolVersion":"2025-06-18"}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"tools/list","id":2}"#
    );
    frames::send(requests.as_bytes(), &mut tx).unwrap();
    let mut lines = BufReader::new(rx).lines();
    let mut receive = || serde_json::from_str::<Value>(&lines.next().unwrap().unwrap()).unwrap();
    assert_eq!(receive()["id"], 1);
    let last = receive();
    assert_eq!(last["id"], 2);
    assert_eq!(last["result"]["tools"], json!([]));
    assert!(lines.next().is_none());
    worker.join().unwrap();
}
