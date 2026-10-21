use super::{fail, ReaderLimits};
use crate::{
    error::Result,
    proto::{self, CompressionKind},
    schema::RootDataType,
};
use prost::Message;
use std::{collections::HashSet, sync::Arc};

/// Exact owned messages from a caller's bounded protobuf preflight. The
/// constructor validates all interpretation-sensitive graph/range fields;
/// it performs no source I/O and does not decode protobuf bytes.
#[derive(Clone, Debug)]
pub struct CheckedMetadata {
    pub(super) file_size: u64,
    pub(super) footer: Arc<proto::Footer>,
    pub(super) stripe_footers: Vec<Arc<proto::StripeFooter>>,
    pub(super) compression: CompressionKind,
    pub(super) block_size: u64,
    retained: usize,
    pub(super) schema_work_bytes: usize,
    pub(super) calendar: proto::CalendarKind,
    tail_start: u64,
}

impl CheckedMetadata {
    pub fn try_new(
        file_size: u64,
        postscript: proto::PostScript,
        footer: proto::Footer,
        stripe_footers: Vec<proto::StripeFooter>,
        limits: &ReaderLimits,
    ) -> Result<Self> {
        let tail_start = footer.content_length.ok_or_else(|| {
            crate::error::OutOfSpecSnafu {
                msg: "ORC metadata without content_length needs an explicit captured tail boundary",
            }
            .build()
        })?;
        let declared = postscript
            .footer_length
            .unwrap_or(0)
            .checked_add(postscript.metadata_length.unwrap_or(0))
            .and_then(|value| value.checked_add(tail_start))
            .and_then(|value| value.checked_add(1))
            .ok_or_else(|| {
                crate::error::OutOfSpecSnafu {
                    msg: "ORC tail lengths overflow",
                }
                .build()
            })?;
        let postscript_length = file_size.checked_sub(declared).ok_or_else(|| {
            crate::error::OutOfSpecSnafu {
                msg: "ORC tail lengths exceed the source",
            }
            .build()
        })?;
        Self::try_new_with_tail(
            file_size,
            tail_start,
            postscript_length,
            postscript,
            footer,
            stripe_footers,
            limits,
        )
    }

