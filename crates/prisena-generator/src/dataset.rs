//! The fixed TPC-H logical schema and a bounded stream over tpchgen's core rows.
//!
//! Decimal values never pass through floating point. The upstream generators
//! retain a process-wide deterministic text pool; rows/batches do not grow with SF.
#[cfg(feature = "parquet-writer")]
use std::collections::HashMap;
#[cfg(feature = "parquet-writer")]
use std::sync::Arc;

#[cfg(feature = "parquet-writer")]
use arrow_array::{
    ArrayRef, Date32Array, Decimal128Array, Int32Array, Int64Array, RecordBatch, StringArray,
};
#[cfg(feature = "parquet-writer")]
use arrow_schema::{DataType, Field, Schema, SchemaRef};
#[cfg(feature = "parquet-writer")]
use parquet::arrow::PARQUET_FIELD_ID_META_KEY;
use serde::Serialize;
use tpchgen::generators::*;

#[cfg(feature = "parquet-writer")]
use crate::GenerationError;
use crate::{ScaleFactor, TpchTable};

pub(crate) const BATCH_ROWS: usize = 8192;

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    Long,
    Int,
    String,
    Date,
    Decimal,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Column {
    pub name: &'static str,
    pub kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    precision: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scale: Option<i8>,
}
impl Column {
    fn new(name: &'static str, kind: Kind) -> Self {
        let decimal = matches!(kind, Kind::Decimal);
        Self {
            name,
            kind,
            precision: decimal.then_some(15),
            scale: decimal.then_some(2),
        }
    }
    #[cfg(feature = "parquet-writer")]
    pub fn arrow_type(&self) -> DataType {
        match self.kind {
            Kind::Long => DataType::Int64,
            Kind::Int => DataType::Int32,
            Kind::String => DataType::Utf8,
            Kind::Date => DataType::Date32,
            Kind::Decimal => DataType::Decimal128(15, 2),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Long(i64),
    Int(i32),
    String(String),
    Date(i32),
    Decimal(i128),
}
#[cfg_attr(not(feature = "all-writers"), allow(dead_code))]
impl Value {
    pub fn text(&self) -> String {
        match self {
            Self::Long(v) => v.to_string(),
            Self::Int(v) => v.to_string(),
            Self::String(v) => v.clone(),
            Self::Date(days) => chrono::NaiveDate::from_num_days_from_ce_opt(*days + 719_163)
                .expect("TPC-H dates fit chrono")
                .format("%Y-%m-%d")
                .to_string(),
            Self::Decimal(v) => format!(
                "{}{}.{:02}",
                if *v < 0 { "-" } else { "" },
                v.abs() / 100,
                v.abs() % 100
            ),
        }
    }
    pub fn json(&self) -> serde_json::Value {
        match self {
            Self::Long(v) => (*v).into(),
            Self::Int(v) => (*v).into(),
            _ => self.text().into(),
        }
    }
}

pub(crate) fn columns(table: TpchTable) -> Vec<Column> {
    use Kind::*;
    let fields: &[(&str, Kind)] = match table {
        TpchTable::Region => &[
            ("r_regionkey", Long),
            ("r_name", String),
            ("r_comment", String),
        ],
        TpchTable::Nation => &[
            ("n_nationkey", Long),
            ("n_name", String),
            ("n_regionkey", Long),
            ("n_comment", String),
        ],
        TpchTable::Supplier => &[
            ("s_suppkey", Long),
            ("s_name", String),
            ("s_address", String),
            ("s_nationkey", Long),
            ("s_phone", String),
            ("s_acctbal", Decimal),
            ("s_comment", String),
        ],
        TpchTable::Customer => &[
            ("c_custkey", Long),
            ("c_name", String),
            ("c_address", String),
            ("c_nationkey", Long),
            ("c_phone", String),
            ("c_acctbal", Decimal),
            ("c_mktsegment", String),
            ("c_comment", String),
        ],
        TpchTable::Part => &[
            ("p_partkey", Long),
            ("p_name", String),
            ("p_mfgr", String),
            ("p_brand", String),
            ("p_type", String),
            ("p_size", Int),
            ("p_container", String),
            ("p_retailprice", Decimal),
            ("p_comment", String),
        ],
        TpchTable::Partsupp => &[
            ("ps_partkey", Long),
            ("ps_suppkey", Long),
            ("ps_availqty", Int),
            ("ps_supplycost", Decimal),
            ("ps_comment", String),
        ],
        TpchTable::Orders => &[
            ("o_orderkey", Long),
            ("o_custkey", Long),
            ("o_orderstatus", String),
            ("o_totalprice", Decimal),
            ("o_orderdate", Date),
            ("o_orderpriority", String),
            ("o_clerk", String),
            ("o_shippriority", Int),
            ("o_comment", String),
        ],
        TpchTable::Lineitem => &[
            ("l_orderkey", Long),
            ("l_partkey", Long),
            ("l_suppkey", Long),
            ("l_linenumber", Int),
            ("l_quantity", Decimal),
            ("l_extendedprice", Decimal),
            ("l_discount", Decimal),
            ("l_tax", Decimal),
            ("l_returnflag", String),
            ("l_linestatus", String),
            ("l_shipdate", Date),
            ("l_commitdate", Date),
            ("l_receiptdate", Date),
            ("l_shipinstruct", String),
            ("l_shipmode", String),
            ("l_comment", String),
        ],
    };
    fields
        .iter()
        .map(|(name, kind)| Column::new(name, *kind))
        .collect()
}

#[cfg(any(
    feature = "parquet-writer",
    feature = "orc-writer",
    feature = "hudi-writer"
))]
pub(crate) fn primary_key(table: TpchTable) -> &'static [&'static str] {
    match table {
        TpchTable::Region => &["r_regionkey"],
        TpchTable::Nation => &["n_nationkey"],
        TpchTable::Supplier => &["s_suppkey"],
        TpchTable::Customer => &["c_custkey"],
        TpchTable::Part => &["p_partkey"],
        TpchTable::Partsupp => &["ps_partkey", "ps_suppkey"],
        TpchTable::Orders => &["o_orderkey"],
        TpchTable::Lineitem => &["l_orderkey", "l_linenumber"],
    }
}

