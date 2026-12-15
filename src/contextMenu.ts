export interface MenuPosition {
  x: number;
  y: number;
}

interface SelectionTarget {
  value: string;
  selectionStart: number | null;
  selectionEnd: number | null;
}

export function selectedTextFromTarget(target: unknown): string {
  if (!target || typeof target !== "object") return "";
  const candidate = target as Partial<SelectionTarget>;
  if (typeof candidate.value !== "string") return "";
  if (typeof candidate.selectionStart !== "number" || typeof candidate.selectionEnd !== "number") {
    return "";
  }
  const start = Math.min(candidate.selectionStart, candidate.selectionEnd);
  const end = Math.max(candidate.selectionStart, candidate.selectionEnd);
  return candidate.value.slice(start, end);
}

export function getSelectedText(
  target: EventTarget | null,
  getSelection: () => { toString(): string } | null = () => window.getSelection(),
): string {
  const fromTarget = selectedTextFromTarget(target);
  if (fromTarget) return fromTarget;
  return getSelection()?.toString() ?? "";
}

export function clampMenuPosition(
  x: number,
  y: number,
  viewportWidth: number,
  viewportHeight: number,
  menuWidth: number,
  menuHeight: number,
  margin = 4,
): MenuPosition {
  const maxX = Math.max(margin, viewportWidth - menuWidth - margin);
  const maxY = Math.max(margin, viewportHeight - menuHeight - margin);
  return {
    x: Math.max(margin, Math.min(x, maxX)),
    y: Math.max(margin, Math.min(y, maxY)),
  };
}

export async function copyText(
  text: string,
  writeText?: (value: string) => Promise<void>,
  execCopy?: () => boolean,
): Promise<boolean> {
  if (!text) return false;
  const clipboardWrite = writeText
    ?? (typeof navigator !== "undefined" && navigator.clipboard?.writeText
      ? (value: string) => navigator.clipboard.writeText(value)
      : undefined);
  if (clipboardWrite) {
    try {
      await clipboardWrite(text);
      return true;
    } catch {
      // Fall through to execCommand fallback.
    }
  }
  const fallbackCopy = execCopy
    ?? (typeof document !== "undefined" && typeof document.execCommand === "function"
      ? () => document.execCommand("copy")
      : undefined);
  if (fallbackCopy) {
    try {
      return fallbackCopy();
    } catch {
      return false;
    }
  }
  return false;
}