    /// Preferred handoff: both framing facts come from the caller's actual
    /// bounded source reads, never by reserializing materialized protobuf.
    pub fn try_new_with_tail(
        file_size: u64,
        tail_start: u64,
        postscript_length: u64,
        postscript: proto::PostScript,
        footer: proto::Footer,
        stripe_footers: Vec<proto::StripeFooter>,
        limits: &ReaderLimits,
    ) -> Result<Self> {
        limits.validate()?;
        if !(1..=255).contains(&postscript_length)
            || postscript.encoded_len() as u64 > postscript_length
            || postscript
                .magic
                .as_deref()
                .is_some_and(|magic| magic != "ORC")
        {
            return fail("ORC PostScript length or magic disagrees with its captured framing");
        }
        let footer_length = postscript
            .footer_length
            .filter(|length| *length > 0)
            .ok_or_else(|| {
                crate::error::OutOfSpecSnafu {
                    msg: "ORC tail is missing a positive Footer length",
                }
                .build()
            })?;
        let declared = footer_length
            .checked_add(postscript.metadata_length.unwrap_or(0))
            .and_then(|value| value.checked_add(postscript_length))
            .and_then(|value| value.checked_add(1))
            .and_then(|value| value.checked_add(tail_start))
            .ok_or_else(|| {
                crate::error::OutOfSpecSnafu {
                    msg: "ORC tail lengths overflow",
                }
                .build()
            })?;
        if tail_start < 3
            || declared != file_size
            || footer
                .content_length
                .is_some_and(|value| value != tail_start)
        {
            return fail("ORC tail lengths disagree with the captured content boundary");
        }
        let compression =
            CompressionKind::try_from(postscript.compression.unwrap_or(0)).map_err(|_| {
                crate::error::OutOfSpecSnafu {
                    msg: "Unknown ORC compression codec",
                }
                .build()
            })?;
        if compression == CompressionKind::Lzo {
            return fail("ORC LZO is not admitted by the bounded reader");
        }
        if postscript.version != [0, 11] && postscript.version != [0, 12] {
            return fail("Unsupported bounded ORC file version");
        }
        if footer.encryption.is_some() || postscript.stripe_statistics_length.unwrap_or(0) != 0 {
            return fail("Encrypted ORC metadata is unsupported");
        }
        let block_size = postscript.compression_block_size.unwrap_or(256 * 1024);
        if block_size == 0 || block_size > 8 * 1024 * 1024 {
            return fail("ORC compression block size exceeds the bounded codec ceiling");
        }
        let mut retained =
            std::mem::size_of::<Self>() + footer.encoded_len() + postscript.encoded_len();
        for stripe in &stripe_footers {
            retained = retained.checked_add(stripe.encoded_len()).ok_or_else(|| {
                crate::error::OutOfSpecSnafu {
                    msg: "ORC metadata size overflows",
                }
                .build()
            })?;
        }
        validate_types(&footer.types, limits)?;
        let schema_work_bytes = schema_work(&footer.types, limits)?;
        let calendar =
            proto::CalendarKind::try_from(footer.calendar.unwrap_or(0)).map_err(|_| {
                crate::error::OutOfSpecSnafu {
                    msg: "Unknown ORC calendar kind",
                }
                .build()
            })?;
        let result = Self {
            file_size,
            footer: Arc::new(footer),
            stripe_footers: stripe_footers.into_iter().map(Arc::new).collect(),
            compression,
            block_size,
            retained,
            schema_work_bytes,
            calendar,
            tail_start,
        };
        result.validate_limits(limits)?;
        Ok(result)
    }

    pub fn file_size(&self) -> u64 {
        self.file_size
    }
    pub fn total_row_count(&self) -> u64 {
        self.footer.number_of_rows()
    }
    /// Serialized messages plus fixed checked-directory overhead. The caller
    /// accounts the already-materialized message capacities at admission.
    pub fn metadata_encoded_bytes(&self) -> usize {
        self.retained
    }

    pub fn schema(&self) -> Result<arrow::datatypes::SchemaRef> {
        Ok(Arc::new(
            RootDataType::from_proto(&self.footer.types)?
                .create_arrow_schema(&std::collections::HashMap::new()),
        ))
    }

    /// Conservative owned Arrow schema allowance for callers that cache it.
    /// Includes fixed nodes, names and nested type/Field copies.
    pub fn schema_retained_bytes_upper_bound(&self) -> u64 {
        self.schema_work_bytes as u64
    }

