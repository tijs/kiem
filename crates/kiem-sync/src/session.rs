//! Lockstep exchanges avoid simultaneous writes filling both TCP windows.
//! Idle ticks exchange only a hash of the ordered Automerge heads.
use anyhow::{ensure, Result};
use kiem_core::{store::NoteStore, sync::SyncEngine};
use serde::{de::DeserializeOwned, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Read, Write},
    net::TcpStream,
};

type Heads = BTreeMap<String, String>;
const MAX: usize = 32 * 1024 * 1024;

fn send<T: Serialize>(s: &mut TcpStream, v: &T) -> Result<()> {
    let buf = serde_json::to_vec(v)?;
    ensure!(buf.len() <= MAX, "sync frame too large");
    s.write_all(&(buf.len() as u32).to_be_bytes())?;
    s.write_all(&buf)?;
    Ok(())
}
fn receive<T: DeserializeOwned>(s: &mut TcpStream) -> Result<T> {
    let mut size = [0; 4];
    s.read_exact(&mut size)?;
    let len = u32::from_be_bytes(size) as usize;
    ensure!(len <= MAX, "oversized sync frame");
    let mut data = vec![0; len];
    s.read_exact(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}
fn exchange<T: Serialize + DeserializeOwned>(s: &mut TcpStream, dial: bool, v: &T) -> Result<T> {
    if dial {
        send(s, v)?;
        receive(s)
    } else {
        let other = receive(s)?;
        send(s, v)?;
        Ok(other)
    }
}

#[derive(Default)]
pub struct Snapshot {
    generation: Option<(i64, u64)>,
    cache: BTreeMap<String, blake3::Hash>,
    heads: Heads,
    root: String,
    pub local: String,
}

pub fn fingerprint(store: &NoteStore) -> Result<String> {
    let mut h = blake3::Hasher::new();
    for (id, bytes) in store.sync_blobs()? {
        h.update(id.as_bytes())
            .update(blake3::hash(&bytes).as_bytes());
    }
    Ok(h.finalize().to_string())
}

impl Snapshot {
    fn refresh(&mut self, store: &NoteStore) -> Result<()> {
        let generation = store.generation()?;
        if self.generation == Some(generation) {
            return Ok(());
        }
        let mut heads = Heads::new();
        let mut hashes = BTreeMap::new();
        let mut h = blake3::Hasher::new();
        for (id, bytes) in store.sync_blobs()? {
            let hash = blake3::hash(&bytes);
            h.update(id.as_bytes()).update(hash.as_bytes());
            let version = if self.cache.get(&id) == Some(&hash) {
                self.heads[&id].clone()
            } else {
                NoteStore::heads_of(&id, &bytes)?
            };
            hashes.insert(id.clone(), hash);
            heads.insert(id, version);
        }
        self.root = blake3::hash(&serde_json::to_vec(&heads)?).to_string();
        self.local = h.finalize().to_string();
        self.heads = heads;
        self.cache = hashes;
        self.generation = Some(generation);
        Ok(())
    }

    pub fn round(
        &mut self,
        store: &mut NoteStore,
        s: &mut TcpStream,
        dial: bool,
        peer: &str,
        mut progress: impl FnMut(usize, usize) -> Result<()>,
    ) -> Result<bool> {
        self.refresh(store)?;
        let (version, root) = exchange(s, dial, &(1u32, self.root.clone()))?;
        ensure!(version == 1, "unsupported Kiem protocol");
        if root == self.root {
            return Ok(self.generation == Some(store.generation()?));
        }
        let remote = exchange(s, dial, &self.heads)?;
        let ids: BTreeSet<_> = self
            .heads
            .keys()
            .chain(remote.keys())
            .filter(|id| self.heads.get(*id) != remote.get(*id))
            .cloned()
            .collect();
        // Both ends derive the same ordered batches, including on an empty replica.
        let ids: Vec<_> = ids.into_iter().collect();
        let total = ids.len();
        for (i, ids) in ids.chunks(64).enumerate() {
            progress(i * 64, total)?;
            let mut engine = SyncEngine::new();
            for _ in 0..16 {
                let mut messages = Vec::new();
                for id in ids {
                    if let Some(data) = engine.generate_message(store, peer, id)? {
                        messages.push((id.clone(), hex::encode(data)));
                    }
                }
                let incoming = exchange(s, dial, &messages)?;
                if messages.is_empty() && incoming.is_empty() {
                    break;
                }
                for (id, data) in incoming {
                    ensure!(ids.contains(&id), "unexpected sync document");
                    engine.receive_message(store, peer, &id, &hex::decode(data)?)?;
                }
                store.flush_search_index()?;
            }
        }
        // Confirm only on a subsequent exchange of matching persisted heads.
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread, time::Duration};

    fn replicate(a: &mut NoteStore, b: &mut NoteStore) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let first = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let second = listener.accept().unwrap().0;
        fn side(store: &mut NoteStore, mut stream: TcpStream, dial: bool) {
            stream
                .set_read_timeout(Some(Duration::from_secs(8)))
                .unwrap();
            let mut view = Snapshot::default();
            for _ in 0..6 {
                if view
                    .round(store, &mut stream, dial, "fixture", |_, _| Ok(()))
                    .unwrap()
                {
                    return;
                }
            }
            panic!("replicas did not converge");
        }
        thread::scope(|scope| {
            scope.spawn(|| side(a, first, true));
            side(b, second, false);
        });
    }
    #[test]
    fn offline_restart_merge_search_and_purge() {
        let dirs = [
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
        ];
        let open = |i: usize| NoteStore::open_dir(dirs[i].path()).unwrap();
        let (mut a, mut b, mut c) = (open(0), open(1), open(2));
        let id = a.create_note("base", "a").unwrap().id;
        let gone = a.create_note("discard", "a").unwrap().id;
        replicate(&mut a, &mut b);
        replicate(&mut b, &mut c);
        a.update_note(&id, "first base").unwrap();
        b.update_note(&id, "base second").unwrap();
        c.delete_note(&gone).unwrap();
        c.purge_deleted().unwrap();
        drop((a, b, c));
        let (mut a, mut b, mut c) = (open(0), open(1), open(2));
        replicate(&mut a, &mut b);
        replicate(&mut c, &mut b);
        replicate(&mut b, &mut a);
        for s in [&a, &b, &c] {
            assert_eq!(s.note_version(&id).unwrap(), a.note_version(&id).unwrap());
            assert_eq!(
                s.get_note(&id).unwrap().unwrap().body.as_str(),
                "first base second"
            );
            assert!(s.get_note(&gone).unwrap().is_none());
            assert_eq!(s.search("second", 10).unwrap().len(), 1);
        }
    }

    #[test]
    fn reject_oversized_frame_before_allocation() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut a = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        a.write_all(&u32::MAX.to_be_bytes()).unwrap();
        assert!(receive::<Heads>(&mut l.accept().unwrap().0).is_err());
    }
}
