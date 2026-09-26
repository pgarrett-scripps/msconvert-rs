use anyhow::{Context, Result, ensure};
use msconvert_rs_core::{Options, Report};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    pub timeout_seconds: u64,
    pub max_memory_mb: u64,
    pub max_temp_bytes: u64,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Fingerprint {
        input: PathBuf,
    },
    Preflight {
        input: PathBuf,
        options: Options,
        full: bool,
    },
    Convert {
        input: PathBuf,
        output: PathBuf,
        options: Options,
    },
    Inspect {
        input: PathBuf,
        options: Options,
    },
    Validate {
        input: PathBuf,
        options: Options,
    },
}
#[derive(Debug)]
pub struct WorkerFailure {
    pub code: String,
    pub message: String,
}
impl std::fmt::Display for WorkerFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for WorkerFailure {}
fn fail(code: &str, message: impl Into<String>) -> anyhow::Error {
    WorkerFailure {
        code: code.into(),
        message: message.into(),
    }
    .into()
}
pub fn error_code(error: &anyhow::Error) -> &str {
    if error.to_string().starts_with("Loss policy violation:") {
        return "LOSS_POLICY_VIOLATION";
    }
    error
        .downcast_ref::<WorkerFailure>()
        .map_or("CONVERSION_FAILED", |e| e.code.as_str())
}
fn classify(message: &str) -> &'static str {
    let lower = message.to_lowercase();
    if lower.contains("loss policy violation") {
        "LOSS_POLICY_VIOLATION"
    } else if lower.contains("limit") || lower.contains("memory allocation") {
        "RESOURCE_LIMIT"
    } else if lower.contains("unsupported")
        || lower.contains("not implemented")
        || lower.contains("requires --")
        || lower.contains("not yet qualified")
    {
        "UNSUPPORTED_CAPABILITY"
    } else if lower.contains("already exists") || lower.contains("aliases") {
        "OUTPUT_CONFLICT"
    } else {
        "INVALID_DATA"
    }
}
fn emit(value: serde_json::Value) {
    println!("{value}");
    let _ = std::io::stdout().flush();
}
pub fn entry() -> i32 {
    let result = std::panic::catch_unwind(|| -> Result<serde_json::Value> {
        let mut payload = Vec::new();
        std::io::stdin()
            .take(MAX_REQUEST_BYTES as u64 + 1)
            .read_to_end(&mut payload)?;
        ensure!(
            payload.len() <= MAX_REQUEST_BYTES,
            "Worker request exceeds protocol limit"
        );
        let request: Request = serde_json::from_slice(&payload)?;
        match &request {
            Request::Fingerprint { .. } => {}
            Request::Preflight { options, .. }
            | Request::Convert { options, .. }
            | Request::Inspect { options, .. }
            | Request::Validate { options, .. } => options.validate()?,
        }
        match request {
            Request::Fingerprint { input } => {
                Ok(serde_json::json!({"sha256": msconvert_rs_core::convert::input_digest(&input)?}))
            }
            Request::Preflight {
                input,
                options,
                full,
            } => {
                ensure!(
                    input.is_file() || input.is_dir(),
                    "Input must be a regular file or acquisition directory"
                );
                msconvert_rs_core::preflight::plan(&input, &options, full)
            }
            Request::Convert {
                input,
                output,
                options,
            } => {
                let mut progress =
                    |event: serde_json::Value| emit(serde_json::json!({"event":event}));
                let report = msconvert_rs_core::convert::convert_with_progress(
                    &input,
                    &output,
                    &options,
                    &AtomicBool::new(false),
                    &mut progress,
                )?;
                Ok(serde_json::to_value(report)?)
            }
            Request::Inspect { input, options } => {
                ensure!(
                    input.is_file() || input.is_dir(),
                    "Input must be a regular file or acquisition directory"
                );
                let reader = msconvert_rs_core::readers::Reader::open(&input, &options)?;
                Ok(serde_json::to_value(reader.inspection)?)
            }
            Request::Validate { input, options } => {
                ensure!(
                    input.is_file() || input.is_dir(),
                    "Input must be a regular file or acquisition directory"
                );
                msconvert_rs_core::convert::validate_file(&input, &options)
            }
        }
    });
    match result {
        Ok(Ok(value)) => {
            emit(serde_json::json!({"result":value}));
            0
        }
        Ok(Err(error)) => {
            let message = format!("{error:#}");
            emit(serde_json::json!({"error":{"code":classify(&message),"message":message}}));
            1
        }
        Err(_) => {
            emit(
                serde_json::json!({"error":{"code":"READER_PANIC","message":"Reader panicked. No output was published"}}),
            );
            1
        }
    }
}
fn temp_size(path: &Path) -> Result<u64> {
    let mut total = 0u64;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let metadata = fs::symlink_metadata(entry.path())?;
        ensure!(
            !metadata.file_type().is_symlink(),
            "Unexpected symlink in worker staging directory"
        );
        if metadata.is_dir() {
            total = total.saturating_add(temp_size(&entry.path())?);
        } else {
            total = total.saturating_add(metadata.len());
        }
    }
    Ok(total)
}
const MAX_REQUEST_BYTES: usize = 1024 * 1024;
const MAX_PROTOCOL_LINE: usize = 8 * 1024 * 1024;
const MAX_PROGRESS_LINE: usize = 64 * 1024;
const MAX_PROTOCOL_TOTAL: usize = 64 * 1024 * 1024;