    /// Tighten a caller's frozen policy from already-admitted metadata without
    /// reading source bytes. Real complex files retain their base ceilings;
    /// tiny scalar files do not reserve every hypothetical maximum at once.
    pub fn reader_limits(&self, base: &ReaderLimits) -> Result<ReaderLimits> {
        self.validate_limits(base)?;
        let mut result = base.clone();
        let count = self.footer.types.len();
        let mut parents = vec![None; count];
        for (id, field) in self.footer.types.iter().enumerate() {
            for &child in &field.subtypes {
                parents[child as usize] = Some(id);
            }
        }
        let mut depth = 1usize;
        for id in 1..count {
            let mut current = Some(id);
            let mut length = 0;
            while let Some(id) = current {
                length += 1;
                current = parents[id];
            }
            depth = depth.max(length);
        }
        result.max_types = count.max(1);
        result.max_depth = depth;
        result.max_stripes = self.footer.stripes.len().max(1);
        result.max_metadata_bytes = self.retained;
        let flat = self.footer.types.iter().skip(1).all(|field| {
            !matches!(
                field.kind(),
                proto::r#type::Kind::Struct
                    | proto::r#type::Kind::List
                    | proto::r#type::Kind::Map
                    | proto::r#type::Kind::Union
            )
        });
        let mut total_streams = 0usize;
        let mut stored_stream = 0usize;
        let mut stored_stripe = 0usize;
        let mut decoded_stream = 0usize;
        let mut decoded_stripe = 0usize;
        let mut dictionary_entries = 0usize;
        let mut dictionary_bytes = 0usize;
        let mut decoder_bytes = 0usize;
        let mut value_bytes = 0usize;
        let mut batch_bytes = 0usize;
        let mut max_rows = 0usize;
        for (info, stripe) in self.footer.stripes.iter().zip(&self.stripe_footers) {
            total_streams += stripe.streams.len();
            let rows = usize::try_from(info.number_of_rows())
                .unwrap_or(usize::MAX)
                .min(base.batch_rows);
            max_rows = max_rows.max(rows);
            let mut data = vec![0usize; count];
            let mut dictionary = vec![0usize; count];
            let mut stored = 0usize;
            let mut decoded = 0usize;
            for stream in &stripe.streams {
                let kind = stream.kind();
                if matches!(
                    kind,
                    proto::stream::Kind::RowIndex
                        | proto::stream::Kind::BloomFilter
                        | proto::stream::Kind::BloomFilterUtf8
                ) {
                    continue;
                }
                let length = usize::try_from(stream.length()).unwrap_or(usize::MAX);
                stored_stream = stored_stream.max(length);
                stored = stored.saturating_add(length);
                // Every nonempty ORC chunk takes at least3header+1payload
                // bytes. The declared decoded block ceiling bounds its output.
                let upper = if self.compression == CompressionKind::None {
                    length.min(base.max_decoded_stream_bytes)
                } else {
                    (length / 4)
                        .saturating_mul(self.block_size as usize)
                        .min(base.max_decoded_stream_bytes)
                };
                decoded_stream = decoded_stream.max(upper);
                decoded = decoded.saturating_add(upper);
                if kind == proto::stream::Kind::Data {
                    data[stream.column() as usize] = upper;
                }
                if kind == proto::stream::Kind::DictionaryData {
                    dictionary[stream.column() as usize] = upper;
                    dictionary_bytes = dictionary_bytes.max(upper);
                }
            }
            stored_stripe = stored_stripe.max(stored);
            decoded_stripe = decoded_stripe.max(decoded);
            let mut initialization = self
                .schema_work_bytes
                .saturating_add(count.saturating_sub(1).saturating_mul(32 * 1024));
            let mut batch = count
                .saturating_sub(1)
                .saturating_mul(rows)
                .saturating_mul(64);
            for (id, encoding) in stripe.columns.iter().enumerate() {
                dictionary_entries =
                    dictionary_entries.max(encoding.dictionary_size.unwrap_or(0) as usize);
                let dictionary_encoded = matches!(
                    encoding.kind(),
                    proto::column_encoding::Kind::Dictionary
                        | proto::column_encoding::Kind::DictionaryV2
                );
                if dictionary_encoded {
                    initialization = initialization
                        .saturating_add(
                            (encoding.dictionary_size.unwrap_or(0) as usize).saturating_mul(64),
                        )
                        .saturating_add(dictionary[id].saturating_mul(2));
                }
                if matches!(
                    self.footer.types[id].kind(),
                    proto::r#type::Kind::String
                        | proto::r#type::Kind::Varchar
                        | proto::r#type::Kind::Char
                        | proto::r#type::Kind::Binary
                ) {
                    let source = if dictionary_encoded {
                        dictionary[id]
                    } else {
                        data[id]
                    };
                    value_bytes = value_bytes.max(source);
                    if flat {
                        let bytes = if dictionary_encoded {
                            source.min(base.max_value_bytes).saturating_mul(rows)
                        } else {
                            source.min(base.max_value_bytes.saturating_mul(rows))
                        };
                        batch = batch.saturating_add(bytes.saturating_mul(2));
                    }
                }
            }
            decoder_bytes = decoder_bytes.max(initialization);
            batch_bytes = batch_bytes.max(batch);
        }
        result.batch_rows = max_rows.max(1);
        result.max_streams = total_streams.max(1);
        result.max_stored_stream_bytes = stored_stream.max(1).min(base.max_stored_stream_bytes);
        result.max_stored_stripe_bytes = stored_stripe.max(1).min(base.max_stored_stripe_bytes);
        result.max_decoded_stream_bytes = decoded_stream.max(1).min(base.max_decoded_stream_bytes);
        result.max_decoded_stripe_bytes = decoded_stripe.max(1).min(base.max_decoded_stripe_bytes);
        result.max_dictionary_entries = dictionary_entries.max(1).min(base.max_dictionary_entries);
        result.max_dictionary_bytes = dictionary_bytes.max(1).min(base.max_dictionary_bytes);
        result.max_dictionary_retained_bytes = decoder_bytes
            .max(self.schema_work_bytes)
            .min(base.max_dictionary_retained_bytes);
        result.max_value_bytes = value_bytes.max(1).min(base.max_value_bytes);
        if flat {
            result.max_batch_bytes = batch_bytes.max(1).min(base.max_batch_bytes);
            if self.footer.types.iter().skip(1).all(|field| {
                !matches!(
                    field.kind(),
                    proto::r#type::Kind::String
                        | proto::r#type::Kind::Varchar
                        | proto::r#type::Kind::Char
                        | proto::r#type::Kind::Binary
                )
            }) {
                result.max_batch_values = result.batch_rows;
            }
        }
        result.validate()?;
        self.validate_limits(&result)?;
        Ok(result)
    }

