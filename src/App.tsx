import { useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  answerHostKey,
  closeTerminal,
  connectHost,
  deleteHost,
  disconnectHost,
  hostLatency,
  hostSystem,
  loadSnapshot,
  metricsSnapshot,
  openTerminal,
  pickPrivateKey,
  saveGroup,
  saveHost,
  sftpCancel,
  sftpStartDownload,
  sftpStartUpload,
} from "./api";
import ContextMenu, { type MenuItem, type MenuState } from "./ContextMenu";
import { askConfirm, ConfirmHost } from "./dialog";
import { Icon } from "./icons";
import { Select } from "./Select";
import MetricsPanel from "./MetricsPanel";
import OsLogo, { type SystemInfo } from "./OsLogo";
import SftpView from "./SftpView";
import TerminalView, { type TerminalActions } from "./TerminalView";
import { decodeBase64, type TerminalTab } from "./terminal";
import licenseText from "../LICENSE?raw";
import type {
  Group,
  Host,
  HostInput,
  HostKeyChallenge,
  MetricsSnapshot,
  Snapshot,
  TerminalChunk,
  TerminalClosed,
  TransferProgress,
} from "./types";

type SftpTab = { hostId: number; title: string };

const emptyForm = (): HostInput => ({
  groupId: null,
  name: "",
  host: "",
  port: 22,
  username: "",
  authMethod: "password",
  privateKeyPath: "",
  password: "",
  passphrase: "",
});

