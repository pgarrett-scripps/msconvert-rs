//! Compare rawbridge with sage-plus-raw 0.3.0 (Thermo) and sage-plus-tdf 0.3.0 (timsTOF frames).
//!
//! Usage: `rawbridge-compare-sage-plus [--max N] FILE...` (`.raw` files and timsTOF `.d`
//! directories). Thermo: every scan up to N is read both ways with sage-plus's settings
//! (`include_profile = false`, i.e. rawbridge's default `centroid = true`) and every field
//! sage-plus uses is compared bit for bit. timsTOF: frame table, PASEF and diaPASEF tables,
//! precursors, m/z and 1/K0 scales, and the decoded frames up to N, compared by value.
//! Exits 1 on any difference.

use std::path::Path;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut max = usize::MAX;
    if let Some(i) = args.iter().position(|a| a == "--max") {
        max = args[i + 1].parse().expect("--max N");
        args.drain(i..=i + 1);
    }
    if let Some(i) = args.iter().position(|a| a == "--time") {
        args.remove(i);
        for file in &args {
            time_thermo(Path::new(file));
        }
        return;
    }
    let mut differences = 0usize;
    for file in &args {
        let path = Path::new(file);
        let n = if path.join("analysis.tsf").is_file() {
            tsf(path, max)
        } else if path.is_dir() {
            tdf(path, max)
        } else {
            thermo(path, max)
        };
        differences += n;
    }
    if differences > 0 {
        println!("FAIL: {differences} differences");
        std::process::exit(1);
    }
    println!("OK: no differences");
}

fn report(diffs: &mut usize, what: impl FnOnce() -> String) {
    *diffs += 1;
    if *diffs <= 20 {
        println!("  DIFF {}", what());
    }
}

fn thermo(path: &Path, max: usize) -> usize {
    let mut old = sage_plus_raw::SpectrumReader::open_path(path).expect("sage-plus-raw opens");
    let new = rawbridge::open(path).expect("rawbridge opens");
    let mut diffs = 0;
    if new.len() != old.num_scans() as usize {
        report(&mut diffs, || {
            format!("scan count {} vs {}", new.len(), old.num_scans())
        });
    }
    let n = new.len().min(max);
    let (mut mz, mut intensity) = (Vec::new(), Vec::new());
    let mut peaks = 0usize;
    let mut with_precursor = 0usize;
    let mut faims = 0usize;
    for idx in 0..n {
        let header = match old.read_spectrum_into(idx as u32, false, &mut mz, &mut intensity) {
            Ok(h) => h,
            Err(e) => {
                if new.get(idx).is_ok() {
                    report(&mut diffs, || {
                        format!("scan {idx}: sage-plus-raw fails ({e}), rawbridge reads it")
                    });
                }
                continue;
            }
        };
        let dropped = header.dropped_peaks;
        let r = header.into_record(Vec::new(), Vec::new());
        let s = match new.get(idx) {
            Ok(s) => s,
            Err(e) => {
                report(&mut diffs, || format!("scan {idx}: rawbridge fails: {e}"));
                continue;
            }
        };
        let _ = dropped;
        peaks += s.mz.len();
        let id = format!("controllerType=0 controllerNumber=1 scan={}", r.scan_number);
        let mut check = |field: &str, a: String, b: String| {
            if a != b {
                report(&mut diffs, || {
                    format!("scan {idx} {field}: sage-plus-raw {a} vs rawbridge {b}")
                });
            }
        };
        check("native id", id, s.native_id.clone());
        check("ms level", r.ms_level.to_string(), s.ms_level.to_string());
        check(
            "rt (s)",
            format!("{}", r.retention_time_min * 60.0),
            format!("{}", s.rt),
        );
        check(
            "filter",
            format!("{:?}", r.filter),
            format!("{:?}", s.filter_string),
        );
        check(
            "tic",
            format!("{:?}", r.total_ion_current),
            format!("{:?}", s.tic.unwrap_or(f64::NAN)),
        );
        check(
            "injection",
            format!("{:?}", r.ion_injection_time_ms),
            format!("{:?}", s.injection_time_ms),
        );
        check(
            "faims",
            format!("{:?}", r.faims_cv),
            format!("{:?}", s.faims_cv),
        );
        check(
            "centroided",
            format!(
                "{:?}",
                r.scan_mode == Some(sage_plus_raw::ScanMode::Centroid)
            ),
            format!("{:?}", s.centroided),
        );
        check(
            "polarity",
            format!("{:?}", r.polarity.map(|p| p as u8)),
            format!(
                "{:?}",
                match s.polarity {
                    rawbridge::Polarity::Negative => Some(0u8),
                    rawbridge::Polarity::Positive => Some(1u8),
                    rawbridge::Polarity::Unknown => None,
                }
            ),
        );
        check("peaks", mz.len().to_string(), s.mz.len().to_string());
        if mz
            .iter()
            .zip(&s.mz)
            .any(|(a, b)| a.to_bits() != b.to_bits())
        {
            check("m/z bits", "..".into(), "differ".into());
        }
        if intensity
            .iter()
            .zip(&s.intensity)
            .any(|(a, b)| a.to_bits() != b.to_bits())
        {
            check("intensity bits", "..".into(), "differ".into());
        }
        if s.faims_cv.is_some() {
            faims += 1;
        }
        let p = r.precursor.as_ref();
        let q = s.precursors.first();
        check(
            "precursor count",
            usize::from(p.is_some()).to_string(),
            s.precursors.len().to_string(),
        );
        if let (Some(p), Some(q)) = (p, q) {
            with_precursor += 1;
            check(
                "selected m/z",
                format!("{:?}", p.selected_mz.or(p.target_mz)),
                format!("{:?}", q.selected_mz),
            );
            check(
                "target m/z",
                format!("{:?}", p.target_mz),
                format!("{:?}", q.isolation_target_mz),
            );
            check(
                "half width",
                format!("{:?}", p.isolation_width.map(|w| w / 2.0)),
                format!("{:?}", q.isolation_lower_offset),
            );
            check(
                "charge",
                format!("{:?}", p.charge.filter(|&c| c != 0)),
                format!("{:?}", q.charge),
            );
            if p.charge == Some(0) {
                check(
                    "charge 0",
                    "Some(0)".into(),
                    format!("{:?} (rawbridge reports 0 as unknown)", q.charge),
                );
            }
            check(
                "master scan",
                format!(
                    "{:?}",
                    p.master_scan_number
                        .map(|n| format!("controllerType=0 controllerNumber=1 scan={n}"))
                ),
                format!("{:?}", q.spectrum_ref),
            );
            check(
                "collision energy",
                format!("{:?}", p.collision_energy),
                format!("{:?}", q.collision_energy),
            );
        }
        // The metadata-only path sage-plus uses for skipped MS1 scans.
        if let (Some(m), Ok(e)) = (
            sage_plus_raw::scan_metadata(old.raw(), idx as u32),
            new.get_metadata(idx),
        ) {
            check(
                "metadata rt",
                format!("{}", m.retention_time_min * 60.0),
                format!("{}", e.rt),
            );
            check(
                "metadata level",
                m.ms_level.to_string(),
                e.ms_level.to_string(),
            );
            check(
                "metadata filter",
                format!("{:?}", m.filter),
                format!("{:?}", e.filter_string),
            );
        }
    }
    println!(
        "{}: Thermo, {n} of {} scans compared ({peaks} peaks, {with_precursor} with a precursor, {faims} with FAIMS CV): {} differences",
        path.display(),
        new.len(),
        diffs
    );
    diffs
}

