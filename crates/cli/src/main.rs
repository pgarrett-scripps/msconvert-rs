use anyhow::{Context, Result, ensure};
use clap::{Args, Parser, Subcommand};
use msconvert_rs_core::{Format, Options, convert, filters::Filter};
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};
mod checkpoint;
mod config;
mod worker;

#[derive(Parser)]
#[command(
    version,
    about = "Native mass spectrometry conversion with explicit data policies",
    after_help = "Examples:\n  msconvert-rs sample.raw --mzML -o output\n  msconvert-rs sample.raw --mgf --stored-centroids -o output\n  msconvert-rs input.mzML --filter 'scanTime [60,120]' --dry-run\n  msconvert-rs --filelist files.txt --jobs 2 --json\nUse --help-filter NAME for filter syntax. Configuration paths are relative to the configuration file."
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    #[arg(value_name = "INPUT")]
    inputs: Vec<PathBuf>,
    #[arg(short = 'f', long = "filelist", value_name = "FILE")]
    filelists: Vec<PathBuf>,
    #[arg(
        short = 'c',
        long,
        conflicts_with = "recipe",
        help = "Strict legacy key=value configuration"
    )]
    config: Option<PathBuf>,
    #[arg(long, help = "Execute a versioned JSON recipe")]
    recipe: Option<PathBuf>,
    #[arg(
        short = 'o',
        long = "outdir",
        alias = "output-dir",
        default_value = "."
    )]
    output: PathBuf,
    #[arg(long, help = "Override the output filename for a single acquisition")]
    outfile: Option<String>,
    #[arg(long = "mzML", alias = "mzml", group = "format")]
    mzml: bool,
    #[arg(long, group = "format")]
    mgf: bool,
    #[arg(long, group = "format")]
    ms2: bool,
    #[arg(long, group = "format")]
    ms1: bool,
    #[arg(long, value_parser=clap::value_parser!(u32).range(0..=9), help="Lossless zlib/gzip level, 0 through 9, default 6")]
    compression_level: Option<u32>,
    #[arg(short = 'z', long, conflicts_with = "no_zlib")]
    zlib: bool,
    #[arg(long)]
    no_zlib: bool,
    #[arg(short = 'g', long, help = "Gzip the complete output file")]
    gzip: bool,
    #[arg(long)]
    noindex: bool,
    #[arg(long)]
    overwrite: bool,
    #[arg(long, help = "Read stored Thermo centroids without peak picking")]
    stored_centroids: bool,
    #[arg(long)]
    allow_experimental: bool,
    #[arg(
        long,
        requires = "allow_experimental",
        help = "Explicitly allow inaccurate approximate calibration for investigation"
    )]
    allow_approximate_calibration: bool,
    #[arg(long, conflicts_with = "bruker_frames")]
    mobility_collapse: bool,
    #[arg(
        long,
        conflicts_with = "mobility_collapse",
        help = "Experimental full Bruker frame segments with mobility arrays"
    )]
    bruker_frames: bool,
    #[arg(long = "32", group = "precision")]
    precision32: bool,
    #[arg(long = "64", group = "precision")]
    precision64: bool,
    #[arg(long = "mz32", group = "mz_precision")]
    mz32: bool,
    #[arg(long = "mz64", group = "mz_precision")]
    mz64: bool,
    #[arg(long = "inten32", group = "intensity_precision")]
    inten32: bool,
    #[arg(long = "inten64", group = "intensity_precision")]
    inten64: bool,
    #[arg(long)]
    require_retention_time: bool,
    #[arg(long)]
    require_mobility: bool,
    #[arg(long, action=clap::ArgAction::Append, help="Reject a named conversion loss")]
    forbid_loss: Vec<String>,
    #[arg(long, action=clap::ArgAction::Append, help="Require metadata in every retained applicable spectrum")]
    require_field: Vec<String>,
    #[arg(
        long,
        conflicts_with = "dry_run",
        help = "Durable batch checkpoint manifest"
    )]
    checkpoint: Option<PathBuf>,
    #[arg(
        long,
        requires = "checkpoint",
        conflicts_with = "dry_run",
        help = "Resume verified work from a checkpoint"
    )]
    resume: bool,
    #[arg(long,action=clap::ArgAction::Append)]
    filter: Vec<String>,
    #[arg(long, value_name = "NAME")]
    help_filter: Option<String>,
    #[arg(
        long,
        help = "Check capabilities and print a recipe without creating outputs"
    )]
    dry_run: bool,
    #[arg(
        long,
        requires = "dry_run",
        help = "Decode all spectra during preflight instead of sampling 32"
    )]
    preflight_full: bool,
    #[arg(long)]
    report: Option<PathBuf>,
    #[arg(long,default_value_t=1,value_parser=clap::value_parser!(u16).range(1..=64))]
    jobs: u16,
    #[arg(long, help = "Stop scheduling new acquisitions after a failure")]
    fail_fast: bool,
    #[arg(long, help = "Emit structured progress events to stderr")]
    progress_jsonl: bool,
    #[command(flatten)]
    limits: LimitArgs,
    #[arg(long)]
    json: bool,
}
#[derive(Clone, Debug, Default, Args)]
struct LimitArgs {
    #[arg(
        long,
        default_value_t = 0,
        help = "Per-acquisition deadline, 0 disables"
    )]
    timeout_seconds: u64,
    #[arg(
        long,
        default_value_t = 0,
        help = "Worker memory limit in MiB (Linux address space, Windows process commit), 0 disables"
    )]
    max_memory_mb: u64,
    #[arg(
        long,
        default_value_t = 0,
        help = "Monitored worker temporary-storage limit, 0 disables"
    )]
    max_temp_bytes: u64,
    #[arg(
        long,
        default_value_t = 0,
        help = "Maximum decompressed input bytes, 0 disables"
    )]
    max_decompressed_bytes: u64,
    #[arg(
        long,
        default_value_t = 0,
        help = "Maximum decoded points per spectrum, 0 disables"
    )]
    max_peaks_per_spectrum: usize,
}
impl LimitArgs {
    fn worker(&self) -> worker::Limits {
        worker::Limits {
            timeout_seconds: self.timeout_seconds,
            max_memory_mb: self.max_memory_mb,
            max_temp_bytes: self.max_temp_bytes,
        }
    }
}
#[derive(Subcommand)]
enum Command {
    Capabilities {
        #[arg(long)]
        json: bool,
    },
    Doctor {
        #[arg(long)]
        json: bool,
    },
    Inspect {
        input: PathBuf,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        allow_experimental: bool,
        #[arg(long, requires = "allow_experimental")]
        allow_approximate_calibration: bool,
        #[arg(long)]
        mobility_collapse: bool,
        #[arg(long)]
        bruker_frames: bool,
        #[command(flatten)]
        limits: LimitArgs,
    },
    Validate {
        input: PathBuf,
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        limits: LimitArgs,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Execution {
    jobs: u16,
    fail_fast: bool,
    limits: worker::Limits,
}
impl Default for Execution {
    fn default() -> Self {
        Self {
            jobs: 1,
            fail_fast: false,
            limits: Default::default(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    schema_version: u32,
    inputs: Vec<PathBuf>,
    output_dir: PathBuf,
    #[serde(default)]
    outfile: Option<String>,
    options: Options,
    #[serde(default)]
    execution: Execution,
}
fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    if args.get(1).is_some_and(|v| v == "__worker") {
        std::process::exit(worker::entry());
    }
    let json = args.iter().any(|v| v == "--json");
    let cli = match config::expand(args) {
        Ok(args) => Cli::parse_from(args),
        Err(e) => {
            finish_error(e, json);
            return;
        }
    };
    match run(cli) {
        Ok(code) => std::process::exit(code),
        Err(e) => finish_error(e, json),
    }
}
fn finish_error(error: anyhow::Error, json: bool) {
    let code = worker::error_code(&error);
    if json {
        println!(
            "{}",
            serde_json::json!({"schema_version":1,"status":"failed","error":{"code":if code=="CONVERSION_FAILED"{"INVALID_REQUEST"}else{code},"message":format!("{error:#}")}})
        );
    }
    eprintln!("error: {error:#}");
    std::process::exit(if code == "CANCELLED" { 130 } else { 1 });
}
fn run(cli: Cli) -> Result<i32> {
    let cancel = Arc::new(AtomicBool::new(false));
    let signal = cancel.clone();
    ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))?;
    if let Some(command) = cli.command {
        let value = match command {
            Command::Capabilities { .. } => msconvert_rs_core::capabilities(),
            Command::Doctor { .. } => {
                serde_json::json!({"schema_version":1,"status":"ok","version":env!("CARGO_PKG_VERSION"),"dotnet_required":false,"docker_required":false,"platform":std::env::consts::OS,"architecture":std::env::consts::ARCH,"memory_limit_supported":cfg!(any(target_os="linux",windows)),"temporary_limit":"monitored","decompression_limit":"enforced by reader"})
            }
            Command::Inspect {
                input,
                allow_experimental,
                allow_approximate_calibration,
                mobility_collapse,
                bruker_frames,
                limits,
                ..
            } => worker::inspect(
                &input,
                &Options {
                    allow_experimental,
                    allow_approximate_calibration,
                    mobility_collapse,
                    bruker_frames,
                    max_decompressed_bytes: limits.max_decompressed_bytes,
                    max_peaks_per_spectrum: limits.max_peaks_per_spectrum,
                    ..Default::default()
                },
                &limits.worker(),
                &cancel,
            )?,
            Command::Validate { input, limits, .. } => worker::validate(
                &input,
                &Options {
                    max_decompressed_bytes: limits.max_decompressed_bytes,
                    max_peaks_per_spectrum: limits.max_peaks_per_spectrum,
                    ..Default::default()
                },
                &limits.worker(),
                &cancel,
            )?,
        };
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(0);
    }
    if let Some(name) = &cli.help_filter {
        let registry = Filter::registry();
        let entries = registry.as_array().context("Invalid filter registry")?;
        let selected: Vec<_> = entries
            .iter()
            .filter(|entry| name == "all" || entry["name"].as_str() == Some(name))
            .collect();
        ensure!(!selected.is_empty(), "Unknown filter: {name}");
        println!("{}", serde_json::to_string_pretty(&selected)?);
        return Ok(0);
    }
    let mut recipe = if let Some(path) = &cli.recipe {
        ensure!(
            cli.inputs.is_empty()
                && cli.filelists.is_empty()
                && cli.filter.is_empty()
                && cli.output == Path::new(".")
                && cli.outfile.is_none()
                && !cli.mzml
                && !cli.mgf
                && !cli.ms2
                && !cli.ms1
                && cli.compression_level.is_none()
                && !cli.zlib
                && !cli.no_zlib
                && !cli.gzip
                && !cli.noindex
                && !cli.overwrite
                && !cli.stored_centroids
                && !cli.allow_experimental
                && !cli.allow_approximate_calibration
                && !cli.mobility_collapse
                && !cli.bruker_frames
                && !cli.precision32
                && !cli.precision64
                && !cli.mz32
                && !cli.mz64
                && !cli.inten32
                && !cli.inten64
                && !cli.require_retention_time
                && !cli.require_mobility
                && cli.forbid_loss.is_empty()
                && cli.require_field.is_empty()
                && cli.jobs == 1
                && !cli.fail_fast
                && cli.limits.timeout_seconds == 0
                && cli.limits.max_memory_mb == 0
                && cli.limits.max_temp_bytes == 0
                && cli.limits.max_decompressed_bytes == 0
                && cli.limits.max_peaks_per_spectrum == 0,
            "Recipe cannot be combined with conversion or execution overrides"
        );
        let path = std::fs::canonicalize(path)?;
        let mut recipe: Recipe = serde_json::from_reader(std::fs::File::open(&path)?)?;
        ensure!(
            recipe.schema_version == 1,
            "Unsupported recipe schema version"
        );
        let parent = path.parent().context("Missing recipe parent")?;
        for input in &mut recipe.inputs {
            if input.is_relative() {
                *input = parent.join(&input);
            }
        }
        if recipe.output_dir.is_relative() {
            recipe.output_dir = parent.join(&recipe.output_dir);
        }
        recipe
    } else {
        let mut inputs = cli.inputs.clone();
        for list in &cli.filelists {
            inputs.extend(config::filelist(list)?);
        }
        let format = if cli.mgf {
            Format::Mgf
        } else if cli.ms1 {
            Format::Ms1
        } else if cli.ms2 {
            Format::Ms2
        } else {
            Format::Mzml
        };
        let precision = if cli.precision32 {
            Some(32)
        } else if cli.precision64 {
            Some(64)
        } else {
            None
        };
        let mz_precision = if cli.mz32 {
            Some(32)
        } else if cli.mz64 {
            Some(64)
        } else {
            precision
        };
        let intensity_precision = if cli.inten32 {
            Some(32)
        } else if cli.inten64 {
            Some(64)
        } else {
            precision
        };
        ensure!(
            format == Format::Mzml
                || (!cli.zlib
                    && !cli.no_zlib
                    && !cli.noindex
                    && mz_precision.is_none()
                    && intensity_precision.is_none()),
            "Array compression, indexing and binary precision options apply only to mzML"
        );
        ensure!(
            cli.compression_level.is_none() || cli.gzip || (format == Format::Mzml && !cli.no_zlib),
            "Compression level requires zlib arrays or gzip output"
        );
        Recipe {
            schema_version: 1,
            inputs,
            output_dir: cli.output.clone(),
            outfile: cli.outfile.clone(),
            options: Options {
                format,
                filters: cli
                    .filter
                    .iter()
                    .map(|v| Filter::parse(v))
                    .collect::<Result<_>>()?,
                indexed: !cli.noindex,
                zlib: !cli.no_zlib,
                gzip: cli.gzip,
                compression_level: cli.compression_level.unwrap_or(6),
                overwrite: cli.overwrite,
                stored_centroids: cli.stored_centroids,
                allow_experimental: cli.allow_experimental,
                allow_approximate_calibration: cli.allow_approximate_calibration,
                mobility_collapse: cli.mobility_collapse,
                bruker_frames: cli.bruker_frames,
                mz_precision,
                intensity_precision,
                max_decompressed_bytes: cli.limits.max_decompressed_bytes,
                max_peaks_per_spectrum: cli.limits.max_peaks_per_spectrum,
                require_retention_time: cli.require_retention_time,
                require_mobility: cli.require_mobility,
                loss_policy: msconvert_rs_core::policy::LossPolicy {
                    deny: cli
                        .forbid_loss
                        .iter()
                        .map(|v| msconvert_rs_core::policy::parse_loss(v))
                        .collect::<Result<_>>()?,
                    require: cli
                        .require_field
                        .iter()
                        .map(|v| msconvert_rs_core::policy::parse_field(v))
                        .collect::<Result<_>>()?,
                },
            },
            execution: Execution {
                jobs: cli.jobs,
                fail_fast: cli.fail_fast,
                limits: cli.limits.worker(),
            },
        }
    };
    recipe.options.validate()?;
    ensure!(
        !recipe.inputs.is_empty(),
        "Provide an input, file list or recipe"
    );
    ensure!(
        (1..=64).contains(&recipe.execution.jobs),
        "Worker count must be 1 through 64"
    );
    ensure!(
        recipe.options.allow_experimental
            || !recipe
                .options
                .filters
                .iter()
                .any(Filter::requires_experimental),
        "Experimental processing requires --allow-experimental"
    );
    ensure!(
        !recipe.options.bruker_frames
            || (!recipe.options.mobility_collapse && recipe.options.format == Format::Mzml),
        "Bruker frame export requires mzML and cannot collapse mobility"
    );
    recipe.inputs = recipe
        .inputs
        .iter()
        .map(std::fs::canonicalize)
        .collect::<std::io::Result<_>>()?;
    recipe.output_dir = convert::resolve_directory(&recipe.output_dir)?;
    if let Some(name) = &recipe.outfile {
        ensure!(
            recipe.inputs.len() == 1,
            "--outfile requires exactly one input"
        );
        ensure!(
            Path::new(name).components().count() == 1
                && matches!(
                    Path::new(name).components().next(),
                    Some(std::path::Component::Normal(_))
                ),
            "Output name must be a filename without directories"
        );
    }
    let mut outputs = Vec::new();
    for input in &recipe.inputs {
        let output = if let Some(name) = &recipe.outfile {
            recipe.output_dir.join(name)
        } else {
            convert::output_path(input, &recipe.output_dir, &recipe.options)?
        };
        ensure!(
            !outputs.contains(&output),
            "Batch inputs produce the same output: {}",
            output.display()
        );
        ensure!(
            !recipe.inputs.iter().any(|i| output.starts_with(i)),
            "Output aliases a batch input"
        );
        ensure!(
            cli.resume || recipe.options.overwrite || !output.exists(),
            "Output already exists: {}",
            output.display()
        );
        ensure!(
            !std::fs::symlink_metadata(&output).is_ok_and(|m| m.file_type().is_symlink()),
            "Refusing a symlink output"
        );
        outputs.push(output);
    }
    let report_target = cli
        .report
        .as_ref()
        .map(|path| absolute_target(path))
        .transpose()?;
    if let Some(path) = &report_target {
        ensure!(!path.exists(), "Report already exists: {}", path.display());
        ensure!(
            !outputs.contains(path) && !recipe.inputs.iter().any(|input| path.starts_with(input)),
            "Report aliases an input or conversion output"
        );
    }
    let checkpoint_target = cli
        .checkpoint
        .as_ref()
        .map(|path| absolute_target(path))
        .transpose()?;
    if let Some(path) = &checkpoint_target {
        for candidate in [path.clone(), checkpoint::lock_path(path)] {
            ensure!(
                !outputs.contains(&candidate)
                    && !recipe
                        .inputs
                        .iter()
                        .any(|input| candidate.starts_with(input))
                    && report_target.as_ref() != Some(&candidate),
                "Checkpoint or lock aliases an input, output or report"
            );
        }
    }
    if cli.dry_run {
        let mut inspections = Vec::new();
        for input in &recipe.inputs {
            inspections.push(worker::preflight(
                input,
                &recipe.options,
                cli.preflight_full,
                &recipe.execution.limits,
                &cancel,
            )?);
        }
        let blocked = inspections.iter().any(|v| v["status"] == "blocked");
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({"schema_version":1,"status":if blocked{"blocked"}else{"planned"},"recipe":recipe,"outputs":outputs,"inspections":inspections,"validation":"Explicit inspection coverage is reported per file. Conversion performs final output validation"})
            )?
        );
        return Ok(if blocked { 1 } else { 0 });
    }
    std::fs::create_dir_all(&recipe.output_dir)?;
    if let Some(path) = &report_target {
        std::fs::create_dir_all(path.parent().context("Missing report parent")?)?;
    }
    let checkpoint = Mutex::new(
        checkpoint_target
            .map(|path| {
                checkpoint::Checkpoint::open(
                    path,
                    checkpoint::Identity::new(&recipe.inputs, &outputs, &recipe.options)?,
                    cli.resume,
                )
            })
            .transpose()?,
    );
    let checkpoint_failed = AtomicBool::new(false);
    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let results = Mutex::new(vec![None; recipe.inputs.len()]);
    std::thread::scope(|scope| {
        for _ in 0..usize::from(recipe.execution.jobs).min(recipe.inputs.len()) {
            let (next, stop, results, cancel, recipe, outputs) =
                (&next, &stop, &results, &cancel, &recipe, &outputs);
            let (checkpoint, checkpoint_failed) = (&checkpoint, &checkpoint_failed);
            scope.spawn(move||loop {
                if cancel.load(Ordering::Relaxed) || stop.load(Ordering::Relaxed){break;}
                let index=next.fetch_add(1,Ordering::Relaxed);
                if index>=recipe.inputs.len(){break;}
                let input=&recipe.inputs[index];
                let output=&outputs[index];
                let mut progress=|event:serde_json::Value| {
                    if cli.progress_jsonl {eprintln!("{}",serde_json::json!({"schema_version":1,"kind":"progress","job_index":index,"input":input,"event":event}));}
                };
                progress(serde_json::json!({"stage":"started"}));
                if !cli.progress_jsonl {eprintln!("Processing {}",input.display());}
                let outcome = (|| -> Result<(msconvert_rs_core::Report, bool)> {
                    let saved = checkpoint.lock().map_err(|_| anyhow::anyhow!("Checkpoint lock poisoned"))?
                        .as_ref().map(|c| c.saved(index)).transpose()?.flatten();
                    if let Some(report) = saved
                        && checkpoint::verified(&report, &recipe.execution.limits, cancel)? {
                        return Ok((report, true));
                    }
                    Ok((worker::convert_isolated(input,output,&recipe.options,&recipe.execution.limits,cancel,&mut progress)?, false))
                })();
                let result=match outcome {
                    Ok((report, resumed))=>{
                        if !cli.progress_jsonl {eprintln!("{} {} spectra at {}", if resumed {"Verified existing"} else {"Wrote"},report.spectra_written,output.display());for warning in &report.warnings{eprintln!("warning: {warning}");}}
                        progress(serde_json::json!({"stage":"completed","spectra_written":report.spectra_written,"resumed":resumed}));
                        serde_json::json!({"status":"success","report":report,"resumed":resumed})
                    }
                    Err(error)=>{
                        if recipe.execution.fail_fast {stop.store(true,Ordering::Relaxed);}
                        let code=worker::error_code(&error);
                        if !cli.progress_jsonl {eprintln!("error: {error:#}");}
                        progress(serde_json::json!({"stage":"failed","code":code,"message":format!("{error:#}")}));
                        serde_json::json!({"status":"failed","input":input,"output":output,"error":format!("{error:#}"),"error_code":code})
                    }
                };
                let checkpoint_result = checkpoint.lock().map_err(|_| anyhow::anyhow!("Checkpoint lock poisoned"))
                    .and_then(|mut guard| guard.as_mut().map(|c| c.record(index, &result)).transpose().map(|_| ()));
                if let Err(error) = checkpoint_result {
                    checkpoint_failed.store(true, Ordering::Relaxed);
                    stop.store(true, Ordering::Relaxed);
                    eprintln!("Checkpoint update failed: {error:#}. Published outputs may require explicit reconciliation");
                }
                results.lock().expect("Batch result lock poisoned")[index]=Some(result);
            });
        }
    });
    let cancelled = cancel.load(Ordering::Relaxed);
    let results:Vec<_>=results.into_inner().map_err(|_|anyhow::anyhow!("Batch result lock poisoned"))?.into_iter().enumerate().map(|(i,result)|result.unwrap_or_else(||serde_json::json!({"status":"not_started","input":recipe.inputs[i],"output":outputs[i],"reason":if cancelled{"cancelled"}else{"fail_fast"}}))).collect();
    let success = results.iter().filter(|v| v["status"] == "success").count();
    let report = serde_json::json!({"schema_version":1,"version":env!("CARGO_PKG_VERSION"),"cancelled":cancelled,"checkpoint_failed":checkpoint_failed.load(Ordering::Relaxed),"results":results,"recipe":recipe});
    if let Some(path) = report_target {
        let mut temporary =
            tempfile::NamedTempFile::new_in(path.parent().context("Missing report parent")?)?;
        serde_json::to_writer_pretty(&mut temporary, &report)?;
        temporary.write_all(b"\n")?;
        temporary.as_file().sync_all()?;
        temporary.persist_noclobber(path)?;
    }
    if cli.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    }
    Ok(if cancelled {
        130
    } else if checkpoint_failed.load(Ordering::Relaxed) {
        1
    } else if success == results.len() {
        0
    } else if success == 0 {
        1
    } else {
        3
    })
}
fn absolute_target(path: &Path) -> Result<PathBuf> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Ok(convert::resolve_directory(parent)?
        .join(path.file_name().context("Missing report filename")?))
}
