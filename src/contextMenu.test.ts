import { describe, expect, it, vi } from "vitest";
import { clampMenuPosition, copyText, getSelectedText, selectedTextFromTarget } from "./contextMenu";

describe("contextMenu", () => {
  it("extracts selection from input-like targets", () => {
    expect(selectedTextFromTarget({ value: "abcdef", selectionStart: 1, selectionEnd: 4 })).toBe("bcd");
    expect(selectedTextFromTarget({ value: "abcdef", selectionStart: 4, selectionEnd: 1 })).toBe("bcd");
    expect(selectedTextFromTarget({ value: "abcdef", selectionStart: 2, selectionEnd: 2 })).toBe("");
    expect(selectedTextFromTarget(null)).toBe("");
  });

  it("falls back to window selection when target has no range selection", () => {
    expect(getSelectedText(null, () => ({ toString: () => "選択済み" }))).toBe("選択済み");
    expect(getSelectedText(null, () => ({ toString: () => "" }))).toBe("");
    expect(
      getSelectedText(
        { value: "hello", selectionStart: 0, selectionEnd: 2 } as unknown as EventTarget,
        () => ({ toString: () => "ignored" }),
      ),
    ).toBe("he");
  });

  it("clamps menu position inside the viewport", () => {
    expect(clampMenuPosition(100, 120, 800, 600, 150, 40)).toEqual({ x: 100, y: 120 });
    expect(clampMenuPosition(790, 590, 800, 600, 150, 40)).toEqual({ x: 646, y: 556 });
    expect(clampMenuPosition(-10, -5, 800, 600, 150, 40)).toEqual({ x: 4, y: 4 });
  });

  it("copies via clipboard API and falls back to execCommand when clipboard rejects", async () => {
    const write = vi.fn().mockResolvedValue(undefined);
    const exec = vi.fn().mockReturnValue(true);
    expect(await copyText("abc", write, exec)).toBe(true);
    expect(write).toHaveBeenCalledExactlyOnceWith("abc");
    expect(exec).not.toHaveBeenCalled();

    const failingWrite = vi.fn().mockRejectedValue(new Error("denied"));
    expect(await copyText("abc", failingWrite, exec)).toBe(true);
    expect(exec).toHaveBeenCalledTimes(1);

    expect(await copyText("", write, exec)).toBe(false);
  });
});
