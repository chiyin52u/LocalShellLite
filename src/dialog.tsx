import { useEffect, useState } from "react";

type ConfirmOptions = {
  title?: string;
  confirmLabel?: string;
  danger?: boolean;
};

type ConfirmRequest = ConfirmOptions & {
  message: string;
  resolve: (ok: boolean) => void;
};

let enqueue: ((request: ConfirmRequest) => void) | null = null;

export function askConfirm(message: string, options: ConfirmOptions = {}) {
  return new Promise<boolean>((resolve) => {
    if (!enqueue) {
      resolve(false);
      return;
    }
    enqueue({ ...options, message, resolve });
  });
}

export function ConfirmHost() {
  const [request, setRequest] = useState<ConfirmRequest | null>(null);

  useEffect(() => {
    enqueue = (next) => setRequest(next);
    return () => {
      enqueue = null;
    };
  }, []);

  useEffect(() => {
    if (!request) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") finish(false);
      if (event.key === "Enter") finish(true);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [request]);

  function finish(ok: boolean) {
    request?.resolve(ok);
    setRequest(null);
  }

  if (!request) return null;
  return (
    <div className="modalback confirmback" onClick={(event) => event.target === event.currentTarget && finish(false)}>
      <div className="modal confirm" role="dialog" aria-modal="true">
        <h3>{request.title ?? "确认"}</h3>
        <p>{request.message}</p>
        <div className="modal-actions">
          <button className="btn" onClick={() => finish(false)}>取消</button>
          <button className={`btn ${request.danger ? "danger" : "primary"}`} onClick={() => finish(true)}>
            {request.confirmLabel ?? "确定"}
          </button>
        </div>
      </div>
    </div>
  );
}
