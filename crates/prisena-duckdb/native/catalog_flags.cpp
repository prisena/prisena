// Private, pinned static-core metadata bridge (proposed ADR-0218).
// No SQL, path opening, view binding or C++ object crosses this C interface.
#include "duckdb.h"
#include "duckdb.hpp"
#include "duckdb/catalog/catalog.hpp"
#include "duckdb/catalog/catalog_entry/table_catalog_entry.hpp"
#include "duckdb/catalog/catalog_entry/schema_catalog_entry.hpp"
#include "duckdb/main/client_context.hpp"
#include "duckdb/main/attached_database.hpp"
#include <cstdint>
#include <cstddef>
#include <cstring>
#include <type_traits>

extern "C" {
struct PrisenaTableIdentity {
    const char *catalog;
    const char *schema;
    const char *table;
    uint64_t catalog_oid;
    uint64_t schema_oid;
    uint64_t table_oid;
    uint64_t column_count;
    uint64_t capacity;
};
struct PrisenaColumnFlags {
    uint8_t generated;
    uint8_t has_default;
};
struct PrisenaTableFlags {
    uint64_t count;
    PrisenaColumnFlags columns[64];
    uint32_t status;
    char error[80];
};
}

static_assert(sizeof(void *) == 8, "the reviewed shim cohort is macOS64");
static_assert(sizeof(PrisenaColumnFlags) == 2, "C ABI flag width");
static_assert(sizeof(PrisenaTableIdentity) == 64, "C ABI identity size");
static_assert(sizeof(PrisenaTableFlags) == 224, "C ABI output size");
static_assert(offsetof(PrisenaTableFlags, columns) == 8, "C ABI flag offset");
static_assert(offsetof(PrisenaTableFlags, status) == 136, "C ABI status offset");
static_assert(offsetof(PrisenaTableFlags, error) == 140, "C ABI diagnostic offset");
static_assert(std::is_standard_layout<PrisenaTableIdentity>::value, "C ABI identity");
static_assert(std::is_standard_layout<PrisenaTableFlags>::value, "C ABI output");

namespace {
bool ValidName(const char *name) noexcept {
    if (!name || !name[0]) return false;
    for (uint64_t i = 0; i <= 1024; i++) {
        if (!name[i]) return i <= 1024;
    }
    return false;
}
void Fail(PrisenaTableFlags &out, uint32_t status, const char *message) noexcept {
    out.count = 0;
    out.status = status;
    uint64_t i = 0;
    while (i + 1 < sizeof(out.error) && message[i]) { out.error[i] = message[i]; i++; }
    out.error[i] = 0;
}
}

extern "C" void prisena_duckdb_table_flags(duckdb_connection raw,
                                          const PrisenaTableIdentity *identity,
                                          PrisenaTableFlags *output) noexcept {
    if (!output) return;
    std::memset(output, 0, sizeof(*output));
    if (!raw || !identity || !ValidName(identity->catalog) || !ValidName(identity->schema)
        || !ValidName(identity->table) || identity->capacity > 64
        || identity->column_count > identity->capacity) {
        Fail(*output, 1, "invalid targeted metadata request");
        return;
    }
    try {
        // The exact v1 duckdb_connect implementation constructs Connection and
        // exposes this same pointer. It is borrowed under the Rust call mutex.
        auto &connection = *reinterpret_cast<duckdb::Connection *>(raw);
        auto &context = *connection.context;
        context.RunFunctionInTransaction([&]() {
            // The typed overload verifies entry->type == TABLE_ENTRY before
            // casting. TABLE_ENTRY's catalog set can also contain views; using
            // the untyped overload and merely casting would be unsafe.
            auto entry = duckdb::Catalog::GetEntry<duckdb::TableCatalogEntry>(
                context,
                duckdb::QualifiedName(duckdb::Identifier(identity->catalog),
                                      duckdb::Identifier(identity->schema),
                                      duckdb::Identifier(identity->table)),
                duckdb::OnEntryNotFound::RETURN_NULL);
            if (!entry) { Fail(*output, 2, "admitted base table is unavailable"); return; }
            auto &catalog = entry->ParentCatalog();
            auto &schema = entry->ParentSchema();
            // Identifier equality is case-insensitive. Exact admitted spelling
            // is checked using its raw value, in addition to all three OIDs.
            if (catalog.GetName().GetIdentifierName() != identity->catalog
                || schema.name.GetIdentifierName() != identity->schema
                || entry->name.GetIdentifierName() != identity->table
                || static_cast<uint64_t>(catalog.GetOid()) != identity->catalog_oid
                || static_cast<uint64_t>(schema.oid) != identity->schema_oid
                || static_cast<uint64_t>(entry->oid) != identity->table_oid
                || entry->internal || entry->temporary || !catalog.GetAttached().IsReadOnly()) {
                Fail(*output, 3, "admitted base-table identity changed"); return;
            }
            const auto &columns = entry->GetColumns();
            if (columns.LogicalColumnCount() != identity->column_count
                || columns.LogicalColumnCount() > identity->capacity) {
                Fail(*output, 4, "admitted base-table column count changed"); return;
            }
            uint64_t at = 0;
            for (const auto &column : columns.Logical()) {
                // The public v1 description getter is NUL-terminated only.
                // Inspect the original length-bearing name before that API
                // can turn malformed persisted metadata into another name.
                const auto &name = column.Name().GetIdentifierName();
                if (name.empty() || name.size() > 1024 || name.find('\0') != duckdb::string::npos) {
                    Fail(*output, 6, "invalid original column identifier"); return;
                }
                output->columns[at].generated = column.Generated() ? 1 : 0;
                output->columns[at].has_default = column.HasDefaultValue() ? 1 : 0;
                at++;
            }
            output->count = at;
        });
    } catch (...) {
        // Exception text may allocate or expose arbitrary source evidence.
        // The entire native allocation path remains explicitly unqualified;
        // this ABI returns only fixed, bounded, caller-owned failure storage.
        Fail(*output, 5, "native targeted metadata failed");
    }
}
