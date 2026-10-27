// Exact pinned-core descriptor locator, not a general replacement filesystem.
// It borrows one strongly Rust-owned RO FD until native database destruction.
#include "duckdb.h"
#include "duckdb.hpp"
#include "duckdb/common/local_file_system.hpp"
#include "duckdb/common/virtual_file_system.hpp"
#include "duckdb/main/config.hpp"
#include <cstdint>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

namespace {
[[noreturn]] void Refuse() {
    throw duckdb::PermissionException("read-only descriptor locator refused operation");
}

class DescriptorLocalFileSystem final : public duckdb::LocalFileSystem {
public:
    DescriptorLocalFileSystem(int fd_p, uint64_t device_p, uint64_t inode_p)
        : fd(fd_p), device(device_p), inode(inode_p), path("/dev/fd/" + std::to_string(fd_p)) {}

    duckdb::string CanonicalizePath(const duckdb::string &name,
                                    duckdb::optional_ptr<duckdb::FileOpener>) override {
        if (!Known(name)) Refuse();
        // Never call realpath: scratch or another ambient grant must not make
        // /dev/fd/N canonicalize to the original basename or another FD.
        return name;
    }
    duckdb::unique_ptr<duckdb::FileHandle> OpenFile(const duckdb::string &name,
            duckdb::FileOpenFlags flags, duckdb::optional_ptr<duckdb::FileOpener> opener) override {
        using F = duckdb::FileOpenFlags;
        constexpr auto allowed = F::FILE_FLAGS_READ | F::FILE_FLAGS_NULL_IF_NOT_EXISTS
                               | F::FILE_FLAGS_PARALLEL_ACCESS | F::FILE_FLAGS_MULTI_CLIENT_ACCESS
                               | F::FILE_FLAGS_DISABLE_LOGGING;
        if (!flags.OpenForReading() || (flags.GetFlagsInternal() & ~allowed)
            || flags.Lock() == duckdb::FileLockType::WRITE_LOCK
            || flags.Compression() != duckdb::FileCompressionType::UNCOMPRESSED) Refuse();
        if (AbsentSibling(name)) {
            // Host admission established absence in the selected namespace.
            // Native read-only WAL discovery must not reopen a source parent.
            if (flags.ReturnNullIfNotExists()) return nullptr;
            Refuse();
        }
        if (name != path) Refuse();
        CheckOriginal();
        // Exact source proves Local OpenFile does ExpandPath then open, never
        // canonicalization. The numeric held-FD spelling has no expansion.
        // Its UnixFileHandle remains bound to *this; ordinary FD I/O delegates.
        return duckdb::LocalFileSystem::OpenFile(path, flags, opener);
    }
    bool FileExists(const duckdb::string &name, duckdb::optional_ptr<duckdb::FileOpener>) override {
        if (name == path) { CheckOriginal(); return true; }
        if (AbsentSibling(name)) return false;
        Refuse();
    }
    duckdb::optional<duckdb::FileMetadata> GetStatsIfExists(const duckdb::OpenFileInfo &name,
            duckdb::optional_ptr<duckdb::FileOpener> opener) override {
        if (AbsentSibling(name.path)) return duckdb::nullopt;
        if (name.path != path) Refuse();
        auto handle = OpenFile(path, duckdb::FileFlags::FILE_FLAGS_READ, opener);
        return Stats(*handle); // inherited Local Stats uses fstat on this FD.
    }
    bool DirectoryExists(const duckdb::string &name, duckdb::optional_ptr<duckdb::FileOpener>) override {
        if (Known(name)) return false;
        Refuse();
    }
    bool IsPipe(const duckdb::string &name, duckdb::optional_ptr<duckdb::FileOpener>) override {
        if (name == path) { CheckOriginal(); return false; }
        if (AbsentSibling(name)) return false;
        Refuse();
    }
    duckdb::unique_ptr<duckdb::MemoryMappedFile> MemoryMapFile(const duckdb::OpenFileInfo &,
            duckdb::FileOpenFlags, const duckdb::MMapOptions &,
            duckdb::optional_ptr<duckdb::FileOpener>) override { Refuse(); }

