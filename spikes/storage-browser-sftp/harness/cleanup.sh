# Sourced by run.sh after WORK/container ownership is established.
cleanup() {
    local primary_status=$? cleanup_status=0
    trap - EXIT
    python3 -I "$HERE/harness/cleanup.py" --docker "$DOCKER" \
        --container "$CONTAINER" --image "$IMAGE" --keep-image "$KEEP_IMAGE" \
        --work "$WORK" --report "$RESULTS/cleanup.json" || cleanup_status=$?
    # Preserve the original scenario/setup failure if cleanup also fails.
    if [ "$primary_status" -ne 0 ]; then exit "$primary_status"; fi
    exit "$cleanup_status"
}
