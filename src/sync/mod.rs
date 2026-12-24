//! Sincronização com o celular pela rede local, sem nuvem.
//!
//! O protocolo é o mesmo do Lumen Music: aparelhos já pareados continuam
//! funcionando. Só responde a quem pareou com um PIN mostrado aqui, e fica
//! desligada até o usuário ligar.

mod http;
mod merge;
pub mod remote;

use std::net::{IpAddr, Ipv4Addr, TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::params;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::music::library::{Library, now_ms};
use http::{Request, Response};

pub const HTTP_PORT: u16 = 45150;
pub const DISCOVERY_PORT: u16 = 45151;
const MAX_CONNECTIONS: usize = 24;
const MAX_PIN_ATTEMPTS: u32 = 5;
const POLL: Duration = Duration::from_millis(200);

pub struct SyncServer {
    stop: Arc<AtomicBool>,
    shared: Arc<Shared>,
    pub port: u16,
}

struct Shared {
    db: PathBuf,
    server_id: String,
    pin: Mutex<PinGuard>,
    /// Nomes dos aparelhos recém-pareados, para a tela avisar.
    paired: Mutex<Vec<String>>,
    /// O histórico de escuta pode ir para o celular.
    history: AtomicBool,
    remote: Arc<remote::Remote>,
    /// Acorda a tela; `true` = a biblioteca ou os aparelhos mudaram.
    wake: Box<dyn Fn(bool) + Send + Sync>,
}

impl SyncServer {
    pub fn start(db: &Path, wake: impl Fn(bool) + Send + Sync + 'static) -> Result<Self, String> {
        Self::bind(db, Ipv4Addr::UNSPECIFIED.into(), HTTP_PORT, true, Box::new(wake))
    }

    fn bind(
        db: &Path,
        addr: IpAddr,
        port: u16,
        discoverable: bool,
        wake: Box<dyn Fn(bool) + Send + Sync>,
    ) -> Result<Self, String> {
        let lib = Library::open(db).map_err(|e| e.to_string())?;
        let listener = TcpListener::bind((addr, port)).map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let shared = Arc::new(Shared {
            db: db.to_path_buf(),
            server_id: server_id(&lib),
            pin: Mutex::default(),
            paired: Mutex::default(),
            history: AtomicBool::new(false),
            remote: Arc::default(),
            wake,
        });
        let stop = Arc::new(AtomicBool::new(false));
        {
            let (shared, stop) = (shared.clone(), stop.clone());
            std::thread::spawn(move || accept(listener, shared, stop));
        }
        if discoverable {
            // Sem a descoberta ainda dá para digitar o endereço no celular.
            match UdpSocket::bind((addr, DISCOVERY_PORT)) {
                Ok(s) => {
                    let (shared, stop) = (shared.clone(), stop.clone());
                    std::thread::spawn(move || announce(s, port, &shared, &stop));
                }
                Err(e) => crate::applog::error(&format!("descoberta na rede: {e}")),
            }
        }
        Ok(SyncServer { stop, shared, port })
    }

    pub fn remote(&self) -> Arc<remote::Remote> {
        self.shared.remote.clone()
    }

    pub fn share_history(&self, on: bool) {
        self.shared.history.store(on, Ordering::Relaxed);
    }

    /// Gera um PIN novo, válido para um pareamento.
    pub fn arm(&self) {
        let mut raw = [0u8; 4];
        if getrandom::fill(&mut raw).is_ok() {
            let pin = format!("{:06}", u32::from_le_bytes(raw) % 1_000_000);
            *self.shared.pin.lock().unwrap() = PinGuard { pin: Some(pin), attempts: 0 };
        }
    }

    pub fn disarm(&self) {
        *self.shared.pin.lock().unwrap() = PinGuard::default();
    }

    pub fn pin(&self) -> Option<String> {
        self.shared.pin.lock().unwrap().pin.clone()
    }

    pub fn take_paired(&self) -> Vec<String> {
        std::mem::take(&mut *self.shared.paired.lock().unwrap())
    }
}

impl Drop for SyncServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Endereço deste computador na rede, para digitar no celular. O `connect` de um
/// socket UDP não envia nada: só faz o sistema escolher a interface.
pub fn local_address() -> Option<IpAddr> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    Some(s.local_addr().ok()?.ip()).filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
}

fn host_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| brand!().into())
}

fn server_id(lib: &Library) -> String {
    if let Some(id) = lib.meta("server_id").filter(|s| !s.is_empty()) {
        return id;
    }
    let h = random_hex(16);
    let id = format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]);
    lib.set_meta("server_id", &id);
    id
}