#[cfg(feature = "parquet-writer")]
pub(crate) fn schema(table: TpchTable, field_ids: bool) -> SchemaRef {
    Arc::new(Schema::new(
        columns(table)
            .iter()
            .enumerate()
            .map(|(index, c)| {
                let field = Field::new(c.name, c.arrow_type(), false);
                if field_ids {
                    field.with_metadata(HashMap::from([(
                        PARQUET_FIELD_ID_META_KEY.to_owned(),
                        (index + 1).to_string(),
                    )]))
                } else {
                    field
                }
            })
            .collect::<Vec<_>>(),
    ))
}

pub(crate) fn rows(
    table: TpchTable,
    scale: ScaleFactor,
) -> Box<dyn Iterator<Item = Vec<Value>> + Send> {
    use Value::{Date as T, Decimal as D, Int as I, Long as L, String as S};
    let sf = scale.value();
    match table {
        TpchTable::Region => Box::new(
            RegionGenerator::new(sf, 1, 1)
                .iter()
                .map(|r| vec![L(r.r_regionkey), S(r.r_name.into()), S(r.r_comment.into())]),
        ),
        TpchTable::Nation => Box::new(NationGenerator::new(sf, 1, 1).iter().map(|r| {
            vec![
                L(r.n_nationkey),
                S(r.n_name.into()),
                L(r.n_regionkey),
                S(r.n_comment.into()),
            ]
        })),
        TpchTable::Supplier => Box::new(SupplierGenerator::new(sf, 1, 1).iter().map(|r| {
            vec![
                L(r.s_suppkey),
                S(r.s_name.to_string()),
                S(r.s_address.to_string()),
                L(r.s_nationkey),
                S(r.s_phone.to_string()),
                D(r.s_acctbal.0.into()),
                S(r.s_comment),
            ]
        })),
        TpchTable::Customer => Box::new(CustomerGenerator::new(sf, 1, 1).iter().map(|r| {
            vec![
                L(r.c_custkey),
                S(r.c_name.to_string()),
                S(r.c_address.to_string()),
                L(r.c_nationkey),
                S(r.c_phone.to_string()),
                D(r.c_acctbal.0.into()),
                S(r.c_mktsegment.into()),
                S(r.c_comment.into()),
            ]
        })),
        TpchTable::Part => Box::new(PartGenerator::new(sf, 1, 1).iter().map(|r| {
            vec![
                L(r.p_partkey),
                S(r.p_name.to_string()),
                S(r.p_mfgr.to_string()),
                S(r.p_brand.to_string()),
                S(r.p_type.into()),
                I(r.p_size),
                S(r.p_container.into()),
                D(r.p_retailprice.0.into()),
                S(r.p_comment.into()),
            ]
        })),
        TpchTable::Partsupp => Box::new(PartSuppGenerator::new(sf, 1, 1).iter().map(|r| {
            vec![
                L(r.ps_partkey),
                L(r.ps_suppkey),
                I(r.ps_availqty),
                D(r.ps_supplycost.0.into()),
                S(r.ps_comment.into()),
            ]
        })),
        TpchTable::Orders => Box::new(OrderGenerator::new(sf, 1, 1).iter().map(|r| {
            vec![
                L(r.o_orderkey),
                L(r.o_custkey),
                S(r.o_orderstatus.as_str().into()),
                D(r.o_totalprice.0.into()),
                T(r.o_orderdate.to_unix_epoch()),
                S(r.o_orderpriority.into()),
                S(r.o_clerk.to_string()),
                I(r.o_shippriority),
                S(r.o_comment.into()),
            ]
        })),
        TpchTable::Lineitem => Box::new(LineItemGenerator::new(sf, 1, 1).iter().map(|r| {
            vec![
                L(r.l_orderkey),
                L(r.l_partkey),
                L(r.l_suppkey),
                I(r.l_linenumber),
                D(i128::from(r.l_quantity) * 100),
                D(r.l_extendedprice.0.into()),
                D(r.l_discount.0.into()),
                D(r.l_tax.0.into()),
                S(r.l_returnflag.into()),
                S(r.l_linestatus.into()),
                T(r.l_shipdate.to_unix_epoch()),
                T(r.l_commitdate.to_unix_epoch()),
                T(r.l_receiptdate.to_unix_epoch()),
                S(r.l_shipinstruct.into()),
                S(r.l_shipmode.into()),
                S(r.l_comment.into()),
            ]
        })),
    }
}

