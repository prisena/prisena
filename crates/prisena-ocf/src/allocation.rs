pub(crate) fn reserve_one<T>(items: &mut Vec<T>) -> Result<(), String> {
    items
        .try_reserve_exact(1)
        .map_err(|_| "Cannot reserve bounded Avro capture storage".into())
}
