# Initial run — log-event count, superseded for request evidence

This unmodified initial report is retained for traceability. At source
`254205c5`, the field named `serverRequests.requests` counted both dispatch
and reply DEBUG3 **log events**, so its value 14 is not 14 protocol requests.
The report's `passed` flag reflects those initial assertions and does not
qualify the absolute server request count. Do not use it as request evidence.

The corrected counter groups `(server pid, session, request id)`, and the
[r2 report](../wp14-layout-debug-20261103-r2/layout.json) requires its result to
equal the Driver's actual seven sends in each mode. All 80 r2 checks pass;
[its environment record](../wp14-layout-debug-20261103-r2/environment.json)
binds source `21f62ec6`, binary, image and debug profile. Raw logs and generated
secrets were not exported and the initial run's cleanup completed.
