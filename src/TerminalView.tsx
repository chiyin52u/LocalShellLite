import { forwardRef, useEffect, useImperativeHandle, useRef } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { terminalInput, terminalResize } from "./api";

export type TerminalActions = {
  copy: () => void;
  paste: () => void;
  selectAll: () => void;
};

type Props = {
  terminalId: number;
  active: boolean;
  fontSize: number;
  fontFamily: string;
  writer: (write: (data: Uint8Array) => void) => void;
  onContextMenu: (event: React.MouseEvent, actions: TerminalActions) => void;
};

const TerminalView = forwardRef<TerminalActions, Props>(function TerminalView(
  { terminalId, active, fontSize, fontFamily, writer, onContextMenu },
  ref,
) {
  const hostRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<Terminal | null>(null);
  const fitRef = useRef<FitAddon | null>(null);
  const writerRef = useRef(writer);
  writerRef.current = writer;

  const restoreFocus = () => {
    const term = termRef.current;
    if (!term) return;
    term.clearSelection();
    term.focus();
  };

  const actions = (): TerminalActions => ({
    copy: () => {
      const selected = termRef.current?.getSelection();
      if (selected) navigator.clipboard.writeText(selected).catch(() => undefined);
    },
    paste: () => {
      navigator.clipboard.readText().then((text) => {
        if (text) terminalInput(terminalId, text).catch(() => undefined);
      }).catch(() => undefined).finally(() => {
        window.setTimeout(restoreFocus, 0);
      });
    },
    selectAll: () => termRef.current?.selectAll(),
  });

  useImperativeHandle(ref, actions);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const term = new Terminal({
      cursorBlink: true,
      fontSize,
      fontFamily,
      scrollback: 5000,
      theme: {
        background: "#080e19",
        foreground: "#dce6f2",
        cursor: "#70ded3",
      },
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(host);
    fit.fit();
    termRef.current = term;
    fitRef.current = fit;
    writerRef.current((data) => term.write(data));
    const input = term.onData((data) => {
      terminalInput(terminalId, data).catch(() => undefined);
    });
    const resize = () => {
      fit.fit();
      terminalResize(terminalId, term.cols, term.rows).catch(() => undefined);
    };
    const observer = new ResizeObserver(resize);
    observer.observe(host);
    resize();

    let ignoreNativePaste = false;
    const onKey = (event: KeyboardEvent) => {
      if (!event.ctrlKey || !event.shiftKey) return true;
      const key = event.key.toLowerCase();
      if (key !== "c" && key !== "v") return true;
      if (event.type === "keydown" && !event.repeat) {
        if (key === "c") actions().copy();
        else {
          ignoreNativePaste = true;
          actions().paste();
          window.setTimeout(() => {
            ignoreNativePaste = false;
          }, 300);
        }
      }
      return false;
    };
    term.attachCustomKeyEventHandler(onKey);
    const onPaste = (event: ClipboardEvent) => {
      if (ignoreNativePaste) {
        ignoreNativePaste = false;
        event.preventDefault();
        event.stopImmediatePropagation();
      }
      window.setTimeout(() => {
        if (termRef.current !== term) return;
        term.clearSelection();
        term.focus();
      }, 0);
    };
    host.addEventListener("paste", onPaste, true);

    return () => {
      host.removeEventListener("paste", onPaste, true);
      observer.disconnect();
      input.dispose();
      term.dispose();
      termRef.current = null;
    };
  }, [terminalId]);

  useEffect(() => {
    const term = termRef.current;
    if (!term) return;
    term.options.fontSize = fontSize;
    term.options.fontFamily = fontFamily;
    fitRef.current?.fit();
  }, [fontSize, fontFamily]);

  useEffect(() => {
    if (!active) return;
    fitRef.current?.fit();
    termRef.current?.focus();
    const term = termRef.current;
    if (term) terminalResize(terminalId, term.cols, term.rows).catch(() => undefined);
  }, [active, terminalId]);

  return (
    <div
      className="terminal-host"
      ref={hostRef}
      hidden={!active}
      onContextMenu={(event) => onContextMenu(event, actions())}
    />
  );
});

export default TerminalView;
