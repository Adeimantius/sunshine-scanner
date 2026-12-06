import { describe, expect, it } from "vitest";
import { isIpAddress, isPrivateOrLocal } from "./net";
import { clearedProfileCookie, profileCookie, readProfileId } from "./profile";

describe("isPrivateOrLocal", () => {
  it("accepts loopback, private and link-local addresses", () => {
    for (const ip of ["127.0.0.1", "10.0.0.5", "172.16.0.1", "172.31.255.255", "192.168.1.20", "169.254.3.4", "::1", "fd00::1", "fe80::1"]) {
      expect(isPrivateOrLocal(ip), ip).toBe(true);
    }
  });

  it("flags everything else, including 'all interfaces'", () => {
    for (const ip of ["0.0.0.0", "8.8.8.8", "172.15.0.1", "172.32.0.1", "203.0.113.9", "::", "2001:db8::1"]) {
      expect(isPrivateOrLocal(ip), ip).toBe(false);
    }
  });

  it("does not treat malformed text as private", () => {
    for (const text of ["", "banana", "192.168.1", "192.168.1.256", "192.168.1.1.1", "1.2.3"]) {
      expect(isPrivateOrLocal(text), text).toBe(false);
    }
  });
});

describe("isIpAddress", () => {
  it("recognises IPv4 and IPv6 forms", () => {
    expect(isIpAddress("192.168.1.2")).toBe(true);
    expect(isIpAddress(" ::1 ")).toBe(true);
    expect(isIpAddress("example.com")).toBe(false);
    expect(isIpAddress("1.2.3")).toBe(false);
  });
});

describe("profile cookie", () => {
  it("round-trips an id among other cookies", () => {
    const set = profileCookie("p2");
    expect(set).toContain("SameSite=Strict");
    expect(set).toContain("Path=/");
    expect(set).toContain("Max-Age=");
    const stored = set.split(";")[0] ?? "";
    expect(readProfileId(`other=1; ${stored}; another=2`)).toBe("p2");
  });

  it("returns null when absent, empty or malformed", () => {
    expect(readProfileId("")).toBeNull();
    expect(readProfileId("a=1")).toBeNull();
    expect(readProfileId("sunshine_profile=")).toBeNull();
    expect(readProfileId("sunshine_profile=%E0%A4%A")).toBeNull();
  });

  it("is cleared by expiring it", () => {
    expect(clearedProfileCookie()).toContain("Max-Age=0");
  });
});
