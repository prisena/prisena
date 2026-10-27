//! Pure recipe invoice geometry only; actual held-source/rows are Host tests.
use deltalake_core::delta_datafusion::native_layout::{
    CheckpointRecipeLayout, ReconciledInputLayout,
};
fn input(members: usize, adds: usize) -> ReconciledInputLayout {
    ReconciledInputLayout {
        fields: 1,
        field_name_bytes: 5,
        active_adds: adds,
        recipe_members: members,
        schema_json_bytes: 100,
        source_string_bytes: 100 + adds * 12,
        map_entries: 0,
        partition_entries: 0,
        tag_entries: 0,
        path_bytes: adds * 12,
        stats_bytes: 0,
        partition_key_bytes: 0,
        partition_value_bytes: 0,
        tag_key_bytes: 0,
        tag_value_bytes: 0,
        partition_columns: 0,
        root_url_bytes: 104,
        recipe_path_bytes: members * 80,
    }
}
#[test]
fn checkpoint_recipe_c_and_both_native_metadata_routes_share_the_real_bounded_domain() {
    let recipes = [
        CheckpointRecipeLayout {
            classic_parts: 1,
            ..Default::default()
        },
        CheckpointRecipeLayout {
            multipart_parts: 32,
            json_files: 64,
            sidecars: 32,
            ..Default::default()
        },
        CheckpointRecipeLayout {
            uuid_json_parts: 1,
            json_files: 2,
            json_origin_adds: 1,
            sidecars: 1,
            ..Default::default()
        },
        CheckpointRecipeLayout {
            uuid_parquet_parts: 1,
            sidecars: 1,
            ..Default::default()
        },
    ];
    for recipe in recipes {
        let members = recipe.classic_parts
            + recipe.multipart_parts
            + recipe.uuid_json_parts
            + recipe.uuid_parquet_parts
            + recipe.json_files
            + recipe.sidecars;
        let d = input(members, 2);
        assert!(d.checkpoint_constructor_components(recipe).is_ok());
        let extra = d
            .checkpoint_constructor_additions(32, 2048, recipe)
            .unwrap();
        assert!(extra.recipe_and_url > 0);
        assert_eq!(
            extra.tags_presence_scratch,
            if recipe.json_origin_adds == 0 {
                0
            } else {
                16 * recipe.json_origin_adds + 4 * 2048
            }
        );
        assert!(d.checkpoint_metadata_kernel_components(recipe).is_ok());
        assert!(d.checkpoint_metadata_datafusion_components(recipe).is_ok());
        if members > 64 {
            assert!(d.direct_constructor_components().is_err());
            assert!(d.native_metadata_kernel_components().is_err());
            assert!(d.native_metadata_datafusion_components().is_err());
        }
    }
    let recipe = CheckpointRecipeLayout {
        classic_parts: 1,
        ..Default::default()
    };
    for members in [0, 2, 129] {
        let d = input(members, 1);
        assert!(d.checkpoint_constructor_components(recipe).is_err());
        assert!(d.checkpoint_metadata_kernel_components(recipe).is_err());
        assert!(d.checkpoint_metadata_datafusion_components(recipe).is_err());
    }
    for recipe in [
        CheckpointRecipeLayout {
            multipart_parts: 33,
            ..Default::default()
        },
        CheckpointRecipeLayout {
            classic_parts: 1,
            json_files: 65,
            ..Default::default()
        },
        CheckpointRecipeLayout {
            classic_parts: 1,
            sidecars: 33,
            ..Default::default()
        },
        CheckpointRecipeLayout {
            classic_parts: 1,
            uuid_json_parts: 1,
            ..Default::default()
        },
        CheckpointRecipeLayout {
            classic_parts: 1,
            json_origin_adds: 3,
            ..Default::default()
        },
    ] {
        let members = recipe.classic_parts
            + recipe.multipart_parts
            + recipe.uuid_json_parts
            + recipe.json_files
            + recipe.sidecars;
        assert!(
            input(members, 2)
                .checkpoint_constructor_components(recipe)
                .is_err()
        );
    }
}
#[test]
fn checkpoint_members_and_json_provenance_have_independent_request_terms() {
    let classic = CheckpointRecipeLayout {
        classic_parts: 1,
        ..Default::default()
    };
    let uuid = CheckpointRecipeLayout {
        uuid_parquet_parts: 1,
        ..Default::default()
    };
    let c = input(1, 2)
        .checkpoint_constructor_additions(32, 2048, classic)
        .unwrap();
    let u = input(1, 2)
        .checkpoint_constructor_additions(32, 2048, uuid)
        .unwrap();
    assert!(u.recipe_and_url > c.recipe_and_url);
    assert_eq!(c.tags_path_strings, 0);
    assert_eq!(u.tags_path_strings, 0);
    let with_tail = CheckpointRecipeLayout {
        classic_parts: 1,
        json_files: 1,
        json_origin_adds: 1,
        ..Default::default()
    };
    let t = input(2, 2)
        .checkpoint_constructor_additions(32, 2048, with_tail)
        .unwrap();
    assert!(t.recipe_and_url > c.recipe_and_url);
    assert_eq!(t.tags_path_strings, 2048);
    let zero = input(1, 0)
        .checkpoint_constructor_components(classic)
        .unwrap();
    assert_eq!(zero.seed_payload, 0);
    assert_eq!(zero.seed_controls, 0);
    assert_eq!(zero.canonical_scalars, 0);
}
