use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

const LIMITS: &str = "tools/failure-causes/legacy-limits.tsv";
const MAIN: &str = "refs/remotes/origin/main";

pub(super) type LegacyCounts<'a> = BTreeMap<&'a str, usize>;

pub(super) fn region_of(path: &str) -> Option<&str> {
    path.match_indices('/').find_map(|(index, _)| {
        let (region, remainder) = path.split_at(index);
        (remainder.starts_with("/src/") && is_region(region)).then_some(region)
    })
}

fn is_region(region: &str) -> bool {
    let mut parts = region.split('/');
    match parts.next() {
        Some("crates") => {
            parts.next().is_some_and(|name| !name.is_empty()) && parts.next().is_none()
        }
        Some("plugins") => {
            parts.next() == Some("formats")
                && parts.next().is_some_and(|id| !id.is_empty())
                && parts.next() == Some("native")
                && parts.next().is_none()
        }
        _ => false,
    }
}

fn parse_limits(contents: &str) -> Result<LegacyCounts<'_>, String> {
    let mut limits = LegacyCounts::new();
    for (index, line) in contents.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let invalid = || {
            format!(
                "{LIMITS}:{} expected a region and its legacy ceiling",
                index + 1
            )
        };
        let (region, ceiling) = line.split_once('\t').ok_or_else(invalid)?;
        if !is_region(region) {
            return Err(invalid());
        }
        let ceiling = ceiling.parse().map_err(|_| invalid())?;
        if limits.insert(region, ceiling).is_some() {
            return Err(format!("{LIMITS}:{} duplicate region {region}", index + 1));
        }
    }
    Ok(limits)
}

pub(super) fn check(root: &Path, actual: &LegacyCounts<'_>) -> Result<(), String> {
    let limits = super::read(root, Path::new(LIMITS))?;
    let limits = parse_limits(&limits)?;
    let baseline_ref = format!("{MAIN}:{}", super::BASELINE);
    let output = Command::new("git")
        .current_dir(root)
        .args(["show", &baseline_ref])
        .output()
        .map_err(|error| format!("could not run git to read {baseline_ref}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "could not read {baseline_ref}. Fetch origin/main before checking legacy ceilings. {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let baseline =
        String::from_utf8(output.stdout).map_err(|error| format!("{baseline_ref}: {error}"))?;
    let previous = super::parse_baseline(&baseline)?.legacy_counts;
    validate(actual, &limits, &previous)?;
    println!(
        "failure-causes: {} legacy sites match their regional ceilings and do not exceed origin/main",
        actual.values().sum::<usize>()
    );
    Ok(())
}

fn validate(
    actual: &LegacyCounts<'_>,
    limits: &LegacyCounts<'_>,
    previous: &LegacyCounts<'_>,
) -> Result<(), String> {
    for (&region, &count) in actual {
        let ceiling = limits.get(region).copied().unwrap_or_default();
        if count > ceiling {
            return Err(format!(
                "{region} has {count} legacy sites above its ceiling of {ceiling} in {LIMITS}"
            ));
        }
    }
    for (&region, &ceiling) in limits {
        let main_count = previous.get(region).copied().unwrap_or_default();
        if ceiling > main_count {
            return Err(format!(
                "{region} legacy ceiling would increase from {main_count} on origin/main to {ceiling}"
            ));
        }
        let count = actual.get(region).copied().unwrap_or_default();
        if ceiling > count {
            return Err(format!(
                "{region} has {count} legacy sites. Lower its ceiling from {ceiling} in {LIMITS}"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reduction_requires_lowering_the_same_regions_ceiling() {
        let previous =
            LegacyCounts::from([("crates/worker", 2), ("plugins/formats/csv/native", 1)]);
        let actual = LegacyCounts::from([("crates/worker", 1)]);
        assert!(validate(&actual, &actual, &previous).is_ok());
        assert!(
            validate(&actual, &previous, &previous)
                .unwrap_err()
                .contains("Lower its ceiling from 2")
        );
    }

    #[test]
    fn simultaneous_edits_to_both_files_cannot_raise_a_regional_ceiling() {
        let previous =
            LegacyCounts::from([("crates/worker", 1), ("plugins/formats/csv/native", 3)]);
        let actual = LegacyCounts::from([("crates/worker", 2), ("plugins/formats/csv/native", 1)]);
        assert!(
            validate(&actual, &previous, &previous)
                .unwrap_err()
                .contains("2 legacy sites above its ceiling of 1")
        );
        assert!(
            validate(&actual, &actual, &previous)
                .unwrap_err()
                .contains("increase from 1 on origin/main to 2")
        );
    }

    #[test]
    fn a_new_region_starts_at_zero_without_shared_registration() {
        let empty = LegacyCounts::new();
        let region = region_of("plugins/formats/src/native/src/lib.rs").unwrap();
        assert_eq!(region, "plugins/formats/src/native");
        assert_eq!(region_of("crates/src/src/lib.rs"), Some("crates/src"));
        let actual = LegacyCounts::from([(region, 1)]);
        assert!(validate(&empty, &empty, &empty).is_ok());
        assert!(
            validate(&actual, &empty, &empty)
                .unwrap_err()
                .contains("above its ceiling of 0")
        );
        assert!(
            validate(&actual, &actual, &empty)
                .unwrap_err()
                .contains("increase from 0")
        );
    }
}
