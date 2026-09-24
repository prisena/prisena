# P05 Run producer checkpoint

This first P05 slice freezes the producing Worker binding in each successful
Run Tab at publication. The binding is copied and frozen separately from the
Session overview, and the projected Run Tab carries it to the owner and
detached Editor realms. Run Result Tool and active Run context select the
frontend contribution through that Run-bound producer. A later Session
projection, default-plugin choice or Worker epoch cannot make an old Run use
a different renderer merely because it is currently active.

The test first failed because a completed Run Tab had no producer field. It
now checks an independent frozen copy of the accepted epoch, and a separate
Run Tool test deliberately changes the Session-level producer while verifying
that the retained Run still selects its original provider. The full local Bun
suite passes 2,021 tests with no failures; TypeScript, production frontend
build, generated plugin assets, import gate and all 15 selected frontend
profiles pass.

This checkpoint still retains the legacy `QueryResult` payload and fixed Run
pages. The remaining P05 work replaces those requirements with a common Run
envelope, validated plugin-private result and plugin-owned page list. Native
Run/Result Tool acceptance belongs to that completed model, not this slice.
