import { useEffect, useRef, useState } from "react";

export function Select({
  value,
  options,
  onChange,
  title,
  className,
}: {
  value: string;
  options: { value: string; label: string }[];
  onChange: (value: string) => void;
  title?: string;
  className?: string;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const current = options.find((item) => item.value === value)?.label ?? value;

  useEffect(() => {
    if (!open) return;
    const close = (event: MouseEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", onKey);
    };
  }, [open]);

  return (
    <div className={`select ${className ?? ""}`} ref={root} title={title}>
      <button type="button" className="select-btn" onClick={() => setOpen((currentOpen) => !currentOpen)}>
        <span>{current}</span>
      </button>
      {open && (
        <div className="select-menu">
          {options.map((item) => (
            <button
              type="button"
              key={item.value}
              className={item.value === value ? "active" : ""}
              onClick={() => {
                onChange(item.value);
                setOpen(false);
              }}
            >
              {item.label}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
