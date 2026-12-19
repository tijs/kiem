//! One supervised process per store. Each configured link is bidirectional.
mod identity;
mod session;
mod storage;
use anyhow::{ensure, Context, Result};
pub use identity::device_id;
use kiem_core::store::NoteStore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::Path,
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Peer {
    pub ip: Ipv4Addr,
    pub node: String,
    pub port: u16,
    #[serde(default)]
    pub listen: bool,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn tail(args: &[&str]) -> Result<Value> {
    let out = Command::new("tailscale")
        .args(args)
        .output()
        .context("running tailscale")?;
    ensure!(out.status.success(), "Tailscale lookup failed");
    Ok(serde_json::from_slice(&out.stdout)?)
}
fn local() -> Result<Ipv4Addr> {
    let v = tail(&["status", "--json"])?;
    ensure!(v["BackendState"] == "Running", "Tailscale is offline");
    Ok(v["Self"]["TailscaleIPs"][0]
        .as_str()
        .context("no Tailscale address")?
        .parse()?)
}
fn validate(p: &Peer) -> Result<()> {
    ensure!(
        u32::from(p.ip) >> 22 == u32::from(Ipv4Addr::new(100, 64, 0, 0)) >> 22
            && !p.node.is_empty()
            && p.port != 0,
        "invalid peer"
    );
    let v = tail(&["whois", "--json", &p.ip.to_string()])?;
    ensure!(v["Node"]["StableID"] == p.node, "peer identity mismatch");
    Ok(())
}
pub fn setup(dir: &Path, host: &str, port: u16, listen: bool) -> Result<Peer> {
    let v = tail(&["status", "--json"])?;
    let peers = v["Peer"].as_object().context("missing tailnet peers")?;
    let found: Vec<_> = peers
        .values()
        .filter(|p| {
            p["DNSName"].as_str().is_some_and(|s| {
                s.trim_end_matches('.').eq_ignore_ascii_case(host)
                    || s.split('.').next().unwrap_or("").eq_ignore_ascii_case(host)
            }) || p["TailscaleIPs"][0] == host
        })
        .collect();
    ensure!(found.len() == 1, "expected one matching tailnet peer");
    let p = Peer {
        ip: found[0]["TailscaleIPs"][0]
            .as_str()
            .context("missing IP")?
            .parse()?,
        node: found[0]["ID"]
            .as_str()
            .context("missing stable ID")?
            .to_owned(),
        port,
        listen,
    };
    validate(&p)?;
    storage::ensure_private_data_dir(dir)?;
    let path = dir.join("tailnet.json");
    let mut peers: Vec<Peer> = if path.exists() {
        serde_json::from_slice(&fs::read(&path)?)?
    } else {
        vec![]
    };
    peers.retain(|other| other.node != p.node);
    ensure!(
        !peers
            .iter()
            .any(|o| o.ip == p.ip || (listen && o.listen && o.port == port)),
        "duplicate peer IP or listener port"
    );
    peers.push(p.clone());
    atomic(&path, &peers)?;
    Ok(p)
}
fn atomic(path: &Path, v: &impl Serialize) -> Result<()> {
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temp, serde_json::to_vec_pretty(v)?)?;
    fs::rename(temp, path)?;
    Ok(())
}

