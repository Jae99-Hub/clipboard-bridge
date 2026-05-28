use axum::Router;
use std::net::SocketAddr;
use tower_http::{cors::CorsLayer, services::ServeDir};

pub async fn start(port: u16) {
    let dir = std::env::temp_dir().join("clipboard-bridge-files");
    std::fs::create_dir_all(&dir).ok();

    let app = Router::new()
        .nest_service("/files", ServeDir::new(dir))
        .layer(CorsLayer::permissive());

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