fn tdf(path: &Path, max: usize) -> usize {
    let old = sage_plus_tdf::TdfReader::open(path).expect("sage-plus-tdf opens");
    let new = rawbridge::bruker::open_tdf(path).expect("rawbridge opens");
    let mut diffs = 0;
    let mut same = |what: &str, a: String, b: String| {
        if a != b {
            let (a, b) = (
                a.chars().take(300).collect::<String>(),
                b.chars().take(300).collect::<String>(),
            );
            report(&mut diffs, || {
                format!("{what}: sage-plus-tdf {a} vs rawbridge {b}")
            });
        }
    };
    let old_frames: Vec<String> = old.frames().map(|f| format!("{f:?}")).collect();
    let new_frames: Vec<String> = new.frames().map(|f| format!("{f:?}")).collect();
    same("frame table", old_frames.join("\n"), new_frames.join("\n"));
    same(
        "acquisition",
        format!("{:?}", old.acquisition_type()),
        format!("{:?}", new.acquisition_type()),
    );
    same(
        "pasef",
        format!("{:?}", old.pasef_frame_msms_info().ok()),
        format!("{:?}", new.pasef_frame_msms_info().ok()),
    );
    same(
        "precursors",
        format!("{:?}", old.precursors().ok()),
        format!("{:?}", new.precursors().ok()),
    );
    same(
        "dia info",
        format!("{:?}", old.dia_frame_msms_info().ok()),
        format!("{:?}", new.dia_frame_msms_info().ok()),
    );
    same(
        "dia windows",
        format!("{:?}", old.dia_frame_msms_windows().ok()),
        format!("{:?}", new.dia_frame_msms_windows().ok()),
    );
    same(
        "mz scale",
        format!("{:?}", old.linear_mz_scale().ok()),
        format!("{:?}", new.linear_mz_scale().ok()),
    );
    same(
        "mobility scale",
        format!("{:?}", old.linear_mobility_scale().ok()),
        format!("{:?}", new.linear_mobility_scale().ok()),
    );
    same(
        "tims calibrations",
        format!("{:?}", old.tims_calibrations().ok()),
        format!("{:?}", new.tims_calibrations().ok()),
    );
    let ids: Vec<u64> = new.frames().map(|f| f.id).take(max).collect();
    let mut points = 0usize;
    for &id in &ids {
        let a = old.read_frame(id);
        let b = new.read_frame(id);
        match (a, b) {
            (Ok(a), Ok(b)) => {
                points += b.intensities.len();
                same(
                    &format!("frame {id} offsets"),
                    format!("{:?}", a.scan_offsets),
                    format!("{:?}", b.scan_offsets),
                );
                if a.tof_indices != b.tof_indices || a.intensities != b.intensities {
                    same(&format!("frame {id} peaks"), "..".into(), "differ".into());
                }
            }
            (Err(a), Err(b)) => same(&format!("frame {id} error"), a.to_string(), b.to_string()),
            (a, b) => same(
                &format!("frame {id}"),
                format!("{:?}", a.is_ok()),
                format!("{:?}", b.is_ok()),
            ),
        }
    }
    println!(
        "{}: timsTOF, {} frames ({} decoded, {points} points), {} differences",
        path.display(),
        new.frames().count(),
        ids.len(),
        diffs
    );
    diffs
}

