import SwiftUI

enum SourceFormat: String, CaseIterable, Identifiable {
  case parquet = "Parquet"
  case iceberg = "Iceberg"
  case postgres = "PostgreSQL"

  var id: Self { self }

  var symbol: String {
    switch self {
    case .parquet: "shippingbox"
    case .iceberg: "snowflake"
    case .postgres: "cylinder.split.1x2"
    }
  }

  var color: Color {
    switch self {
    case .parquet: .blue
    case .iceberg: .cyan
    case .postgres: .purple
    }
  }
}

struct InspectionSource: Identifiable, Hashable {
  let id: String
  let title: String
  let subtitle: String
  let format: SourceFormat
  let scope: String
  let isProposed: Bool
}

struct EvidenceRecord: Identifiable, Hashable {
  let id: String
  let primary: String
  let secondary: String
  let count: String
  let storage: String
  let detail: String
  let state: String
}

struct FieldRecord: Identifiable, Hashable {
  let id: String
  let name: String
  let logicalType: String
  let physicalType: String
  let requirement: String
  let evidence: String
}

struct PlanOperator: Identifiable, Hashable {
  let id: String
  let depth: Int
  let name: String
  let detail: String
  let rows: String
  let elapsed: String
  let evidence: String
}

enum PlanStage: String, CaseIterable, Identifiable {
  case logical = "Logical"
  case physical = "Physical"
  case metrics = "Metrics"

  var id: Self { self }
}

enum MockCatalog {
  static let sources: [InspectionSource] = [
    InspectionSource(
      id: "parquet-yellow",
      title: "yellow_tripdata_2025-01.parquet",
      subtitle: "rev · 8f2a:35c1",
      format: .parquet,
      scope: "Local file · 9.17 GiB",
      isProposed: false
    ),
    InspectionSource(
      id: "iceberg-orders",
      title: "orders@s8472",
      subtitle: "Snapshot 8472",
      format: .iceberg,
      scope: "s3://warehouse/orders · static mock",
      isProposed: true
    ),
    InspectionSource(
      id: "postgres-orders",
      title: "warehouse.orders",
      subtitle: "analytics · public",
      format: .postgres,
      scope: "PostgreSQL 18 · static mock",
      isProposed: true
    ),
  ]

  static let rowGroups: [EvidenceRecord] = [
    EvidenceRecord(
      id: "rg-0", primary: "#0", secondary: "pickup_at ASC", count: "401,315", storage: "29.16 MiB",
      detail: "3.21× · offset 4 B", state: "Indexes 100%"),
    EvidenceRecord(
      id: "rg-1", primary: "#1", secondary: "pickup_at ASC", count: "418,251", storage: "31.31 MiB",
      detail: "3.20× · offset 29.2 MiB", state: "Indexes 100%"),
    EvidenceRecord(
      id: "rg-2", primary: "#2", secondary: "pickup_at ASC", count: "427,777", storage: "32.52 MiB",
      detail: "3.19× · offset 60.5 MiB", state: "Indexes 100%"),
    EvidenceRecord(
      id: "rg-3", primary: "#3", secondary: "pickup_at ASC", count: "394,608", storage: "28.71 MiB",
      detail: "3.26× · offset 93.0 MiB", state: "Indexes 92%"),
    EvidenceRecord(
      id: "rg-4", primary: "#4", secondary: "pickup_at ASC", count: "411,920", storage: "30.08 MiB",
      detail: "3.24× · offset 121.7 MiB", state: "Indexes 100%"),
    EvidenceRecord(
      id: "rg-5", primary: "#5", secondary: "pickup_at ASC", count: "423,108", storage: "31.84 MiB",
      detail: "3.17× · offset 151.8 MiB", state: "Indexes 100%"),
    EvidenceRecord(
      id: "rg-6", primary: "#6", secondary: "pickup_at ASC", count: "406,773", storage: "29.74 MiB",
      detail: "3.23× · offset 183.6 MiB", state: "Indexes 100%"),
    EvidenceRecord(
      id: "rg-7", primary: "#7", secondary: "pickup_at ASC", count: "429,201", storage: "32.10 MiB",
      detail: "3.18× · offset 213.4 MiB", state: "Indexes 100%"),
  ]

  static let manifests: [EvidenceRecord] = [
    EvidenceRecord(
      id: "manifest-23", primary: "manifest-00023.avro", secondary: "data · partition dt",
      count: "318 files", storage: "682 KiB", detail: "+12 · 306 existing", state: "Current"),
    EvidenceRecord(
      id: "manifest-22", primary: "manifest-00022.avro", secondary: "data · partition dt",
      count: "284 files", storage: "611 KiB", detail: "+0 · 284 existing", state: "Referenced"),
    EvidenceRecord(
      id: "manifest-21", primary: "manifest-00021.avro", secondary: "delete · position",
      count: "14 files", storage: "94 KiB", detail: "+3 · 11 existing", state: "Current"),
    EvidenceRecord(
      id: "manifest-20", primary: "manifest-00020.avro", secondary: "data · partition region",
      count: "301 files", storage: "648 KiB", detail: "+0 · 301 existing", state: "Referenced"),
    EvidenceRecord(
      id: "manifest-19", primary: "manifest-00019.avro", secondary: "data · unpartitioned",
      count: "266 files", storage: "584 KiB", detail: "+0 · 266 existing", state: "Referenced"),
  ]

