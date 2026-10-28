# Hudi v6 COW recording metadata

The timeline metadata of the official hudi-rs `v6_nonpartitioned`
Copy-on-Write sample table (apache/hudi-rs commit
`cc5365b59a4fc84051718fbb40abe2dd444ce0ba`, Apache-2.0, see
`crates/prisena-hudi/checks/cow_selection/LICENSE` and `NOTICE`). The files are
byte-identical copies of tracked inputs:

| File | Copied from |
| --- | --- |
| `.hoodie/hoodie.properties` | `crates/prisena-hudi/checks/cow_selection/testdata/v6_nonpartitioned/.hoodie/` |
| `.hoodie/20240418173550988.commit` | `crates/prisena-hudi/checks/commit/testdata/v6_nonpartitioned/.hoodie/` |
| `.hoodie/20240418173551906.commit` | the same directory |

The ignored `record_browser_mock_payloads` test assembles the table beneath
`/tmp/prisena-browser-mock/` from these files. Beside them it restores the two
base-file versions from their tracked copies in
`crates/prisena-parquet-admission/checks/hudi_v6/testdata/`, checking each
against its recorded SHA-256 and giving it back its original name. It also adds
the empty `.hoodie/archived` namespace that the properties declare. No base
file is duplicated here. This is the Hudi Browser Mock source: the real Worker
opens a frozen COW recipe and reads its snapshot rows through Preview and Query.
