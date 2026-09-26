//! Caller-selected preservation requirements, enforced before publication.
use crate::{
    Format, Options, Spectrum,
    readers::{Reader, Source},
};
use anyhow::{Result, ensure};
use mzdata::{
    params::ParamDescribed,
    prelude::*,
    spectrum::{IsolationWindowState, ScanPolarity},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Loss {
    UnqualifiedCalibration,
    PrecisionReduction,
    MobilityCollapse,
    ChromatogramLoss,
    ReducedTextMetadata,
    ExperimentalProcessing,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Field {
    Polarity,
    PrecursorIsolation,
    PrecursorTarget,
    CollisionEnergy,
    PrecursorCharge,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LossPolicy {
    pub deny: Vec<Loss>,
    pub require: Vec<Field>,
}
fn label(value: impl Serialize) -> String {
    serde_json::to_value(value)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}
pub fn parse_loss(value: &str) -> Result<Loss> {
    Ok(serde_json::from_value(serde_json::Value::String(
        value.into(),
    ))?)
}
pub fn parse_field(value: &str) -> Result<Field> {
    Ok(serde_json::from_value(serde_json::Value::String(
        value.into(),
    ))?)
}
pub fn check_recipe(options: &Options) -> Result<()> {
    for loss in &options.loss_policy.deny {
        let present = match loss {
            Loss::UnqualifiedCalibration => false,
            Loss::PrecisionReduction => {
                options.mz_precision == Some(32) || options.intensity_precision == Some(32)
            }
            Loss::MobilityCollapse => options.mobility_collapse,
            Loss::ChromatogramLoss => options.format != Format::Mzml || !options.filters.is_empty(),
            Loss::ReducedTextMetadata => options.format != Format::Mzml,
            Loss::ExperimentalProcessing => options
                .filters
                .iter()
                .any(crate::filters::Filter::requires_experimental),
        };
        ensure!(!present, "Loss policy violation: forbidden {}", label(loss));
    }
    for field in &options.loss_policy.require {
        let retained = match field {
            Field::Polarity => options.format != Format::Mgf,
            Field::PrecursorIsolation | Field::PrecursorTarget | Field::CollisionEnergy => {
                options.format == Format::Mzml
            }
            Field::PrecursorCharge => true,
        };
        ensure!(
            retained,
            "Loss policy violation: output cannot retain required {}",
            label(field)
        );
    }
    Ok(())
}
pub fn check_reader(reader: &Reader, options: &Options) -> Result<()> {
    if options.loss_policy.deny.contains(&Loss::ChromatogramLoss) {
        ensure!(
            !matches!(
                reader.source,
                Source::Thermo { .. }
                    | Source::Agilent(_)
                    | Source::BrukerFrames(_)
                    | Source::Bruker { .. }
            ),
            "Loss policy violation: source chromatogram preservation is incomplete for this native reader"
        );
    }
    if options
        .loss_policy
        .deny
        .contains(&Loss::UnqualifiedCalibration)
    {
        ensure!(
            !matches!(
                reader.source,
                Source::BrukerFrames(_) | Source::Bruker { .. }
            ),
            "Loss policy violation: forbidden unqualified-calibration for Bruker export. A supported formula is not independent qualification for every acquisition"
        );
    }
    Ok(())
}
pub fn check_spectrum(spectrum: &Spectrum, options: &Options) -> Result<()> {
    if options.format != Format::Mzml && options.loss_policy.deny.contains(&Loss::MobilityCollapse)
    {
        let has_mobility = spectrum.description.acquisition.scans.iter().any(|scan| {
            scan.params()
                .iter()
                .any(|p| matches!(p.accession, Some(1002476 | 1002815 | 1001581 | 1003371)))
        }) || spectrum
            .raw_arrays()
            .is_some_and(|arrays| arrays.iter().any(|(kind, _)| kind.is_ion_mobility()));
        ensure!(
            !has_mobility,
            "Loss policy violation: text output would discard source mobility"
        );
    }

    if options
        .loss_policy
        .deny
        .contains(&Loss::UnqualifiedCalibration)
    {
        ensure!(
            !spectrum
                .params()
                .iter()
                .any(|p| p.name == "TDF calibration qualification"),
            "Loss policy violation: inherited unqualified-calibration provenance"
        );
    }
    for field in &options.loss_policy.require {
        let precursors = &spectrum.description.precursor;
        let present = match field {
            Field::Polarity => spectrum.polarity() != ScanPolarity::Unknown,
            _ if spectrum.ms_level() < 2 => true,
            Field::PrecursorTarget => {
                !precursors.is_empty()
                    && precursors.iter().all(|p| {
                        !matches!(p.isolation_window.flags, IsolationWindowState::Unknown)
                            && p.isolation_window.target.is_finite()
                            && p.isolation_window.target > 0.0
                    })
            }
            Field::PrecursorIsolation => {
                !precursors.is_empty()
                    && precursors.iter().all(|p| {
                        matches!(p.isolation_window.flags, IsolationWindowState::Complete)
                            && p.isolation_window.target.is_finite()
                            && p.isolation_window.lower_bound.is_finite()
                            && p.isolation_window.upper_bound.is_finite()
                            && p.isolation_window.lower_bound > 0.0
                            && p.isolation_window.lower_bound < p.isolation_window.target
                            && p.isolation_window.target < p.isolation_window.upper_bound
                    })
            }
            Field::CollisionEnergy => {
                !precursors.is_empty()
                    && precursors.iter().all(|p| {
                        p.activation.energy > 0.0
                            || p.activation.params().iter().any(|v| {
                                matches!(
                                    v.accession,
                                    Some(1000045 | 1000138 | 1000139 | 1002680 | 1002679)
                                ) && v.to_f64().is_ok_and(|x| x.is_finite() && x >= 0.0)
                            })
                    })
            }
            Field::PrecursorCharge => {
                !precursors.is_empty()
                    && precursors.iter().all(|p| {
                        !p.ions.is_empty()
                            && p.ions.iter().all(|i| i.charge.is_some_and(|z| z != 0))
                    })
            }
        };
        ensure!(
            present,
            "Loss policy violation: required {} absent in {}",
            label(field),
            spectrum.id()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mzdata::spectrum::{IsolationWindow, Precursor, ScanEvent, SpectrumDescription};
    fn spectrum(lower: f32, upper: f32, flags: IsolationWindowState) -> Spectrum {
        let mut d = SpectrumDescription {
            ms_level: 2,
            ..Default::default()
        };
        d.precursor.push(Precursor {
            isolation_window: IsolationWindow::new(500.0, lower, upper, flags),
            ..Default::default()
        });
        Spectrum::from_arrays_and_description(
            crate::readers::arrays64(&[100.0], &[10.0]).unwrap(),
            d,
        )
    }
    #[test]
    fn isolation_requires_finite_bilateral_bounds_and_actual_isolation() {
        let mut options = Options::default();
        options.loss_policy.require.push(Field::PrecursorIsolation);
        assert!(
            check_spectrum(
                &spectrum(499.0, 501.0, IsolationWindowState::Complete),
                &options
            )
            .is_ok()
        );
        for (lo, hi, flags) in [
            (0.0, 501.0, IsolationWindowState::Complete),
            (500.0, 501.0, IsolationWindowState::Complete),
            (499.0, 500.0, IsolationWindowState::Complete),
            (499.0, 501.0, IsolationWindowState::NoIsolation),
            (499.0, f32::INFINITY, IsolationWindowState::Complete),
        ] {
            assert!(check_spectrum(&spectrum(lo, hi, flags), &options).is_err());
        }
        options.loss_policy.require = vec![Field::PrecursorTarget];
        assert!(
            check_spectrum(&spectrum(0.0, 0.0, IsolationWindowState::Unknown), &options).is_err()
        );
        assert!(
            check_spectrum(
                &spectrum(0.0, 0.0, IsolationWindowState::Complete),
                &options
            )
            .is_ok()
        );
    }
    #[test]
    fn text_output_cannot_bypass_mobility_loss_policy() {
        let mut spectrum = spectrum(499.0, 501.0, IsolationWindowState::Complete);
        let mut scan = ScanEvent::default();
        scan.params_mut().push(crate::readers::cv(
            1002815,
            "inverse reduced ion mobility",
            1.0,
            mzdata::params::Unit::VoltSecondPerSquareCentimeter,
        ));
        spectrum.description.acquisition.scans.push(scan);
        let mut options = Options::default();
        options.loss_policy.deny.push(Loss::MobilityCollapse);
        assert!(check_spectrum(&spectrum, &options).is_ok());
        options.format = Format::Mgf;
        assert!(check_spectrum(&spectrum, &options).is_err());
    }
}
