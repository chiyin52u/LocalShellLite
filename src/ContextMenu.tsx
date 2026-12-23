import { useEffect } from "react";

export type MenuItem = {
  label: string;
  disabled?: boolean;
  danger?: boolean;
  run: () => void;
};

export type MenuState = {
  x: number;
  y: number;
  items: MenuItem[];
};

export default function ContextMenu({
  menu,
  onClose,
}: {
  menu: MenuState | null;
  onClose: () => void;
}) {
  useEffect(() => {
    if (!menu) return;
    const close = () => onClose();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("click", close);
    window.addEventListener("blur", close);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("blur", close);
      window.removeEventListener("keydown", onKey);
    };
  }, [menu, onClose]);

  if (!menu) return null;
  const left = Math.min(menu.x, window.innerWidth - 180);
  const top = Math.min(menu.y, window.innerHeight - menu.items.length * 32 - 12);
  return (
    <div className="ctxmenu" style={{ left, top }} onClick={(event) => event.stopPropagation()}>
      {menu.items.map((item) => (
        <button
          key={item.label}
          className={item.danger ? "danger" : ""}
          disabled={item.disabled}
          onClick={() => {
            if (item.disabled) return;
            onClose();
            item.run();
          }}
        >
          {item.label}
        </button>
      ))}
    </div>
  );
}