#[cfg(feature = "parquet-writer")]
pub(crate) struct Batches {
    schema: SchemaRef,
    rows: Box<dyn Iterator<Item = Vec<Value>> + Send>,
}
#[cfg(feature = "parquet-writer")]
impl Batches {
    pub fn new(table: TpchTable, scale: ScaleFactor, field_ids: bool) -> Self {
        Self {
            schema: schema(table, field_ids),
            rows: rows(table, scale),
        }
    }
}
#[cfg(feature = "parquet-writer")]
impl Iterator for Batches {
    type Item = Result<RecordBatch, GenerationError>;
    fn next(&mut self) -> Option<Self::Item> {
        let rows: Vec<_> = self.rows.by_ref().take(BATCH_ROWS).collect();
        if rows.is_empty() {
            return None;
        }
        let arrays: Vec<ArrayRef> = self
            .schema
            .fields()
            .iter()
            .enumerate()
            .map(|(index, field)| match field.data_type() {
                DataType::Int64 => Arc::new(Int64Array::from_iter_values(rows.iter().map(|r| {
                    if let Value::Long(v) = r[index] {
                        v
                    } else {
                        unreachable!()
                    }
                }))) as ArrayRef,
                DataType::Int32 => Arc::new(Int32Array::from_iter_values(rows.iter().map(|r| {
                    if let Value::Int(v) = r[index] {
                        v
                    } else {
                        unreachable!()
                    }
                }))),
                DataType::Date32 => Arc::new(Date32Array::from_iter_values(rows.iter().map(|r| {
                    if let Value::Date(v) = r[index] {
                        v
                    } else {
                        unreachable!()
                    }
                }))),
                DataType::Decimal128(_, _) => Arc::new(
                    Decimal128Array::from_iter_values(rows.iter().map(|r| {
                        if let Value::Decimal(v) = r[index] {
                            v
                        } else {
                            unreachable!()
                        }
                    }))
                    .with_precision_and_scale(15, 2)
                    .expect("fixed valid decimal type"),
                ),
                DataType::Utf8 => Arc::new(StringArray::from_iter_values(rows.iter().map(|r| {
                    if let Value::String(ref v) = r[index] {
                        v.as_str()
                    } else {
                        unreachable!()
                    }
                }))),
                _ => unreachable!("fixed TPC-H schema"),
            })
            .collect();
        Some(
            RecordBatch::try_new(Arc::clone(&self.schema), arrays)
                .map_err(|e| GenerationError::new("writeFailed", e.to_string())),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_tables_have_deterministic_typed_rows_and_bounded_batches() {
        for (table, count) in TpchTable::ALL
            .into_iter()
            .zip([5, 25, 10, 150, 200, 800, 1500, 6005])
        {
            let first = rows(table, ScaleFactor::Tiny).next().unwrap();
            assert_eq!(first, rows(table, ScaleFactor::Tiny).next().unwrap());
            assert_eq!(first.len(), columns(table).len());
            #[cfg(feature = "parquet-writer")]
            {
                let mut seen = 0;
                for batch in Batches::new(table, ScaleFactor::Tiny, false) {
                    let batch = batch.unwrap();
                    assert!(batch.num_rows() <= BATCH_ROWS);
                    assert_eq!(batch.schema(), schema(table, false));
                    seen += batch.num_rows();
                }
                assert_eq!(seen, count, "{table:?}");
            }
            #[cfg(not(feature = "parquet-writer"))]
            assert_eq!(rows(table, ScaleFactor::Tiny).count(), count, "{table:?}");
        }
        let order = rows(TpchTable::Orders, ScaleFactor::Tiny).next().unwrap();
        assert_eq!(order[0], Value::Long(1));
        assert_eq!(order[4].text(), "1996-01-02");
        assert!(matches!(order[3], Value::Decimal(_)));
        assert_eq!(Value::Decimal(-1).text(), "-0.01");
        assert_eq!(Value::Decimal(100).text(), "1.00");
        // Published tpchgen reference row: this catches an accidental cents /
        // units conversion or date-offset change independently of the writer.
        let line = rows(TpchTable::Lineitem, ScaleFactor::Large)
            .next()
            .unwrap();
        assert_eq!(line[1], Value::Long(155_190));
        assert_eq!(line[4], Value::Decimal(1_700));
        assert_eq!(line[5], Value::Decimal(2_116_823));
        assert_eq!(line[6], Value::Decimal(4));
        assert_eq!(line[10].text(), "1996-03-13");
    }
}
