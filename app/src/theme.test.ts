import { describe, expect, it } from "vitest";
import { THEME_COOKIE, parseTheme, readThemeCookie, resolveTheme, themeCookie, withTheme } from "./theme";

describe("theme choice", () => {
  it("accepts the three known choices and treats anything else as 'system'", () => {
    expect(parseTheme("light")).toBe("light");
    expect(parseTheme("dark")).toBe("dark");
    expect(parseTheme("system")).toBe("system");
    for (const junk of [undefined, null, "", "Dark", "blue", 1, {}, ["dark"]]) {
      expect(parseTheme(junk)).toBe("system");
    }
  });

  it("follows the device only when the choice is 'system'", () => {
    expect(resolveTheme("system", true)).toBe("dark");
    expect(resolveTheme("system", false)).toBe("light");
    expect(resolveTheme("dark", false)).toBe("dark");
    expect(resolveTheme("light", true)).toBe("light");
  });

  it("sets the theme without touching other preferences", () => {
    const prefs = { hidden_measures: ["hpi"], theme: "light" };
    expect(withTheme(prefs, "dark")).toEqual({ hidden_measures: ["hpi"], theme: "dark" });
    expect(prefs.theme).toBe("light");
  });
});

describe("theme cookie", () => {
  it("round-trips through a cookie string", () => {
    for (const choice of ["system", "light", "dark"] as const) {
      const assignment = themeCookie(choice);
      expect(assignment).toContain("Path=/");
      expect(assignment).toContain("SameSite=Strict");
      expect(readThemeCookie(`other=1; ${assignment.split(";")[0]}; more=2`)).toBe(choice);
    }
  });

  it("falls back to 'system' when absent, damaged or similarly named", () => {
    expect(readThemeCookie("")).toBe("system");
    expect(readThemeCookie("a=b")).toBe("system");
    expect(readThemeCookie(`${THEME_COOKIE}=purple`)).toBe("system");
    expect(readThemeCookie(`x${THEME_COOKIE}=dark`)).toBe("system");
  });
});
