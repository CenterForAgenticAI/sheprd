//! Local warm-QUIC broker for `relay-connect`.
//!
//! `sheprd-remote-control relay-broker --state-dir DIR` listens on an
//! owner-only Unix socket in `DIR/desktop/relay-broker.sock` and keeps a
//! [`Pool`] of warm QUIC connections to relays. When `relay-connect` runs, it
//! connects to the broker synchronously (without starting a Tokio runtime or
//! doing a cold QUIC/TLS handshake) and hands off the target host name. If no
//! broker is listening, `relay-connect` falls back to its direct path.
//!
//! The broker exits cleanly as soon as its standard input closes (tied to the
//! parent app's lifetime).

#[cfg(unix)]
mod unix {
    use super::super::{Error, Result, chain, connect, files};
    use sheprd_client::relay_host::{CONNECT_TIMEOUT, directory, host_id};
    use std::{
        fs,
        io::{self, BufRead as _, BufReader, Read as _, Write as _},
        net::Shutdown,
        os::unix::{
            fs::{MetadataExt as _, PermissionsExt as _},
            net::UnixStream as StdUnixStream,
        },
        path::{Path, PathBuf},
        process::ExitCode,
        sync::Arc,
        thread,
        time::Duration,
    };
    use tokio::{
        io::{
            AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _,
            BufReader as AsyncBufReader,
        },
        net::{UnixListener, UnixStream},
        sync::watch,
    };

    const SOCKET_NAME: &str = "relay-broker.sock";
    const MAX_LINE: usize = 512;
    const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
    const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(20);

    /// Where the broker listens inside `state_dir`.
    pub(crate) fn socket_path(state_dir: &Path) -> PathBuf {
        directory(state_dir).join(SOCKET_NAME)
    }

    /// Serves warm relay tunnels on [`socket_path`] until standard input
    /// closes. Returns `Ok(())` immediately if another live broker already
    /// owns the socket.
    pub(crate) async fn serve(state_dir: &Path) -> Result<()> {
        let (stop, stopped) = watch::channel(false);
        let stdin_stop = stop.clone();
        tokio::spawn(async move {
            let mut buf = [0u8; 64];
            let mut stdin = tokio::io::stdin();
            loop {
                match stdin.read(&mut buf).await {
                    Ok(0) | Err(_) => {
                        let _ = stdin_stop.send(true);
                        return;
                    }
                    Ok(_) => {}
                }
            }
        });
        serve_until(state_dir, connect::Pool::default(), stopped).await
    }

