# Changelog

## Unreleased

## 0.5.0 - 2026-12-19

- Kiem is now a standalone CLI for Apple silicon and Linux x86-64.
  The Mac and iOS apps remain archived at v0.4.4.
- Work offline and replicate automatically over explicitly approved Tailscale
  links. Check `kiem sync-status --json` for confirmation and pending writes.
- Use `context`, `recall` and retry-safe `handoff` for project memory. Todo
  check and uncheck accept `--expect` to guard against stale checkbox positions.
- **Migration required.** The new transport cannot sync with iroh peers.
  Reconcile and back up first. See the [migration guide](https://github.com/tijs/kiem/blob/v0.5.0/deploy/README.md).

## 0.4.4 - 2026-12-19

- Restored iPhone and Simulator builds by updating the networking
  dependencies and linking the iOS system DNS resolver.
- Updated the sync transport to iroh 1.7.0 on macOS and iOS.

## 0.4.3 - 2026-12-19

- Piping Kiem output to a command that stops early, such as
  `kiem notes | head -n 1`, now exits quietly and successfully.
  This also works with `--json`. Other output errors still report a failure.
- Updated Rust dependencies in the app and CLI.

## 0.4.2 - 2026-09-12

- Changed: `kiem todos` and `kiem todo check`/`uncheck` now use 1-based
  checkbox indexes (1 = first checkbox), matching what the list displays.
  The CLI rejects index 0 with a clear error and converts to the core
  store's zero-based positions internally; the store and FFI indexing is
  unchanged.
- Removed: the real-network CLI sync integration test
  (`crates/kiem-cli/tests/sync_test.rs`), which routinely failed because
  iroh discovery/relay and multi-process startup timing are
  nondeterministic. Deterministic sync coverage remains: the
  `SyncEngine` integration tests in `kiem-core` and the loopback and
  pairing tests in `kiem-sync`.

## 0.4.1 - 2026-09-06

- Changed: the iOS app is no longer a stub. It now opens the same Rust-backed Kiem store, shows the note list and editor, and has an explicit pairing screen (a QR code, paste field, expiry countdown, and a shortened device id to compare with the approval prompt on the other device) that is only discoverable while the pairing sheet is open. Sync soundly pauses when the app leaves the foreground and re-arms on return, and pending edits are flushed before the process can be suspended.
- Fixed: concurrent GUI, CLI, and sync edits to the same note could silently overwrite one another. Note mutations now use Automerge version tokens and SQLite compare-and-swap protection; stale GUI drafts are rejected and retained for manual conflict resolution, while incoming sync documents merge against the latest local state and retry after races.
- Fixed: the default data directory and persisted identity/sync metadata could inherit permissive filesystem modes. Unix installations now enforce owner-only permissions for the data directory and sensitive files, repairing existing identity keys and metadata without rotating device identities.
- Fixed: simultaneous pairing or unpairing operations could lose trust-list entries or expose partially-written state. Known-peer updates are now serialized and atomically replaced.
- Added: tapping a `#hashtag` in the editor selects it in the sidebar, mirroring the project breadcrumb.

## 0.4.0 - 2026-08-28

- Added: clicking a hashtag in a note now selects that tag in the sidebar and shows its notes. Project hashtags such as `#proj/kiem_app` select the matching project, and hashtags show a pointing-hand cursor on hover.

## 0.3.1 - 2026-08-16

- Changed: pairing is now explicit. Opening Sync settings no longer makes this Mac discoverable; pairing starts from a dedicated sheet that shows the QR code, paste field, expiry countdown, and a shortened device id to compare with the approval prompt on the other device.
- Added: the initial iOS app target and test bundle stubs are now tracked, ready for the future iOS KiemKit and Pulp integrations.

## 0.3.0 - 2026-07-27

- Added: you can unpair a device you no longer have. Settings → Sync → Paired devices now has a Forget button on each device (with a confirmation), and the CLI has `kiem pair list` and `kiem pair forget <peer-id>`. A forgotten device stops syncing immediately — the live connection closes, it can no longer connect in either direction, and its name and sync state are dropped. Notes it already sent stay; pairing it again later is a normal fresh pairing.
- Changed: reconnecting to a paired device after the connection drops now resumes from where the two devices last agreed, instead of re-negotiating every note from scratch. Sync state was discarded outright on every disconnect, on the assumption that a fresh handshake is cheap — on a store with hundreds of notes it is not, because each note's opening message then has to summarise that note's entire history. What survives a disconnect is now exactly what the sync library defines as safe to reuse; a device that genuinely lost its copy still starts over, as before.

## 0.2.3 - 2026-07-25

- Fixed: the app could freeze for seconds during ordinary note actions — adding a tag, deleting, pinning, creating a note — on a store with hundreds of notes and sync running. Every call into the core ran on the main thread and waited on the same lock the background sync round holds for its whole tick, so anything landing mid-tick blocked the whole UI. Those calls now run off the main thread, and the window stays responsive while they complete. The underlying per-tick cost is unchanged, so a slow action can still take a moment — it just no longer freezes the app while it does.
- Fixed: two paired devices with a large store (hundreds of notes) could sit on "Syncing" indefinitely without anything replicating. Emptying the trash records the purged notes so peers erase them too; adopting that list on the other side removed each note from the search index one at a time, and each removal waited out the full retry budget for a lock that the ongoing sync already held. A few dozen purged notes could hold the store for over a minute, and nothing else — sync included — could get in. Those removals now go through the same batched path the rest of sync uses.
- Fixed: the lock shared between sync and everything else was unfair on macOS, so the periodic sync round could be starved for over a minute while incoming notes were being applied. It is now a fair lock, which bounds the wait to about a millisecond.
- Changed: an idle sync round on a store of ~680 notes now takes 11-16ms instead of 224-242ms. Each round used to re-read every note's document from disk just to check whether it had changed; it now checks a timestamp first and only re-reads what actually changed.
- Added: `KIEM_SYNC_TRACE_DOC=<note-id-prefix>` makes `kiem sync` print one line per sync step touching a matching note, showing which branch the sync protocol took and what it exchanged. Off by default; for diagnosing a single note that will not converge, where `KIEM_SYNC_TRACE`'s per-round view is too coarse.
- Added: `KIEM_SYNC_TRACE=1` makes `kiem sync` print per-round sync diagnostics to stderr (documents offered, frames sent and received, time spent waiting on the store lock versus working). Off by default, and intended for diagnosing a stalled sync against a large store.

## 0.2.2 - 2026-07-22

- Fixed: `kiem` could refuse to start at all — `NoteStore::open_dir` failing with "Operation not supported on socket" — the first time a new version opened a data dir where a sync daemon's `control.sock` was still on disk (e.g. after the daemon was killed rather than exiting cleanly). The one-time backup taken on a version upgrade copied every file in the data dir including that socket, and `fs::copy` can't copy a socket. Non-regular files (sockets, FIFOs) are now skipped in that backup instead of failing it.

## 0.2.1 - 2026-07-22

- Fixed: creating, editing, deleting, or restoring a note could fail with a "Something went wrong" search-index error even though the change had already saved successfully — most likely with a `kiem` CLI command and the app running against the same data dir at once. The search index is a derived, rebuildable structure; a transient index-update failure is now logged and skipped instead of failing the whole operation.

## 0.2.0 - 2026-07-22

- Added: `scripts/sync-agent/` packages `kiem sync` as a per-user launchd LaunchAgent, for running sync unattended on a headless Mac (no GUI app open, no one logged in interactively — just auto-login). `install.sh` sets it up and guards against installing alongside a running GUI app; `uninstall.sh` reverses it. See `scripts/sync-agent/README.md`.
- Fixed: the CLI and the app could both bind a P2P mesh to the same device identity at once (e.g. the GUI app open while `kiem sync` or `kiem pair` also runs) — two accept/dial loops on one identity corrupted peer discovery. Starting a mesh now takes an exclusive lock for the data dir, so a second attempt fails clearly instead of silently colliding.
- Fixed: syncing after both peers restart around the same time could take minutes instead of seconds on a store with hundreds of notes. Every note received during a sync burst was committing the search index individually (a real disk flush + reader reload each time); it now batches those commits once per sync tick instead of once per note.
- Fixed: a single hiccup during sync (e.g. a transient local error unrelated to the connection) could permanently stop syncing with that peer until the app restarted. Sync now logs and continues past a non-connection error instead of tearing down the session.
- Fixed: a fully caught-up peer in the Sync settings pane could get stuck showing "Syncing" forever. The periodic sync ticker was reporting activity on every round even when it had nothing to send; it now only reports activity when data actually goes out, and the pane re-checks the status every second so it settles back to "Connected" a couple seconds after the last real exchange.
- Fixed: long peer ids in the Sync settings no longer overflow the fixed-width window. The pane now scrolls vertically, the settings window can be resized wider, and ids are truncated in the middle with the full value available on hover.

## 0.1.0 - 2026-07-19

- Added: `kiem://note/<id>` references round-trip between the app and the terminal. Right-click a note (or multi-selection) in the app and choose "Copy Reference" to copy `kiem://note/<id>` to the pasteboard; paste it in a terminal and cmd+click to open that note in Kiem. The `kiem` CLI accepts these references anywhere it takes a note id (`show`, `edit`, `delete`, `todo`, `note set-type`, `bulk --id`, etc.). Trashed-note references open the note in the Trash filter, and the app stashes an incoming reference if the store is still starting up.
- Added: the Sync settings pane now shows a per-peer list with human-readable device names, connection status, and a transient "Syncing" indicator when traffic is flowing. You can also rename this device; the new name is sent to peers during the next handshake.
- Fixed: a pending editor edit could clobber a note body that just arrived via P2P sync or an external CLI write. The app now reloads the editor from the store when the open note changed externally and the user isn't actively typing.
- Fixed: a pending editor edit could freeze the app when an import/export started — the debounced save is now flushed before the transfer takes the store lock. The transfer's summary alert also waits for the progress sheet to fully close, so it can no longer be dropped.
- Fixed: notes in the Trash can no longer be dragged onto projects, tags, or Pinned — trashed notes only restore, matching the right-click menu. Sidebar rows that take no drops (Todo, Today, Untagged) no longer show an accepting drag cursor.
- Fixed: a panic or commit failure during a bulk import no longer leaves the store with an open transaction and search disabled — the transaction rolls back and the search index is restored.
