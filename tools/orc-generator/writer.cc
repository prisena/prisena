// Private bounded ORC Generator adapter. The Rust owner grants a new output
// inside its staging tree and owns cancellation, cleanup and publication.
#include <orc/OrcFile.hh>
#include <nlohmann/json.hpp>

#include <cerrno>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <fcntl.h>
#include <iostream>
#include <limits>
#include <optional>
#include <set>
#include <stdexcept>
#include <string>
#include <unistd.h>
#include <vector>

namespace {
using Json = nlohmann::json;
constexpr size_t kMaxLineBytes = 65'536;
constexpr size_t kBatchRows = 8'192;
constexpr size_t kBatchTextBytes = 8 * 1024 * 1024;
constexpr uint64_t kMaxRows = 6'100'000;

void require(bool condition, const std::string& message) {
  if (!condition) throw std::runtime_error(message);
}

std::optional<std::string> read_line() {
  std::string line;
  char byte;
  while (std::cin.get(byte)) {
    if (byte == '\n') return line;
    require(line.size() < kMaxLineBytes, "Input line exceeds the byte bound");
    line.push_back(byte);
  }
  require(std::cin.eof(), "Input read failed");
  if (line.empty()) return std::nullopt;
  return line;
}

Json parse(const std::string& line) {
  std::vector<std::set<std::string>> objects;
  return Json::parse(line, [&](int depth, Json::parse_event_t event, Json& value) {
    require(depth <= 8, "Input nesting exceeds the protocol bound");
    if (event == Json::parse_event_t::object_start) objects.emplace_back();
    if (event == Json::parse_event_t::key) {
      require(!objects.empty() && objects.back().insert(value.get<std::string>()).second,
              "Duplicate JSON object key");
    }
    if (event == Json::parse_event_t::object_end) objects.pop_back();
    return true;
  });
}

void exact_keys(const Json& value, const std::set<std::string>& expected) {
  require(value.is_object() && value.size() == expected.size(), "Unexpected object fields");
  for (const auto& key : expected) require(value.contains(key), "Missing field: " + key);
}

std::string text(const Json& value) {
  require(value.is_string(), "Expected a string");
  return value.get<std::string>();
}

int64_t integer(const Json& value) {
  require(value.is_number_integer(), "Expected an integer");
  if (value.is_number_unsigned()) {
    require(value.get<uint64_t>() <= uint64_t(std::numeric_limits<int64_t>::max()),
            "Integer exceeds signed 64-bit range");
  }
  return value.get<int64_t>();
}

uint64_t bounded(const Json& value, int64_t minimum, int64_t maximum) {
  auto number = integer(value);
  require(number >= minimum && number <= maximum, "Integer is outside the admitted range");
  return uint64_t(number);
}

int digits(const std::string& value, size_t offset, size_t size) {
  int result = 0;
  for (size_t i = offset; i < offset + size; ++i) {
    require(value[i] >= '0' && value[i] <= '9', "Invalid calendar date");
    result = result * 10 + value[i] - '0';
  }
  return result;
}

int64_t date(const Json& value) {
  auto source = text(value);
  require(source.size() == 10 && source[4] == '-' && source[7] == '-', "Expected ISO calendar date");
  std::chrono::year_month_day calendar{
      std::chrono::year(digits(source, 0, 4)),
      std::chrono::month(unsigned(digits(source, 5, 2))),
      std::chrono::day(unsigned(digits(source, 8, 2)))};
  require(calendar.ok(), "Invalid calendar date");
  return std::chrono::sys_days(calendar).time_since_epoch().count();
}

int64_t decimal(const Json& value) {
  auto source = text(value);
  bool negative = !source.empty() && source[0] == '-';
  size_t start = negative ? 1 : 0;
  require(source.size() >= start + 4 && source.size() <= start + 16 &&
              source[source.size() - 3] == '.', "Expected exact decimal(15,2) text");
  int64_t units = 0;
  for (size_t i = start; i < source.size(); ++i) {
    if (i == source.size() - 3) continue;
    require(source[i] >= '0' && source[i] <= '9', "Invalid decimal digit");
    units = units * 10 + source[i] - '0';
  }
  require(units <= 999'999'999'999'999, "Decimal exceeds precision 15");
  return negative ? -units : units;
}

// No-overwrite descriptor ownership also prevents a supplied final symlink
// from redirecting the helper. The Rust staging directory remains the authority.
class Output final : public orc::OutputStream {
 public:
  explicit Output(std::string path) : path_(std::move(path)) {
    fd_ = ::open(path_.c_str(), O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0600);
    require(fd_ >= 0, "Cannot create new output: " + std::string(std::strerror(errno)));
  }
  ~Output() override { if (fd_ >= 0) ::close(fd_); }
  uint64_t getLength() const override { return length_; }
  uint64_t getNaturalWriteSize() const override { return 64 * 1024; }
  const std::string& getName() const override { return path_; }
  void write(const void* data, size_t size) override {
    require(fd_ >= 0, "Output is already closed");
    auto bytes = static_cast<const char*>(data);
    while (size != 0) {
      auto written = ::write(fd_, bytes, size);
      if (written < 0 && errno == EINTR) continue;
      require(written > 0, "Output write failed");
      bytes += written;
      size -= size_t(written);
      length_ += uint64_t(written);
    }
  }
  void flush() override { require(fd_ >= 0 && ::fsync(fd_) == 0, "Output flush failed"); }
  void close() override {
    if (fd_ < 0) return;
    int descriptor = fd_;
    fd_ = -1;
    require(::close(descriptor) == 0, "Output close failed");
  }
 private:
  std::string path_;
  int fd_ = -1;
  uint64_t length_ = 0;
};

struct Column { std::string name; std::string kind; };
struct Header {
  std::unique_ptr<orc::Type> schema = orc::createStructType();
  std::vector<Column> columns;
  orc::WriterOptions options;
};

Header header(const Json& root) {
  exact_keys(root, {"schema", "primaryKey", "options"});
  const auto& schema = root.at("schema");
  require(schema.is_array() && !schema.empty() && schema.size() <= 32, "Invalid schema size");
  Header result;
  std::set<std::string> names;
  for (const auto& column : schema) {
    auto kind = text(column.at("kind"));
    exact_keys(column, kind == "decimal" ? std::set<std::string>{"name", "kind", "precision", "scale"}
                                         : std::set<std::string>{"name", "kind"});
    auto name = text(column.at("name"));
    require(!name.empty() && name.size() <= 128 && names.insert(name).second, "Invalid or duplicate column name");
    for (char byte : name) {
      require((byte >= 'a' && byte <= 'z') || (byte >= 'A' && byte <= 'Z') ||
                  (byte >= '0' && byte <= '9') || byte == '_', "Invalid column name");
    }
    std::unique_ptr<orc::Type> type;
    if (kind == "long") type = orc::createPrimitiveType(orc::LONG);
    else if (kind == "int") type = orc::createPrimitiveType(orc::INT);
    else if (kind == "string") type = orc::createPrimitiveType(orc::STRING);
    else if (kind == "date") type = orc::createPrimitiveType(orc::DATE);
    else if (kind == "decimal") {
      require(integer(column.at("precision")) == 15 && integer(column.at("scale")) == 2,
              "Only decimal(15,2) is admitted");
      type = orc::createDecimalType(15, 2);
    } else throw std::runtime_error("Unsupported column kind");
    result.schema->addStructField(name, std::move(type));
    result.columns.push_back({name, kind});
  }
  const auto& key_fields = root.at("primaryKey");
  require(key_fields.is_array() && !key_fields.empty() && key_fields.size() <= schema.size(), "Invalid primary key");
  std::set<std::string> keys;
  for (const auto& value : key_fields) {
    auto key = text(value);
    require(names.contains(key) && keys.insert(key).second, "Unknown or duplicate primary key");
  }
  const auto& options = root.at("options");
  exact_keys(options, {"compression", "stripeMiB", "bufferKiB", "rowIndexStride", "bloomColumns", "bloomFpp"});
  auto codec = text(options.at("compression"));
  orc::CompressionKind compression;
  if (codec == "none") compression = orc::CompressionKind_NONE;
  else if (codec == "zlib") compression = orc::CompressionKind_ZLIB;
  else if (codec == "snappy") compression = orc::CompressionKind_SNAPPY;
  else if (codec == "zstd") compression = orc::CompressionKind_ZSTD;
  else throw std::runtime_error("Unsupported compression");
  uint64_t stride = bounded(options.at("rowIndexStride"), 0, 1'000'000);
  require(stride == 0 || stride >= 1'000, "Invalid Row Index stride");
  auto bloom = text(options.at("bloomColumns"));
  require(bloom == "none" || bloom == "keys" || bloom == "all", "Unsupported Bloom column selection");
  require(stride != 0 || bloom == "none", "Bloom requires Row Index");
  const auto& fpp_value = options.at("bloomFpp");
  require(fpp_value.is_number(), "Expected numeric Bloom FPP");
  double fpp = fpp_value.get<double>();
  require(std::isfinite(fpp) && fpp >= 0.0001 && fpp <= 0.1, "Invalid Bloom FPP");
  std::set<uint64_t> bloom_columns;
  for (size_t i = 0; i < result.columns.size(); ++i) {
    if (bloom == "all" || (bloom == "keys" && keys.contains(result.columns[i].name))) bloom_columns.insert(i + 1);
  }
  auto buffer_bytes = bounded(options.at("bufferKiB"), 4, 1024) * 1024;
  result.options.setCompression(compression)
      .setStripeSize(bounded(options.at("stripeMiB"), 1, 128) * 1024 * 1024)
      // The C++ library requires the compression block to be a multiple of
      // its input memory block. Match them for every admitted KiB value.
      .setMemoryBlockSize(buffer_bytes)
      .setCompressionBlockSize(buffer_bytes)
      .setRowIndexStride(stride)
      .setColumnsUseBloomFilter(bloom_columns)
      .setBloomFilterFPP(fpp)
      .setTimezoneName("UTC");
  return result;
}

void generate(Header& contract, const std::string& path) {
  Output output(path);
  auto writer = orc::createWriter(*contract.schema, &output, contract.options);
  auto batch = writer->createRowBatch(kBatchRows);
  auto& record = dynamic_cast<orc::StructVectorBatch&>(*batch);
  std::vector<std::vector<std::string>> strings(contract.columns.size(), std::vector<std::string>(kBatchRows));
  uint64_t total = 0;
  size_t rows = 0, text_bytes = 0;
  auto flush = [&] {
    if (rows == 0) return;
    record.numElements = rows;
    for (auto* field : record.fields) field->numElements = rows;
    writer->add(record);
    // Releasing each finished batch prevents differently sized later rows from
    // leaving large string capacities spread across all reusable row slots.
    for (size_t column = 0; column < contract.columns.size(); ++column) {
      if (contract.columns[column].kind == "string") {
        for (size_t row = 0; row < rows; ++row) std::string().swap(strings[column][row]);
      }
    }
    std::cout << "{\"rowsWritten\":" << total << "}\n" << std::flush;
    require(std::cout.good(), "Progress pipe closed");
    rows = 0;
    text_bytes = 0;
  };
  while (auto line = read_line()) {
    require(total < kMaxRows, "Row count exceeds the protocol bound");
    auto values = parse(*line);
    require(values.is_array() && values.size() == contract.columns.size(), "Row does not match schema");
    for (size_t column = 0; column < contract.columns.size(); ++column) {
      const auto& kind = contract.columns[column].kind;
      const auto& value = values[column];
      auto* field = record.fields[column];
      if (kind == "string") {
        auto& retained = strings[column][rows];
        retained = text(value);
        text_bytes += retained.size();
        auto& typed = dynamic_cast<orc::StringVectorBatch&>(*field);
        typed.data[rows] = retained.data();
        typed.length[rows] = int64_t(retained.size());
      } else if (kind == "decimal") {
        dynamic_cast<orc::Decimal64VectorBatch&>(*field).values[rows] = decimal(value);
      } else {
        int64_t number = kind == "date" ? date(value) : integer(value);
        if (kind == "int") require(number >= INT32_MIN && number <= INT32_MAX, "Integer exceeds signed 32-bit range");
        dynamic_cast<orc::LongVectorBatch&>(*field).data[rows] = number;
      }
    }
    ++rows;
    ++total;
    if (rows == kBatchRows || text_bytes >= kBatchTextBytes) flush();
  }
  flush();
  writer->close();
  output.close();
  if (total == 0) {
    std::cout << "{\"rowsWritten\":0}\n" << std::flush;
    require(std::cout.good(), "Progress pipe closed");
  }
}
}  // namespace

int main(int argc, char** argv) {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  try {
    if (argc == 2 && std::string(argv[1]) == "--version") {
      std::cout << "prisena-orc-writer protocol/2 Apache ORC 2.3.1\n";
      return 0;
    }
    require(argc == 5 && std::string(argv[1]) == "orc" && std::string(argv[4]) == "--protocol=2",
            "Expected: orc <new-output-path> <table-name> --protocol=2");
    auto first = read_line();
    require(first.has_value(), "Missing protocol header");
    auto contract = header(parse(*first));
    generate(contract, argv[2]);
    return 0;
  } catch (const std::exception& error) {
    std::cerr << "ORC generation failed: " << error.what() << '\n';
    return 1;
  }
}
