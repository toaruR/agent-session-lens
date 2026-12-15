// Pure display helpers (architecture-v5 section 4).

/** Keep attachment metadata out of the single-line preview of a Codex prompt. */
export function requestPreview(message?: string): string {
  const text = message?.trim() ?? "";
  const marker = "## My request:";
  const index = text.startsWith("# Files mentioned by the user:") ? text.indexOf(marker) : -1;
  return (index < 0 ? text : text.slice(index + marker.length)).trim().replace(/\s+/g, " ");
}

/** Collapse whitespace for the single-line preview of an assistant reply. */
export function replyPreview(message?: string): string {
  return (message?.trim() ?? "").replace(/\s+/g, " ");
}

export function relativeTime(ageS: number, source?: "event" | "file_mtime"): string {
  const base = ageS < 60 ? "1分未満" : `${Math.floor(ageS / 60)}分前`;
  return source === "file_mtime" ? `~${base}` : base;
}

export function updatingLabel(updating: boolean, confidence?: "high" | "low"): string {
  if (!updating) return "";
  return confidence === "low" ? "更新中?" : "更新中";
}
