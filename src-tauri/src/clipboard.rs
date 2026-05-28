use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;
use tokio::time::{sleep, Duration};

use crate::network::ClipboardMessage;

pub async fn start_monitor(
    device_id: String,
    device_name: String,
    outgoing_tx: broadcast::Sender<ClipboardMessage>,
    last_from_network: Arc<Mutex<Option<String>>>,
) {
    let mut last_text = tauri::async_runtime::spawn_blocking(|| {
        arboard::Clipboard::new()
            .ok()
            .and_then(|mut cb| cb.get_text().ok())
            .unwrap_or_default()
    })
    .await
    .unwrap_or_default();

    loop {
        sleep(Duration::from_millis(500)).await;

        let current = match tauri::async_runtime::spawn_blocking(|| {
            arboard::Clipboard::new()
                .ok()
                .and_then(|mut cb| cb.get_text().ok())
        })
        .await
        {
            Ok(Some(text)) => text,
            _ => continue,
        };

        if current.is_empty() || current == last_text {
            continue;
        }

        // Skip if we just set this from the network
        {
            let mut lfn = last_from_network.lock().unwrap();
            if lfn.as_deref() == Some(current.as_str()) {
                last_text = current;
                *lfn = None;
                continue;
            }
        }

        last_text = current.clone();
        outgoing_tx
            .send(ClipboardMessage::Text {
                data: current,
                device_id: device_id.clone(),
                device_name: device_name.clone(),
            })
            .ok();
    }
}
