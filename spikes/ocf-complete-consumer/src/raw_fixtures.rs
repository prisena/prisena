// Trusted Array fixtures isolate the PRE-normalization visitor semantics. They
// are not OCF constructors, complete-source proof or official parser acceptance.
pub(crate) fn metric_data(
    name: &str,
    keys: &[Option<i32>],
    numbers: &[Option<i64>],
    bounds: Option<&[Option<&[u8]>]>,
    present: bool,
) -> arrow_array::StructArray {
    use arrow_array::builder::{
        BinaryBuilder, Int32Builder, Int64Builder, ListBuilder, StructBuilder,
    };
    use arrow_array::{Array, ArrayRef};
    use arrow_schema::{DataType, Field};
    use std::sync::Arc;
    let value_type = if bounds.is_some() {
        DataType::Binary
    } else {
        DataType::Int64
    };
    let mut fields: Vec<Box<dyn arrow_array::builder::ArrayBuilder>> =
        vec![Box::new(Int32Builder::new())];
    fields.push(if bounds.is_some() {
        Box::new(BinaryBuilder::new())
    } else {
        Box::new(Int64Builder::new())
    });
    let mut builder = ListBuilder::new(StructBuilder::new(
        vec![
            Field::new("key", DataType::Int32, true),
            Field::new("value", value_type, true),
        ],
        fields,
    ));
    for (i, key) in keys.iter().enumerate() {
        let values = builder.values();
        values
            .field_builder::<Int32Builder>(0)
            .unwrap()
            .append_option(*key);
        if let Some(bounds) = bounds {
            values
                .field_builder::<BinaryBuilder>(1)
                .unwrap()
                .append_option(bounds[i]);
        } else {
            values
                .field_builder::<Int64Builder>(1)
                .unwrap()
                .append_option(numbers[i]);
        }
        values.append(true);
    }
    builder.append(present);
    let list = Arc::new(builder.finish()) as ArrayRef;
    arrow_array::StructArray::from(vec![(
        Arc::new(Field::new(name, list.data_type().clone(), true)),
        list,
    )])
}