#[derive(Default, Serialize, Clone)]
struct Health {
    peer_id: String,
    state: String,
    last_success: Option<u64>,
    fingerprint: Option<String>,
    last_error: Option<String>,
    retry_at: Option<u64>,
    updated: u64,
    batch_progress: Option<(usize, usize)>,
}
type Shared = Arc<Mutex<Health>>;
fn connect(p: &Peer) -> Result<TcpStream> {
    let ip = local()?;
    validate(p)?;
    let s = if p.listen {
        let l = TcpListener::bind((ip, p.port))?;
        l.set_nonblocking(true)?;
        let start = Instant::now();
        loop {
            match l.accept() {
                Ok((s, addr)) if addr.ip() == p.ip => break s,
                Ok(_) => continue,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(100))
                }
                Err(e) => return Err(e.into()),
            }
            ensure!(
                start.elapsed() < Duration::from_secs(30),
                "waiting for peer"
            );
        }
    } else {
        TcpStream::connect_timeout(&SocketAddr::from((p.ip, p.port)), Duration::from_secs(5))?
    };
    ensure!(
        s.local_addr()?.ip() == ip && s.peer_addr()?.ip() == p.ip,
        "unexpected route"
    );
    validate(p)?;
    s.set_nodelay(true)?;
    s.set_read_timeout(Some(Duration::from_secs(45)))?;
    s.set_write_timeout(Some(Duration::from_secs(45)))?;
    Ok(s)
}
fn session(
    dir: &Path,
    p: &Peer,
    health: &Shared,
    interval: Duration,
    failures: &mut u32,
) -> Result<()> {
    let mut stream = connect(p)?;
    let mut store = NoteStore::open_dir(dir)?;
    let mut snapshot = session::Snapshot::default();
    let mut checked = Instant::now();
    let mut progress = Instant::now();
    loop {
        if checked.elapsed() >= Duration::from_secs(15) {
            validate(p)?;
            ensure!(stream.local_addr()?.ip() == local()?, "route changed");
            checked = Instant::now();
        }
        let same = snapshot.round(
            &mut store,
            &mut stream,
            !p.listen,
            &p.node,
            |done, total| {
                if checked.elapsed() >= Duration::from_secs(10) {
                    validate(p)?;
                    checked = Instant::now();
                }
                let mut h = health.lock().unwrap();
                h.state = "syncing".into();
                h.batch_progress = Some((done, total));
                h.updated = now();
                h.retry_at = None;
                h.last_error = None;
                if done > 0 {
                    progress = Instant::now();
                }
                Ok(())
            },
        )?;
        {
            let mut h = health.lock().unwrap();
            h.updated = now();
            h.retry_at = None;
            h.last_error = None;
            h.state = if same { "synced" } else { "syncing" }.into();
            if same {
                h.batch_progress = None;
                h.last_success = Some(now());
                h.fingerprint = Some(snapshot.local.clone());
                progress = Instant::now();
                *failures = 0;
            }
        }
        ensure!(
            progress.elapsed() < Duration::from_secs(120),
            "no confirmed convergence"
        );
        if same {
            thread::sleep(interval);
        }
    }
}
pub fn run(dir: &Path, interval: Duration) -> Result<()> {
    storage::ensure_private_data_dir(dir)?;
    let lock = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("mesh.lock"))?;
    lock.try_lock().context("another process owns sync")?;
    let config = fs::read(dir.join("tailnet.json")).context("run kiem setup --peer HOST first")?;
    let peers: Vec<Peer> = serde_json::from_slice(&config)?;
    ensure!(!peers.is_empty(), "no peers configured");
    let id = device_id(dir)?;
    let mut states = Vec::new();
    let status_path = dir.join("sync-status.json");
    let old: Value = fs::read(&status_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    for peer in peers {
        let prior = old["links"]
            .as_array()
            .and_then(|v| v.iter().find(|e| e["peer_id"] == peer.node));
        let health = Arc::new(Mutex::new(Health {
            peer_id: peer.node.clone(),
            state: "connecting".into(),
            updated: now(),
            fingerprint: prior.and_then(|e| e["fingerprint"].as_str().map(str::to_owned)),
            last_success: prior.and_then(|e| e["last_success"].as_u64()),
            ..Health::default()
        }));
        states.push(health.clone());
        let path = dir.to_owned();
        thread::spawn(move || {
            let mut failures = 0;
            loop {
                if let Err(e) = session(&path, &peer, &health, interval, &mut failures) {
                    let wait = if peer.listen {
                        1
                    } else {
                        (1u64 << failures.min(5)) + rand::random::<u64>() % 3
                    };
                    failures += 1;
                    {
                        let mut h = health.lock().unwrap();
                        h.state = "disconnected".into();
                        h.last_error = Some(format!("{e:#}"));
                        h.updated = now();
                        h.retry_at = Some(now() + wait);
                    }
                    thread::sleep(Duration::from_secs(wait));
                }
            }
        });
    }
    loop {
        let links: Vec<_> = states.iter().map(|s| s.lock().unwrap().clone()).collect();
        // Let launchd/systemd recover a hung network lookup or panicked worker.
        ensure!(
            links.iter().all(|h| now().saturating_sub(h.updated) < 240),
            "stalled sync worker"
        );
        atomic(
            &status_path,
            &json!({"endpoint_id":id,"links":links,"updated_at_epoch_secs":now()}),
        )?;
        thread::sleep(Duration::from_secs(1));
        ensure!(
            fs::read(dir.join("tailnet.json"))? == config,
            "configuration changed, restart sync"
        );
    }
}

