//! Zero-I/O Quick Look projection for `csv-standard-v1`.

use prisena_model::CommandResult;
use prisena_model::quick_look::{QuickLookAccount, QuickLookRequest, QuickLookSubject};

/// CSV declares logical rows and columns but no physical structural layer.
/// Both CSV routes therefore address the target and receive the same explicit
/// not-applicable account.
pub fn quick_look_account(request: &QuickLookRequest) -> CommandResult<QuickLookAccount> {
    if !matches!(request.subject, QuickLookSubject::Target { .. }) {
        return Err(
            "This session is a CSV file, so it has no structural subject beneath its target"
                .to_owned(),
        );
    }
    Ok(QuickLookAccount::not_applicable(
        request.subject.clone(),
        request.detail,
        "CSV declares no physical substructure".to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_model::quick_look::{QuickLookCoverage, QuickLookDetail};

    #[test]
    fn target_is_explicitly_not_applicable_and_substructure_is_rejected() {
        let account = quick_look_account(&QuickLookRequest::new(
            QuickLookSubject::target(),
            QuickLookDetail::All,
        ))
        .unwrap();
        assert!(matches!(
            account.coverage,
            QuickLookCoverage::NotApplicable { .. }
        ));

        let error = quick_look_account(&QuickLookRequest::new(
            QuickLookSubject::ParquetRowGroup { row_group: 0 },
            QuickLookDetail::Folded,
        ))
        .unwrap_err();
        assert!(error.contains("no structural subject"));
    }
}
