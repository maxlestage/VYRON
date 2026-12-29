//! The server of VYRON, for a team that wants its own.
//!
//! It is a second program: the window never holds it, and works without it. It
//! keeps who is there ([`store`]), answers under `/v1` ([`http`]), and tells
//! what happens as it does ([`live`]), and shows it in a browser under
//! `/console`. What both say to each other is in
//! `vyron-collaboration`.
//!
//! It answers this computer alone unless its owner writes otherwise in
//! `server.toml` ([`settings`]).

mod console;
mod files;
pub mod http;
mod jobs;
pub mod live;
mod notices;
pub mod settings;
pub mod store;
pub mod tls;

use http::Server;
use settings::Settings;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use store::Store;
use tokio::net::TcpListener;

/// The file of what is kept, in the folder of the server.
pub fn kept(folder: &Path) -> PathBuf {
    folder.join("server.db")
}

/// How often what is over is forgotten.
const CLEANS: Duration = Duration::from_secs(3600);

/// Serves the folder until `stop` ends, then lets the answers under way end.
/// `told` is given the address it answers at.
pub async fn serve(
    folder: &Path,
    settings: &Settings,
    told: impl FnOnce(SocketAddr),
    stop: impl Future<Output = ()> + Send + 'static,
) -> Result<(), String> {
    let store = Arc::new(Store::open(&kept(folder))?);
    let at = settings.listen;
    let listener = TcpListener::bind(at).await;
    let listener = listener.map_err(|e| format!("{at}: {e}"))?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    let certificate = settings.certificate(folder)?;
    let cleaned = Arc::clone(&store);
    let cleaning = tokio::spawn(async move {
        let mut every = tokio::time::interval(CLEANS);
        loop {
            every.tick().await;
            let store = Arc::clone(&cleaned);
            // What is wrong is in the log already.
            let _ = tokio::task::spawn_blocking(move || store.clean()).await;
        }
    });
    let app = Server::new(store, settings)
        .router()
        .into_make_service_with_connect_info::<http::From>();
    told(address);
    let done = match certificate {
        Some(certificate) => {
            let listener = tls::Listener::new(listener, certificate);
            let served = axum::serve(listener, app);
            served.with_graceful_shutdown(stop).await
        }
        None => {
            let served = axum::serve(listener, app);
            served.with_graceful_shutdown(stop).await
        }
    };
    cleaning.abort();
    done.map_err(|e| e.to_string())
}
