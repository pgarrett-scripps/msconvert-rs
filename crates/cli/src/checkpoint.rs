//! Durable acquisition-level recovery. Published outputs require matching evidence.
use anyhow::{Context, Result, ensure};
use msconvert_rs_core::{Options, Report};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    inputs: Vec<PathBuf>,
    outputs: Vec<PathBuf>,
    options: Value,
    executable_sha256: String,
    version: String,
}
impl Identity {
    pub fn new(inputs: &[PathBuf], outputs: &[PathBuf], options: &Options) -> Result<Self> {
        let mut options = options.clone();
        options.overwrite = false;
        Ok(Self {
            inputs: inputs.to_vec(),
            outputs: outputs.to_vec(),
            options: serde_json::to_value(options)?,
            executable_sha256: msconvert_rs_core::convert::input_digest(&std::env::current_exe()?)?,
            version: env!("CARGO_PKG_VERSION").into(),
        })
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_version: u32,
    identity: Identity,
    results: Vec<Option<Value>>,
}
pub struct Checkpoint {
    path: PathBuf,
    manifest: Manifest,
    _lock: File,
}
pub fn lock_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".lock");
    path.with_file_name(name)
}
fn lock(path: &Path) -> Result<File> {
    ensure!(
        !fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_file()),
        "Checkpoint lock must be a regular file"
    );
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    let file = options
        .open(path)
        .context("Cannot acquire checkpoint lock")?;
    ensure!(
        file.metadata()?.file_type().is_file(),
        "Checkpoint lock must be a regular file"
    );
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        ensure!(
            unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0,
            "Checkpoint is in use by another process"
        );
    }
    #[cfg(not(any(unix, windows)))]
    anyhow::bail!("Checkpoint locking is unsupported on this platform");
    Ok(file)
}
impl Checkpoint {
    pub fn open(path: PathBuf, identity: Identity, resume: bool) -> Result<Self> {
        fs::create_dir_all(path.parent().context("Missing checkpoint parent")?)?;
        let held = lock(&lock_path(&path))?;
        ensure!(
            !fs::symlink_metadata(&path).is_ok_and(|m| !m.file_type().is_file()),
            "Checkpoint must be a regular file"
        );
        let manifest = if resume {
            let mut bytes = Vec::new();
            let mut read_options = OpenOptions::new();
            read_options.read(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                read_options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
            }
            let source = read_options
                .open(&path)
                .context("Resume checkpoint does not exist")?;
            ensure!(
                source.metadata()?.file_type().is_file(),
                "Checkpoint must be a regular file"
            );
            source.take(64 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
            ensure!(
                bytes.len() <= 64 * 1024 * 1024,
                "Checkpoint exceeds size limit"
            );
            let manifest: Manifest =
                serde_json::from_slice(&bytes).context("Invalid checkpoint")?;
            ensure!(
                manifest.schema_version == 1 && manifest.identity == identity,
                "Checkpoint recipe, input/output paths or executable changed. Start a new checkpoint instead of reusing incompatible evidence"
            );
            ensure!(
                manifest.results.len() == identity.inputs.len(),
                "Checkpoint result count differs from batch"
            );
            manifest
        } else {
            ensure!(
                !path.exists(),
                "Checkpoint already exists. Use --resume or a new checkpoint"
            );
            Manifest {
                schema_version: 1,
                results: vec![None; identity.inputs.len()],
                identity,
            }
        };
        let checkpoint = Self {
            path,
            manifest,
            _lock: held,
        };
        if !resume {
            checkpoint.persist(false)?;
        }
        Ok(checkpoint)
    }
    fn persist(&self, replace: bool) -> Result<()> {
        let parent = self.path.parent().context("Missing checkpoint parent")?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(&mut temp, &self.manifest)?;
        temp.write_all(b"\n")?;
        temp.as_file().sync_all()?;
        if replace {
            temp.persist(&self.path)?;
        } else {
            temp.persist_noclobber(&self.path)?;
        }
        #[cfg(unix)]
        File::open(parent)?.sync_all()?;
        Ok(())
    }
    pub fn record(&mut self, index: usize, value: &Value) -> Result<()> {
        self.manifest.results[index] = Some(value.clone());
        self.persist(true)
    }
    pub fn saved(&self, index: usize) -> Result<Option<Report>> {
        let Some(result) = &self.manifest.results[index] else {
            return Ok(None);
        };
        if result["status"] != "success" {
            return Ok(None);
        }
        let report: Report = serde_json::from_value(result["report"].clone())
            .context("Invalid successful checkpoint record")?;
        let mut options = report.options.clone();
        options.overwrite = false;
        ensure!(
            report.input == self.manifest.identity.inputs[index]
                && report.output == self.manifest.identity.outputs[index]
                && report.tool_version == self.manifest.identity.version
                && serde_json::to_value(options)? == self.manifest.identity.options,
            "Checkpoint record disagrees with batch identity"
        );
        Ok(Some(report))
    }
}
pub fn verified(
    report: &Report,
    limits: &crate::worker::Limits,
    cancel: &AtomicBool,
) -> Result<bool> {
    if !fs::symlink_metadata(&report.output)
        .is_ok_and(|m| m.file_type().is_file() && m.len() == report.output_bytes)
    {
        return Ok(false);
    }
    Ok(
        crate::worker::fingerprint(&report.input, limits, cancel)? == report.input_sha256
            && crate::worker::fingerprint(&report.output, limits, cancel)? == report.output_sha256,
    )
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(unix)]
    fn special_manifest_and_lock_are_rejected_before_opening() {
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.json");
        let name = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        assert!(super::lock(&path).is_err());
        let identity = super::Identity {
            inputs: vec![],
            outputs: vec![],
            options: serde_json::Value::Null,
            executable_sha256: String::new(),
            version: String::new(),
        };
        assert!(super::Checkpoint::open(path, identity, true).is_err());
    }

    #[test]
    fn exclusive_lock_is_released_on_close() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.lock");
        let held = super::lock(&path).unwrap();
        assert!(super::lock(&path).is_err());
        drop(held);
        // A concurrent fork can briefly retain the descriptor until exec closes it.
        let start = std::time::Instant::now();
        loop {
            if super::lock(&path).is_ok() {
                break;
            }
            assert!(start.elapsed() < std::time::Duration::from_secs(1));
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}
