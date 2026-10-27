// Target-only parsed declared metadata. No binding/evaluation/SQL or C++ object
// crosses this ABI. Native ToString temporaries remain explicitly unqualified.
#include "duckdb.h"
#include "duckdb.hpp"
#include "duckdb/catalog/catalog.hpp"
#include "duckdb/catalog/catalog_entry/table_catalog_entry.hpp"
#include "duckdb/catalog/catalog_entry/schema_catalog_entry.hpp"
#include "duckdb/main/client_context.hpp"
#include "duckdb/main/attached_database.hpp"
#include "duckdb/parser/constraints/not_null_constraint.hpp"
#include "duckdb/parser/constraints/unique_constraint.hpp"
#include "duckdb/parser/constraints/foreign_key_constraint.hpp"
#include "duckdb/parser/constraints/check_constraint.hpp"
#include "duckdb/parser/keyword_helper.hpp"
#include <cstdint>
#include <cstddef>
#include <cstring>

extern "C" {
struct PrisenaConstraintIdentity {
    const char *catalog; const char *schema; const char *table;
    uint64_t catalog_oid; uint64_t schema_oid; uint64_t table_oid;
    uint64_t column_count; uint64_t capacity;
};
struct PrisenaConstraintSlice { uint32_t offset; uint32_t length; };
struct PrisenaConstraintRecord {
    uint32_t kind; uint32_t column_count; uint32_t foreign_count; uint32_t flags;
    uint32_t columns[64];
    PrisenaConstraintSlice foreign_columns[64];
    PrisenaConstraintSlice foreign_schema; PrisenaConstraintSlice foreign_table;
    PrisenaConstraintSlice expression; PrisenaConstraintSlice normalized;
};
struct PrisenaConstraintSummary {
    uint64_t count; uint64_t bytes; uint32_t status; char error[80];
};
}
static_assert(sizeof(PrisenaConstraintIdentity) == 64, "identity ABI");
static_assert(sizeof(PrisenaConstraintRecord) == 816, "record ABI");
static_assert(offsetof(PrisenaConstraintRecord, columns) == 16, "columns ABI");
static_assert(offsetof(PrisenaConstraintRecord, foreign_columns) == 272, "references ABI");
static_assert(offsetof(PrisenaConstraintRecord, normalized) == 808, "text ABI");
static_assert(sizeof(PrisenaConstraintSummary) == 104, "summary ABI");

namespace {
struct MetadataLimit {};
bool Name(const duckdb::string &value, uint64_t maximum) {
    return !value.empty() && value.size() <= maximum && value.find('\0') == duckdb::string::npos;
}
bool InputName(const char *name) {
    if (!name || !name[0]) return false;
    for (uint64_t i = 0; i <= 1024; i++) if (!name[i]) return true;
    return false;
}
void Fail(PrisenaConstraintSummary &out, uint32_t code, const char *text) noexcept {
    out.count = 0; out.bytes = 0; out.status = code;
    uint64_t i = 0; while (i + 1 < sizeof(out.error) && text[i]) { out.error[i] = text[i]; i++; }
    out.error[i] = 0;
}
struct Output {
    char *text; uint64_t capacity; uint64_t limit; uint64_t field_limit;
    uint64_t identifier_limit; uint64_t used = 0; bool copy;
    PrisenaConstraintSlice Field(const duckdb::string &value, bool identifier = false) {
        const auto maximum = identifier ? identifier_limit : field_limit;
        if (value.size() > maximum || used > limit || value.size() > limit - used) throw MetadataLimit {};
        if ((identifier && !Name(value, maximum)) || value.find('\0') != duckdb::string::npos) {
            throw duckdb::InvalidInputException("declared constraint metadata text");
        }
        PrisenaConstraintSlice result {static_cast<uint32_t>(used), static_cast<uint32_t>(value.size())};
        if (copy && !value.empty()) {
            if (!text || used > capacity || value.size() > capacity - used) {
                throw duckdb::InvalidInputException("declared constraint output capacity");
            }
            std::memcpy(text + used, value.data(), value.size());
        }
        used += value.size(); return result;
    }
};
uint32_t Column(const duckdb::ColumnList &columns, duckdb::LogicalIndex index,
                uint64_t count, uint64_t identifier_limit) {
    if (index.index >= count) throw duckdb::InvalidInputException("constraint column index");
    const auto &column = columns.GetColumn(index);
    if (!Name(column.Name().GetIdentifierName(), identifier_limit)) {
        throw duckdb::InvalidInputException("constraint column identifier");
    }
    return static_cast<uint32_t>(index.index);
}
uint32_t Column(const duckdb::ColumnList &columns, const duckdb::Identifier &name,
                uint64_t count, uint64_t identifier_limit) {
    if (!Name(name.GetIdentifierName(), identifier_limit) || !columns.ColumnExists(name)) {
        throw duckdb::InvalidInputException("constraint column reference");
    }
    return Column(columns, columns.GetColumn(name).Logical(), count, identifier_limit);
}
void Append(PrisenaConstraintRecord &record, uint32_t index) {
    if (record.column_count >= 64) throw duckdb::InvalidInputException("constraint association limit");
    for (uint32_t i = 0; i < record.column_count; i++) {
        if (record.columns[i] == index) throw duckdb::InvalidInputException("duplicate constraint association");
    }
    record.columns[record.column_count++] = index;
}
duckdb::string Group(const duckdb::ColumnList &columns, const PrisenaConstraintRecord &record) {
    duckdb::string result = "(";
    for (uint32_t i = 0; i < record.column_count; i++) {
        if (i) result += ", ";
        result += duckdb::SQLIdentifier(columns.GetColumn(duckdb::LogicalIndex(record.columns[i])).Name());
    }
    return result + ")";
}
}