export default function App() {
  const [data, setData] = useState<Snapshot>({ groups: [], hosts: [], connections: [] });
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [query, setQuery] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [editor, setEditor] = useState<HostInput | null>(null);
  const [challenge, setChallenge] = useState<HostKeyChallenge | null>(null);
  const [tabs, setTabs] = useState<TerminalTab[]>([]);
  const [activeTerminal, setActiveTerminal] = useState<number | null>(null);
  const [fontSize, setFontSize] = useState(() => Number(localStorage.getItem("localshell.fontSize")) || 13);
  const [fontFamily, setFontFamily] = useState(() => localStorage.getItem("localshell.fontFamily") || "Consolas, Cascadia Code, monospace");
  const [view, setView] = useState<"terminal" | "sftp">("terminal");
  const [sftpTabs, setSftpTabs] = useState<SftpTab[]>([]);
  const [activeSftp, setActiveSftp] = useState<number | null>(null);
  const [transfers, setTransfers] = useState<TransferProgress[]>([]);
  const [metrics, setMetrics] = useState<MetricsSnapshot | null>(null);
  const [system, setSystem] = useState<SystemInfo | null>(null);
  const [latency, setLatency] = useState<number | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const [showLicense, setShowLicense] = useState(false);
  const [maximized, setMaximized] = useState(false);
  const writers = useRef(new Map<number, (data: Uint8Array) => void>());
  const pending = useRef(new Map<number, Uint8Array[]>());
  const terminalActions = useRef(new Map<number, TerminalActions>());

  const selected = data.hosts.find((host) => host.id === selectedId) ?? null;
  const connected = data.connections.find((item) => item.hostId === selectedId) ?? null;

  async function refresh(keepId = selectedId) {
    const next = await loadSnapshot();
    setData(next);
    if (keepId && !next.hosts.some((host) => host.id === keepId)) {
      setSelectedId(next.hosts[0]?.id ?? null);
    } else if (!keepId && next.hosts[0]) {
      setSelectedId((current) => current ?? next.hosts[0].id);
    }
  }

  useEffect(() => {
    const blockNativeMenu = (event: MouseEvent) => {
      const target = event.target as HTMLElement | null;
      if (target?.closest("input, textarea")) return;
      event.preventDefault();
    };
    window.addEventListener("contextmenu", blockNativeMenu);
    return () => window.removeEventListener("contextmenu", blockNativeMenu);
  }, []);

  useEffect(() => {
    const appWindow = getCurrentWindow();
    appWindow.isMaximized().then(setMaximized).catch(() => undefined);
    const unlisten = appWindow.onResized(() => {
      appWindow.isMaximized().then(setMaximized).catch(() => undefined);
    });
    return () => {
      unlisten.then((stop) => stop());
    };
  }, []);

  useEffect(() => {
    refresh(null).catch((err) => setError(String(err)));
    const unlistenKey = listen<HostKeyChallenge>("host-key", (event) => {
      setChallenge(event.payload);
    });
    const unlistenData = listen<TerminalChunk>("terminal-data", (event) => {
      const bytes = decodeBase64(event.payload.data);
      const write = writers.current.get(event.payload.terminalId);
      if (write) write(bytes);
      else {
        const queued = pending.current.get(event.payload.terminalId) ?? [];
        queued.push(bytes);
        pending.current.set(event.payload.terminalId, queued);
      }
    });
    const unlistenTransfer = listen<TransferProgress>("transfer-progress", (event) => {
      setTransfers((current) => {
        const next = current.filter((item) => item.transferId !== event.payload.transferId);
        return [event.payload, ...next].slice(0, 12);
      });
    });
    const unlistenSession = listen<{ hostId: number; reason: string }>("session-closed", (event) => {
      setError(event.payload.reason);
      setTabs((current) =>
        current.map((tab) => (tab.hostId === event.payload.hostId ? { ...tab, closed: true } : tab)),
      );
      setSftpTabs((current) => current.filter((tab) => tab.hostId !== event.payload.hostId));
      setActiveSftp((current) => (current === event.payload.hostId ? null : current));
      setView((current) => (current === "sftp" ? "terminal" : current));
      setMetrics(null);
      loadSnapshot().then(setData).catch((err) => setError(String(err)));
    });
    const unlistenClosed = listen<TerminalClosed>("terminal-closed", (event) => {
      setTabs((current) =>
        current.map((tab) =>
          tab.terminalId === event.payload.terminalId ? { ...tab, closed: true } : tab,
        ),
      );
      const write = writers.current.get(event.payload.terminalId);
      write?.(new TextEncoder().encode(`\r\n[${event.payload.reason}]\r\n`));
    });
    return () => {
      unlistenKey.then((stop) => stop());
      unlistenData.then((stop) => stop());
      unlistenClosed.then((stop) => stop());
      unlistenTransfer.then((stop) => stop());
      unlistenSession.then((stop) => stop());
    };
  }, []);

  useEffect(() => {
    localStorage.setItem("localshell.fontSize", String(fontSize));
    localStorage.setItem("localshell.fontFamily", fontFamily);
  }, [fontSize, fontFamily]);

  useEffect(() => {
    if (!selectedId || !connected) {
      setSystem(null);
      return;
    }
    let cancelled = false;
    hostSystem(selectedId)
      .then((next) => {
        if (!cancelled) setSystem(next);
      })
      .catch(() => {
        if (!cancelled) setSystem(null);
      });
    return () => {
      cancelled = true;
    };
  }, [selectedId, connected]);

  useEffect(() => {
    if (!selectedId || !connected) {
      setLatency(null);
      return;
    }
    let cancelled = false;
    const load = () => {
      hostLatency(selectedId)
        .then((next) => {
          if (!cancelled) setLatency(next);
        })
        .catch(() => {
          if (!cancelled) setLatency(null);
        });
    };
    load();
    const timer = window.setInterval(load, 4000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [selectedId, connected]);

  useEffect(() => {
    if (!selectedId || !connected) {
      setMetrics(null);
      return;
    }
    let cancelled = false;
    const load = () => {
      metricsSnapshot(selectedId)
        .then((next) => {
          if (!cancelled) setMetrics(next);
        })
        .catch(() => undefined);
    };
    load();
    const timer = window.setInterval(load, 2000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [selectedId, connected]);

  const visible = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return data.hosts;
    return data.hosts.filter((host) =>
      `${host.name} ${host.host} ${host.username}`.toLowerCase().includes(q),
    );
  }, [data.hosts, query]);

  function hostsIn(groupId: number | null) {
    return visible.filter((host) => host.groupId === groupId);
  }

  function openMenu(event: React.MouseEvent, items: MenuItem[]) {
    event.preventDefault();
    event.stopPropagation();
    setMenu({ x: event.clientX, y: event.clientY, items });
  }

  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError("");
    try {
      await action();
      await refresh();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  function openCreate() {
    setEditor(emptyForm());
  }

  async function openShell(hostId: number, title: string) {
    const opened = await openTerminal(hostId, 80, 24);
    setTabs((current) => [
      ...current,
      { terminalId: opened.terminalId, hostId, title, closed: false },
    ]);
    setActiveTerminal(opened.terminalId);
    setSelectedId(hostId);
    setView("terminal");
  }

  function openSftp(hostId: number, title: string) {
    setSftpTabs((current) => (current.some((tab) => tab.hostId === hostId) ? current : [...current, { hostId, title }]));
    setActiveSftp(hostId);
    setSelectedId(hostId);
    setView("sftp");
  }

  function selectHost(id: number) {
    setSelectedId(id);
    const tab = tabs.find((item) => item.hostId === id && !item.closed) ?? tabs.find((item) => item.hostId === id);
    setActiveTerminal(tab?.terminalId ?? null);
    if (view === "sftp" && sftpTabs.some((item) => item.hostId === id)) setActiveSftp(id);
  }

  function openEdit(host: Host) {
    setEditor({
      id: host.id,
      groupId: host.groupId,
      name: host.name,
      host: host.host,
      port: host.port,
      username: host.username,
      authMethod: host.authMethod,
      privateKeyPath: host.privateKeyPath ?? "",
      password: "",
      passphrase: "",
    });
  }

  async function connectAndOpen(host: Host) {
    await connectHost(host.id);
    await openShell(host.id, host.name);
  }

  async function disconnectSelected(hostId: number) {
    await disconnectHost(hostId);
    setTabs((current) => current.filter((tab) => tab.hostId !== hostId));
    setSftpTabs((current) => current.filter((tab) => tab.hostId !== hostId));
    setActiveTerminal(null);
    setActiveSftp(null);
    setView("terminal");
    setMetrics(null);
  }

  function closeTerminalTab(terminalId: number) {
    closeTerminal(terminalId).catch((err) => setError(String(err)));
    setTabs((current) => current.filter((item) => item.terminalId !== terminalId));
    if (activeTerminal === terminalId) setActiveTerminal(null);
  }

  function closeSftpTab(hostId: number) {
    setSftpTabs((current) => current.filter((item) => item.hostId !== hostId));
    if (activeSftp === hostId) {
      setActiveSftp(null);
      setView("terminal");
    }
  }

  const appWindow = getCurrentWindow();

  return (
    <div className="app">
      <header
        className="topbar"
        data-tauri-drag-region
        onMouseDownCapture={(event) => {
          if (event.button !== 0) return;
          if ((event.target as HTMLElement).closest(".window-controls")) return;
          // The second press of a double-click must not start a drag. A drag
          // swallows the mouse release, so the page can resize while the window stays put.
          event.preventDefault();
          event.stopPropagation();
          if (event.detail > 1) {
            appWindow.toggleMaximize().catch(() => undefined);
            return;
          }
          appWindow.startDragging().catch(() => undefined);
        }}
      >
        <div className="brand" data-tauri-drag-region>
          <img src="/logo.png" alt="" data-tauri-drag-region />
          <span data-tauri-drag-region>
            LocalShell <span>Lite</span>
          </span>
        </div>
        <div className="window-controls">
          <button className="winbtn" title="最小化" onClick={() => appWindow.minimize().catch(() => undefined)}>
            <Icon.minimize />
          </button>
          <button className="winbtn" title={maximized ? "还原" : "最大化"} onClick={() => appWindow.toggleMaximize().catch(() => undefined)}>
            {maximized ? <Icon.restore /> : <Icon.maximize />}
          </button>
          <button className="winbtn close" title="关闭" onClick={() => appWindow.close().catch(() => undefined)}>
            <Icon.close />
          </button>
        </div>
      </header>

      <main className="main">
        <aside className="sidebar">
          <div className="sidehead">
            <span>服务器</span>
            <div className="side-actions">
              <button className="iconbtn" title="刷新" onClick={() => refresh().catch((err) => setError(String(err)))}>
                <Icon.refresh />
              </button>
              <button className="iconbtn" title="新建主机" onClick={openCreate}>
                <Icon.plus />
              </button>
            </div>
          </div>
          <div className="search">
            <input value={query} placeholder="搜索主机" onChange={(e) => setQuery(e.target.value)} />
          </div>
          <div
            className="host-list"
            onContextMenu={(event) => {
              if ((event.target as HTMLElement).closest(".host")) return;
            }}
          >
            <HostGroup
              title="未分组"
              hosts={hostsIn(null)}
              selectedId={selectedId}
              connections={data.connections}
              onSelect={selectHost}
              onMenu={(event, host) => hostMenu(event, host)}
            />
            {data.groups.map((group) => (
              <HostGroup
                key={group.id}
                title={group.name}
                hosts={hostsIn(group.id)}
                selectedId={selectedId}
                connections={data.connections}
                onSelect={selectHost}
                onMenu={(event, host) => hostMenu(event, host)}
              />
            ))}
          </div>
          <div className="sidefoot">
            <span>{data.hosts.length} 台主机</span>
          </div>
        </aside>

        <section className="workspace">
          <div className="toolbar">
            <div className="crumb">
              <b>{selected?.name ?? "未选择"}</b>
            </div>
            <div className="spacer" />
            <span className="connection" title={connected ? "已连接" : "未连接"}>
              <i className={`status-dot ${connected ? "" : "off"}`} />
            </span>
            <Select
              className="compact"
              title="字号"
              value={String(fontSize)}
              options={[12, 13, 14, 16, 18].map((size) => ({ value: String(size), label: String(size) }))}
              onChange={(value) => setFontSize(Number(value))}
            />
            <Select
              className="compact"
              title="字体"
              value={fontFamily}
              options={[
                { value: "Consolas, Cascadia Code, monospace", label: "Consolas" },
                { value: "Cascadia Code, Consolas, monospace", label: "Cascadia" },
                { value: "Microsoft YaHei, sans-serif", label: "雅黑" },
              ]}
              onChange={setFontFamily}
            />
            {selected && connected && (
              <button className="iconbtn" title="断开" disabled={busy} onClick={() => run(() => disconnectSelected(selected.id))}>
                <Icon.disconnect />
              </button>
            )}
            {selected && connected && (
              <button className="iconbtn" title="新终端" disabled={busy} onClick={() => run(() => openShell(selected.id, selected.name))}>
                <Icon.terminal />
              </button>
            )}
            {selected && connected && (
              <button className="iconbtn" title="浏览文件" onClick={() => openSftp(selected.id, selected.name)}>
                <Icon.folder />
              </button>
            )}
          </div>

          <div
            className="tabs"
            onContextMenu={(event) => {
              if ((event.target as HTMLElement).closest(".tab")) return;
              if (!selected || !connected) return;
              openMenu(event, [
                { label: "新建终端", run: () => run(() => openShell(selected.id, selected.name)) },
                { label: "浏览文件", run: () => openSftp(selected.id, selected.name) },
              ]);
            }}
          >
            {tabs.map((tab) => (
              <button
                key={tab.terminalId}
                className={`tab ${view === "terminal" && tab.terminalId === activeTerminal ? "active" : ""}`}
                onClick={() => {
                  setActiveTerminal(tab.terminalId);
                  setSelectedId(tab.hostId);
                  setView("terminal");
                }}
                onContextMenu={(event) =>
                  openMenu(event, [
                    {
                      label: "新建终端",
                      disabled: !data.connections.some((item) => item.hostId === tab.hostId),
                      run: () => run(() => openShell(tab.hostId, tab.title)),
                    },
                    { label: "关闭", run: () => closeTerminalTab(tab.terminalId) },
                    {
                      label: "关闭其他",
                      run: () => {
                        tabs.filter((item) => item.terminalId !== tab.terminalId).forEach((item) => closeTerminalTab(item.terminalId));
                        setActiveTerminal(tab.terminalId);
                        setSelectedId(tab.hostId);
                        setView("terminal");
                      },
                    },
                  ])
                }
              >
                {tab.title}{tab.closed ? " · 断开" : ""}
                <span
                  className="close"
                  onClick={(event) => {
                    event.stopPropagation();
                    closeTerminalTab(tab.terminalId);
                  }}
                >
                  ×
                </span>
              </button>
            ))}
            {sftpTabs.map((tab) => (
              <button
                key={`sftp-${tab.hostId}`}
                className={`tab ${view === "sftp" && tab.hostId === activeSftp ? "active" : ""}`}
                onClick={() => {
                  setActiveSftp(tab.hostId);
                  setSelectedId(tab.hostId);
                  setView("sftp");
                }}
                onContextMenu={(event) =>
                  openMenu(event, [
                    { label: "新建终端", run: () => run(() => openShell(tab.hostId, tab.title)) },
                    { label: "关闭", run: () => closeSftpTab(tab.hostId) },
                  ])
                }
              >
                {tab.title} · SFTP
                <span
                  className="close"
                  onClick={(event) => {
                    event.stopPropagation();
                    closeSftpTab(tab.hostId);
                  }}
                >
                  ×
                </span>
              </button>
            ))}
          </div>

          <div className="content">
            <div className="center">
              {view === "sftp" && activeSftp && (
                <SftpView hostId={activeSftp} onError={setError} onMenu={openMenu} />
              )}
              {tabs.length > 0 && (
                <div
                  className="terminal-stack"
                  hidden={view !== "terminal" || !selectedId || !tabs.some((tab) => tab.hostId === selectedId)}
                >
                  {tabs.map((tab) => (
                    <TerminalView
                      key={tab.terminalId}
                      terminalId={tab.terminalId}
                      active={tab.terminalId === activeTerminal}
                      fontSize={fontSize}
                      fontFamily={fontFamily}
                      ref={(actions) => {
                        if (actions) terminalActions.current.set(tab.terminalId, actions);
                        else terminalActions.current.delete(tab.terminalId);
                      }}
                      writer={(write) => {
                        writers.current.set(tab.terminalId, write);
                        const queued = pending.current.get(tab.terminalId) ?? [];
                        queued.forEach((chunk) => write(chunk));
                        pending.current.delete(tab.terminalId);
                      }}
                      onContextMenu={(event, actions) =>
                        openMenu(event, [
                          { label: "复制", run: actions.copy },
                          { label: "粘贴", run: actions.paste },
                          { label: "全选", run: actions.selectAll },
                        ])
                      }
                    />
                  ))}
                </div>
              )}
              {view !== "sftp" && (!selectedId || !tabs.some((tab) => tab.hostId === selectedId)) && (
              <div className="panel">
                {!selected ? (
                  <div className="welcome">
                    <img src="/logo.png" alt="" />
                    <h2>LocalShell Lite</h2>
                    <p>{data.hosts.length === 0 ? "还没有主机。添加一台服务器后即可连接。" : "从左侧选择一台主机。"}</p>
                    {data.hosts.length === 0 && (
                      <button className="btn primary" onClick={openCreate}>添加主机</button>
                    )}
                  </div>
                ) : (
                  <div className="card hostcard">
                    <div className="hostcard-head">
                      <div className="oslogo"><OsLogo id={system?.id} /></div>
                      <div>
                        <h2>{selected.name}</h2>
                        <div className="hostmeta">
                          {system
                            ? `${system.name}${system.version ? ` ${system.version}` : ""}`
                            : connected
                              ? "正在识别系统"
                              : "连接后显示系统"}
                        </div>
                      </div>
                    </div>
                    <div className="hostfacts">
                      <span>地址<b>{selected.username}@{selected.host}:{selected.port}</b></span>
                      <span>认证<b>{selected.authMethod === "password" ? "密码" : "私钥"}</b></span>
                      <span>状态<b className={connected ? "ok" : ""}>{connected ? "已连接" : "未连接"}</b></span>
                    </div>
                    {connected && <div className="fingerprint">{connected.fingerprint}</div>}
                    <div className="actions">
                      {!connected && (
                        <button className="iconbtn primary" title="连接" disabled={busy} onClick={() => run(() => connectAndOpen(selected))}>
                          <Icon.connect />
                        </button>
                      )}
                      <button className="iconbtn" title="编辑" onClick={() => openEdit(selected)}><Icon.edit /></button>
                      {connected && (
                        <button className="iconbtn primary" title="打开终端" disabled={busy} onClick={() => run(() => openShell(selected.id, selected.name))}>
                          <Icon.terminal />
                        </button>
                      )}
                      {connected && (
                        <button className="iconbtn" title="浏览文件" onClick={() => openSftp(selected.id, selected.name)}>
                          <Icon.folder />
                        </button>
                      )}
                      <button
                        className="iconbtn danger"
                        title="删除"
                        disabled={busy || !!connected}
                        onClick={() => {
                          askConfirm(`删除主机 ${selected.name}？`, { title: "删除主机", confirmLabel: "删除", danger: true }).then((ok) => {
                            if (ok) run(() => deleteHost(selected.id));
                          });
                        }}
                      >
                        <Icon.trash />
                      </button>
                    </div>
                    {error && <div className="notice">{error}</div>}
                  </div>
                )}
                {!selected && error && <div className="notice">{error}</div>}
              </div>
              )}
              {(tabs.length > 0 || view === "sftp") && error && <div className="notice terminal-error">{error}</div>}
            </div>
            <aside className="rightpanel">
              <div className="linkinfo">
                <span className={`linkmark ${connected ? "on" : ""}`} title={connected ? "已连接" : "未连接"}>
                  {connected ? <Icon.connect /> : <Icon.disconnect />}
                </span>
                <div className="linktext">
                  <div>{selected?.name ?? "未选择主机"}</div>
                  <div className="hostmeta">
                    {selected ? `${selected.username}@${selected.host}:${selected.port}` : "选择主机后显示"}
                  </div>
                </div>
                <span className="latency" title="当前延迟">{connected ? (latency == null ? "— ms" : `${latency} ms`) : "— ms"}</span>
              </div>
              <MetricsPanel metrics={connected ? metrics : null} />
              {transfers.map((item) => (
                <div className="transfer" key={item.transferId}>
                  <div className="transfer-row">
                    <b>{item.direction === "upload" ? "↑" : "↓"} {item.name}</b>
                    <span>{transferLabel(item)}</span>
                  </div>
                  <div className="progress"><i style={{ width: `${transferPercent(item)}%` }} /></div>
                  <small>{formatBytes(item.transferred)} / {formatBytes(item.total)} · {formatBytes(item.speed)}/s</small>
                  {item.error && <small className="warn">{item.error}</small>}
                  <div className="transfer-actions">
                    {item.status === "running" && (
                      <button className="iconbtn" title="取消" onClick={() => sftpCancel(item.transferId).catch((err) => setError(String(err)))}>
                        <Icon.close />
                      </button>
                    )}
                    {(item.status === "failed" || item.status === "cancelled") && (
                      <button className="iconbtn" title="重试" onClick={() => retryTransfer(item).catch((err) => setError(String(err)))}>
                        <Icon.refresh />
                      </button>
                    )}
                  </div>
                </div>
              ))}
              {!connected || !metrics?.processes.length ? null : (
                <div className="proc">
                  <div className="proc-row proc-head"><span>名称</span><span>CPU</span><span>内存</span></div>
                  {metrics.processes.map((item, index) => (
                    <div className="proc-row" key={`${item.name}-${index}`}>
                      <span title={item.name}>{item.name}</span>
                      <span>{item.cpu.toFixed(1)}</span>
                      <span>{item.memory.toFixed(1)}</span>
                    </div>
                  ))}
                </div>
              )}
            </aside>
          </div>
        </section>
      </main>

      <footer className="bottom">
        <span title={data.connections.length ? "存在已连接会话" : "当前没有活动连接"}>
          <i className={`status-dot ${data.connections.length ? "" : "off"}`} />
          {data.connections.length}
        </span>
        <button className="license-link" type="button" onClick={() => setShowLicense(true)}>
          MIT 许可证
        </button>
      </footer>

      {editor && (
        <HostEditor
          value={editor}
          groups={data.groups}
          editing={data.hosts.find((host) => host.id === editor.id)}
          onClose={() => setEditor(null)}
          onCreateGroup={async (name) => {
            const group = await saveGroup(name);
            await refresh();
            return group;
          }}
          onSave={async (input) => {
            const saved = await saveHost(input);
            setSelectedId(saved.id);
            setEditor(null);
            await refresh();
          }}
        />
      )}

      {challenge && (
        <div className="modalback">
          <div className="modal">
            <h3>{challenge.changed ? "主机指纹已变化" : "确认主机指纹"}</h3>
            <p>
              {challenge.host}:{challenge.port} 的 {challenge.keyType} 指纹：
            </p>
            <div className="fingerprint">{challenge.fingerprint}</div>
            {challenge.changed && (
              <p className="warn">已保存的指纹是 {challenge.previousFingerprint}。指纹变化时连接会被拒绝，请先核对服务器。</p>
            )}
            <div className="modal-actions">
              <button
                className="btn"
                onClick={() => {
                  answerHostKey(challenge.requestId, false).catch((err) => setError(String(err)));
                  setChallenge(null);
                }}
              >
                {challenge.changed ? "关闭" : "拒绝"}
              </button>
              {!challenge.changed && (
                <button
                  className="btn primary"
                  onClick={() => {
                    answerHostKey(challenge.requestId, true).catch((err) => setError(String(err)));
                    setChallenge(null);
                  }}
                >
                  信任并保存
                </button>
              )}
            </div>
          </div>
        </div>
      )}

      {showLicense && (
        <div
          className="modalback"
          onClick={() => setShowLicense(false)}
          onKeyDown={(event) => {
            if (event.key === "Escape") setShowLicense(false);
          }}
        >
          <div className="modal license-modal" onClick={(event) => event.stopPropagation()}>
            <h3>MIT 许可证</h3>
            <pre className="license-text">{licenseText}</pre>
            <div className="modal-actions">
              <button className="btn" type="button" onClick={() => setShowLicense(false)}>
                关闭
              </button>
            </div>
          </div>
        </div>
      )}

      <ConfirmHost />
      <ContextMenu menu={menu} onClose={() => setMenu(null)} />
    </div>
  );

  function hostMenu(event: React.MouseEvent, host: Host) {
    const live = data.connections.some((item) => item.hostId === host.id);
    selectHost(host.id);
    openMenu(event, [
      live
        ? { label: "断开", run: () => run(() => disconnectSelected(host.id)) }
        : { label: "连接", run: () => run(() => connectAndOpen(host)) },
      { label: "新建终端", disabled: !live, run: () => run(() => openShell(host.id, host.name)) },
      { label: "浏览文件", disabled: !live, run: () => openSftp(host.id, host.name) },
      { label: "编辑", run: () => openEdit(host) },
      {
        label: "删除",
        danger: true,
        disabled: live,
        run: () => {
          askConfirm(`删除主机 ${host.name}？`, { title: "删除主机", confirmLabel: "删除", danger: true }).then((ok) => {
            if (ok) run(() => deleteHost(host.id));
          });
        },
      },
    ]);
  }
}

async function retryTransfer(item: TransferProgress) {
  if (item.direction === "upload") {
    const remoteDir = item.remotePath.replace(/\/[^/]+$/, "") || "/";
    await sftpStartUpload(item.hostId, remoteDir, item.localPath, true);
    return;
  }
  await sftpStartDownload(item.hostId, item.remotePath, item.localPath, true);
}

function transferPercent(item: TransferProgress) {
  if (item.status === "done") return 100;
  if (!item.total) return 0;
  return Math.min(100, Math.round((item.transferred / item.total) * 100));
}

function transferLabel(item: TransferProgress) {
  if (item.status === "done") return "完成";
  if (item.status === "failed") return "失败";
  if (item.status === "cancelled") return "已取消";
  return `${transferPercent(item)}%`;
}

function formatBytes(size: number) {
  if (size < 1024) return `${size} B`;
  if (size < 1024 * 1024) return `${(size / 1024).toFixed(1)} KB`;
  return `${(size / 1024 / 1024).toFixed(1)} MB`;
}

function HostGroup({
  title,
  hosts,
  selectedId,
  connections,
  onSelect,
  onMenu,
}: {
  title: string;
  hosts: Host[];
  selectedId: number | null;
  connections: { hostId: number }[];
  onSelect: (id: number) => void;
  onMenu: (event: React.MouseEvent, host: Host) => void;
}) {
  if (hosts.length === 0) return null;
  return (
    <>
      <div className="group-label"><span>{title}</span></div>
      {hosts.map((host) => (
        <div
          key={host.id}
          className={`host ${host.id === selectedId ? "active" : ""}`}
          onClick={() => onSelect(host.id)}
          onContextMenu={(event) => onMenu(event, host)}
        >
          <div className="hosticon">▣</div>
          <div className="hostinfo">
            <div className="hostname">{host.name}</div>
            <div className="hostmeta">{host.host} · {host.username}</div>
          </div>
          {connections.some((item) => item.hostId === host.id) && <i className="online" />}
        </div>
      ))}
    </>
  );
}

function HostEditor({
  value,
  groups,
  editing,
  onClose,
  onSave,
  onCreateGroup,
}: {
  value: HostInput;
  groups: Group[];
  editing?: Host;
  onClose: () => void;
  onSave: (input: HostInput) => Promise<void>;
  onCreateGroup: (name: string) => Promise<Group>;
}) {
  const [form, setForm] = useState(value);
  const [newGroup, setNewGroup] = useState("");
  const [groupError, setGroupError] = useState("");
  const [saveError, setSaveError] = useState("");
  const [saving, setSaving] = useState(false);
  const set = (patch: Partial<HostInput>) => setForm((current) => ({ ...current, ...patch }));
  const keyName = (form.privateKeyPath ?? "").split(/[/\\]/).filter(Boolean).pop() ?? "";

  async function browseKey() {
    setSaveError("");
    try {
      const path = await pickPrivateKey();
      if (path) set({ privateKeyPath: path });
    } catch (err) {
      setSaveError(String(err));
    }
  }

  async function submit() {
    setSaving(true);
    setSaveError("");
    try {
      await onSave(form);
    } catch (err) {
      setSaveError(String(err));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="modalback" onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div className="modal host-modal" role="dialog" aria-modal="true">
        <div className="host-modal-head">
          <div>
            <h3>{form.id ? "编辑连接" : "新建连接"}</h3>
            <p>保存后可直接连接</p>
          </div>
          <button className="iconbtn" title="关闭" onClick={onClose}><Icon.close /></button>
        </div>
        <div className="host-grid">
          <div className="field">
            <label>名称</label>
            <input autoFocus value={form.name} placeholder="例如：Ubuntu" onChange={(e) => set({ name: e.target.value })} />
          </div>
          <div className="field">
            <label>地址</label>
            <input value={form.host} placeholder="IP 或域名" onChange={(e) => set({ host: e.target.value })} />
          </div>
          <div className="field">
            <label>端口</label>
            <input
              type="number"
              value={form.port}
              onChange={(e) => set({ port: Number(e.target.value) || 22 })}
            />
          </div>
          <div className="field">
            <label>用户名</label>
            <input value={form.username} placeholder="root" onChange={(e) => set({ username: e.target.value })} />
          </div>
          <div className="field">
            <label>分组</label>
            <Select
              value={form.groupId == null ? "" : String(form.groupId)}
              options={[{ value: "", label: "未分组" }, ...groups.map((group) => ({ value: String(group.id), label: group.name }))]}
              onChange={(value) => set({ groupId: value ? Number(value) : null })}
            />
          </div>
          <div className="field">
            <label>新分组</label>
            <div className="group-line">
              <input
                value={newGroup}
                placeholder="名称"
                onChange={(e) => setNewGroup(e.target.value)}
              />
              <button
                className="iconbtn"
                title="创建分组"
                disabled={!newGroup.trim()}
                onClick={() => {
                  const name = newGroup.trim();
                  onCreateGroup(name)
                    .then((group) => {
                      set({ groupId: group.id });
                      setNewGroup("");
                      setGroupError("");
                    })
                    .catch((err) => setGroupError(String(err)));
                }}
              >
                <Icon.plus />
              </button>
            </div>
          </div>
          <div className="field">
            <label>认证</label>
            <Select
              value={form.authMethod}
              options={[
                { value: "password", label: "密码" },
                { value: "private_key", label: "私钥" },
              ]}
              onChange={(value) => set({ authMethod: value as HostInput["authMethod"] })}
            />
          </div>
          {form.authMethod === "password" ? (
            <div className="field">
              <label>{editing?.hasPassword ? "密码，留空保持不变" : "密码"}</label>
              <input type="password" value={form.password ?? ""} onChange={(e) => set({ password: e.target.value })} />
            </div>
          ) : (
            <div className="field">
              <label>{editing?.hasPassphrase ? "口令，留空保持不变" : "私钥口令"}</label>
              <input type="password" value={form.passphrase ?? ""} placeholder="可选" onChange={(e) => set({ passphrase: e.target.value })} />
            </div>
          )}
          {form.authMethod === "private_key" && (
            <div className="field span-2">
              <label>私钥</label>
              <div className="key-pick">
                <input
                  value={form.privateKeyPath ?? ""}
                  placeholder={editing?.hasPrivateKey ? "已保存私钥，可重新选择" : "选择电脑上的私钥文件"}
                  onChange={(e) => set({ privateKeyPath: e.target.value })}
                />
                <button className="btn" type="button" onClick={() => void browseKey()}>选择文件</button>
              </div>
              <div className="key-note">
                {editing?.hasPrivateKey
                  ? "私钥已保存在本机，原文件不在时仍可连接。"
                  : keyName
                    ? `保存后写入本机：${keyName}`
                    : "选择后保存到本机，原文件路径失效也不影响连接。"}
              </div>
            </div>
          )}
        </div>
        {(groupError || saveError) && <div className="notice">{groupError || saveError}</div>}
        <div className="modal-actions">
          <button className="btn" onClick={onClose}>取消</button>
          <button className="btn primary" disabled={saving} onClick={() => void submit()}>保存</button>
        </div>
      </div>
    </div>
  );
}
