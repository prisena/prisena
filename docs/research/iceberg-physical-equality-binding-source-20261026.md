# Iceberg physical-domain EQ binding source

Implemented source, uncompiled/unrun. This packet follows the first composition source packet at6b2a059c. It does not enable normal Rows.

## Original semantic path

`delete_file_loader::evolve_schema_paid` still evolves real delete keys to the logical selected schema before the original tuple parser. In already-admitted checked.rs, `CheckedEqualityCompilation::compile` installs the original before_compile owner, combines the original predicates, then builds a private view only when a selected logical Long key really has a canonical physical Int32 ID. Original `Predicate::bind` (`expr/predicate.rs`) calls `Datum::to` (`spec/values/datum.rs`), which produces Int or AboveMax/BelowMin. The original NotEq folding then handles every i64, including min/max and one-over boundaries. No safe cast to NULL, copied comparison, new plan or filter order is introduced.

The temporary view retains logical ID/name/required/doc and schema ID/identifiers. Only affected key types become actual Int32. Unchanged NestedField Arcs remain original schema aliases. No defaults are copied into a changed field; actual unsupported defaults refuse before construction. The private schema never replaces the selected metadata/output schema. Final promotion still occurs only in the original post-delete transformer.

## Actual additional original-W requests

The pure borrowed quote is called by compiler_bytes before before_compile returns. The returned payment is installed before any constructor. The source bill has a single builder field Vec directly extended from the exact-size Map iterator (there is no caller collect Vec), changed NestedField Arc + Box<Type> + exact name/doc clones, Schema Arc, actual identifier HashSet, all flat accessor Arcs/id maps, full/short/reversed/lowercase maps including reserve(n), parent-index stack, both reused name stacks, both join iterator Vecs/String histories and UTF-8 lowercase histories. All counts and source bytes come from the actual Task/file. Typed Layouts use the existing accessor reflection; no new source getter/path is added.

SchemaBuilder itself uses flat visitor Vec<()> (ZST) and no parent result entries. Its StructType id/name OnceLocks remain empty because original Reference::bind accesses Schema's own name/accessor maps; no warm-cache assumption is used. Existing predicate clone/combine/bind/program fees remain separate. Data-stage scalar casts disappear because the bound literal is already Int; prior standalone safe-cast probes remain historical corroboration, not this compiler's execution proof.

BoundReference holds actual new field/accessor Arcs after the temporary Schema is dropped. CheckedEqualityCompilation drops bound/loaded before work/prefix. Existing owned error carriers keep the same compilation/work owner; no runtime clone substitutes for payment. Original same-account output/selection-mask/transform receipts remain unchanged.

## Written tests / remaining scope

One new native original-W test exercises the actual public SchemaBuilder request family under q/q−1 and preserves paid field storage after dropping the Schema; the original binder oracle runs outside the observed source branch. A new actual ordinary Host function executes all four out-of-range boundaries through registered Query/actual Task/Fn4/private checked compiler and verifies real result schema/value/COUNT/SUM/null/residual/FD/account/ResultOwner cleanup. Existing negative test now covers only missing nonNULL Identity EQ keys with same-Host recovery. New source is not compiled or executed.

Next is the real typedStruct Identity-key constant seam, preserving original Transform::project/bind/expression evaluator; no fake DataFile or path-derived facts. Wider types/spec evolution/defaults/nesting and full application C/P/W/native gates remain outstanding.