  static let relations: [EvidenceRecord] = [
    EvidenceRecord(
      id: "rel-orders", primary: "orders", secondary: "partitioned table", count: "42.8M est.",
      storage: "8.91 GiB", detail: "17 columns · 4 indexes", state: "Catalog estimate"),
    EvidenceRecord(
      id: "rel-items", primary: "order_items", secondary: "heap table", count: "187.2M est.",
      storage: "31.4 GiB", detail: "11 columns · 3 indexes", state: "Catalog estimate"),
    EvidenceRecord(
      id: "rel-customer", primary: "customers", secondary: "heap table", count: "9.4M est.",
      storage: "3.72 GiB", detail: "22 columns · 6 indexes", state: "Catalog estimate"),
    EvidenceRecord(
      id: "rel-events", primary: "order_events", secondary: "partitioned table", count: "612M est.",
      storage: "94.8 GiB", detail: "8 columns · 2 indexes", state: "Catalog estimate"),
  ]

  static let fields: [FieldRecord] = [
    FieldRecord(
      id: "vendor_id", name: "vendor_id", logicalType: "Int32", physicalType: "INT32",
      requirement: "REQUIRED", evidence: "Field ID 1"),
    FieldRecord(
      id: "pickup_at", name: "pickup_at", logicalType: "Timestamp(μs, UTC)", physicalType: "INT64",
      requirement: "REQUIRED", evidence: "Field ID 2"),
    FieldRecord(
      id: "dropoff_at", name: "dropoff_at", logicalType: "Timestamp(μs, UTC)",
      physicalType: "INT64", requirement: "OPTIONAL", evidence: "Field ID 3"),
    FieldRecord(
      id: "passenger_count", name: "passenger_count", logicalType: "Int32", physicalType: "INT32",
      requirement: "OPTIONAL", evidence: "Field ID 4"),
    FieldRecord(
      id: "trip_distance", name: "trip_distance", logicalType: "Float64", physicalType: "DOUBLE",
      requirement: "REQUIRED", evidence: "Field ID 5"),
    FieldRecord(
      id: "fare_amount", name: "fare_amount", logicalType: "Decimal128(12, 2)",
      physicalType: "FIXED_LEN_BYTE_ARRAY", requirement: "REQUIRED", evidence: "Field ID 6"),
    FieldRecord(
      id: "payment", name: "payment", logicalType: "Struct", physicalType: "GROUP",
      requirement: "OPTIONAL", evidence: "2 children"),
    FieldRecord(
      id: "pickup_location", name: "pickup_location", logicalType: "Struct", physicalType: "GROUP",
      requirement: "REQUIRED", evidence: "2 children"),
  ]

  static let planOperators: [PlanOperator] = [
    PlanOperator(
      id: "sort", depth: 0, name: "SortPreservingMergeExec",
      detail: "[borough ASC, pickup_day ASC]", rows: "140", elapsed: "22.8 ms", evidence: "Observed"
    ),
    PlanOperator(
      id: "aggregate", depth: 1, name: "AggregateExec",
      detail: "FinalPartitioned · groups=[borough, pickup_day]", rows: "140", elapsed: "41.2 ms",
      evidence: "Observed"),
    PlanOperator(
      id: "coalesce", depth: 2, name: "CoalesceBatchesExec", detail: "target_batch_size=8192",
      rows: "1,200", elapsed: "3.7 ms", evidence: "Observed"),
    PlanOperator(
      id: "partial", depth: 3, name: "AggregateExec", detail: "Partial · count(*) · avg(distance)",
      rows: "1,200", elapsed: "183.5 ms", evidence: "Observed"),
    PlanOperator(
      id: "filter", depth: 4, name: "FilterExec", detail: "pickup_at >= 2025-01-01", rows: "9.8M",
      elapsed: "264.1 ms", evidence: "Observed"),
    PlanOperator(
      id: "scan", depth: 5, name: "DataSourceExec", detail: "format=parquet · pruning=317/320",
      rows: "9.8M", elapsed: "1.31 s", evidence: "Observed"),
  ]

  static let planText = """
    SortPreservingMergeExec: [borough@0 ASC, pickup_day@1 ASC]
      AggregateExec: mode=FinalPartitioned, gby=[borough@0, pickup_day@1]
        CoalesceBatchesExec: target_batch_size=8192
          AggregateExec: mode=Partial, aggr=[count(*), avg(trip_distance)]
            FilterExec: pickup_at >= 2025-01-01T00:00:00Z
              DataSourceExec: file_groups={3 groups}, format=parquet
                predicate=pickup_at >= 1735689600000000
                pruning=317/320 row groups
    """

  static func source(id: String) -> InspectionSource {
    sources.first(where: { $0.id == id }) ?? sources[0]
  }

  static func source(title: String) -> InspectionSource {
    sources.first(where: { title.hasPrefix($0.title) }) ?? sources[0]
  }

  static func evidence(for format: SourceFormat) -> [EvidenceRecord] {
    switch format {
    case .parquet: rowGroups
    case .iceberg: manifests
    case .postgres: relations
    }
  }
}
