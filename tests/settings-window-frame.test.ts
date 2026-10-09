import { describe, expect, test } from "bun:test";
import {
  SETTINGS_WINDOW_MINIMUM_SIZE,
  moveSettingsWindow,
  resizeSettingsWindow,
  settingsWindowFrame,
} from "../src/components/settings/settingsWindowFrame";

/**
 * The Settings window moves and resizes as Code-OSS's modal editor does
 * (ADR-0174): every edge within the area below the title bar, never below
 * 400×300, settling back into the centre when moved near it.
 */

const AREA = { width: 1024, height: 768, top: 35 } as const;
// The stylesheet's default at 1024×768: centred below the 35px title bar.
const START = { left: 102.5, top: 108.5, width: 819, height: 586 } as const;

describe("the Settings window frame", () => {
  test("resizes from any edge or corner while the opposite edges stay put", () => {
    expect(resizeSettingsWindow(START, { south: true, east: true }, -99, -77, AREA)).toEqual({
      width: 720, height: 509, position: { left: 102.5, top: 108.5 },
    });
    expect(resizeSettingsWindow(START, { north: true, west: true }, 50, 40, AREA)).toEqual({
      width: 769, height: 546, position: { left: 152.5, top: 148.5 },
    });
    // Never below the minimum, the anchored edge holding still.
    expect(resizeSettingsWindow(START, { west: true }, 900, 0, AREA)).toEqual({
      width: SETTINGS_WINDOW_MINIMUM_SIZE.width, height: 586, position: { left: 521.5, top: 108.5 },
    });
  });

  test("keeps every edge inside the area below the title bar", () => {
    // Dragged past the window's edge or up under the title bar, the edge stops there.
    expect(resizeSettingsWindow(START, { east: true }, 500, 0, AREA)).toEqual({
      width: 1024 - 102.5, height: 586, position: { left: 102.5, top: 108.5 },
    });
    expect(resizeSettingsWindow(START, { north: true }, 0, -200, AREA)).toEqual({
      width: 819, height: 586 + 108.5 - 35, position: { left: 102.5, top: 35 },
    });
    expect(resizeSettingsWindow(START, { west: true }, -500, 0, AREA)).toEqual({
      width: 819 + 102.5, height: 586, position: { left: 0, top: 108.5 },
    });
  });

  test("moves within the area and settles into the default centre near it", () => {
    expect(moveSettingsWindow(START, -300, 120, AREA)).toEqual({
      width: 819, height: 586, position: { left: 0, top: 182 },
    });
    // The centre it settles into is the stylesheet's own default, below the
    // title bar, so a small nudge never shifts the window.
    expect(moveSettingsWindow(START, 5, 0, AREA)).toEqual({ width: 819, height: 586, position: null });
    expect(settingsWindowFrame({ width: 819, height: 586, position: null }, AREA)).toEqual(START);
    // Within 20px of the centre on both axes it is centred, and stays so.
    expect(moveSettingsWindow(START, 12, -15, AREA)).toEqual({ width: 819, height: 586, position: null });
    expect(moveSettingsWindow(START, 25, 0, AREA)).toEqual({
      width: 819, height: 586, position: { left: 127.5, top: 108.5 },
    });
  });

  test("fits a remembered frame into a smaller window", () => {
    const placed = { width: 900, height: 700, position: { left: 600, top: 400 } };
    expect(settingsWindowFrame(placed, { width: 800, height: 600, top: 35 })).toEqual({
      width: 800, height: 565, left: 0, top: 35,
    });
    expect(settingsWindowFrame({ width: 500, height: 300, position: null }, AREA)).toEqual({
      width: 500, height: 300, left: 262, top: 251.5,
    });
  });
});
