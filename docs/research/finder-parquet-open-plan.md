# Open Parquet files from Finder

This plan covers the Parquet part of
[#212](https://github.com/prisena/prisena/issues/212),
[#215](https://github.com/prisena/prisena/issues/215), and
[#217](https://github.com/prisena/prisena/issues/217). It builds on the
[macOS document association research](macos-document-icons-and-associations.md).

## User workflow

In Finder, choose **Open With → Prisena** for a local `.parquet` or `.pq` file.
To make double-click use Prisena, select **Get Info → Open with → Prisena →
Change All**. macOS stores this preference for the file type. Prisena declares
itself a read-only alternate viewer and leaves the choice to the user.

Each requested file enters the ordinary tracked Open flow and opens a fresh
File Tab with its own captured Revision. A repeated Open can therefore inspect
the current contents while an older Tab still represents its original
Revision. The receiving Workbench keeps its existing Workspace Root. Custom
document icons, additional file formats, and directory packages are outside
this slice.

## Pull request sequence

| PR | Change | Verification before release |
| --- | --- | --- |
| 1. Plan | Record the entry point, ownership, limits, and release checks. | Documentation checks. |
| 2. Open delivery | Consume Tauri's macOS `Opened` event. Queue local Parquet intents in the Host and bring them into the selected Window's tracked Open flow. | Rust and frontend tests, wire parity, native delivery with an explicit app target. |
| 3. Finder association | Register both extensions in one Viewer entry in the shipped bundle and document the Finder workflow. | Inspect the bundled plist and verify Open With and double-click on a disposable macOS installation. |

## Open delivery

Use the native Workbench that owns the most recently focused live Window. If
that Window is a detached Editor, deliver to its owner. Fall back to the main
Workbench and create a Workbench if none can receive the request. Buffer
cold-start requests until the app can choose an owner. Bind a delivered
request to that owner; closing the Window drops its unclaimed requests.

The Host holds the native paths and admits only local `file:` URLs with a
Parquet suffix. It keeps at most 32 pending requests across the process. A
Window consumes its requests in delivery order, one at a time, alongside the
existing Workbench Open limit. It reports excess requests and individual
failures; a failed file leaves the rest of its batch available.

The Window subscribes to a notification and then reads the pending state.
The notification is a wake-up hint. The Window receives an opaque intent ID
and can redeem it only once through its existing Host Workbench. Native
acceptance checks the regular file and reuses local recognition, Open
operation selection, the cancellation fence, and the existing source
authority. File paths for authority stay in the Host. A corrupt or unavailable
file uses the ordinary Open failure surface.

## Native acceptance

- Inspect the final `Prisena.app/Contents/Info.plist` for one `Viewer` with
  rank `Alternate` and both filename extensions. Check both suffixes in
  Finder and confirm LaunchServices can keep the existing content type when
  another Owner is registered.
- Open a disposable fixture using an explicit app target with Prisena quit,
  running, and running without a Workbench. Use a path containing spaces and
  Unicode. Verify an inspection document and Preview from the selected file.
- Test a multi-selection with valid and invalid inputs, a repeat Open, and a
  detached Editor. Verify that pending work survives startup, remains with
  the selected Workbench, and respects the existing Open cancellation rules.
- In a disposable macOS user account or VM, choose Prisena via **Open With**,
  then use **Change All** and verify double-click. Repeat for the second
  suffix if Finder uses separate content types. Check that registering
  Prisena leaves an existing user-selected handler preference in place.
  Record the build commit and the cases actually exercised.