fn tsf(path: &Path, max: usize) -> usize {
    let old = sage_plus_tdf::TsfReader::open(path).expect("sage-plus-tdf opens the TSF");
    let new = rawbridge::bruker::TsfReader::open(path).expect("rawbridge opens the TSF");
    let mut diffs = 0;
    let mut same = |what: &str, a: String, b: String| {
        if a != b {
            let (a, b) = (
                a.chars().take(300).collect::<String>(),
                b.chars().take(300).collect::<String>(),
            );
            report(&mut diffs, || {
                format!("{what}: sage-plus-tdf {a} vs rawbridge {b}")
            });
        }
    };
    let old_frames: Vec<String> = old.frames().map(|f| format!("{f:?}")).collect();
    let new_frames: Vec<String> = new.frames().map(|f| format!("{f:?}")).collect();
    same("frame table", old_frames.join("\n"), new_frames.join("\n"));
    same(
        "msms",
        format!("{:?}", old.frame_msms_info().ok()),
        format!("{:?}", new.frame_msms_info().ok()),
    );
    same(
        "mz scale",
        format!("{:?}", old.linear_mz_scale().ok()),
        format!("{:?}", new.linear_mz_scale().ok()),
    );
    let ids: Vec<u64> = new.frames().map(|f| f.id).take(max).collect();
    for &id in &ids {
        let a = old.read_line_spectrum(id).map(|s| format!("{s:?}"));
        let b = new.read_line_spectrum(id).map(|s| format!("{s:?}"));
        same(
            &format!("frame {id} line spectrum"),
            format!("{:?}", a.map_err(|e| e.to_string())),
            format!("{:?}", b.map_err(|e| e.to_string())),
        );
    }
    println!(
        "{}: TSF, {} frames ({} line spectra compared), {} differences",
        path.display(),
        new.frames().count(),
        ids.len(),
        diffs
    );
    diffs
}

/// Sequential read of every scan, sage-plus-raw's loop (buffers reused) against
/// `rawbridge::Run::spectra`; best of five, after one warm-up each.
fn time_thermo(path: &Path) {
    use std::time::Instant;
    let old_pass = || {
        let mut reader = sage_plus_raw::SpectrumReader::open_path(path).unwrap();
        let (mut mz, mut intensity) = (Vec::new(), Vec::new());
        let mut peaks = 0usize;
        for idx in 0..reader.num_scans() {
            if reader
                .read_spectrum_into(idx, false, &mut mz, &mut intensity)
                .is_ok()
            {
                peaks += mz.len();
            }
        }
        peaks
    };
    let new_pass = || {
        let run = rawbridge::open(path).unwrap();
        run.spectra()
            .filter_map(Result::ok)
            .map(|s| s.mz.len())
            .sum::<usize>()
    };
    let best = |f: &dyn Fn() -> usize| {
        let n = f();
        let mut best = f64::MAX;
        for _ in 0..5 {
            let t = Instant::now();
            assert_eq!(f(), n);
            best = best.min(t.elapsed().as_secs_f64());
        }
        (best, n)
    };
    let (a, n) = best(&old_pass);
    let (b, m) = best(&new_pass);
    assert_eq!(n, m, "peak counts");
    println!(
        "{}: sage-plus-raw {a:.3}s, rawbridge {b:.3}s ({:+.1}%), {n} peaks",
        path.display(),
        100.0 * (b - a) / a
    );
}