fn random_hex(bytes: usize) -> String {
    let mut raw = vec![0u8; bytes];
    getrandom::fill(&mut raw).expect("aleatoriedade do sistema");
    hex(&raw)
}

fn hex(raw: &[u8]) -> String {
    raw.iter().map(|b| format!("{b:02x}")).collect()
}

fn hash_token(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

/// Comparação que não revela, pelo tempo, quantos caracteres acertaram.
fn same_secret(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        diff |= (a.get(i).unwrap_or(&0) ^ b.get(i).unwrap_or(&0)) as usize;
    }
    diff == 0
}

/// PIN de uso único: acertou, gasta; errou cinco vezes, também. É o que impede
/// alguém na rede de tentar o milhão de combinações.
#[derive(Default)]
struct PinGuard {
    pin: Option<String>,
    attempts: u32,
}

impl PinGuard {
    fn verify(&mut self, got: &str) -> bool {
        let Some(pin) = &self.pin else { return false };
        let ok = same_secret(pin, got);
        self.attempts += 1;
        if ok || self.attempts >= MAX_PIN_ATTEMPTS {
            *self = Self::default();
        }
        ok
    }
}

fn accept(listener: TcpListener, shared: Arc<Shared>, stop: Arc<AtomicBool>) {
    let active = Arc::new(AtomicUsize::new(0));
    while !stop.load(Ordering::Relaxed) {
        let Ok((stream, _)) = listener.accept() else {
            std::thread::sleep(POLL);
            continue;
        };
        // No Windows a conexão herda o modo não bloqueante de quem a aceitou.
        stream.set_nonblocking(false).ok();
        let busy = active.fetch_add(1, Ordering::Relaxed) >= MAX_CONNECTIONS;
        let (shared, active) = (shared.clone(), active.clone());
        std::thread::spawn(move || {
            http::serve(stream, |r| if busy { Response::error(503, "busy") } else { shared.route(r) });
            active.fetch_sub(1, Ordering::Relaxed);
        });
    }
}

fn announce(socket: UdpSocket, port: u16, shared: &Shared, stop: &AtomicBool) {
    socket.set_read_timeout(Some(Duration::from_millis(500))).ok();
    let mut buf = [0u8; 513];
    while !stop.load(Ordering::Relaxed) {
        let Ok((n, from)) = socket.recv_from(&mut buf) else {
            // Tempo esgotado, ou o Windows avisando que uma resposta não chegou.
            std::thread::sleep(Duration::from_millis(20));
            continue;
        };
        if is_probe(&buf[..n]) {
            let reply = shared.identity(json!({ "lumen": "announce", "port": port }));
            socket.send_to(reply.to_string().as_bytes(), from).ok();
        }
    }
}

fn is_probe(raw: &[u8]) -> bool {
    raw.len() <= 512
        && serde_json::from_slice::<Value>(raw).is_ok_and(|v| v["lumen"] == "discover")
}

impl Shared {
    fn identity(&self, mut v: Value) -> Value {
        v["serverId"] = json!(self.server_id);
        v["name"] = json!(host_name());
        v["proto"] = json!(merge::PROTO);
        v["appVersion"] = json!(crate::updater::CURRENT_VERSION);
        v
    }

