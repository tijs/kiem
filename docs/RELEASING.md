# CLI releases

Update all three crate versions, Cargo.lock and CHANGELOG.md. Run `cargo test --workspace --locked`. Test offline edits and reconnect on disposable peers. Build Apple silicon with `cargo build --release --locked -p kiem-cli` and Linux with `cargo zigbuild --target x86_64-unknown-linux-gnu.2.36 --release --locked -p kiem-cli`. Check the Linux executable on Debian 13.

Sign the macOS binary using Developer ID Application with hardened runtime and timestamp. Submit a ZIP containing the signed binary to notarytool. Require Accepted and verify the signature before packaging. Each archive contains one executable named kiem. Use kiem-VERSION-aarch64-apple-darwin.tar.gz and kiem-VERSION-x86_64-unknown-linux-gnu.tar.gz. Generate SHA256SUMS and verify the published asset digests against it.

Tag the tested main commit and publish the archives and checksums to GitHub. Update the formula in tijs/homebrew-tap. Test install, service restart, PATH, status, project reads and recovery. Keep private data, backups, logs and signing material out of the release.
