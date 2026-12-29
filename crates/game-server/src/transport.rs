use futures_util::{SinkExt, StreamExt};
use net_protocol::{ClientMessage, ServerMessage};
use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message as WsMessage;

/// Bounded per-client outbound buffer so a stalled socket never blocks the 125Hz sim tick.
const CLIENT_OUTBOUND_CAPACITY: usize = 64;

/// Transport backend identifier.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum TransportKind {
    WebSocket,
    /// Reserved for HTTP/3 QUIC datagram transport (`wtransport`) without changing server core.
    #[allow(dead_code)]
    WebTransportQuic,
}

/// Transport-agnostic events fed into the 125Hz authoritative server loop.
#[derive(Debug)]
pub enum TransportEvent {
    Connected {
        peer_id: u32,
        outbound_tx: mpsc::Sender<ServerMessage>,
    },
    Message {
        peer_id: u32,
        msg: ClientMessage,
    },
    Disconnected {
        peer_id: u32,
    },
}

/// Active transport handle returned after binding a listener socket.
pub struct RunningTransport {
    pub kind: TransportKind,
    pub local_addr: SocketAddr,
    pub accept_handle: JoinHandle<()>,
}

/// Pluggable network transport abstraction separating wire framing (WebSocket now,
/// `wtransport` HTTP/3 QUIC datagrams next) from the deterministic 125Hz `AuthoritativeServer`.
pub trait TransportServer {
    fn start(
        self,
        event_tx: mpsc::Sender<TransportEvent>,
    ) -> impl Future<Output = io::Result<RunningTransport>> + Send;
}

/// Production WebSocket transport (`tokio-tungstenite`) accepting JSON text or binary frames.
pub struct WebSocketTransport {
    bind_addr: SocketAddr,
}

impl WebSocketTransport {
    pub fn new(bind_addr: SocketAddr) -> Self {
        Self { bind_addr }
    }
}

impl TransportServer for WebSocketTransport {
    async fn start(self, event_tx: mpsc::Sender<TransportEvent>) -> io::Result<RunningTransport> {
        let listener = TcpListener::bind(self.bind_addr).await?;
        let local_addr = listener.local_addr()?;
        let next_peer_id = Arc::new(AtomicU32::new(1));

        let accept_handle = tokio::spawn(async move {
            loop {
                let (stream, _remote_addr) = match listener.accept().await {
                    Ok(pair) => pair,
                    Err(err) => {
                        eprintln!("[urt-hd transport] accept error: {err}");
                        continue;
                    }
                };
                let peer_id = next_peer_id.fetch_add(1, Ordering::Relaxed);
                let tx = event_tx.clone();
                tokio::spawn(async move {
                    handle_ws_connection(peer_id, stream, tx).await;
                });
            }
        });

        Ok(RunningTransport {
            kind: TransportKind::WebSocket,
            local_addr,
            accept_handle,
        })
    }
}

async fn handle_ws_connection(
    peer_id: u32,
    stream: TcpStream,
    event_tx: mpsc::Sender<TransportEvent>,
) {
    let _ = stream.set_nodelay(true);
    let ws_stream = match tokio_tungstenite::accept_async(stream).await {
        Ok(ws) => ws,
        Err(err) => {
            eprintln!("[urt-hd transport] ws handshake failed for peer {peer_id}: {err}");
            return;
        }
    };

    let (mut ws_sink, mut ws_source) = ws_stream.split();
    let (outbound_tx, mut outbound_rx) = mpsc::channel::<ServerMessage>(CLIENT_OUTBOUND_CAPACITY);

    if event_tx
        .send(TransportEvent::Connected {
            peer_id,
            outbound_tx,
        })
        .await
        .is_err()
    {
        return;
    }

    let writer_task = tokio::spawn(async move {
        while let Some(server_msg) = outbound_rx.recv().await {
            let Ok(payload) = server_msg.to_json() else {
                continue;
            };
            if ws_sink.send(WsMessage::Text(payload.into())).await.is_err() {
                break;
            }
        }
    });

    while let Some(frame_result) = ws_source.next().await {
        match frame_result {
            Ok(WsMessage::Text(text)) => {
                if let Ok(msg) = ClientMessage::from_json(text.as_str()) {
                    if event_tx
                        .send(TransportEvent::Message { peer_id, msg })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            }
            Ok(WsMessage::Binary(bytes)) => {
                if let Ok(msg) = ClientMessage::from_json_slice(&bytes) {
                    if event_tx
                        .send(TransportEvent::Message { peer_id, msg })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            }
            Ok(WsMessage::Close(_)) => break,
            Ok(WsMessage::Ping(_) | WsMessage::Pong(_) | WsMessage::Frame(_)) => {}
            Err(_) => break,
        }
    }

    writer_task.abort();
    let _ = event_tx
        .send(TransportEvent::Disconnected { peer_id })
        .await;
}

/// Configuration placeholder for attaching `wtransport` HTTP/3 QUIC datagrams behind `TransportServer`.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct WebTransportQuicConfig {
    pub bind_addr: SocketAddr,
    pub cert_pem_path: String,
    pub key_pem_path: String,
}