    fn route(&self, r: &Request) -> Response {
        let post = r.method == "POST";
        let Ok(lib) = Library::open(&self.db) else {
            return Response::error(500, "db");
        };
        match r.path.as_str() {
            "/v1/ping" => return Response::json(&self.identity(json!({}))),
            "/v1/pair" if post => return self.pair(&lib, r),
            "/v1/pair" => return Response::error(400, "bad_method"),
            _ => {}
        }
        let Some(device) = authenticate(&lib, r.header("x-lumen-token")) else {
            return Response::error(401, "unauthorized");
        };
        match r.path.as_str() {
            "/v1/library" => match merge::snapshot(&lib, &self.server_id) {
                Ok(v) => Response::json(&v),
                Err(_) => Response::error(500, "db"),
            },
            "/v1/push" if post => {
                let Ok(push) = serde_json::from_slice::<Value>(&r.body) else {
                    return Response::error(400, "bad_json");
                };
                let done = merge::apply_push(&lib, &device, &push);
                (self.wake)(true);
                match done {
                    Ok(v) => Response::json(&v),
                    Err(e) => {
                        crate::applog::error(&format!("sincronização: {e}"));
                        Response::error(500, "merge_failed")
                    }
                }
            }
            "/v1/push" => Response::error(400, "bad_method"),
            "/v1/extras" => {
                let history = self.history.load(Ordering::Relaxed);
                match merge::extras(&lib, &device, history, r.header("x-lumen-rev")) {
                    Ok(v) => Response::json(&v),
                    Err(_) => Response::error(500, "db"),
                }
            }
            "/v1/player" if !self.remote.on.load(Ordering::Relaxed) => Response::error(403, "remote_off"),
            "/v1/player" if post => {
                let cmd = serde_json::from_slice::<Value>(&r.body).ok().and_then(|v| remote::parse(&v));
                let Some(cmd) = cmd else { return Response::error(400, "bad_command") };
                self.remote.push(cmd);
                (self.wake)(false);
                Response::json(&json!({ "ok": true }))
            }
            "/v1/player" => match self.remote.read(|| (self.wake)(false)) {
                Some(v) => Response::json(&v),
                None => Response::error(503, "busy"),
            },
            path if id_in(path, "/v1/tracks/", "/cover").is_some() => {
                let id = id_in(path, "/v1/tracks/", "/cover").unwrap_or_default();
                let art = merge::track_file(&lib, id).map(crate::music::covers::Art::Track);
                match art.and_then(|a| crate::music::covers::read_art(&a)) {
                    Some(bytes) => Response { body: http::Body::Bytes(bytes), content_type: "image/*", ..Response::json(&json!({})) },
                    None => Response::error(404, "no_cover"),
                }
            }
            path => match (id_in(path, "/v1/tracks/", "/file"), id_in(path, "/v1/playlists/", "/cover")) {
                (Some(id), _) => track_file(&lib, id),
                (_, Some(id)) => match merge::playlist_cover(&lib, id) {
                    Some(p) => Response::file(p.into(), "image/*"),
                    None => Response::error(404, "no_cover"),
                },
                _ => Response::error(404, "not_found"),
            },
        }
    }

    fn pair(&self, lib: &Library, r: &Request) -> Response {
        let Ok(v) = serde_json::from_slice::<Value>(&r.body) else {
            return Response::error(400, "bad_json");
        };
        let text = |k: &str| v[k].as_str().unwrap_or_default().trim().to_string();
        let (pin, device, name) = (text("pin"), text("deviceId"), text("deviceName"));
        if device.is_empty() {
            return Response::error(400, "missing_device_id");
        }
        let ok = self.pin.lock().unwrap().verify(&pin);
        (self.wake)(true);
        if !ok {
            return Response::error(403, "bad_pin");
        }
        // Guardamos só o hash: quem ler o banco não consegue se passar pelo celular.
        let token = random_hex(32);
        let saved = lib.conn.execute(
            "INSERT INTO sync_devices (device_id, name, token_hash, created_at) VALUES (?1,?2,?3,?4) \
             ON CONFLICT(device_id) DO UPDATE SET name = excluded.name, token_hash = excluded.token_hash",
            params![device, name, hash_token(&token), now_ms()],
        );
        if saved.is_err() {
            return Response::error(500, "store_failed");
        }
        self.paired.lock().unwrap().push(if name.is_empty() { device } else { name });
        Response::json(&json!({
            "token": token, "serverId": self.server_id, "serverName": host_name()
        }))
    }
}

fn authenticate(lib: &Library, token: &str) -> Option<String> {
    if token.is_empty() {
        return None;
    }
    let hash = hash_token(token);
    let mut q = lib.conn.prepare("SELECT device_id, token_hash FROM sync_devices").ok()?;
    let rows = q.query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?))).ok()?;
    // Percorre todos de propósito, pelo mesmo motivo de `same_secret`.
    rows.flatten().fold(None, |found, (id, h)| if same_secret(&h, &hash) { Some(id) } else { found })
}

fn id_in(path: &str, prefix: &str, suffix: &str) -> Option<i64> {
    path.strip_prefix(prefix)?.strip_suffix(suffix)?.parse().ok()
}

