use anyhow::{Context, Result, bail, ensure};
use std::{collections::HashSet, ffi::OsString, path::Path};

pub fn expand(arguments: Vec<OsString>) -> Result<Vec<OsString>> {
    let mut config = None;
    let mut i = 1;
    while i < arguments.len() {
        let value = arguments[i].to_string_lossy();
        if value == "--" {
            break;
        }
        let path = if value == "--config" || value == "-c" {
            i += 1;
            Some(
                arguments
                    .get(i)
                    .context("Missing configuration path")?
                    .clone(),
            )
        } else {
            value.strip_prefix("--config=").map(OsString::from)
        };
        if let Some(path) = path {
            ensure!(
                config.replace(path).is_none(),
                "Only one configuration file is allowed"
            );
        }
        i += 1;
    }
    let Some(path) = config else {
        return Ok(arguments);
    };
    let path = std::fs::canonicalize(path).context("Cannot open configuration file")?;
    let parent = path.parent().context("Missing configuration parent")?;
    let text = std::fs::read_to_string(&path)?;
    let mut injected = Vec::new();
    let mut seen = HashSet::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .with_context(|| format!("Configuration line {} must be key=value", index + 1))?;
        let key = key.trim();
        let value = unquote(value.trim());
        ensure!(!value.is_empty(), "Empty configuration value for {key}");
        ensure!(
            matches!(
                key,
                "filter" | "input" | "filelist" | "forbid-loss" | "require-field"
            ) || seen.insert(key),
            "Repeated configuration key: {key}"
        );
        match key {
            "filter" | "outfile" | "compression-level" | "forbid-loss" | "require-field" => {
                injected.push(format!("--{key}").into());
                injected.push(value.into());
            }
            "outdir" | "filelist" => {
                injected.push(format!("--{key}").into());
                injected.push(resolve(parent, value).into_os_string());
            }
            "input" => injected.push(resolve(parent, value).into_os_string()),
            "mzML"
            | "mgf"
            | "ms2"
            | "ms1"
            | "32"
            | "64"
            | "mz32"
            | "mz64"
            | "inten32"
            | "inten64"
            | "gzip"
            | "noindex"
            | "overwrite"
            | "stored-centroids"
            | "allow-experimental"
            | "allow-approximate-calibration"
            | "mobility-collapse"
            | "bruker-frames"
            | "require-retention-time"
            | "require-mobility" => match value {
                "true" | "1" | "on" => injected.push(format!("--{key}").into()),
                "false" | "0" | "off" => {}
                _ => bail!("Invalid boolean for {key}"),
            },
            "zlib" => {
                injected.push(
                    match value {
                        "true" | "1" | "on" => "--zlib",
                        "false" | "0" | "off" => "--no-zlib",
                        _ => bail!("Invalid zlib setting"),
                    }
                    .into(),
                );
            }
            _ => bail!("Unsupported configuration key: {key}"),
        }
    }
    let mut output = vec![arguments[0].clone()];
    output.extend(injected);
    output.extend(arguments.into_iter().skip(1));
    Ok(output)
}
fn unquote(value: &str) -> &str {
    if value.len() >= 2
        && ((value.starts_with('"') && value.ends_with('"'))
            || (value.starts_with('\'') && value.ends_with('\'')))
    {
        &value[1..value.len() - 1]
    } else {
        value
    }
}
fn resolve(parent: &Path, value: &str) -> std::path::PathBuf {
    let path = Path::new(value);
    if path.is_absolute() {
        path.to_owned()
    } else {
        parent.join(path)
    }
}
pub fn filelist(path: &Path) -> Result<Vec<std::path::PathBuf>> {
    let path = std::fs::canonicalize(path)?;
    let parent = path.parent().context("Missing file-list parent")?;
    let text = std::fs::read_to_string(&path)?;
    let mut inputs = Vec::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|v| !v.is_empty() && !v.starts_with('#'))
    {
        inputs.push(resolve(parent, unquote(line)));
    }
    ensure!(!inputs.is_empty(), "File list is empty: {}", path.display());
    Ok(inputs)
}
