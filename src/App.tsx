import { useState, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import "./App.css";

interface PeerInfo {
  device_id: string;
  device_name: string;
  address: string;
  port: number;
}

interface ClipEvent {
  preview: string;
  device_name: string;
}

interface FileEvent {
  filename: string;
  size: number;
  url: string;
  device_name: string;
}

interface HistoryItem {
  id: number;
  preview: string;
  device: string;
  time: string;
}

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

export default function App() {
  const [myName, setMyName] = useState("");
  const [peers, setPeers] = useState<PeerInfo[]>([]);
  const [clipHistory, setClipHistory] = useState<HistoryItem[]>([]);
  const [fileQueue, setFileQueue] = useState<FileEvent[]>([]);
  const [downloading, setDownloading] = useState<string | null>(null);
  const [sendStatus, setSendStatus] = useState("");

  useEffect(() => {
    invoke<any>("get_device_info").then((info) => {
      setMyName(info.device_name);
      setPeers(info.peers ?? []);
    });

    const u1 = listen<PeerInfo[]>("peers-updated", (e) => setPeers(e.payload));

    const u2 = listen<ClipEvent>("clipboard-received", (e) => {
      setClipHistory((prev) =>
        [
          {
            id: Date.now(),
            preview: e.payload.preview,
            device: e.payload.device_name,
            time: new Date().toLocaleTimeString(),
          },
          ...prev,
        ].slice(0, 30)
      );
    });

    const u3 = listen<FileEvent>("file-received", (e) => {
      setFileQueue((prev) => [e.payload, ...prev].slice(0, 10));
    });

    return () => {
      u1.then((f) => f());
      u2.then((f) => f());
      u3.then((f) => f());
    };
  }, []);

  async function handleSendFile() {
    const path = await open({ multiple: false });
    if (!path || typeof path !== "string") return;
    try {
      await invoke("send_file", { path });
      setSendStatus("전송 알림 완료!");
    } catch (e) {
      setSendStatus(`오류: ${e}`);
    }
    setTimeout(() => setSendStatus(""), 3000);
  }

  async function handleDownload(file: FileEvent) {
    setDownloading(file.filename);
    try {
      const saved = await invoke<string>("download_file", {
        url: file.url,
        filename: file.filename,
      });
      setFileQueue((prev) => prev.filter((f) => f !== file));
      alert(`저장 완료: ${saved}`);
    } catch (e) {
      alert(`다운로드 실패: ${e}`);
    }
    setDownloading(null);
  }

  return (
    <div className="app">
      <header>
        <div className="logo-row">
          <div className="logo-icon">⇄</div>
          <div>
            <h1>Clipboard Bridge</h1>
            <span className="my-name">{myName || "…"}</span>
          </div>
        </div>
      </header>

      <section className="card">
        <div className="card-title">
          <span>연결된 기기</span>
          <span className={`badge ${peers.length > 0 ? "green" : "gray"}`}>
            {peers.length}
          </span>
        </div>
        {peers.length === 0 ? (
          <p className="empty">같은 Wi-Fi에서 기기를 찾는 중…</p>
        ) : (
          <ul className="peer-list">
            {peers.map((p) => (
              <li key={p.device_id}>
                <span className="dot" />
                <span className="peer-name">{p.device_name}</span>
                <span className="peer-addr">{p.address}</span>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="card">
        <div className="card-title">
          <span>클립보드 히스토리</span>
          {clipHistory.length > 0 && (
            <button className="clear-btn" onClick={() => setClipHistory([])}>
              지우기
            </button>
          )}
        </div>
        {clipHistory.length === 0 ? (
          <p className="empty">다른 기기에서 복사하면 여기 표시됩니다</p>
        ) : (
          <ul className="clip-list">
            {clipHistory.map((item) => (
              <li key={item.id}>
                <span className="clip-preview">{item.preview}</span>
                <span className="clip-meta">
                  {item.device} · {item.time}
                </span>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="card">
        <div className="card-title">
          <span>파일 전송</span>
          <div className="row-gap">
            {sendStatus && <span className="send-status">{sendStatus}</span>}
            <button
              className="btn"
              onClick={handleSendFile}
              disabled={peers.length === 0}
            >
              파일 보내기
            </button>
          </div>
        </div>
        {fileQueue.length === 0 ? (
          <p className="empty">받은 파일 없음</p>
        ) : (
          <ul className="file-list">
            {fileQueue.map((f, i) => (
              <li key={i}>
                <div className="file-info">
                  <span className="file-name">{f.filename}</span>
                  <span className="file-size">{formatSize(f.size)}</span>
                </div>
                <span className="file-from">From {f.device_name}</span>
                <button
                  className="btn-sm"
                  onClick={() => handleDownload(f)}
                  disabled={downloading === f.filename}
                >
                  {downloading === f.filename ? "저장 중…" : "다운로드"}
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