fn track_file(lib: &Library, id: i64) -> Response {
    let Some(path) = merge::track_file(lib, id) else {
        return Response::error(404, "file_missing");
    };
    let meta = std::fs::metadata(&path).ok();
    let mut r = Response::file(path.into(), "application/octet-stream");
    if let Some(m) = meta {
        r.headers.push(("X-Lumen-Size", m.len().to_string()));
        r.headers.push(("X-Lumen-Mtime", merge::mtime(&m).to_string()));
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::library::NewTrack;

    #[test]
    fn pin_is_single_use_and_burns_after_five_errors() {
        let armed = || PinGuard { pin: Some("123456".into()), attempts: 0 };
        let mut g = armed();
        assert!(!g.verify("000000") && g.verify("123456") && !g.verify("123456"));
        let mut g = armed();
        for _ in 0..5 {
            assert!(!g.verify("999999"));
        }
        assert!(!g.verify("123456"), "queimado depois de cinco erros");
        assert!(!PinGuard::default().verify(""), "sem PIN gerado ninguém pareia");
    }

    #[test]
    fn secrets_and_probes() {
        assert!(same_secret("abc", "abc") && !same_secret("abc", "abd") && !same_secret("abc", "ab"));
        assert!(is_probe(br#"{"lumen":"discover","proto":1}"#));
        assert!(!is_probe(br#"{"lumen":"announce"}"#) && !is_probe(b"oi"));
        assert_eq!(id_in("/v1/tracks/12/file", "/v1/tracks/", "/file"), Some(12));
        assert_eq!(id_in("/v1/tracks/../file", "/v1/tracks/", "/file"), None);
    }

    /// Do pareamento ao arquivo, por HTTP de verdade no endereço local.
    #[tokio::test]
    async fn phone_pairs_syncs_and_downloads() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("lumen.db");
        let song = dir.path().join("a.mp3");
        std::fs::write(&song, "0123456789").unwrap();
        let lib = Library::open(&db).unwrap();
        let path = song.to_string_lossy().into_owned();
        let (id, _) =
            lib.add_track(&NewTrack { title: "A".into(), path, ..Default::default() }).unwrap();
        let server =
            SyncServer::bind(&db, Ipv4Addr::LOCALHOST.into(), 0, false, Box::new(|_| {})).unwrap();
        let url = |p: &str| format!("http://127.0.0.1:{}{p}", server.port);
        let http = reqwest::Client::new();
        let status = |r: reqwest::Response| r.status().as_u16();

        let ping: Value = http.get(url("/v1/ping")).send().await.unwrap().json().await.unwrap();
        assert_eq!(ping["proto"], 1);
        assert_eq!(status(http.get(url("/v1/library")).send().await.unwrap()), 401);

        let pair = |pin: String| {
            http.post(url("/v1/pair"))
                .json(&json!({"pin": pin, "deviceId": "d1", "deviceName": "Celular"}))
                .send()
        };
        assert_eq!(status(pair("123456".into()).await.unwrap()), 403, "nenhum PIN na tela");
        server.arm();
        let ok: Value = pair(server.pin().unwrap()).await.unwrap().json().await.unwrap();
        let token = ok["token"].as_str().unwrap();
        assert_eq!((server.pin(), server.take_paired()), (None, vec!["Celular".to_string()]));
        assert_eq!(ok["serverId"], ping["serverId"]);

        let get = |p: String| http.get(url(&p)).header("X-Lumen-Token", token);
        let snap: Value = get("/v1/library".into()).send().await.unwrap().json().await.unwrap();
        assert_eq!(snap["tracks"][0]["fileSize"], 10);

        let file = format!("/v1/tracks/{id}/file");
        let full = get(file.clone()).send().await.unwrap();
        assert_eq!(full.headers()["x-lumen-size"], "10");
        assert_eq!(full.text().await.unwrap(), "0123456789");
        let part = get(file).header("Range", "bytes=7-").send().await.unwrap();
        assert_eq!((part.status().as_u16(), part.text().await.unwrap().as_str()), (206, "789"));

        // Controle remoto: só com a opção ligada, e o comando espera a tela.
        let player = || http.post(url("/v1/player")).header("X-Lumen-Token", token).json(&json!({"cmd":"next"})).send();
        assert_eq!(status(player().await.unwrap()), 403);
        server.remote().on.store(true, Ordering::Relaxed);
        assert_eq!(status(player().await.unwrap()), 200);
        assert_eq!(status(http.post(url("/v1/player")).send().await.unwrap()), 401, "sem parear, nada");
        let extras: Value = get("/v1/extras".into()).send().await.unwrap().json().await.unwrap();
        assert!(extras["plays"].is_null(), "o histórico só vai com permissão");
        assert_eq!(status(get(format!("/v1/tracks/{id}/cover")).send().await.unwrap()), 404);

        let push = http
            .post(url("/v1/push"))
            .header("X-Lumen-Token", token)
            .json(&json!({"likes":[{"trackId": id, "liked": true, "likedAt": now_ms() + 1000}]}))
            .send()
            .await
            .unwrap();
        assert_eq!(status(push), 200);
        assert!(lib.tracks()[0].liked);
        assert!(lib.devices()[0].last_sync_at > 0);
        lib.revoke_device("d1");
        assert_eq!(status(get("/v1/library".into()).send().await.unwrap()), 401);
    }
}
