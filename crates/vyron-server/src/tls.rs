//! Answering in HTTPS, with the certificate of the owner.

use rustls::ServerConfig;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

/// How long someone has to agree on a secret.
const WITHIN: Duration = Duration::from_secs(10);
/// How many may be agreeing, or waiting to be answered, at once.
const WAITING: usize = 256;

/// Those who came, and agreed on a secret.
pub struct Listener {
    came: mpsc::Receiver<(TlsStream<TcpStream>, SocketAddr)>,
    address: io::Result<SocketAddr>,
}

impl Listener {
    /// Takes those who come here. Each agrees on its own: one that says
    /// nothing keeps nobody waiting.
    pub fn new(listener: TcpListener, config: Arc<ServerConfig>) -> Listener {
        let address = listener.local_addr();
        let acceptor = TlsAcceptor::from(config);
        let (ready, came) = mpsc::channel(WAITING);
        let seats = Arc::new(tokio::sync::Semaphore::new(WAITING));
        tokio::spawn(async move {
            loop {
                let Ok(seat) = Arc::clone(&seats).acquire_owned().await else {
                    return;
                };
                let (stream, from) = match listener.accept().await {
                    Ok(one) => one,
                    Err(e) => {
                        // Too many files open, most often: it passes.
                        tracing::warn!("nobody can come in: {e}");
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        continue;
                    }
                };
                let (acceptor, ready) = (acceptor.clone(), ready.clone());
                if ready.is_closed() {
                    return;
                }
                tokio::spawn(async move {
                    let _seat = seat;
                    let agreed = tokio::time::timeout(WITHIN, acceptor.accept(stream)).await;
                    if let Ok(Ok(stream)) = agreed {
                        // Nobody waits for them when the server stops.
                        let _ = ready.send((stream, from)).await;
                    }
                });
            }
        });
        Listener { came, address }
    }
}

impl axum::serve::Listener for Listener {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.came.recv().await {
            Some(one) => one,
            // The task above lasts as long as the server.
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        match &self.address {
            Ok(address) => Ok(*address),
            Err(e) => Err(io::Error::new(e.kind(), e.to_string())),
        }
    }
}

impl axum::extract::connect_info::Connected<axum::serve::IncomingStream<'_, Listener>>
    for super::http::From
{
    fn connect_info(stream: axum::serve::IncomingStream<'_, Listener>) -> Self {
        super::http::From(*stream.remote_addr())
    }
}

impl axum::extract::connect_info::Connected<axum::serve::IncomingStream<'_, TcpListener>>
    for super::http::From
{
    fn connect_info(stream: axum::serve::IncomingStream<'_, TcpListener>) -> Self {
        super::http::From(*stream.remote_addr())
    }
}