fn read_protocol(
    source: impl Read,
    events: mpsc::SyncSender<serde_json::Value>,
    dropped: Arc<AtomicU64>,
) -> Result<serde_json::Value> {
    let mut source = BufReader::new(source);
    let mut result = None;
    let mut total = 0usize;
    loop {
        let mut line = String::new();
        let count = source
            .by_ref()
            .take(MAX_PROTOCOL_LINE as u64 + 1)
            .read_line(&mut line)?;
        if count == 0 {
            break;
        }
        total = total.saturating_add(count);
        ensure!(
            count <= MAX_PROTOCOL_LINE && line.ends_with('\n'),
            "Worker report exceeds protocol line limit"
        );
        ensure!(
            total <= MAX_PROTOCOL_TOTAL,
            "Worker output exceeds protocol total limit"
        );
        ensure!(
            result.is_none(),
            "Worker emitted data after terminal result"
        );
        let value: serde_json::Value =
            serde_json::from_str(&line).context("Invalid worker JSON")?;
        let object = value
            .as_object()
            .context("Worker message must be an object")?;
        ensure!(
            object.len() == 1,
            "Worker message must contain exactly one envelope field"
        );
        if let Some(event) = value.get("event") {
            ensure!(
                count <= MAX_PROGRESS_LINE && event.is_object(),
                "Invalid worker progress event"
            );
            match events.try_send(event.clone()) {
                Ok(()) => {}
                Err(mpsc::TrySendError::Full(_)) => {
                    dropped.fetch_add(1, Ordering::Relaxed);
                }
                Err(mpsc::TrySendError::Disconnected(_)) => {
                    anyhow::bail!("Worker progress consumer disconnected")
                }
            }
        } else {
            ensure!(
                value.get("result").is_some() || value.get("error").is_some(),
                "Unknown worker message envelope"
            );
            result = Some(value);
        }
    }
    result.context("Worker returned no terminal result")
}
fn execute(
    request: &Request,
    stage: &Path,
    limits: &Limits,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(serde_json::Value),
) -> Result<serde_json::Value> {
    if cancel.load(Ordering::Relaxed) {
        return Err(fail("CANCELLED", "Operation cancelled"));
    }
    let payload = serde_json::to_vec(request)?;
    ensure!(
        payload.len() <= MAX_REQUEST_BYTES,
        "Worker request exceeds protocol limit"
    );
    let memory_bytes = limits
        .max_memory_mb
        .checked_mul(1024 * 1024)
        .context("Memory limit is too large")?;
    let mut command = Command::new(std::env::current_exe()?);
    command
        .arg("__worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("TMPDIR", stage)
        .env("TMP", stage)
        .env("TEMP", stage);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        #[allow(clippy::useless_conversion)]
        let bytes: libc::rlim_t = memory_bytes
            .try_into()
            .context("Memory limit exceeds platform range")?;
        // Only async-signal-safe system calls run between fork and exec.
        unsafe {
            command.pre_exec(move || {
                if libc::setpgid(0, 0) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if bytes > 0 {
                    let limit = libc::rlimit {
                        rlim_cur: bytes,
                        rlim_max: bytes,
                    };
                    if libc::setrlimit(libc::RLIMIT_AS, &limit) != 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                }
                Ok(())
            });
        }
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    ensure!(
        memory_bytes == 0,
        "Process memory limits are not implemented on this platform"
    );
    let mut child = ChildGuard::new(command.spawn()?, memory_bytes)?;
    let start = Instant::now();
    let mut stdin = child.stdin.take().context("No worker stdin")?;
    let input_writer = thread::spawn(move || -> std::io::Result<()> {
        stdin.write_all(&payload)?;
        stdin.flush()
    });
    let stdout = child.stdout.take().context("No worker stdout")?;
    let stderr = child.stderr.take().context("No worker stderr")?;
    let (sender, receiver) = mpsc::sync_channel(32);
    let dropped = Arc::new(AtomicU64::new(0));
    let reader_dropped = dropped.clone();
    let mut reader = Some(thread::spawn(move || {
        read_protocol(stdout, sender, reader_dropped)
    }));
    let errors = thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut stderr = stderr;
        let mut buf = [0u8; 4096];
        while let Ok(n) = stderr.read(&mut buf) {
            if n == 0 {
                break;
            }
            let take = n.min((64 * 1024usize).saturating_sub(bytes.len()));
            bytes.extend_from_slice(&buf[..take]);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let mut terminal = None;
    let mut failure = None;
    let status = loop {
        for value in receiver.try_iter().take(32) {
            progress(value);
        }
        if reader.as_ref().is_some_and(|handle| handle.is_finished()) {
            match reader.take().unwrap().join() {
                Ok(Ok(value)) => terminal = Some(value),
                Ok(Err(error)) => failure = Some(fail("WORKER_PROTOCOL", format!("{error:#}"))),
                Err(_) => failure = Some(fail("WORKER_PROTOCOL", "Worker output reader panicked")),
            }
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if cancel.load(Ordering::Relaxed) {
            failure = Some(fail("CANCELLED", "Operation cancelled"));
        } else if limits.timeout_seconds > 0 && start.elapsed().as_secs() >= limits.timeout_seconds
        {
            failure = Some(fail("TIMEOUT", "Operation timed out"));
        } else if limits.max_temp_bytes > 0 && temp_size(stage)? > limits.max_temp_bytes {
            failure = Some(fail("TEMP_LIMIT", "Temporary storage limit exceeded"));
        }
        if failure.is_some() {
            child.terminate_tree();
            break child.wait()?;
        }
        thread::sleep(Duration::from_millis(25));
    };
    // A descendant must not retain stdout or stderr after the worker has exited.
    child.terminate_tree();
    let _ = input_writer.join();
    if let Some(reader) = reader {
        match reader.join() {
            Ok(Ok(value)) => terminal = Some(value),
            Ok(Err(error)) if failure.is_none() => {
                failure = Some(fail("WORKER_PROTOCOL", format!("{error:#}")))
            }
            Err(_) if failure.is_none() => {
                failure = Some(fail("WORKER_PROTOCOL", "Worker output reader panicked"))
            }
            _ => {}
        }
    }
    let stderr = errors.join().unwrap_or_default();
    for value in receiver.try_iter() {
        progress(value);
    }
    let dropped_count = dropped.load(Ordering::Relaxed);
    if dropped_count > 0 {
        progress(serde_json::json!({"stage":"progress_coalesced","events_dropped":dropped_count}));
    }
    if !status.success()
        && terminal.is_none()
        && failure
            .as_ref()
            .is_none_or(|e| error_code(e) == "WORKER_PROTOCOL")
    {
        let code = if stderr.contains("memory allocation") {
            "RESOURCE_LIMIT"
        } else {
            "WORKER_CRASH"
        };
        return Err(fail(
            code,
            format!("Worker exited with {status}. {}", stderr.trim()),
        ));
    }
    if let Some(error) = failure {
        return Err(error);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(fail("CANCELLED", "Operation cancelled"));
    }
    if limits.max_temp_bytes > 0 && temp_size(stage)? > limits.max_temp_bytes {
        return Err(fail("TEMP_LIMIT", "Temporary storage limit exceeded"));
    }
    let result = terminal.context("Worker returned no result")?;
    if let Some(error) = result.get("error") {
        return Err(fail(
            error["code"].as_str().unwrap_or("WORKER_FAILED"),
            error["message"].as_str().unwrap_or("Worker failed"),
        ));
    }
    ensure!(
        status.success(),
        "Worker returned a result but exited unsuccessfully"
    );
    result
        .get("result")
        .cloned()
        .context("Missing worker result")
}
pub fn fingerprint(input: &Path, limits: &Limits, cancel: &AtomicBool) -> Result<String> {
    let stage = tempfile::tempdir()?;
    let value = execute(
        &Request::Fingerprint {
            input: input.to_owned(),
        },
        stage.path(),
        limits,
        cancel,
        &mut |_| {},
    )?;
    Ok(value["sha256"]
        .as_str()
        .context("Missing fingerprint")?
        .to_owned())
}

pub fn preflight(
    input: &Path,
    options: &Options,
    full: bool,
    limits: &Limits,
    cancel: &AtomicBool,
) -> Result<serde_json::Value> {
    let stage = tempfile::tempdir()?;
    execute(
        &Request::Preflight {
            input: input.to_owned(),
            options: options.clone(),
            full,
        },
        stage.path(),
        limits,
        cancel,
        &mut |_| {},
    )
}
pub fn inspect(
    input: &Path,
    options: &Options,
    limits: &Limits,
    cancel: &AtomicBool,
) -> Result<serde_json::Value> {
    let stage = tempfile::tempdir()?;
    execute(
        &Request::Inspect {
            input: input.to_owned(),
            options: options.clone(),
        },
        stage.path(),
        limits,
        cancel,
        &mut |_| {},
    )
}
pub fn validate(
    input: &Path,
    options: &Options,
    limits: &Limits,
    cancel: &AtomicBool,
) -> Result<serde_json::Value> {
    let stage = tempfile::tempdir()?;
    execute(
        &Request::Validate {
            input: input.to_owned(),
            options: options.clone(),
        },
        stage.path(),
        limits,
        cancel,
        &mut |_| {},
    )
}
pub fn convert_isolated(
    input: &Path,
    output: &Path,
    options: &Options,
    limits: &Limits,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(serde_json::Value),
) -> Result<Report> {
    verify_destination(input, output, options.overwrite)?;
    let parent = output.parent().context("Missing destination directory")?;
    let stage = tempfile::Builder::new()
        .prefix(".msconvert-rs-")
        .tempdir_in(parent)?;
    let staged = stage
        .path()
        .join(output.file_name().context("Missing output name")?);
    let mut worker_options = options.clone();
    worker_options.overwrite = false;
    let value = execute(
        &Request::Convert {
            input: input.to_owned(),
            output: staged.clone(),
            options: worker_options,
        },
        stage.path(),
        limits,
        cancel,
        progress,
    )?;
    let mut report: Report = serde_json::from_value(value)?;
    ensure!(
        report.output == staged,
        "Worker reported an unexpected output"
    );
    if cancel.load(Ordering::Relaxed) {
        return Err(fail("CANCELLED", "Conversion cancelled"));
    }
    verify_destination(input, output, options.overwrite)?;
    ensure!(
        fs::symlink_metadata(&staged)?.file_type().is_file(),
        "Worker output must be a regular file"
    );
    ensure!(
        fs::metadata(&staged)?.len() == report.output_bytes,
        "Worker output size disagrees with report"
    );
    if options.overwrite {
        fs::rename(&staged, output)?;
    } else {
        publish_noclobber(&staged, output).map_err(|error| {
            if error
                .chain()
                .filter_map(|cause| cause.downcast_ref::<std::io::Error>())
                .any(|cause| cause.kind() == std::io::ErrorKind::AlreadyExists)
            {
                fail(
                    "OUTPUT_CONFLICT",
                    "Another operation published the output first",
                )
            } else {
                error
            }
        })?;
    }
    #[cfg(unix)]
    fs::File::open(parent)?.sync_all()?;
    report.output = output.to_owned();
    report.options = options.clone();
    Ok(report)
}
fn verify_destination(input: &Path, output: &Path, overwrite: bool) -> Result<()> {
    let input = fs::canonicalize(input)?;
    let parent = fs::canonicalize(output.parent().context("Missing destination directory")?)?;
    ensure!(
        !input.is_dir() || !parent.starts_with(&input),
        "Output must not be inside acquisition input"
    );
    if let Ok(metadata) = fs::symlink_metadata(output) {
        ensure!(
            !metadata.file_type().is_symlink(),
            "Output must not be a symlink"
        );
        ensure!(fs::canonicalize(output)? != input, "Output aliases input");
        if !overwrite {
            return Err(fail("OUTPUT_CONFLICT", "Output already exists"));
        }
        ensure!(metadata.is_file(), "Output must be a regular file");
    }
    Ok(())
}
fn publish_noclobber(source: &Path, target: &Path) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let source_c = std::ffi::CString::new(source.as_os_str().as_bytes())?;
        let target_c = std::ffi::CString::new(target.as_os_str().as_bytes())?;
        let code = unsafe {
            libc::renameat2(
                libc::AT_FDCWD,
                source_c.as_ptr(),
                libc::AT_FDCWD,
                target_c.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        if code == 0 {
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        if !matches!(
            error.raw_os_error(),
            Some(libc::ENOSYS | libc::EINVAL | libc::EOPNOTSUPP)
        ) {
            return Err(error.into());
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW};
        let source_wide: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
        let target_wide: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
        ensure!(
            !source_wide[..source_wide.len() - 1].contains(&0)
                && !target_wide[..target_wide.len() - 1].contains(&0),
            "NUL in output path"
        );
        if unsafe {
            MoveFileExW(
                source_wide.as_ptr(),
                target_wide.as_ptr(),
                MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let source_c = std::ffi::CString::new(source.as_os_str().as_bytes())?;
        let target_c = std::ffi::CString::new(target.as_os_str().as_bytes())?;
        if unsafe { libc::renamex_np(source_c.as_ptr(), target_c.as_ptr(), libc::RENAME_EXCL) } == 0
        {
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        if !matches!(error.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) {
            return Err(error.into());
        }
    }
    #[cfg(not(windows))]
    {
        fs::hard_link(source, target)
            .context("Filesystem cannot publish atomically without overwrite")?;
        fs::remove_file(source)?;
        Ok(())
    }
}
struct ChildGuard {
    child: std::process::Child,
    tree_terminated: bool,
    #[cfg(windows)]
    job: Option<windows_job::Job>,
}
impl ChildGuard {
    fn new(child: std::process::Child, memory_bytes: u64) -> Result<Self> {
        let mut guard = Self {
            child,
            tree_terminated: false,
            #[cfg(windows)]
            job: None,
        };
        #[cfg(windows)]
        {
            guard.job = Some(windows_job::Job::attach(&guard.child, memory_bytes)?);
        }
        #[cfg(not(windows))]
        {
            let _ = (&mut guard, memory_bytes);
        }
        Ok(guard)
    }
    fn terminate_tree(&mut self) {
        if self.tree_terminated {
            return;
        }
        self.tree_terminated = true;
        #[cfg(unix)]
        unsafe {
            libc::kill(-(self.child.id() as libc::pid_t), libc::SIGKILL);
        }
        #[cfg(windows)]
        {
            self.job.take();
        }
        let _ = self.child.kill();
    }
}
impl std::ops::Deref for ChildGuard {
    type Target = std::process::Child;
    fn deref(&self) -> &Self::Target {
        &self.child
    }
}
impl std::ops::DerefMut for ChildGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.child
    }
}
impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.terminate_tree();
        let _ = self.child.wait();
    }
}
#[cfg(windows)]
mod windows_job {
    use anyhow::{Context, Result};
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::JobObjects::*,
    };
    pub struct Job(HANDLE);
    impl Job {
        pub fn attach(child: &std::process::Child, memory_bytes: u64) -> Result<Self> {
            let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if handle.is_null() {
                return Err(std::io::Error::last_os_error().into());
            }
            let job = Self(handle);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if memory_bytes > 0 {
                limits.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_PROCESS_MEMORY;
                limits.ProcessMemoryLimit = memory_bytes
                    .try_into()
                    .context("Memory limit exceeds platform range")?;
            }
            let applied = unsafe {
                SetInformationJobObject(
                    handle,
                    JobObjectExtendedLimitInformation,
                    &limits as *const _ as *const _,
                    std::mem::size_of_val(&limits) as u32,
                )
            };
            if applied == 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            if unsafe { AssignProcessToJobObject(handle, child.as_raw_handle()) } == 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            Ok(job)
        }
    }
    impl Drop for Job {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn protocol(text: &[u8]) -> Result<serde_json::Value> {
        let (send, _receive) = mpsc::sync_channel(32);
        read_protocol(text, send, Arc::new(AtomicU64::new(0)))
    }
    #[test]
    fn protocol_requires_one_terminal_envelope() {
        assert!(protocol(b"{\"result\":{}}\n").is_ok());
        assert!(protocol(b"{\"result\":{}}\n{\"result\":{}}\n").is_err());
        assert!(protocol(b"{\"result\":{},\"error\":{}}\n").is_err());
        assert!(protocol(b"{\"event\":{}}\n").is_err());
        assert!(protocol(b"{\"result\":{}}").is_err());
    }
    #[test]
    fn progress_queue_is_bounded_without_blocking_terminal_result() {
        let (send, receive) = mpsc::sync_channel(1);
        let dropped = Arc::new(AtomicU64::new(0));
        let bytes = b"{\"event\":{\"stage\":\"a\"}}\n{\"event\":{\"stage\":\"b\"}}\n{\"result\":{\"ok\":true}}\n";
        let value = read_protocol(bytes.as_slice(), send, dropped.clone()).unwrap();
        assert_eq!(value["result"]["ok"], true);
        assert_eq!(receive.try_iter().count(), 1);
        assert_eq!(dropped.load(Ordering::Relaxed), 1);
    }
    #[test]
    fn large_progress_and_report_lines_are_rejected() {
        let event =
            serde_json::json!({"event":{"stage":"x".repeat(MAX_PROGRESS_LINE)}}).to_string() + "\n";
        assert!(protocol(event.as_bytes()).is_err());
        let huge = "x".repeat(MAX_PROTOCOL_LINE + 1);
        assert!(protocol(huge.as_bytes()).is_err());
    }
    #[test]
    fn publication_does_not_overwrite_existing_destination() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let target = temp.path().join("target");
        fs::write(&source, "new").unwrap();
        fs::write(&target, "existing").unwrap();
        assert!(publish_noclobber(&source, &target).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "existing");
        assert_eq!(fs::read_to_string(&source).unwrap(), "new");
    }
    #[cfg(unix)]
    #[test]
    fn process_group_cleanup_terminates_pipe_holding_descendant() {
        use std::os::unix::process::CommandExt;
        let mut command = Command::new("sh");
        command
            .args(["-c", "sleep 60 & printf '%s\\n' \"$!\"; wait"])
            .stdout(Stdio::piped());
        unsafe {
            command.pre_exec(|| {
                if libc::setpgid(0, 0) == 0 {
                    Ok(())
                } else {
                    Err(std::io::Error::last_os_error())
                }
            });
        }
        let mut child = ChildGuard::new(command.spawn().unwrap(), 0).unwrap();
        let pipe = child.stdout.take().unwrap();
        let mut reader = BufReader::new(pipe);
        let mut pid = String::new();
        reader.read_line(&mut pid).unwrap();
        assert!(pid.trim().parse::<u32>().unwrap() > 0);
        child.terminate_tree();
        child.wait().unwrap();
        let (send, receive) = mpsc::channel();
        thread::spawn(move || {
            let mut remaining = String::new();
            let value = reader.read_to_string(&mut remaining);
            let _ = send.send(value);
        });
        assert!(
            receive
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .is_ok()
        );
    }
}
