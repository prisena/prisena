//! Pure projected-schema source quote tests, below the importer observer.
//! Constructing a full native owner/reader requires the actual original Job
//! route and remains a distinct qualification gate.
use super::*;
use crate::row_runtime::expected_schema::{Required, quote_borrowed};
use arrow_schema::{DataType, Field, Schema};
use prisena_plugin_sdk::query_funding::QueryPlanningOwner;

fn schema() -> Schema {
    Schema::new(vec![
        Field::new("id", DataType::Int64, false),
        Field::new("region", DataType::Utf8, true),
    ])
}
#[test]
fn projected_expected_quote_is_borrowed_and_charges_its_own_projection_storage() {
    let schema = schema();
    let (quotes, sample) = observed(|| {
        (
            quote_borrowed(&schema, None),
            quote_borrowed(&schema, Some(&[1, 0])),
        )
    });
    let full = quotes.0.unwrap();
    let projected = quotes.1.unwrap();
    assert_eq!((sample.count, sample.requested), (0, 0));
    assert!(
        projected.total() > full.total(),
        "a fresh projected Schema is not covered by cloning BootstrapPayment"
    );
}
#[test]
fn projected_expected_invalid_refuses_and_registered_buffer_free_quote_is_allocation_free() {
    let schema = schema();
    let ((), sample) = observed(|| {
        assert_eq!(
            quote_borrowed(&schema, Some(&[2])),
            Err(Required::Projection)
        );
        let empty = quote_borrowed(&schema, Some(&[])).unwrap();
        assert!(empty.total() > 0);
    });
    assert_eq!((sample.count, sample.requested), (0, 0));
}
#[test]
fn projected_expected_quote_uses_original_p_and_one_less_cannot_buy_the_subdivision() {
    let schema = schema();
    let quote = quote_borrowed(&schema, Some(&[1])).unwrap();
    let task = datafusion::execution::TaskContext::default();
    let controls = QueryPlanningOwner::control_bytes().unwrap();
    let short = QueryPlanningOwner::admit(&task, controls + quote.total() - 1).unwrap();
    let exact = QueryPlanningOwner::admit(&task, controls + quote.total()).unwrap();
    let (refused, sample) = observed(|| short.reserve(quote.total()));
    assert!(refused.is_err());
    assert_eq!((sample.count, sample.requested), (0, 0));
    let (paid, sample) = observed(|| exact.reserve(quote.total()));
    let paid = paid.unwrap();
    assert_eq!((sample.count, sample.requested), (0, 0));
    assert!(exact.reserve(1).is_err());
    drop(paid);
    assert!(exact.reserve(quote.total()).is_ok());
}