    /// Capacity account of the exact owned handoff, including each Arc header
    /// and collection's spare capacity. It excludes allocator/kernel overhead.
    pub fn retained_bytes(&self) -> u64 {
        use std::mem::size_of;
        let footer = &self.footer;
        let mut bytes = size_of::<Self>()
            + size_of::<proto::Footer>()
            + 2 * size_of::<usize>()
            + footer.stripes.capacity() * size_of::<proto::StripeInformation>()
            + footer.types.capacity() * size_of::<proto::Type>()
            + footer.metadata.capacity() * size_of::<proto::UserMetadataItem>()
            + footer.statistics.capacity() * size_of::<proto::ColumnStatistics>()
            + self.stripe_footers.capacity() * size_of::<Arc<proto::StripeFooter>>();
        for field in &footer.types {
            bytes += field.subtypes.capacity() * size_of::<u32>()
                + field.field_names.capacity() * size_of::<String>()
                + field.attributes.capacity() * size_of::<proto::StringPair>();
            bytes += field
                .field_names
                .iter()
                .map(String::capacity)
                .sum::<usize>();
            for attribute in &field.attributes {
                bytes += attribute.key.as_ref().map_or(0, String::capacity)
                    + attribute.value.as_ref().map_or(0, String::capacity);
            }
        }
        for stripe in &footer.stripes {
            bytes += stripe.encrypted_local_keys.capacity() * size_of::<Vec<u8>>();
        }
        for item in &footer.metadata {
            bytes += item.name.as_ref().map_or(0, String::capacity)
                + item.value.as_ref().map_or(0, Vec::capacity);
        }
        bytes += footer.software_version.as_ref().map_or(0, String::capacity);
        for statistic in &footer.statistics {
            if let Some(string) = &statistic.string_statistics {
                bytes += [
                    &string.minimum,
                    &string.maximum,
                    &string.lower_bound,
                    &string.upper_bound,
                ]
                .into_iter()
                .map(|value| value.as_ref().map_or(0, String::capacity))
                .sum::<usize>();
            }
            if let Some(decimal) = &statistic.decimal_statistics {
                bytes += [&decimal.minimum, &decimal.maximum, &decimal.sum]
                    .into_iter()
                    .map(|value| value.as_ref().map_or(0, String::capacity))
                    .sum::<usize>();
            }
            if let Some(bucket) = &statistic.bucket_statistics {
                bytes += bucket.count.capacity() * size_of::<u64>();
            }
        }
        for stripe in &self.stripe_footers {
            bytes += size_of::<proto::StripeFooter>()
                + 2 * size_of::<usize>()
                + stripe.streams.capacity() * size_of::<proto::Stream>()
                + stripe.columns.capacity() * size_of::<proto::ColumnEncoding>()
                + stripe.encryption.capacity() * size_of::<proto::StripeEncryptionVariant>()
                + stripe.writer_timezone.as_ref().map_or(0, String::capacity);
        }
        bytes as u64
    }

