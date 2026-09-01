use prisena_hudi_integration_spike::{
    probe_local_fixtures, release_types_are_distinct_from_workspace, HUDI_MAIN, HUDI_RELEASE,
    PRISENA_WORKSPACE,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let probe = probe_local_fixtures().await?;
    println!("HUDI_PHASE0_SPIKE_OK");
    println!("release_cohort={HUDI_RELEASE:?}");
    println!("main_cohort={HUDI_MAIN:?}");
    println!("workspace_cohort={PRISENA_WORKSPACE:?}");
    println!(
        "release_types_distinct_from_workspace={}",
        release_types_are_distinct_from_workspace()
    );
    println!("cow={:?}", probe.cow);
    println!("mor_topology_only={:?}", probe.mor);
    println!("remote_caller_owned_storage=BLOCKED");
    println!("mor_payload_and_query=UNPROVED");
    Ok(())
}
