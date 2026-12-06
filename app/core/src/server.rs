//! Starts the HTTP listeners.
//!
//! * Bound to a loopback address (the default): one listener, this computer only.
//! * Bound to anything else: a LAN listener on that address, plus a separate loopback listener
//!   on a free port for the desktop window. Only the loopback listener may change server
//!   settings, so a device on the network can never re-bind the app.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::api;
use crate::error::Result;
use crate::state::{AppState, Listener, ListenerKind, RuntimeInfo};

pub struct RunningServer {
    pub local_addr: SocketAddr,
    pub lan_addr: Option<SocketAddr>,
    shutdown: watch::Sender<bool>,
    tasks: Vec<JoinHandle<()>>,
}

impl RunningServer {
    /// The address the desktop window opens.
    pub fn local_url(&self) -> String {
        format!("http://{}", self.local_addr)
    }

    pub async fn shutdown(self) {
        let _ = self.shutdown.send(true);
        for task in self.tasks {
            let _ = task.await;
        }
    }
}

fn loopback_for(ip: IpAddr) -> SocketAddr {
    match ip {
        IpAddr::V6(_) => SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, 0)),
        IpAddr::V4(_) => SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, 0)),
    }
}

fn friendly_bind_error(addr: SocketAddr, e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::AddrInUse => format!(
            "Port {} is already in use on {}. Another program is using it.",
            addr.port(),
            addr.ip()
        ),
        std::io::ErrorKind::AddrNotAvailable => format!(
            "This computer does not have the address {}. Check the address in the server settings.",
            addr.ip()
        ),
        std::io::ErrorKind::PermissionDenied => {
            format!("Windows did not allow the app to listen on {addr}. Try a port above 1024.")
        }
        _ => format!("The app could not listen on {addr}: {e}"),
    }
}

fn spawn_listener(
    state: Arc<AppState>,
    listener: TcpListener,
    kind: ListenerKind,
    mut stop: watch::Receiver<bool>,
) -> std::io::Result<JoinHandle<()>> {
    let port = listener.local_addr()?.port();
    let app = api::router(state, Listener { kind, port });
    Ok(tokio::spawn(async move {
        let result = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = stop.wait_for(|v| *v).await;
            })
            .await;
        if let Err(e) = result {
            tracing::error!("listener stopped with an error: {e}");
        }
    }))
}

/// Binds the listeners described by the saved settings and starts serving.
///
/// Failing to bind the configured LAN address is not fatal: the app keeps running on this
/// computer only and records why, so the settings screen can explain it.
pub async fn start(state: Arc<AppState>) -> Result<RunningServer> {
    let wanted = state.settings().socket_addr();
    let (stop_tx, stop_rx) = watch::channel(false);
    let mut tasks = Vec::new();

    let mut lan_error = None;
    let mut lan_addr = None;
    let local_listener;

    if wanted.ip().is_loopback() {
        local_listener = match TcpListener::bind(wanted).await {
            Ok(l) => l,
            Err(e) => {
                lan_error = Some(friendly_bind_error(wanted, &e));
                TcpListener::bind(loopback_for(wanted.ip())).await?
            }
        };
    } else {
        local_listener = TcpListener::bind(loopback_for(IpAddr::from([127, 0, 0, 1]))).await?;
        match TcpListener::bind(wanted).await {
            Ok(lan) => {
                lan_addr = Some(lan.local_addr()?);
                tasks.push(spawn_listener(
                    state.clone(),
                    lan,
                    ListenerKind::Lan,
                    stop_rx.clone(),
                )?);
            }
            Err(e) => lan_error = Some(friendly_bind_error(wanted, &e)),
        }
    }

    let local_addr = local_listener.local_addr()?;
    tasks.push(spawn_listener(
        state.clone(),
        local_listener,
        ListenerKind::Local,
        stop_rx,
    )?);

    if let Some(msg) = &lan_error {
        tracing::warn!("{msg} Running on this computer only.");
    }
    tracing::info!("window address http://{local_addr}; network address {lan_addr:?}");

    state.set_runtime(RuntimeInfo {
        local_addr,
        lan_addr,
        lan_error,
        started_with: Some(wanted),
    });
    Ok(RunningServer {
        local_addr,
        lan_addr,
        shutdown: stop_tx,
        tasks,
    })
}