    pub(super) fn validate_limits(&self, limits: &ReaderLimits) -> Result<()> {
        let footer = &self.footer;
        if self.file_size < 4
            || self.retained > limits.max_metadata_bytes
            || footer.types.is_empty()
            || footer.types.len() > limits.max_types
            || footer.stripes.len() > limits.max_stripes
            || footer.stripes.len() != self.stripe_footers.len()
        {
            return fail("ORC checked metadata exceeds its source/schema/stripe/byte limits");
        }
        validate_types(&footer.types, limits)?;
        schema_work(&footer.types, limits)?;
        // Safe only after graph validation; this also checks ORC-to-Arrow
        // precision/type compatibility before a decoder indexes its children.
        RootDataType::from_proto(&footer.types)?;
        let mut end = footer.header_length.unwrap_or(3);
        if end < 3 || end > self.file_size {
            return fail("ORC header extent is invalid");
        }
        let content_end = self.tail_start;
        if content_end < end || content_end > self.file_size {
            return fail("ORC content extent is invalid");
        }
        let mut rows = 0u64;
        let mut total_streams = 0usize;
        for (info, stripe) in footer.stripes.iter().zip(&self.stripe_footers) {
            if info.offset.is_none()
                || info.index_length.is_none()
                || info.data_length.is_none()
                || info.footer_length.is_none()
                || info.number_of_rows.is_none()
                || info.offset() < end
                || !info.encrypted_local_keys.is_empty()
                || info.encrypt_stripe_id.is_some()
                || !stripe.encryption.is_empty()
            {
                return fail("Invalid, overlapping or encrypted ORC stripe directory");
            }
            let index_end = extent(info.offset(), info.index_length(), content_end)?;
            let data_end = extent(index_end, info.data_length(), content_end)?;
            end = extent(data_end, info.footer_length(), content_end)?;
            rows = rows.checked_add(info.number_of_rows()).ok_or_else(|| {
                crate::error::OutOfSpecSnafu {
                    msg: "ORC row-count sum overflows",
                }
                .build()
            })?;
            usize::try_from(info.number_of_rows()).map_err(|_| {
                crate::error::OutOfSpecSnafu {
                    msg: "ORC stripe row count does not fit this platform",
                }
                .build()
            })?;
            total_streams = total_streams
                .checked_add(stripe.streams.len())
                .ok_or_else(|| {
                    crate::error::OutOfSpecSnafu {
                        msg: "ORC stream count overflows",
                    }
                    .build()
                })?;
            if total_streams > limits.max_streams || stripe.columns.len() != footer.types.len() {
                return fail("ORC stripe stream/encoding dimensions exceed their limits");
            }
            let mut seen = HashSet::new();
            let mut position = info.offset();
            let mut stored = 0usize;
            for stream in &stripe.streams {
                let kind =
                    proto::stream::Kind::try_from(stream.kind.unwrap_or(0)).map_err(|_| {
                        crate::error::OutOfSpecSnafu {
                            msg: "Unknown ORC stream kind",
                        }
                        .build()
                    })?;
                if stream.column.is_none()
                    || stream.length.is_none()
                    || stream.column() as usize >= footer.types.len()
                    || !seen.insert((stream.column(), kind))
                {
                    return fail("Invalid or duplicate ORC stream column/kind");
                }
                let index = matches!(
                    kind,
                    proto::stream::Kind::RowIndex
                        | proto::stream::Kind::BloomFilter
                        | proto::stream::Kind::BloomFilterUtf8
                );
                if matches!(
                    kind,
                    proto::stream::Kind::EncryptedIndex
                        | proto::stream::Kind::EncryptedData
                        | proto::stream::Kind::StripeStatistics
                        | proto::stream::Kind::FileStatistics
                ) {
                    return fail("Unsupported encrypted or virtual ORC stream");
                }
                if (index && position > index_end) || (!index && position < index_end) {
                    return fail("ORC stream disagrees with its index/data region");
                }
                position = extent(
                    position,
                    stream.length(),
                    if index { index_end } else { data_end },
                )?;
                if !index {
                    let length = usize::try_from(stream.length()).map_err(|_| {
                        crate::error::OutOfSpecSnafu {
                            msg: "ORC stream length exceeds platform capacity",
                        }
                        .build()
                    })?;
                    if length > limits.max_stored_stream_bytes {
                        return fail("ORC stored stream exceeds its byte limit");
                    }
                    stored = stored.checked_add(length).ok_or_else(|| {
                        crate::error::OutOfSpecSnafu {
                            msg: "ORC stored stripe size overflows",
                        }
                        .build()
                    })?;
                }
            }
            if position != data_end || stored > limits.max_stored_stripe_bytes {
                return fail(
                    "ORC stream lengths disagree with stripe data or exceed its stored-byte limit",
                );
            }
            for (id, encoding) in stripe.columns.iter().enumerate() {
                let kind = proto::column_encoding::Kind::try_from(encoding.kind.unwrap_or(0))
                    .map_err(|_| {
                        crate::error::OutOfSpecSnafu {
                            msg: "Unknown ORC column encoding",
                        }
                        .build()
                    })?;
                let dictionary = matches!(
                    kind,
                    proto::column_encoding::Kind::Dictionary
                        | proto::column_encoding::Kind::DictionaryV2
                );
                let string = matches!(
                    footer.types[id].kind(),
                    proto::r#type::Kind::String
                        | proto::r#type::Kind::Varchar
                        | proto::r#type::Kind::Char
                );
                if dictionary && !string {
                    return fail("ORC dictionary encoding is valid only for string columns");
                }
                if encoding.dictionary_size.unwrap_or(0) as usize > limits.max_dictionary_entries {
                    return fail("ORC dictionary exceeds its entry-count limit");
                }
            }
            if let Some(timezone) = &stripe.writer_timezone {
                if timezone.len() > 4096 || timezone.parse::<chrono_tz::Tz>().is_err() {
                    return fail("ORC writer timezone is invalid or exceeds its text limit");
                }
            } else if info.number_of_rows() > 0
                && footer
                    .types
                    .iter()
                    .any(|field| field.kind() == proto::r#type::Kind::Timestamp)
            {
                return fail("ORC TIMESTAMP rows require a known writer timezone; this Stripe does not declare one");
            }
        }
        if rows != footer.number_of_rows() {
            return fail("ORC stripe row counts disagree with the file count");
        }
        Ok(())
    }
}

fn extent(offset: u64, length: u64, limit: u64) -> Result<u64> {
    offset
        .checked_add(length)
        .filter(|end| *end <= limit)
        .ok_or_else(|| {
            crate::error::OutOfSpecSnafu {
                msg: "ORC stream/stripe extent is outside its checked source range",
            }
            .build()
        })
}

fn validate_types(types: &[proto::Type], limits: &ReaderLimits) -> Result<()> {
    use proto::r#type::Kind;
    if types.is_empty() || types.len() > limits.max_types {
        return fail("ORC schema exceeds its type-count limit");
    }
    let mut parents = vec![None; types.len()];
    for (id, field) in types.iter().enumerate() {
        let kind = Kind::try_from(field.kind.unwrap_or(0)).map_err(|_| {
            crate::error::OutOfSpecSnafu {
                msg: "Unknown ORC schema type",
            }
            .build()
        })?;
        if id == 0 && kind != Kind::Struct {
            return fail("ORC schema root must be STRUCT");
        }
        let arity = match kind {
            Kind::Struct => field.field_names.len() == field.subtypes.len(),
            Kind::List => field.subtypes.len() == 1 && field.field_names.is_empty(),
            Kind::Map => field.subtypes.len() == 2 && field.field_names.is_empty(),
            Kind::Union => {
                (1..=127).contains(&field.subtypes.len()) && field.field_names.is_empty()
            }
            _ => field.subtypes.is_empty() && field.field_names.is_empty(),
        };
        if !arity
            || field.subtypes.len() > limits.max_types
            || field.field_names.iter().any(|name| name.len() > 65536)
        {
            return fail("Invalid ORC schema arity or field-name dimensions");
        }
        if matches!(kind, Kind::Char | Kind::Varchar) && field.maximum_length.unwrap_or(0) == 0 {
            return fail("ORC character type requires a positive maximum length");
        }
        if kind == Kind::Decimal
            && (field.precision.unwrap_or(38) == 0
                || field.precision.unwrap_or(38) > 38
                || field.scale.unwrap_or(10) > field.precision.unwrap_or(38))
        {
            return fail("Invalid ORC decimal precision/scale");
        }
        for &child in &field.subtypes {
            let child = child as usize;
            if child <= id || child >= types.len() || parents[child].replace(id).is_some() {
                return fail("ORC schema has cyclic/shared/out-of-range children");
            }
        }
    }
    for id in 1..types.len() {
        let mut depth = 1;
        let mut parent = Some(id);
        while let Some(id) = parent {
            depth += 1;
            if depth > limits.max_depth + 1 {
                return fail("ORC schema exceeds its depth limit");
            }
            parent = parents[id];
        }
        if parents[id].is_none() {
            return fail("ORC schema contains an unreachable type");
        }
    }
    Ok(())
}

fn schema_work(types: &[proto::Type], limits: &ReaderLimits) -> Result<usize> {
    let mut parents = vec![None; types.len()];
    for (id, field) in types.iter().enumerate() {
        for &child in &field.subtypes {
            parents[child as usize] = Some(id);
        }
    }
    let mut bytes = 0usize;
    for (id, field) in types.iter().enumerate() {
        let mut depth = 1usize;
        let mut parent = parents[id];
        while let Some(id) = parent {
            depth += 1;
            parent = parents[id];
        }
        let names = field
            .field_names
            .iter()
            .try_fold(0usize, |sum, name| sum.checked_add(name.len()))
            .ok_or_else(|| {
                crate::error::OutOfSpecSnafu {
                    msg: "ORC schema name bytes overflow",
                }
                .build()
            })?;
        // Bound the upstream owned DataType subtree copies before conversion
        // or Column::children can clone them recursively. The depth factor
        // covers simultaneously live copies along the complete ancestry.
        let charge = names
            .checked_mul(depth + 2)
            .and_then(|value| value.checked_add(256 * depth))
            .ok_or_else(|| {
                crate::error::OutOfSpecSnafu {
                    msg: "ORC schema clone allowance overflows",
                }
                .build()
            })?;
        bytes = bytes
            .checked_add(charge)
            .filter(|&value| value <= limits.max_dictionary_retained_bytes)
            .ok_or_else(|| {
                crate::error::OutOfSpecSnafu {
                    msg: "ORC schema copies exceed the retained decoder allocation limit",
                }
                .build()
            })?;
    }
    Ok(bytes)
}
