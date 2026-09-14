import { followEvidenceWindowSetting } from "./evidenceWindow";
import { bootstrapPrisena } from "./bootstrap";
import "@vscode/codicons/dist/codicon.css";
import "./styles.css";

// Started outside React: the readers that ask for a window are request
// builders, not components, so the value has to be in place before the first
// route builds its account request rather than after a provider mounts.
followEvidenceWindowSetting();
void bootstrapPrisena();
