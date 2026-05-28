use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State as AxumState,
    },
    response::Response,
    routing::get,
    Router,
};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
};
use tauri::{AppHandle, Emitter};
use tokio::sync::broadcast;
use tokio_tungstenite::{connect_async, tungstenite::Message as WsMessage};

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct PeerInfo {
    pub device_id: String,
    pub device_name: String,
    pub address: String,
    pub port: u16,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClipboardMessage {
    Text {
        data: String,
        device_id: String,
        device_name: String,
    },
    FileReady {
        filename: String,
        size: u64,
        url: String,
        device_id: String,
        device_name: String,
    },
}

struct ServerState {
    app: AppHandle,
    device_id: String,
    outgoing_tx: broadcast::Sender<ClipboardMessage>,
    last_from_network: Arc<Mutex<Option<String>>>,
}

pub async fn start_server(
    app: AppHandle,
    port: u16,
    device_id: String,
    outgoing_tx: broadcast::Sender<ClipboardMessage>,
    last_from_network: Arc<Mutex<Option<String>>>,
) {
    let state = Arc::new(ServerState {
        app,
        device_id,
        outgoing_tx,
        last_from_network,
    });

    let router = Router::new()
        .route("/ws", get(ws_handler))
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, router).await.unwrap();
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    AxumState(state): AxumState<Arc<ServerState>>,
) -> Response {
    ws.on_upgrade(|socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: Arc<ServerState>) {
    let (mut sender, mut receiver) = socket.split();
    let mut rx = state.outgoing_tx.subscribe();

    let send_task = tauri::async_runtime::spawn(async move {
        while let Ok(msg) = rx.recv().await {
            let text = serde_json::to_string(&msg).unwrap();
            if sender.send(Message::Text(text)).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(msg)) = receiver.next().await {
        if let Message::Text(text) = msg {
            if let Ok(cm) = serde_json::from_str::<ClipboardMessage>(&text) {
                apply_message(&state.app, &state.device_id, cm, &state.last_from_network).await;
            }
        }
    }

    send_task.abort();
}

pub async fn apply_message(
    app: &AppHandle,
    our_device_id: &str,
    msg: ClipboardMessage,
    last_from_network: &Arc<Mutex<Option<String>>>,
) {
    match msg {
        ClipboardMessage::Text {
            data,
            device_id,
            device_name,
        } => {
            if device_id == our_device_id {
                return;
            }
            let data2 = data.clone();
            let lfn = last_from_network.clone();
            tauri::async_runtime::spawn_blocking(move || {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    if cb.get_text().map(|t| t == data2).unwrap_or(false) {
                        return;
                    }
                    cb.set_text(&data2).ok();
                    *lfn.lock().unwrap() = Some(data2);
                }
            })
            .await
            .ok();

            let preview = if data.chars().count() > 60 {
                format!("{}…", data.chars().take(60).collect::<String>())
            } else {
                data.clone()
            };
            app.emit(
                "clipboard-received",
                serde_json::json!({ "preview": preview, "device_name": device_name }),
            )
            .ok();
        }
        ClipboardMessage::FileReady {
            filename,
            size,
            url,
            device_id,
            device_name,
        } => {
            if device_id == our_device_id {
                return;
            }
            app.emit(
                "file-received",
                serde_json::json!({ "filename": filename, "size": size, "url": url, "device_name": device_name }),
            )
            .ok();
        }
    }
}

pub async fn connect_to_peer(
    addr: String,
    peer: PeerInfo,
    app: AppHandle,
    device_id: String,
    outgoing_tx: broadcast::Sender<ClipboardMessage>,
    last_from_network: Arc<Mutex<Option<String>>>,
    peers: Arc<Mutex<Vec<PeerInfo>>>,
) {
    let url = format!("ws://{}/ws", addr);
    match connect_async(&url).await {
        Ok((ws_stream, _)) => {
            let (mut write, mut read) = ws_stream.split();
            let mut rx = outgoing_tx.subscribe();

            let write_task = tauri::async_runtime::spawn(async move {
                while let Ok(msg) = rx.recv().await {
                    let text = serde_json::to_string(&msg).unwrap();
                    if write.send(WsMessage::Text(text)).await.is_err() {
                        break;
                    }
                }
            });

            while let Some(Ok(msg)) = read.next().await {
                if let WsMessage::Text(text) = msg {
                    if let Ok(cm) = serde_json::from_str::<ClipboardMessage>(&text) {
                        apply_message(&app, &device_id, cm, &last_from_network).await;
                    }
                }
            }

            write_task.abort();
        }
        Err(e) => {
            eprintln!("Connection to {} failed: {}", url, e);
        }
    }

    // Remove disconnected peer
    {
        peers
            .lock()
            .unwrap()
            .retain(|p| p.device_id != peer.device_id);
    }
    app.emit("peers-updated", peers.lock().unwrap().clone()).ok();
}
