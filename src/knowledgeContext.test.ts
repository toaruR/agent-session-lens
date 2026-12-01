import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  getSessionKnowledgeContext,
  resetKnowledgeContextLoadsForTest,
  subscribeToKnowledgeContext,
  visibleKnowledgeContext,
} from "./knowledgeContext";
import type { KnowledgeContext } from "./types";

function context(overrides: Partial<KnowledgeContext> = {}): KnowledgeContext {
  return {
    items: Array.from({ length: 6 }, (_, index) => ({
      knowledgeId: String(index), projectKey: "project-a", claim: `claim ${index}`,
      kind: "fact", confidence: 0.9, state: "active", verifiedAt: "2026-12-01T00:00:00Z",
      revision: 1, evidence: [],
    })),
    truncated: true,
    ...overrides,
  };
}

describe("knowledge context", () => {
  beforeEach(resetKnowledgeContextLoadsForTest);

  it("loads_once_after_first_user_message", async () => {
    const load = vi.fn().mockResolvedValue(context());
    const onLoaded = vi.fn();

    subscribeToKnowledgeContext("codex:one", false, onLoaded, load);
    expect(load).not.toHaveBeenCalled();
    subscribeToKnowledgeContext("codex:one", true, onLoaded, load);
    await vi.waitFor(() => expect(onLoaded).toHaveBeenCalledTimes(1));

    expect(load).toHaveBeenCalledExactlyOnceWith("codex:one");
  });

  it("renders_unsuppressed_context_limit_and_truncation", () => {
    const visible = visibleKnowledgeContext(context());
    expect(visible?.items).toHaveLength(5);
    expect(visible?.truncated).toBe(true);
  });

  it("rerender_does_not_redisplay", async () => {
    const load = vi.fn().mockResolvedValue(context());
    const onLoaded = vi.fn();
    const unsubscribe = subscribeToKnowledgeContext("agy:one", true, onLoaded, load);
    await vi.waitFor(() => expect(onLoaded).toHaveBeenCalledTimes(1));
    unsubscribe?.();

    subscribeToKnowledgeContext("agy:one", true, onLoaded, load);
    expect(load).toHaveBeenCalledTimes(1);
    expect(onLoaded).toHaveBeenCalledTimes(1);
  });

  it("delivers the pending result after effect cleanup and setup", async () => {
    const load = vi.fn().mockResolvedValue(context());
    const cancelled = vi.fn();
    const onLoaded = vi.fn();
    const unsubscribe = subscribeToKnowledgeContext("codex:one", true, cancelled, load);
    unsubscribe?.();

    subscribeToKnowledgeContext("codex:one", true, onLoaded, load);
    await vi.waitFor(() => expect(onLoaded).toHaveBeenCalledWith(visibleKnowledgeContext(context())));

    expect(load).toHaveBeenCalledTimes(1);
    expect(cancelled).not.toHaveBeenCalled();
  });

  it.each(["no_project", "no_active_knowledge", "source_partial", "store_disabled"] as const)("suppressed_context_is_hidden: %s", (suppressed) => {
    expect(visibleKnowledgeContext(context({ suppressed }))).toBeNull();
  });

  it("invoke_has_no_foreign_project_key", async () => {
    const calls: unknown[][] = [];
    const fakeInvoke = async <T,>(...args: unknown[]) => {
      calls.push(args);
      return context({ items: [] }) as T;
    };
    await getSessionKnowledgeContext("claude:one", fakeInvoke as typeof import("@tauri-apps/api/core").invoke);
    expect(calls).toEqual([["get_session_knowledge_context", { sessionUid: "claude:one" }]]);
  });
});
