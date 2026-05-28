use std::sync::{Arc, Mutex};
use tauri::Manager;
use tokio::sync::broadcast;

mod clipboard;
mod discovery;
mod file_server;
mod network;

pub use network::{ClipboardMessage, PeerInfo};

pub const WS_PORT: u16 = 7878;
pub const HTTP_PORT: u16 = 7879;
pub const DISCOVERY_PORT: u16 = 7877;

pub struct AppState {
    pub device_id: String,
    pub device_name: String,
    pub peers: Arc<Mutex<Vec<PeerInfo>>>,
    pub outgoing_tx: broadcast::Sender<ClipboardMessage>,
    pub last_from_network: Arc<Mutex<Option<String>>>,
}

#[tauri::command]
fn get_device_info(state: tauri::State<AppState>) -> serde_json::Value {
    let peers = state.peers.lock().unwrap().clone();
    serde_json::json!({
        "device_id": state.device_id,
        "device_name": state.device_name,
        "peers": peers,
    })
}

#[tauri::command]
async fn send_file(
    path: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let p = std::path::Path::new(&path);
    let filename = p
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("Invalid filename")?
        .to_string();
    let size = std::fs::metadata(p).map_err(|e| e.to_string())?.len();

    let temp_dir = std::env::temp_dir().join("clipboard-bridge-files");
    std::fs::create_dir_all(&temp_dir).ok();
    std::fs::copy(p, temp_dir.join(&filename)).map_err(|e| e.to_string())?;

    let ip = local_ip_address::local_ip().map_err(|e| e.to_string())?;
    let url = format!("http://{}:{}/files/{}", ip, HTTP_PORT, filename);

    state
        .outgoing_tx
        .send(ClipboardMessage::FileReady {
            filename,
            size,
            url,
            device_id: state.device_id.clone(),
            device_name: state.device_name.clone(),
        })
        .ok();
    Ok(())
}

#[tauri::command]
async fn download_file(url: String, filename: String) -> Result<String, String> {
    let bytes = reqwest::get(&url)
        .await
        .map_err(|e| e.to_string())?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;

    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    let downloads = std::path::Path::new(&home).join("Downloads");
    std::fs::create_dir_all(&downloads).ok();
    let save_path = downloads.join(&filename);
    std::fs::write(&save_path, bytes).map_err(|e| e.to_string())?;
    Ok(save_path.to_string_lossy().to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let device_id = uuid::Uuid::new_v4().to_string();
    let device_name = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "Unknown Device".to_string());

    let (outgoing_tx, _) = broadcast::channel::<ClipboardMessage>(100);
    let peers = Arc::new(Mutex::new(Vec::<PeerInfo>::new()));
    let last_from_network = Arc::new(Mutex::new(None::<String>));

    let state = AppState {
        device_id: device_id.clone(),
        device_name: device_name.clone(),
        peers: peers.clone(),
        outgoing_tx: outgoing_tx.clone(),
        last_from_network: last_from_network.clone(),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            get_device_info,
            send_file,
            download_file
        ])
        .setup(move |app| {
            let handle = app.handle().clone();

            tauri::async_runtime::spawn(file_server::start(HTTP_PORT));

            tauri::async_runtime::spawn(network::start_server(
                handle.clone(),
                WS_PORT,
                device_id.clone(),
                outgoing_tx.clone(),
                last_from_network.clone(),
            ));

            tauri::async_runtime::spawn(clipboard::start_monitor(
                device_id.clone(),
                device_name.clone(),
                outgoing_tx.clone(),
                last_from_network.clone(),
            ));

            tauri::async_runtime::spawn(discovery::start_discovery(
                handle.clone(),
                device_id.clone(),
                device_name.clone(),
                peers.clone(),
                outgoing_tx.clone(),
                last_from_network.clone(),
            ));

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