    void Write(duckdb::FileHandle &, void *, int64_t, duckdb::idx_t) override { Refuse(); }
    int64_t Write(duckdb::FileHandle &, void *, int64_t) override { Refuse(); }
    void Truncate(duckdb::FileHandle &, int64_t) override { Refuse(); }
    bool Trim(duckdb::FileHandle &, duckdb::idx_t, duckdb::idx_t) override { Refuse(); }
    void FileSync(duckdb::FileHandle &) override { Refuse(); }
    void AbortFileWrite(duckdb::FileHandle &) override { Refuse(); }
    void CreateDirectory(const duckdb::string &, duckdb::optional_ptr<duckdb::FileOpener>) override { Refuse(); }
    bool CreateDirectoryExtended(const duckdb::string &, const duckdb::CreateDirectoryOptions &,
            duckdb::optional_ptr<duckdb::FileOpener>) override { Refuse(); }
    void CreateDirectoriesRecursive(const duckdb::string &, duckdb::optional_ptr<duckdb::FileOpener>) override { Refuse(); }
    void RemoveDirectory(const duckdb::string &, duckdb::optional_ptr<duckdb::FileOpener>) override { Refuse(); }
    bool RemoveDirectoryExtended(const duckdb::string &, const duckdb::RemoveDirectoryOptions &,
            duckdb::optional_ptr<duckdb::FileOpener>) override { Refuse(); }
    void MoveFile(const duckdb::string &, const duckdb::string &, duckdb::optional_ptr<duckdb::FileOpener>) override { Refuse(); }
    void RemoveFile(const duckdb::string &, duckdb::optional_ptr<duckdb::FileOpener>) override { Refuse(); }
    bool TryRemoveFile(const duckdb::string &, duckdb::optional_ptr<duckdb::FileOpener>) override { Refuse(); }
    void RemoveFiles(const duckdb::vector<duckdb::string> &, duckdb::optional_ptr<duckdb::FileOpener>) override { Refuse(); }

protected:
    bool ListFilesExtended(const duckdb::string &,
            const std::function<void(duckdb::OpenFileInfo &)> &,
            duckdb::optional_ptr<duckdb::FileOpener>) override { Refuse(); }
    duckdb::unique_ptr<duckdb::MultiFileList> GlobFilesExtended(const duckdb::string &,
            const duckdb::FileGlobInput &, duckdb::optional_ptr<duckdb::FileOpener>) override { Refuse(); }

private:
    bool AbsentSibling(const duckdb::string &name) const {
        return name == path + ".wal" || name == path + ".wal.checkpoint" || name == path + ".wal.recovery";
    }
    bool Known(const duckdb::string &name) const { return name == path || AbsentSibling(name); }
    void CheckOriginal() const {
        struct stat status;
        const auto flags = fcntl(fd, F_GETFL);
        if (flags < 0 || (flags & O_ACCMODE) != O_RDONLY || fstat(fd, &status)
            || !S_ISREG(status.st_mode) || static_cast<uint64_t>(status.st_dev) != device
            || static_cast<uint64_t>(status.st_ino) != inode) Refuse();
    }
    const int fd;
    const uint64_t device;
    const uint64_t inode;
    const duckdb::string path;
};
}

extern "C" uint32_t prisena_duckdb_bind_descriptor_config(duckdb_config raw, int32_t fd,
        uint64_t device, uint64_t inode, uint64_t bytes) noexcept {
    try {
        struct stat status;
        const auto flags = fcntl(fd, F_GETFL);
        if (!raw || fd < 0 || flags < 0 || (flags & O_ACCMODE) != O_RDONLY
            || fstat(fd, &status) || !S_ISREG(status.st_mode) || status.st_size < 0
            || static_cast<uint64_t>(status.st_dev) != device
            || static_cast<uint64_t>(status.st_ino) != inode
            || static_cast<uint64_t>(status.st_size) != bytes) return 1;
        // Exact C API v1 create/set/open all reinterpret this handle as DBConfig.
        auto &config = *reinterpret_cast<duckdb::DBConfig *>(raw);
        if (config.file_system) return 2;
        // DatabaseInstance performs a VirtualFileSystem cast and chooses its
        // local default. A bare custom FS or IsLocalFileSystem=false would be
        // unsafe or install an unrestricted LocalFileSystem fallback.
        config.file_system = duckdb::make_uniq<duckdb::VirtualFileSystem>(
            duckdb::make_uniq<DescriptorLocalFileSystem>(fd, device, inode));
        return 0;
    } catch (...) {
        return 3; // fixed bounded ABI status; no C++ exception/object escapes.
    }
}