extern "C" void prisena_duckdb_table_constraints(duckdb_connection raw,
        const PrisenaConstraintIdentity *identity, uint64_t constraint_limit,
        uint64_t identifier_limit, uint64_t field_limit, uint64_t total_limit,
        PrisenaConstraintRecord *records, uint64_t record_capacity,
        char *text, uint64_t text_capacity, uint32_t copy,
        PrisenaConstraintSummary *output) noexcept {
    if (!output) return;
    std::memset(output, 0, sizeof(*output));
    if (!raw || !identity || !InputName(identity->catalog) || !InputName(identity->schema)
        || !InputName(identity->table) || identity->column_count > 64 || identity->capacity > 64
        || identity->column_count > identity->capacity || !constraint_limit || constraint_limit > 64
        || !identifier_limit || identifier_limit > 1024 || !field_limit || field_limit > 4096
        || total_limit > 8 * 1024 * 1024 || record_capacity > 64 || copy > 1
        || (copy && record_capacity && !records)) {
        Fail(*output, 1, "invalid targeted constraint request"); return;
    }
    try {
        auto &context = *reinterpret_cast<duckdb::Connection *>(raw)->context;
        context.RunFunctionInTransaction([&]() {
            auto entry = duckdb::Catalog::GetEntry<duckdb::TableCatalogEntry>(context,
                duckdb::QualifiedName(duckdb::Identifier(identity->catalog), duckdb::Identifier(identity->schema),
                                      duckdb::Identifier(identity->table)), duckdb::OnEntryNotFound::RETURN_NULL);
            if (!entry) { Fail(*output, 2, "admitted constraint table unavailable"); return; }
            auto &catalog = entry->ParentCatalog(); auto &schema = entry->ParentSchema();
            if (catalog.GetName().GetIdentifierName() != identity->catalog
                || schema.name.GetIdentifierName() != identity->schema || entry->name.GetIdentifierName() != identity->table
                || static_cast<uint64_t>(catalog.GetOid()) != identity->catalog_oid
                || static_cast<uint64_t>(schema.oid) != identity->schema_oid || static_cast<uint64_t>(entry->oid) != identity->table_oid
                || entry->internal || entry->temporary || !catalog.GetAttached().IsReadOnly()
                || entry->GetColumns().LogicalColumnCount() != identity->column_count) {
                Fail(*output, 3, "admitted constraint table identity changed"); return;
            }
            const auto &columns = entry->GetColumns(); const auto &constraints = entry->GetConstraints();
            if (constraints.size() > constraint_limit) { Fail(*output, 4, "constraint count exceeds limit"); return; }
            Output arena {text, text_capacity, total_limit, field_limit, identifier_limit, 0, copy != 0};
            uint64_t count = 0;
            for (const auto &value : constraints) {
                PrisenaConstraintRecord record {}; duckdb::string normalized;
                record.flags = 1; // direct column association is complete; CHECK overrides.
                switch (value->type) {
                case duckdb::ConstraintType::NOT_NULL: {
                    record.kind = 1;
                    const auto &constraint = value->Cast<duckdb::NotNullConstraint>();
                    Append(record, Column(columns, constraint.index, identity->column_count, identifier_limit));
                    normalized = duckdb::SQLIdentifier(columns.GetColumn(duckdb::LogicalIndex(record.columns[0])).Name()) + " NOT NULL"; break;
                }
                case duckdb::ConstraintType::UNIQUE: {
                    const auto &constraint = value->Cast<duckdb::UniqueConstraint>();
                    record.kind = constraint.IsPrimaryKey() ? 3 : 2;
                    if (constraint.HasIndex()) {
                        Append(record, Column(columns, constraint.GetIndex(), identity->column_count, identifier_limit));
                    } else {
                        const auto &names = constraint.GetColumnNames();
                        if (names.empty() || names.size() > 64) throw duckdb::InvalidInputException("constraint association count");
                        for (const auto &name : names) Append(record, Column(columns, name, identity->column_count, identifier_limit));
                    }
                    normalized = (constraint.IsPrimaryKey() ? "PRIMARY KEY " : "UNIQUE ") + Group(columns, record); break;
                }
                case duckdb::ConstraintType::FOREIGN_KEY: {
                    const auto &constraint = value->Cast<duckdb::ForeignKeyConstraint>();
                    if (constraint.info.type == duckdb::ForeignKeyType::FK_TYPE_PRIMARY_KEY_TABLE) continue;
                    if (constraint.info.type != duckdb::ForeignKeyType::FK_TYPE_FOREIGN_KEY_TABLE
                        && constraint.info.type != duckdb::ForeignKeyType::FK_TYPE_SELF_REFERENCE_TABLE) {
                        throw duckdb::InvalidInputException("unknown foreign constraint category");
                    }
                    record.kind = 4;
                    if (constraint.fk_columns.empty() || constraint.fk_columns.size() > 64 || constraint.pk_columns.size() > 64) {
                        throw duckdb::InvalidInputException("foreign constraint association count");
                    }
                    for (const auto &name : constraint.fk_columns) Append(record, Column(columns, name, identity->column_count, identifier_limit));
                    if (!constraint.info.schema.empty()) record.foreign_schema = arena.Field(constraint.info.schema.GetIdentifierName(), true);
                    record.foreign_table = arena.Field(constraint.info.table.GetIdentifierName(), true);
                    if (!constraint.pk_columns.empty()) {
                        if (constraint.pk_columns.size() != constraint.fk_columns.size()) throw duckdb::InvalidInputException("foreign association width");
                        record.flags |= 2;
                        for (const auto &name : constraint.pk_columns) record.foreign_columns[record.foreign_count++] = arena.Field(name.GetIdentifierName(), true);
                    }
                    normalized = constraint.ToString(); break;
                }
                case duckdb::ConstraintType::CHECK: {
                    record.kind = 5; record.flags = 0; // no bound/inferred column dependency claim.
                    const auto &constraint = value->Cast<duckdb::CheckConstraint>();
                    if (!constraint.expression) throw duckdb::InvalidInputException("missing check expression");
                    const auto expression = constraint.expression->ToString();
                    record.expression = arena.Field(expression); normalized = "CHECK(" + expression + ")"; break;
                }
                default: throw duckdb::InvalidInputException("unsupported declared constraint category");
                }
                if (normalized.empty()) throw duckdb::InvalidInputException("empty declared constraint");
                record.normalized = arena.Field(normalized);
                if (copy) {
                    if (count >= record_capacity) throw duckdb::InvalidInputException("constraint record output capacity");
                    records[count] = record;
                }
                count++;
            }
            output->count = count; output->bytes = arena.used;
        });
    } catch (const MetadataLimit &) { Fail(*output, 4, "declared constraint metadata byte limit"); }
    catch (...) { Fail(*output, 5, "targeted declared constraint metadata failed"); }
}
