import { describe, expect, it } from "vitest";
import { formatTime } from "./time";

describe("formatTime", () => {
  it("formats minutes, seconds and hundredths", () => {
    expect(formatTime(0)).toBe("00:00.00");
    expect(formatTime(75.5)).toBe("01:15.50");
    expect(formatTime(-3)).toBe("00:00.00");
  });
});
