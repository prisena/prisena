import { expect, test } from "bun:test";
import schema from "../schemas/performance-capture-preview-v1.schema.json";
import { messages } from "../src/i18n";
import { PERFORMANCE_CODE_LABELS, PERFORMANCE_OPERATION_LABELS, PERFORMANCE_REALM_LABELS, PERFORMANCE_STAGE_LABELS } from "../src/components/workbench/performanceCapturePresentation";

for (const [name, labels] of [
  ["PluginPerformanceRealm", PERFORMANCE_REALM_LABELS],
  ["PluginPerformanceOperation", PERFORMANCE_OPERATION_LABELS],
  ["PluginPerformanceStage", PERFORMANCE_STAGE_LABELS],
  ["PluginPerformanceCode", PERFORMANCE_CODE_LABELS],
] as const) test(`${name} has a catalog label for every generated closed enum member`, () => {
  expect(Object.keys(labels).sort()).toEqual([...schema.definitions[name].enum].sort());
  for (const key of Object.values(labels)) expect(messages[key]).toBeTruthy();
});
