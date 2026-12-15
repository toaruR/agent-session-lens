import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { clampMenuPosition, copyText, getSelectedText, type MenuPosition } from "./contextMenu";

interface MenuState {
  anchor: MenuPosition;
  position: MenuPosition;
  text: string;
}

const ESTIMATED_WIDTH = 152;
const ESTIMATED_HEIGHT = 40;

export function CopyContextMenu() {
  const [menu, setMenu] = useState<MenuState | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const onContextMenu = (e: MouseEvent) => {
      e.preventDefault();
      const text = getSelectedText(e.target);
      if (!text) {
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
      setMenu({ anchor, position, text });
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
    window.addEventListener("scroll", close, true);
    return () => {
      window.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("blur", close);
      window.removeEventListener("resize", close);
      window.removeEventListener("scroll", close, true);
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

  if (!menu) return null;

  return (
    <div
      ref={menuRef}
      role="menu"
      aria-label="コンテキストメニュー"
      style={{ left: menu.position.x, top: menu.position.y }}
      onMouseDown={(e) => e.preventDefault()}
      className="fixed z-50 min-w-36 rounded-md border border-zinc-200 bg-white p-1 text-xs shadow-lg dark:border-zinc-700 dark:bg-zinc-900"
    >
      <button
        type="button"
        role="menuitem"
        onClick={() => {
          const text = menu.text;
          setMenu(null);
          void copyText(text);
        }}
        className="flex w-full cursor-pointer items-center justify-between gap-4 rounded px-2.5 py-1.5 text-left text-zinc-900 hover:bg-zinc-100 focus-visible:bg-zinc-100 focus-visible:outline-none dark:text-zinc-100 dark:hover:bg-zinc-800 dark:focus-visible:bg-zinc-800"
      >
        <span>コピー</span>
        <span className="text-zinc-400 dark:text-zinc-500">Ctrl+C</span>
      </button>
    </div>
  );
}
