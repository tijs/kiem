use anyhow::Result;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
pub struct Options {
    pub data_dir: PathBuf,
    pub interval: Duration,
}
pub fn run(opts: Options) -> Result<()> {
    kiem_sync::run(&opts.data_dir, opts.interval.min(Duration::from_secs(10)))
}
pub fn print_status(dir: &Path, json: bool) -> Result<()> {
    let v = kiem_sync::status(dir)?;
    if json {
        return crate::output::print_json(&v);
    }
    outln!("Sync: {}", v["state"].as_str().unwrap_or("unknown"));
    for p in v["links"].as_array().into_iter().flatten() {
        outln!(
            "{} {}  last confirmed: {}  {}",
            p["peer_id"],
            p["state"],
            p["last_success"],
            p["last_error"].as_str().unwrap_or("")
        );
    }
    Ok(())
}
