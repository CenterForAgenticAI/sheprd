//! Both Ollama requests must use the socket whose peer we checked. If the
//! server closes after /show, never reconnect to send the images.
use std::{
    io::{self, Read, Write},
    net::TcpStream,
    sync::Mutex,
    time::Duration,
};
use ureq::{
    Agent, Error,
    unversioned::{
        resolver::DefaultResolver,
        transport::{Buffers, ConnectionDetails, Connector, LazyBuffers, NextTimeout, Transport},
    },
};

pub(super) fn agent(stream: TcpStream) -> Agent {
    let config = Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(45)))
        .build();
    Agent::with_parts(
        config,
        Once(Mutex::new(Some(stream))),
        DefaultResolver::default(),
    )
}

#[derive(Debug)]
struct Once(Mutex<Option<TcpStream>>);

impl Connector for Once {
    type Out = Connection;

    fn connect(
        &self,
        details: &ConnectionDetails<'_>,
        _: Option<()>,
    ) -> Result<Option<Connection>, Error> {
        let stream = self
            .0
            .lock()
            .map_err(|_| io::Error::from(io::ErrorKind::NotConnected))?
            .take()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))?;
        let buffers = LazyBuffers::new(
            details.config.input_buffer_size(),
            details.config.output_buffer_size(),
        );
        Ok(Some(Connection { stream, buffers }))
    }
}

struct Connection {
    stream: TcpStream,
    buffers: LazyBuffers,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ollama connection")
    }
}

impl Transport for Connection {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), Error> {
        self.stream
            .set_write_timeout(timeout.for_write().not_zero().map(|t| *t))?;
        self.stream.write_all(&self.buffers.output()[..amount])?;
        Ok(())
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, Error> {
        self.stream
            .set_read_timeout(timeout.for_read().not_zero().map(|t| *t))?;
        let n = self.stream.read(self.buffers.input_append_buf())?;
        self.buffers.input_appended(n);
        Ok(n != 0)
    }

    fn is_open(&mut self) -> bool {
        if self.stream.set_nonblocking(true).is_err() {
            return false;
        }
        let idle =
            matches!(self.stream.peek(&mut [0]), Err(e) if e.kind() == io::ErrorKind::WouldBlock);
        self.stream.set_nonblocking(false).is_ok() && idle
    }
}
