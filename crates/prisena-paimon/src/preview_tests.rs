use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use datafusion::arrow::record_batch::RecordBatch;
use datafusion::arrow::util::display::array_value_to_string;
use futures_util::{FutureExt, TryStreamExt};

use super::*;
use crate::open_paimon_table;

type Rows = Vec<Vec<String>>;

async fn open(name: &str) -> PaimonSession {
    let session = open_paimon_table(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/paimon")
            .join(name),
        1,
    )
    .await
    .expect("fixture opens");
    session.ensure_snapshot_present().unwrap();
    session.ensure_live_sources_unchanged().unwrap();
    session
}

fn append_rows(rows: &mut Rows, batch: RecordBatch) {
    rows.extend((0..batch.num_rows()).map(|index| {
        batch
            .columns()
            .iter()
            .map(|column| array_value_to_string(column.as_ref(), index).unwrap())
            .collect()
    }));
}

async fn collect(mut stream: ArrowRecordBatchStream) -> Rows {
    let mut rows = Vec::new();
    while let Some(batch) = stream.next().await {
        append_rows(&mut rows, batch.expect("read succeeds"));
    }
    rows
}

async fn splits(session: &PaimonSession) -> Vec<DataSplit> {
    session
        .queryable()
        .unwrap()
        .new_read_builder()
        .new_scan()
        .plan()
        .await
        .unwrap()
        .into_splits()
}

async fn window(session: &PaimonSession, offset: usize, limit: usize) -> Rows {
    session.ensure_snapshot_present().unwrap();
    session.ensure_live_sources_unchanged().unwrap();
    let mut read = session
        .prepare_preview_read(&PaimonPreviewScope::Table)
        .await
        .unwrap();
    let mut rows = Vec::new();
    while let Some(batch) = read.stream.next().await {
        append_rows(&mut rows, batch.unwrap());
        if rows.len() >= offset + limit {
            break;
        }
    }
    drop(read);
    session.ensure_snapshot_present().unwrap();
    session.ensure_live_sources_unchanged().unwrap();
    rows.into_iter().skip(offset).take(limit).collect()
}

