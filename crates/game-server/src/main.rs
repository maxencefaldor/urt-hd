mod server;
mod transport;

use crate::server::{AuthoritativeServer, ServerEvent, SNAPSHOT_INTERVAL_TICKS};
use crate::transport::{TransportEvent, TransportServer, WebSocketTransport};
use net_protocol::{ServerMessage, PROTOCOL_VERSION};
use sim_core::{PhysicsConfig, TICK_RATE};
use std::collections::HashMap;
use std::env;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::process;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{interval, MissedTickBehavior};

const EVENT_CHANNEL_CAPACITY: usize = 1024;
const TICK_INTERVAL_MICROS: u64 = 1_000_000 / (TICK_RATE as u64); // 8000 us = 125 Hz

struct CliOptions {
    soak: bool,
    soak_ticks: u32,
    host: IpAddr,
    port: u16,
    map_json: Option<PathBuf>,
}

fn parse_cli_options() -> CliOptions {
    let default_port = env::var("PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(7777);
    let default_host = env::var("HOST")
        .ok()
        .and_then(|v| v.parse::<IpAddr>().ok())
        .unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    let default_map = env::var("MAP_JSON").ok().filter(|s| !s.is_empty()).map(PathBuf::from);

    let mut opts = CliOptions {
        soak: false,
        soak_ticks: 125,
        host: default_host,
        port: default_port,
        map_json: default_map,
    };

    let args: Vec<String> = env::args().collect();
    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--soak" => {
                opts.soak = true;
            }
            "--soak-ticks" if i + 1 < args.len() => {
                i += 1;
                if let Ok(n) = args[i].parse::<u32>() {
                    opts.soak_ticks = n.max(1);
                }
            }
            "--port" if i + 1 < args.len() => {
                i += 1;
                if let Ok(p) = args[i].parse::<u16>() {
                    opts.port = p;
                }
            }
            "--host" if i + 1 < args.len() => {
                i += 1;
                if let Ok(h) = args[i].parse::<IpAddr>() {
                    opts.host = h;
                }
            }
            "--map" if i + 1 < args.len() => {
                i += 1;
                opts.map_json = Some(PathBuf::from(&args[i]));
            }
            _ => {}
        }
        i += 1;
    }

    opts
}

fn dispatch_events(
    events: Vec<ServerEvent>,
    peers: &HashMap<u32, mpsc::Sender<ServerMessage>>,
) {
    for event in events {
        match event {
            ServerEvent::Direct { player_id, message } => {
                if let Some(tx) = peers.get(&player_id) {
                    let _ = tx.try_send(message);
                }
            }
            ServerEvent::Broadcast(message) => {
                for tx in peers.values() {
                    let _ = tx.try_send(message.clone());
                }
            }
        }
    }
}

/// Runs the deterministic 125Hz dedicated server loop backed by any `TransportServer`.
async fn run_live_server<T: TransportServer>(
    mut sim: AuthoritativeServer,
    transport: T,
    mut shutdown_rx: oneshot::Receiver<()>,
) -> std::io::Result<SocketAddr> {
    let (event_tx, mut event_rx) = mpsc::channel::<TransportEvent>(EVENT_CHANNEL_CAPACITY);
    let running = transport.start(event_tx).await?;
    let local_addr = running.local_addr;

    println!(
        "[urt-hd game-server] listening on ws://{} ({:?}) protocol=v{} mode={:?} tickrate={}Hz snapshot={}Hz arena=\"{}\" brushes={}",
        local_addr,
        running.kind,
        PROTOCOL_VERSION,
        sim.mode(),
        TICK_RATE,
        TICK_RATE as f32 / SNAPSHOT_INTERVAL_TICKS as f32,
        sim.arena_name(),
        sim.brush_count()
    );

    let mut peers: HashMap<u32, mpsc::Sender<ServerMessage>> = HashMap::new();
    let mut ticker = interval(Duration::from_micros(TICK_INTERVAL_MICROS));
    ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            biased;
            _ = &mut shutdown_rx => {
                break;
            }
            Some(ev) = event_rx.recv() => {
                match ev {
                    TransportEvent::Connected { peer_id, outbound_tx } => {
                        peers.insert(peer_id, outbound_tx);
                        sim.register_connection(peer_id);
                    }
                    TransportEvent::Message { peer_id, msg } => {
                        let out = sim.handle_client_message(peer_id, msg);
                        dispatch_events(out, &peers);
                    }
                    TransportEvent::Disconnected { peer_id } => {
                        peers.remove(&peer_id);
                        sim.remove_player(peer_id);
                    }
                }
            }
            _ = ticker.tick() => {
                let out = sim.step_tick();
                dispatch_events(out, &peers);
            }
        }
    }

    running.accept_handle.abort();
    Ok(local_addr)
}

fn run_soak(mut sim: AuthoritativeServer, soak_ticks: u32) {
    let tick_duration = Duration::from_secs_f64(1.0 / (TICK_RATE as f64));
    sim.register_connection(1);

    println!(
        "[urt-hd game-server] protocol=v{} mode={:?} tickrate={}Hz preset=\"{}\" arena=\"{}\" brushes={} players={}",
        PROTOCOL_VERSION,
        sim.mode(),
        TICK_RATE,
        sim.config().preset_name,
        sim.arena_name(),
        sim.brush_count(),
        sim.player_count()
    );

    let empty_inputs = HashMap::new();
    let start = Instant::now();
    for _ in 0..soak_ticks {
        let _snap = sim.step_soak_tick(&empty_inputs);
    }
    let elapsed = start.elapsed();
    println!(
        "[urt-hd game-server] simulated {} ticks (tick={}) in {:.2}ms (budget: {:.2}ms/tick)",
        soak_ticks,
        sim.tick(),
        elapsed.as_secs_f64() * 1000.0,
        tick_duration.as_secs_f64() * 1000.0
    );
}