pub fn status(dir: &Path) -> Result<Value> {
    let mut v: Value = match fs::read(dir.join("sync-status.json")) {
        Ok(raw) => serde_json::from_slice(&raw)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(e) => return Err(e.into()),
    };
    let stopped = fs::File::open(dir.join("mesh.lock"))
        .map(|f| f.try_lock().is_ok())
        .unwrap_or(true);
    let stale = stopped || now().abs_diff(v["updated_at_epoch_secs"].as_u64().unwrap_or(0)) > 5;
    let mut connected = vec![];
    let mut summary = "unknown";
    let mut current: Option<String> = None;
    if let Some(links) = v["links"].as_array_mut() {
        if !links.is_empty() {
            summary = "synced";
        }
        for link in links {
            // Validate the last acknowledged snapshot even while disconnected.
            if link["fingerprint"].is_string() && current.is_none() && dir.join("kiem.db").is_file()
            {
                current = Some(session::fingerprint(&NoteStore::open(
                    &dir.join("kiem.db"),
                )?)?);
            }
            if stale {
                link["state"] = json!("unknown");
            } else if now().abs_diff(link["updated"].as_u64().unwrap_or(0)) > 50 {
                link["state"] = json!("stalled");
            }
            if link["state"] == "synced" || link["state"] == "syncing" {
                connected.push(json!({"peer_id":link["peer_id"]}));
            }
            if link["state"] == "synced" {
                if link["fingerprint"].as_str() != current.as_deref() {
                    link["state"] = json!("pending");
                }
            }
            if link["state"] != "synced" {
                summary = "degraded";
            }
            link["pending"] = match (link["fingerprint"].as_str(), current.as_deref()) {
                (Some(previous), Some(local)) => json!(previous != local),
                _ => Value::Null,
            };
        }
        v["peers"] = json!(connected);
    }
    v["initialized"] = json!(v["links"]
        .as_array()
        .is_some_and(|links| links.iter().any(|p| p["last_success"].is_number())));
    v["stale"] = json!(stale);
    v["state"] = json!(if stale { "unknown" } else { summary });
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stopped_daemon_and_stale_ack_do_not_report_success() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let mut store = NoteStore::open_dir(dir).unwrap();
        let lock = fs::File::create(dir.join("mesh.lock")).unwrap();
        lock.try_lock().unwrap();
        let fingerprint = session::fingerprint(&store).unwrap();
        let status_file = dir.join("sync-status.json");
        atomic(&status_file,&json!({"updated_at_epoch_secs":now(),"links":[{"updated":now(),"state":"synced","fingerprint":fingerprint,"last_success":now()}]})).unwrap();
        assert_eq!(status(dir).unwrap()["state"], "synced");
        store.create_note("after confirmation", "test").unwrap();
        assert_eq!(status(dir).unwrap()["links"][0]["pending"], true);
        drop(lock);
        assert_eq!(status(dir).unwrap()["state"], "unknown");
    }
    #[test]
    fn reject_public_or_loopback_config() {
        for ip in [
            Ipv4Addr::LOCALHOST,
            Ipv4Addr::UNSPECIFIED,
            Ipv4Addr::new(192, 168, 0, 1),
        ] {
            assert!(validate(&Peer {
                ip,
                node: "fixture".into(),
                port: 974,
                listen: false
            })
            .is_err());
        }
    }
}