#[tokio::test]
async fn mixed_raw_and_merge_splits_are_lazy_even_when_the_first_is_pending() {
    let session = open("partitioned_buckets").await;
    let splits = order_preview_splits(splits(&session).await).unwrap();
    assert!(splits.iter().any(DataSplit::raw_convertible));
    assert!(splits.iter().any(|split| !split.raw_convertible()));
    let first = splits[0].serialize_split_v1().unwrap();
    let started = Arc::new(Mutex::new(Vec::new()));
    let observed = Arc::clone(&started);
    let table = session.queryable().unwrap().clone();
    let (release, ready) = tokio::sync::oneshot::channel();
    let mut ready = Some(ready);
    let mut stream = read_splits_in_order(splits, move |split| {
        observed
            .lock()
            .unwrap()
            .push(split.serialize_split_v1().unwrap());
        let native = table
            .new_read_builder()
            .new_read()?
            .to_arrow(std::slice::from_ref(&split))?;
        Ok(if let Some(ready) = ready.take() {
            stream::once(async move {
                ready.await.expect("test releases the first split");
                Ok::<_, paimon::Error>(native)
            })
            .try_flatten()
            .boxed()
        } else {
            native
        })
    });

    assert!(started.lock().unwrap().is_empty());
    assert!(stream.next().now_or_never().is_none());
    assert_eq!(*started.lock().unwrap(), vec![first]);
    release.send(()).unwrap();
    assert!(stream.next().await.unwrap().unwrap().num_rows() > 0);
    // Dropping a bounded Preview after its first batch must never even create
    // readers for the other splits, regardless of their I/O readiness.
    drop(stream);
    assert_eq!(started.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn split_errors_terminate_before_starting_later_splits() {
    let session = open("partitioned_buckets").await;
    let splits = splits(&session).await;
    for fail_at_construction in [false, true] {
        let started = Arc::new(Mutex::new(0));
        let observed = Arc::clone(&started);
        let mut stream = read_splits_in_order(splits.clone(), move |_| {
            *observed.lock().unwrap() += 1;
            let error = paimon::Error::Unsupported {
                message: "injected split failure".to_owned(),
            };
            if fail_at_construction {
                Err(error)
            } else {
                Ok(stream::once(async { Err(error) }).boxed())
            }
        });
        assert!(stream.next().await.unwrap().is_err());
        assert!(stream.next().await.is_none());
        assert_eq!(*started.lock().unwrap(), 1);
    }
}

#[tokio::test]
async fn split_order_breaks_first_file_ties_without_changing_complete_splits() {
    let session = open("append_only").await;
    let original = splits(&session).await.remove(0);
    assert!(original.data_files().len() > 2);
    let mut variant_json = serde_json::to_value(&original).unwrap();
    variant_json["data_files"]
        .as_array_mut()
        .unwrap()
        .swap(1, 2);
    let variant: DataSplit = serde_json::from_value(variant_json.clone()).unwrap();
    variant_json["row_ranges"] = serde_json::json!([{ "from": 1, "to": 2 }]);
    let range_variant: DataSplit = serde_json::from_value(variant_json).unwrap();
    let input = vec![original, variant, range_variant];
    let mut reversed = input.clone();
    reversed.reverse();
    let expected = order_preview_splits(input.clone()).unwrap();
    assert_eq!(order_preview_splits(reversed).unwrap(), expected);
    assert_eq!(expected.len(), input.len());
    assert!(input.iter().all(|split| expected.contains(split)));
}

#[tokio::test]
async fn reread_pages_keep_exact_rows_across_raw_merge_and_bucket_boundaries() {
    for (name, count) in [("partitioned_buckets", 12), ("dynamic_pk", 8)] {
        let session = open(name).await;
        let ordered = order_preview_splits(splits(&session).await).unwrap();
        let reader = session
            .queryable()
            .unwrap()
            .new_read_builder()
            .new_read()
            .unwrap();
        let mut expected = Vec::new();
        for split in &ordered {
            expected.extend(collect(reader.to_arrow(std::slice::from_ref(split)).unwrap()).await);
        }
        assert_eq!(expected.len(), count, "{name}");
        // Exercise complete windows, every split boundary, and overlapping
        // windows. Compare sequence, not a sorted population or row count.
        for limit in [1, 2, 4, count] {
            for offset in 0..=count {
                assert_eq!(
                    window(&session, offset, limit).await,
                    expected[offset..count.min(offset + limit)],
                    "{name}: offset {offset}, limit {limit}"
                );
            }
        }
    }
}

#[tokio::test]
async fn raw_multifile_splits_keep_native_file_order_and_schema_mapping() {
    for name in ["append_only", "schema_evo"] {
        let session = open(name).await;
        let ordered = order_preview_splits(splits(&session).await).unwrap();
        assert_eq!(
            ordered.len(),
            1,
            "fixture exercises one raw multifile split"
        );
        let split = &ordered[0];
        assert!(split.raw_convertible());
        assert!(split.data_files().len() > 1);
        let reader = session
            .queryable()
            .unwrap()
            .new_read_builder()
            .new_read()
            .unwrap();
        let mut expected = Vec::new();
        for file in split.data_files() {
            // This reference read is safe only for these append-only fixtures.
            // Production always passes the complete original split unchanged.
            let mut single = serde_json::to_value(split).unwrap();
            single["data_files"] = serde_json::to_value(vec![file]).unwrap();
            single["data_deletion_files"] = serde_json::Value::Null;
            let single = serde_json::from_value(single).unwrap();
            expected.extend(collect(reader.to_arrow(&[single]).unwrap()).await);
        }
        assert_eq!(window(&session, 0, 100).await, expected, "{name}");
        for offset in 0..expected.len() {
            assert_eq!(
                window(&session, offset, 1).await,
                expected[offset..offset + 1]
            );
        }
    }
}