fn build_server(opts: &CliOptions) -> AuthoritativeServer {
    let cfg = PhysicsConfig::urt_authentic();
    if let Some(ref map_path) = opts.map_json {
        match AuthoritativeServer::from_arena_json_file(map_path, cfg) {
            Ok(server) => server,
            Err(err) => {
                eprintln!("[urt-hd game-server] {err}");
                process::exit(1);
            }
        }
    } else {
        AuthoritativeServer::with_default_arena(cfg)
    }
}

#[tokio::main]
async fn main() {
    let opts = parse_cli_options();
    let sim = build_server(&opts);

    if opts.soak {
        run_soak(sim, opts.soak_ticks);
        return;
    }

    let bind_addr = SocketAddr::new(opts.host, opts.port);
    let transport = WebSocketTransport::new(bind_addr);
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();

    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        println!("[urt-hd game-server] shutdown signal received, stopping 125Hz loop...");
        let _ = shutdown_tx.send(());
    });

    if let Err(err) = run_live_server(sim, transport, shutdown_rx).await {
        eprintln!("[urt-hd game-server] fatal server error: {err}");
        process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::{SinkExt, StreamExt};
    use net_protocol::{ClientInputPacket, ClientMessage, Team};
    use sim_core::PlayerInput;
    use tokio_tungstenite::tungstenite::Message as WsMessage;

    #[tokio::test]
    async fn live_websocket_server_handles_join_ping_input_and_snapshots() {
        let sim = AuthoritativeServer::with_default_arena(PhysicsConfig::urt_authentic());
        let bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        let (event_tx, mut event_rx) = mpsc::channel::<TransportEvent>(EVENT_CHANNEL_CAPACITY);
        let running = WebSocketTransport::new(bind_addr)
            .start(event_tx)
            .await
            .expect("bind ephemeral ws transport");
        let addr = running.local_addr;

        // Run live 125Hz tick loop on a background task
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
        let server_task = tokio::spawn(async move {
            let mut sim = sim;
            let mut peers: HashMap<u32, mpsc::Sender<ServerMessage>> = HashMap::new();
            let mut ticker = interval(Duration::from_micros(TICK_INTERVAL_MICROS));
            ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);

            loop {
                tokio::select! {
                    biased;
                    _ = &mut shutdown_rx => break,
                    Some(ev) = event_rx.recv() => match ev {
                        TransportEvent::Connected { peer_id, outbound_tx } => {
                            peers.insert(peer_id, outbound_tx);
                            sim.register_connection(peer_id);
                        }
                        TransportEvent::Message { peer_id, msg } => {
                            let out = sim.handle_client_message(peer_id, msg);
                            dispatch_events(out, &peers);
                        }
                        TransportEvent::Disconnected { peer_id } => {
                            peers.remove(&peer_id);
                            sim.remove_player(peer_id);
                        }
                    },
                    _ = ticker.tick() => {
                        let out = sim.step_tick();
                        dispatch_events(out, &peers);
                    }
                }
            }
            running.accept_handle.abort();
        });

        let url = format!("ws://{addr}");
        let (mut ws, _) = tokio_tungstenite::connect_async(&url)
            .await
            .expect("connect ws client");

        // Send Join, Ping, and Input frames
        ws.send(WsMessage::Text(
            ClientMessage::Join {
                name: "TestBot".to_string(),
                team: Team::Blue,
            }
            .to_json()
            .unwrap()
            .into(),
        ))
        .await
        .unwrap();

        ws.send(WsMessage::Text(
            ClientMessage::Ping {
                client_time_ms: 42_000,
            }
            .to_json()
            .unwrap()
            .into(),
        ))
        .await
        .unwrap();

        ws.send(WsMessage::Text(
            ClientMessage::Input(ClientInputPacket {
                protocol_version: PROTOCOL_VERSION,
                client_id: 1,
                last_acked_snapshot_tick: 0,
                inputs: vec![PlayerInput {
                    tick: 1,
                    forward: 1.0,
                    ..Default::default()
                }],
            })
            .to_json()
            .unwrap()
            .into(),
        ))
        .await
        .unwrap();

        let mut got_welcome = false;
        let mut got_pong = false;
        let mut got_snapshot = false;

        let deadline = tokio::time::sleep(Duration::from_secs(3));
        tokio::pin!(deadline);

        while !(got_welcome && got_pong && got_snapshot) {
            tokio::select! {
                _ = &mut deadline => break,
                frame = ws.next() => {
                    let Some(Ok(WsMessage::Text(text))) = frame else { break };
                    let msg = ServerMessage::from_json(text.as_str()).expect("valid ServerMessage JSON");
                    match msg {
                        ServerMessage::Welcome { tick_rate: 125, .. } => got_welcome = true,
                        ServerMessage::Pong { client_time_ms: 42_000, .. } => got_pong = true,
                        ServerMessage::Snapshot(snap) if !snap.players.is_empty() => got_snapshot = true,
                        _ => {}
                    }
                }
            }
        }

        let _ = ws.close(None).await;
        let _ = shutdown_tx.send(());
        let _ = server_task.await;

        assert!(got_welcome, "client must receive Welcome message");
        assert!(got_pong, "client must receive Pong reply");
        assert!(got_snapshot, "client must receive live 62.5Hz Snapshot");
    }
}
