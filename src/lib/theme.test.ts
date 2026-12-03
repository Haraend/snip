import assert from "node:assert/strict";
import { test } from "node:test";
import { nextTheme, type ThemePref } from "./theme.ts";

test("the mode cycles System, Light, Dark", () => {
  const seen: ThemePref[] = ["system"];
  for (let i = 0; i < 3; i++) seen.push(nextTheme(seen[i]));
  assert.deepEqual(seen, ["system", "light", "dark", "system"]);
});
