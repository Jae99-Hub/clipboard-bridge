use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};
use tokio::{
    net::UdpSocket,
    sync::broadcast,
    time::{interval, Duration},
};

use crate::network::{connect_to_peer, ClipboardMessage, PeerInfo};
use crate::{DISCOVERY_PORT, WS_PORT};

#[derive(Serialize, Deserialize, Debug)]
struct Announce {
    device_id: String,
    device_name: String,
    ws_port: u16,
}

pub async fn start_discovery(
    app: AppHandle,
    device_id: String,
    device_name: String,
    peers: Arc<Mutex<Vec<PeerInfo>>>,
    outgoing_tx: broadcast::Sender<ClipboardMessage>,
    last_from_network: Arc<Mutex<Option<String>>>,
) {
    let announce = serde_json::to_string(&Announce {
        device_id: device_id.clone(),
        device_name: device_name.clone(),
        ws_port: WS_PORT,
    })
    .unwrap();

    let listen_socket = match UdpSocket::bind(format!("0.0.0.0:{}", DISCOVERY_PORT)).await {
        Ok(s) => s,
        Err(e) => {
            eprintln!("UDP bind failed (port {}): {}", DISCOVERY_PORT, e);
            return;
        }
    };

    let send_socket = UdpSocket::bind("0.0.0.0:0").await.unwrap();
    send_socket.set_broadcast(true).unwrap();

    let mut ticker = interval(Duration::from_secs(5));
    let mut buf = vec![0u8; 2048];

    // Send first announcement immediately
    send_socket
        .send_to(
            announce.as_bytes(),
            format!("255.255.255.255:{}", DISCOVERY_PORT),
        )
        .await
        .ok();

    loop {
        tokio::select! {
            _ = ticker.tick() => {
                send_socket
                    .send_to(
                        announce.as_bytes(),
                        format!("255.255.255.255:{}", DISCOVERY_PORT),
                    )
                    .await
                    .ok();
            }
            result = listen_socket.recv_from(&mut buf) => {
                let Ok((len, addr)) = result else { continue };
                let text = std::str::from_utf8(&buf[..len]).unwrap_or("");
                let Ok(packet) = serde_json::from_str::<Announce>(text) else { continue };

                if packet.device_id == device_id {
                    continue;
                }

                let already_known = peers
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|p| p.device_id == packet.device_id);

                if !already_known {
                    let peer_addr = format!("{}:{}", addr.ip(), packet.ws_port);
                    let peer = PeerInfo {
                        device_id: packet.device_id.clone(),
                        device_name: packet.device_name.clone(),
                        address: addr.ip().to_string(),
                        port: packet.ws_port,
                    };

                    peers.lock().unwrap().push(peer.clone());
                    app.emit("peers-updated", peers.lock().unwrap().clone()).ok();

                    let (app2, did2, tx2, lfn2, peers2) = (
                        app.clone(),
                        device_id.clone(),
                        outgoing_tx.clone(),
                        last_from_network.clone(),
                        peers.clone(),
                    );
                    tauri::async_runtime::spawn(async move {
                        connect_to_peer(peer_addr, peer, app2, did2, tx2, lfn2, peers2).await;
                    });
                }
            }
        }
    }
}
