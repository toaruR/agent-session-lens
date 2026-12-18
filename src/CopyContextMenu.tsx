import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { clampMenuPosition, copyText, getSelectedText, type MenuPosition } from "./contextMenu";

interface MenuState {
  anchor: MenuPosition;
  position: MenuPosition;
  text: string;
  key?: string;
  settings?: boolean;
}

const item = "flex w-full cursor-pointer items-center justify-between gap-4 rounded px-2.5 py-1.5 text-left hover:bg-zinc-100 focus-visible:bg-zinc-100 dark:hover:bg-zinc-800 dark:focus-visible:bg-zinc-800 disabled:opacity-50";
const preferences = {
  editor: { vsCode: "VS Code", cursor: "Cursor" },
  git: { browser: "ブラウザ", fork: "Fork" },
} as const;

function loadPreferences() {
  return {
    editor: localStorage.getItem("project.editor") === "cursor" ? "cursor" : "vsCode",
    git: localStorage.getItem("project.git") === "fork" ? "fork" : "browser",
  } as const;
}

const ESTIMATED_WIDTH = 152;
const ESTIMATED_HEIGHT = 40;

export function CopyContextMenu() {
  const [menu, setMenu] = useState<MenuState | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const [prefs, setPrefs] = useState(loadPreferences);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  useEffect(() => {
    if (!notice) return;
    const id = setTimeout(() => setNotice(""), 5000);
    return () => clearTimeout(id);
  }, [notice]);

  async function run(key: string, action: string) {
    setMenu(null);
    setNotice("");
    setBusy(true);
    try {
      setNotice(await invoke<string>("project_action", { key, action }));
    } catch (error) {
      setNotice(typeof error === "string" ? error : "プロジェクト操作に失敗しました");
    } finally {
      setBusy(false);
    }
  }

  useEffect(() => {
    const onContextMenu = (e: MouseEvent) => {
      e.preventDefault();
      const text = getSelectedText(e.target);
      const key = e.target instanceof Element ? e.target.closest<HTMLElement>("tr[data-project-key]")?.dataset.projectKey : undefined;
      if (!text && !key) {
        setMenu(null);
        return;
      }
      const anchor = { x: e.clientX, y: e.clientY };
      const position = clampMenuPosition(
        anchor.x,
        anchor.y,
        window.innerWidth,
        window.innerHeight,
        ESTIMATED_WIDTH,
        ESTIMATED_HEIGHT,
      );
      setMenu({ anchor, position, text, key });
    };
    window.addEventListener("contextmenu", onContextMenu);
    return () => window.removeEventListener("contextmenu", onContextMenu);
  }, []);

  useEffect(() => {
    if (!menu) return;
    const close = () => setMenu(null);
    const onPointerDown = (e: PointerEvent) => {
      if (menuRef.current && e.target instanceof Node && menuRef.current.contains(e.target)) return;
      setMenu(null);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setMenu(null);
    };
    window.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("blur", close);
    window.addEventListener("resize", close);
    const onScroll = (e: Event) => { if (e.target !== menuRef.current) close(); };
    window.addEventListener("scroll", onScroll, true);
    return () => {
      window.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("blur", close);
      window.removeEventListener("resize", close);
      window.removeEventListener("scroll", onScroll, true);
    };
  }, [menu]);

  useLayoutEffect(() => {
    if (!menu || !menuRef.current) return;
    const rect = menuRef.current.getBoundingClientRect();
    const clamped = clampMenuPosition(
      menu.anchor.x,
      menu.anchor.y,
      window.innerWidth,
      window.innerHeight,
      rect.width,
      rect.height,
    );
    if (clamped.x !== menu.position.x || clamped.y !== menu.position.y) {
      setMenu((prev) => (prev ? { ...prev, position: clamped } : null));
    }
  }, [menu]);

  if (!menu) return notice || busy ? (
    <div role="status" className="fixed bottom-3 left-1/2 z-50 -translate-x-1/2 rounded bg-zinc-800 px-3 py-2 text-xs text-white shadow dark:bg-zinc-200 dark:text-zinc-900">
      {busy ? "操作中…" : notice}
    </div>
  ) : null;
  const key = menu.key;

  return (
    <div
      ref={menuRef}
      role="menu"
      aria-label="コンテキストメニュー"
      style={{ left: menu.position.x, top: menu.position.y }}
      onMouseDown={(e) => e.preventDefault()}
      className="fixed z-50 max-h-[calc(100dvh-8px)] min-w-44 overflow-auto rounded-md border border-zinc-200 bg-white p-1 text-xs text-zinc-900 shadow-lg dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-100"
    >
      {key && !menu.settings && <>
        <div className="max-w-64 truncate px-2.5 py-1 text-left text-zinc-500" dir="rtl" title={key}><bdi dir="ltr">{key}</bdi></div>
        {([["エディタ", prefs.editor], ["フォルダ", "folder"], ["Docker", "docker"], ["Git", prefs.git]] as const).map(([label, action]) =>
          <button key={label} type="button" role="menuitem" disabled={busy} className={item} onClick={() => void run(key, action)}>
            {label}
            <span className="text-zinc-500 dark:text-zinc-400">
              {label === "エディタ" ? preferences.editor[prefs.editor] : label === "Git" ? preferences.git[prefs.git] : label === "Docker" ? "起動 / 停止" : ""}
            </span>
          </button>
        )}
        <div className="my-1 border-t border-zinc-200 dark:border-zinc-700" />
        <button type="button" role="menuitem" className={item} onClick={() => setMenu({ ...menu, settings: true })}>設定<span>›</span></button>
      </>}
      {menu.settings && <>
        <button type="button" role="menuitem" className={item} onClick={() => setMenu({ ...menu, settings: false })}>‹　戻る</button>
        {(["editor", "git"] as const).map(group =>
          <div key={group} role="group" className="mt-1 border-t border-zinc-200 pt-1 dark:border-zinc-700">
            <div className="px-2.5 py-1 text-zinc-500">{group === "editor" ? "新しく開くエディタ" : "Git の開き方"}</div>
            {Object.entries(preferences[group]).map(([value, label]) =>
              <button type="button" role="menuitemradio" aria-checked={prefs[group] === value} key={value} className={item}
                onClick={() => {
                  localStorage.setItem("project." + group, value);
                  setPrefs(loadPreferences());
                }}>
                {label}<span>{prefs[group] === value ? "✓" : ""}</span>
              </button>
            )}
          </div>
        )}
      </>}
      {menu.text && !menu.settings && <button
        type="button"
        role="menuitem"
        onClick={() => {
          const text = menu.text;
          setMenu(null);
          void copyText(text);
        }}
        className={item}
      >
        <span>コピー</span>
        <span className="text-zinc-400 dark:text-zinc-500">Ctrl+C</span>
      </button>}
    </div>
  );
}
