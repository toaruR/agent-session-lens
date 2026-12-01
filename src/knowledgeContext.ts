import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import type { KnowledgeContext } from "./types";

// Keep the request until a live subscriber receives it. A null entry marks a completed lookup.
const contextLoads = new Map<string, Promise<KnowledgeContext | null> | null>();
const MAX_CONTEXT_ITEMS = 5;

export function resetKnowledgeContextLoadsForTest(): void {
  contextLoads.clear();
}

export function visibleKnowledgeContext(context: KnowledgeContext | null): KnowledgeContext | null {
  if (!context || context.suppressed || context.items.length === 0) return null;
  return { ...context, items: context.items.slice(0, MAX_CONTEXT_ITEMS) };
}

export async function getSessionKnowledgeContext(
  sessionUid: string,
  invokeCommand: typeof invoke = invoke,
): Promise<KnowledgeContext> {
  // Deliberately send only sessionUid: the backend resolves its project boundary.
  return invokeCommand<KnowledgeContext>("get_session_knowledge_context", { sessionUid });
}

export function subscribeToKnowledgeContext(
  sessionUid: string,
  hasFirstUserMessage: boolean,
  onLoaded: (context: KnowledgeContext | null) => void,
  load: typeof getSessionKnowledgeContext = getSessionKnowledgeContext,
): (() => void) | undefined {
  if (!hasFirstUserMessage) return;
  let pending = contextLoads.get(sessionUid);
  if (pending === null) return;
  if (pending === undefined) {
    pending = load(sessionUid).catch(() => null);
    contextLoads.set(sessionUid, pending);
  }

  let active = true;
  void pending.then((result) => {
    if (!active || contextLoads.get(sessionUid) !== pending) return;
    contextLoads.set(sessionUid, null);
    onLoaded(visibleKnowledgeContext(result));
  });
  return () => { active = false; };
}

/** Reads and displays prior knowledge once per session. It never changes agent input or source logs. */
export function useSessionKnowledgeContext(sessionUid: string, hasFirstUserMessage: boolean): KnowledgeContext | null {
  const [loaded, setLoaded] = useState<{ sessionUid: string; context: KnowledgeContext | null }>();

  useEffect(() => subscribeToKnowledgeContext(sessionUid, hasFirstUserMessage, (context) => {
    setLoaded({ sessionUid, context });
  }), [sessionUid, hasFirstUserMessage]);

  return loaded?.sessionUid === sessionUid ? loaded.context : null;
}
