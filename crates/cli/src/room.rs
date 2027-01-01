//! A computer too small for a model says it, before a download or a long wait.
use anyhow::bail;
use local_assistant_models::ModelCard;
use sysinfo::{MemoryRefreshKind, RefreshKind, System};

/// The conversation and the work of the models, measured with the default models.
const OWN: u64 = 1_000_000_000;

pub fn check<'a>(models: impl Iterator<Item = &'a ModelCard>) -> anyhow::Result<()> {
    let refresh = RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram());
    let system = System::new_with_specifics(refresh);
    enough(
        system.map_or(0, |system| system.total_memory()),
        models.map(|model| model.bytes).sum(),
    )
}

/// Compares with the whole memory: the part free now changes, and systems count it differently.
fn enough(total: u64, models: u64) -> anyhow::Result<()> {
    // Zero: the system does not tell.
    if models > 0 && total > 0 && total < models + OWN {
        let size = |bytes: u64| bytes as f64 / 1e9;
        bail!(
            "this computer has {:.1} GB of memory, and the chosen models need {:.1} GB: choose a smaller model",
            size(total),
            size(models + OWN)
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_computer_too_small_for_the_models_refuses() {
        let error = enough(4_000_000_000, 3_200_000_000).unwrap_err();
        assert_eq!(
            error.to_string(),
            "this computer has 4.0 GB of memory, and the chosen models need 4.2 GB: choose a smaller model"
        );
        for (total, models) in [(8_000_000_000, 3_050_000_000), (500_000_000, 0), (0, 1)] {
            assert!(enough(total, models).is_ok(), "{total} {models}");
        }
    }
}
