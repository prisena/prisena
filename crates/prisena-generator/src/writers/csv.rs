use super::{Context, error};
use crate::{CsvLineEnding, CsvQuoteStyle, GenerationError, dataset};
use std::{fs::File, path::Path};

pub(crate) fn write(context: &Context<'_>, path: &Path) -> Result<u64, GenerationError> {
    let file = File::options()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(error)?;
    let mut writer = csv::WriterBuilder::new()
        .terminator(match context.format_options.csv.line_ending {
            CsvLineEnding::Lf => csv::Terminator::Any(b'\n'),
            CsvLineEnding::Crlf => csv::Terminator::CRLF,
        })
        .quote_style(match context.format_options.csv.quote_style {
            CsvQuoteStyle::Necessary => csv::QuoteStyle::Necessary,
            CsvQuoteStyle::Always => csv::QuoteStyle::Always,
        })
        .from_writer(file);
    writer
        .write_record(dataset::columns(context.table).iter().map(|c| c.name))
        .map_err(error)?;
    let mut count = 0_u64;
    for row in dataset::rows(context.table, context.scale) {
        if count.is_multiple_of(dataset::BATCH_ROWS as u64) {
            context.checkpoint()?;
            context.progress(count);
        }
        writer
            .write_record(row.iter().map(dataset::Value::text))
            .map_err(error)?;
        count += 1;
    }
    writer.flush().map_err(error)?;
    context.progress(count);
    Ok(count)
}