    /// [`serve`] driven by an explicit `stopped` signal and `pool`, for tests.
    pub(crate) async fn serve_until(
        state_dir: &Path,
        pool: connect::Pool,
        mut stopped: watch::Receiver<bool>,
    ) -> Result<()> {
        let dir = directory(state_dir);
        files::create_private_dir(&dir)?;
        let path = socket_path(state_dir);
        if path.exists() {
            if StdUnixStream::connect(&path).is_ok() {
                return Ok(());
            }
            let _ = fs::remove_file(&path);
        }
        let listener = UnixListener::bind(&path).map_err(|source| Error::File {
            operation: "bind",
            path: path.clone(),
            source,
        })?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).map_err(|source| {
            Error::File {
                operation: "chmod",
                path: path.clone(),
                source,
            }
        })?;
        let owner_uid = fs::metadata(&path)
            .map_err(|source| Error::File {
                operation: "stat",
                path: path.clone(),
                source,
            })?
            .uid();
        let state_dir: Arc<PathBuf> = Arc::new(state_dir.to_owned());
        loop {
            tokio::select! {
                _ = stopped.wait_for(|done| *done) => break,
                accepted = listener.accept() => {
                    let Ok((stream, _)) = accepted else { continue };
                    let Ok(cred) = stream.peer_cred() else { continue };
                    if cred.uid() != owner_uid {
                        continue;
                    }
                    let state_dir = Arc::clone(&state_dir);
                    let pool = pool.clone();
                    tokio::spawn(async move {
                        let _ = handle(stream, &state_dir, &pool).await;
                    });
                }
            }
        }
        let _ = fs::remove_file(&path);
        Ok(())
    }

    async fn handle(stream: UnixStream, state_dir: &Path, pool: &connect::Pool) -> io::Result<()> {
        let (reader, mut writer) = stream.into_split();
        let mut reader = AsyncBufReader::new(reader);
        let mut line = String::new();
        let read = tokio::time::timeout(REQUEST_TIMEOUT, async {
            (&mut reader)
                .take(MAX_LINE as u64 + 1)
                .read_line(&mut line)
                .await
        })
        .await;
        match read {
            Ok(Ok(0)) | Err(_) => return Ok(()),
            Ok(Err(error)) => return Err(error),
            Ok(Ok(_)) if line.len() > MAX_LINE => {
                writer.write_all(b"ERR host line too long\n").await?;
                writer.flush().await?;
                return Ok(());
            }
            Ok(Ok(_)) => {}
        }
        let host = line.trim();
        if host_id(host).is_none() {
            writer.write_all(b"ERR invalid relay host\n").await?;
            writer.flush().await?;
            return Ok(());
        }
        match connect::open_pooled(state_dir, host, pool).await {
            Ok((_connection, tunnel)) => {
                writer.write_all(b"OK\n").await?;
                writer.flush().await?;
                let _ = connect::splice_stream(reader, writer, tunnel).await;
            }
            Err(error) => {
                if let Some(ban) = error.ban() {
                    let ban_line = format!("BAN {}\n", ban.encode());
                    let _ = writer.write_all(ban_line.as_bytes()).await;
                }
                let err_line = format!("ERR {}\n", chain(&error));
                let _ = writer.write_all(err_line.as_bytes()).await;
                let _ = writer.flush().await;
            }
        }
        Ok(())
    }

    /// Connects through a running local broker on [`socket_path`] without
    /// booting a Tokio runtime. Returns `None` when no broker is listening or
    /// the broker closes before answering, so the caller can fall back to
    /// connecting directly.
    pub(crate) fn try_connect(state_dir: &Path, host: &str) -> Option<ExitCode> {
        let path = socket_path(state_dir);
        let stream = StdUnixStream::connect(&path).ok()?;
        let _ = stream.set_read_timeout(Some(CONNECT_TIMEOUT.max(HANDSHAKE_TIMEOUT)));
        let _ = stream.set_write_timeout(Some(REQUEST_TIMEOUT));
        let mut writer = stream.try_clone().ok()?;
        let mut request = String::with_capacity(host.len() + 1);
        request.push_str(host);
        request.push('\n');
        writer.write_all(request.as_bytes()).ok()?;
        writer.flush().ok()?;
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        loop {
            line.clear();
            let read = (&mut reader)
                .take(MAX_LINE as u64 + 1)
                .read_line(&mut line)
                .ok()?;
            if read == 0 || line.len() > MAX_LINE {
                return None;
            }
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if trimmed == "OK" {
                break;
            }
            if let Some(ban) = trimmed.strip_prefix("BAN ") {
                eprintln!("{} {ban}", sheprd_relay::ban::LINE_PREFIX);
                continue;
            }
            if let Some(message) = trimmed.strip_prefix("ERR ") {
                eprintln!("relay-connect: {message}");
                return Some(ExitCode::FAILURE);
            }
            return None;
        }
        let _ = reader.get_ref().set_read_timeout(None);
        let _ = writer.set_write_timeout(None);
        splice_io(io::stdin(), io::stdout(), reader, writer);
        Some(ExitCode::SUCCESS)
    }

    pub(crate) fn splice_io<R, W>(
        mut input: R,
        mut output: W,
        mut from_broker: BufReader<StdUnixStream>,
        mut to_broker: StdUnixStream,
    ) where
        R: io::Read + Send + 'static,
        W: io::Write,
    {
        // Detached intentionally: when the broker/relay closes the download
        // side first, the upload thread can remain blocked reading `ssh`'s
        // stdin. Returning immediately lets `relay-connect` exit and close its
        // stdout pipe so `ssh` observes EOF and reconnects instead of hanging.
        let _upload = thread::spawn(move || {
            let _ = io::copy(&mut input, &mut to_broker);
            let _ = to_broker.shutdown(Shutdown::Write);
        });
        // Flush every chunk: `std::io::stdout()` is line-buffered, so
        // `io::copy` without flushing deadlocks SSH handshakes when a small
        // encrypted frame without `\n` stays in `LineWriter`'s buffer.
        let mut buf = [0u8; 16 * 1024];
        loop {
            match from_broker.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if output.write_all(&buf[..n]).is_err() || output.flush().is_err() {
                        break;
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        let _ = output.flush();
        let _ = from_broker.get_ref().shutdown(Shutdown::Both);
    }
}

#[cfg(unix)]
pub(crate) use unix::{serve, try_connect};
#[cfg(all(test, unix))]
pub(crate) use unix::{serve_until, socket_path, splice_io};

#[cfg(not(unix))]
pub(crate) async fn serve(_state_dir: &std::path::Path) -> super::Result<()> {
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn try_connect(
    _state_dir: &std::path::Path,
    _host: &str,
) -> Option<std::process::ExitCode> {
    None
}
