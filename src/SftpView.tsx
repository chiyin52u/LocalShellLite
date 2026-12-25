import { useEffect, useRef, useState } from "react";
import {
  pickDownloadPath,
  pickUploadFiles,
  sftpCompress,
  sftpCreateFile,
  sftpExtract,
  sftpList,
  sftpMkdir,
  sftpReadText,
  sftpRemove,
  sftpRename,
  sftpStartDownload,
  sftpStartUpload,
  sftpWriteText,
} from "./api";
import type { MenuItem } from "./ContextMenu";
import { askConfirm } from "./dialog";
import { Icon } from "./icons";
import type { RemoteEntry, RemoteListing } from "./types";

export default function SftpView({
  hostId,
  onError,
  onMenu,
}: {
  hostId: number;
  onError: (message: string) => void;
  onMenu: (event: React.MouseEvent, items: MenuItem[]) => void;
}) {
  const [listing, setListing] = useState<RemoteListing | null>(null);
  const listingRef = useRef<RemoteListing | null>(null);
  const [history, setHistory] = useState<string[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [prompt, setPrompt] = useState<{ kind: "mkdir" | "rename" | "file" | "compress"; value: string; path?: string } | null>(null);
  const [editor, setEditor] = useState<{ path: string; name: string; mode: "view" | "edit"; content: string } | null>(null);

  async function load(path?: string, push = false) {
    setBusy(true);
    onError("");
    try {
      const next = await sftpList(hostId, path);
      const current = listingRef.current;
      if (push && current && current.path !== next.path) {
        setHistory((items) => [...items, current.path]);
      }
      listingRef.current = next;
      setListing(next);
      setSelected(null);
    } catch (err) {
      onError(String(err));
    } finally {
      setBusy(false);
    }
  }

  useEffect(() => {
    setHistory([]);
    listingRef.current = null;
    setListing(null);
    load().catch((err) => onError(String(err)));
  }, [hostId]);

  const current = listing?.entries.find((entry) => entry.path === selected) ?? null;

  async function enter(entry: RemoteEntry) {
    if (entry.kind === "dir" || entry.kind === "symlink") {
      await load(entry.path, true);
      return;
    }
    await openEditor(entry, "view");
  }

  async function openEditor(entry: RemoteEntry, mode: "view" | "edit") {
    if (entry.kind === "dir") {
      onError("文件夹不能打开编辑");
      return;
    }
    setBusy(true);
    onError("");
    try {
      const content = await sftpReadText(hostId, entry.path);
      setEditor({ path: entry.path, name: entry.name, mode, content });
    } catch (err) {
      onError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function saveEditor() {
    if (!editor || editor.mode !== "edit") return;
    setBusy(true);
    try {
      await sftpWriteText(hostId, editor.path, editor.content);
      setEditor(null);
      if (listing) await load(listing.path);
    } catch (err) {
      onError(String(err));
      setBusy(false);
    }
  }

  async function goParent() {
    if (!listing || listing.path === "/") return;
    const parent = listing.path.replace(/\/+$/, "").replace(/\/[^/]+$/, "") || "/";
    await load(parent, true);
  }

  async function goBack() {
    const previous = history[history.length - 1];
    if (!previous) return;
    setHistory((items) => items.slice(0, -1));
    await load(previous, false);
  }

  async function upload(overwritePath?: string) {
    if (!listing) return;
    const files = overwritePath ? [overwritePath] : await pickUploadFiles();
    if (!files || files.length === 0) return;
    for (const localPath of files) {
      let overwrite = false;
      for (;;) {
        const started = await sftpStartUpload(hostId, listing.path, localPath, overwrite);
        if (started.exists) {
          if (!(await askConfirm(`${started.name} 已存在，是否覆盖？`, { title: "覆盖文件", confirmLabel: "覆盖" }))) break;
          overwrite = true;
          continue;
        }
        break;
      }
    }
  }

  async function download(entry: RemoteEntry) {
    if (entry.kind === "dir") {
      onError("请选择文件下载");
      return;
    }
    const localPath = await pickDownloadPath(entry.name);
    if (!localPath) return;
    let overwrite = true;
    for (;;) {
      const started = await sftpStartDownload(hostId, entry.path, localPath, overwrite);
      if (started.exists) {
        if (!(await askConfirm(`${started.name} 已存在，是否覆盖？`, { title: "覆盖文件", confirmLabel: "覆盖" }))) return;
        overwrite = true;
        continue;
      }
      return;
    }
  }

  async function submitPrompt() {
    if (!listing || !prompt) return;
    const value = prompt.value.trim();
    if (!value) return;
    setBusy(true);
    try {
      if (prompt.kind === "mkdir") await sftpMkdir(hostId, listing.path, value);
      else if (prompt.kind === "file") await sftpCreateFile(hostId, listing.path, value);
      else if (prompt.kind === "compress" && prompt.path) {
        let overwrite = false;
        for (;;) {
          const result = await sftpCompress(hostId, prompt.path, value, overwrite);
          if (!result.exists) break;
          if (!(await askConfirm(`${result.name} 已存在，是否覆盖？`, { title: "覆盖压缩包", confirmLabel: "覆盖" }))) {
            setBusy(false);
            return;
          }
          overwrite = true;
        }
      } else if (current) await sftpRename(hostId, current.path, value);
      setPrompt(null);
      await load(listing.path);
    } catch (err) {
      onError(String(err));
      setBusy(false);
    }
  }

  function startCompress(entry: RemoteEntry) {
    setPrompt({ kind: "compress", value: `${entry.name}.tar.gz`, path: entry.path });
  }

  async function extractArchive(entry: RemoteEntry) {
    if (!listing) return;
    if (!(await askConfirm(`解压 ${entry.name}？如果同名文件或文件夹已存在，会改用带 -extracted 的名称。`, { title: "解压", confirmLabel: "解压" }))) {
      return;
    }
    setBusy(true);
    onError("");
    try {
      let overwrite = false;
      for (;;) {
        const result = await sftpExtract(hostId, entry.path, overwrite);
        if (!result.exists) break;
        if (!(await askConfirm(`${result.name} 已存在，是否覆盖？`, { title: "覆盖解压结果", confirmLabel: "覆盖" }))) {
          setBusy(false);
          return;
        }
        overwrite = true;
      }
      await load(listing.path);
    } catch (err) {
      onError(String(err));
      setBusy(false);
    }
  }

  function archiveItems(entry: RemoteEntry): MenuItem[] {
    const items: MenuItem[] = [
      { label: "压缩", run: () => startCompress(entry) },
    ];
    if (isArchiveName(entry.name)) {
      items.push({ label: "解压", run: () => extractArchive(entry).catch((err) => onError(String(err))) });
    }
    return items;
  }

  function removeCurrent() {
    if (!current || !listing) return;
    const label = current.kind === "dir" ? "文件夹及其内容" : "文件";
    askConfirm(`删除${label} ${current.name}？`, { title: "删除", confirmLabel: "删除", danger: true }).then((ok) => {
      if (!ok) return;
      setBusy(true);
      sftpRemove(hostId, current.path)
        .then(() => load(listing.path))
        .catch((err) => {
          onError(String(err));
          setBusy(false);
        });
    });
  }

  return (
    <div className="sftp">
      <div className="sftp-toolbar">
        <button className="iconbtn" title="返回" disabled={busy || history.length === 0} onClick={() => goBack()}>
          <Icon.back />
        </button>
        <button className="iconbtn" title="上级" disabled={busy || !listing || listing.path === "/"} onClick={() => goParent()}>
          <Icon.up />
        </button>
        <div className="pathbox">{listing?.path ?? "正在打开…"}</div>
        <button className="iconbtn" title="刷新" disabled={busy || !listing} onClick={() => listing && load(listing.path)}>
          <Icon.refresh />
        </button>
        <button className="iconbtn" title="新建文件夹" disabled={busy || !listing} onClick={() => setPrompt({ kind: "mkdir", value: "" })}>
          <Icon.mkdir />
        </button>
        <button
          className="iconbtn"
          title="重命名"
          disabled={busy || !current}
          onClick={() => current && setPrompt({ kind: "rename", value: current.name })}
        >
          <Icon.rename />
        </button>
        <button className="iconbtn danger" title="删除" disabled={busy || !current} onClick={removeCurrent}>
          <Icon.trash />
        </button>
        <button className="iconbtn" title="压缩" disabled={busy || !current} onClick={() => current && startCompress(current)}>
          <Icon.archive />
        </button>
        <button
          className="iconbtn"
          title="解压"
          disabled={busy || !current || !isArchiveName(current.name)}
          onClick={() => current && extractArchive(current).catch((err) => onError(String(err)))}
        >
          <Icon.extract />
        </button>
        <button
          className="iconbtn"
          title="下载"
          disabled={busy || !current || current.kind === "dir"}
          onClick={() => current && download(current).catch((err) => onError(String(err)))}
        >
          <Icon.download />
        </button>
        <button className="iconbtn primary" title="上传" disabled={busy || !listing} onClick={() => upload().catch((err) => onError(String(err)))}>
          <Icon.upload />
        </button>
      </div>
      <div
        className="filewrap"
        onContextMenu={(event) => {
          if ((event.target as HTMLElement).closest("tr")) return;
          onMenu(event, [
            { label: "刷新", disabled: !listing, run: () => listing && load(listing.path) },
            { label: "新建文件夹", disabled: !listing, run: () => setPrompt({ kind: "mkdir", value: "" }) },
            { label: "新建文件", disabled: !listing, run: () => setPrompt({ kind: "file", value: "" }) },
            { label: "上传", disabled: !listing, run: () => upload().catch((err) => onError(String(err))) },
          ]);
        }}
      >
        <table className="filetable">
          <thead>
            <tr>
              <th>名称</th>
              <th>大小</th>
              <th>修改时间</th>
              <th>权限</th>
            </tr>
          </thead>
          <tbody>
            {listing?.entries.map((entry) => (
              <tr
                key={entry.path}
                className={entry.path === selected ? "active" : ""}
                onClick={() => setSelected(entry.path)}
                onDoubleClick={() => enter(entry).catch((err) => onError(String(err)))}
                onContextMenu={(event) => {
                  setSelected(entry.path);
                  onMenu(event, [
                    {
                      label: "打开",
                      run: () => enter(entry).catch((err) => onError(String(err))),
                    },
                    ...(entry.kind === "dir"
                      ? []
                      : [
                          { label: "浏览", run: () => openEditor(entry, "view") },
                          { label: "编辑", run: () => openEditor(entry, "edit") },
                          { label: "下载", run: () => download(entry).catch((err) => onError(String(err))) },
                        ]),
                    ...archiveItems(entry),
                    { label: "重命名", run: () => setPrompt({ kind: "rename", value: entry.name }) },
                    {
                      label: "删除",
                      danger: true,
                      run: () => {
                        const label = entry.kind === "dir" ? "文件夹及其内容" : "文件";
                        askConfirm(`删除${label} ${entry.name}？`, { title: "删除", confirmLabel: "删除", danger: true }).then((ok) => {
                          if (!ok || !listing) return;
                          setBusy(true);
                          sftpRemove(hostId, entry.path)
                            .then(() => load(listing.path))
                            .catch((err) => {
                              onError(String(err));
                              setBusy(false);
                            });
                        });
                      },
                    },
                  ]);
                }}
              >
                <td>
                  <span className={entry.kind === "dir" ? "folder" : "file"}>{entry.kind === "dir" ? "▰" : "▤"}</span>
                  {entry.name}
                </td>
                <td>{entry.kind === "dir" ? "—" : formatSize(entry.size)}</td>
                <td>{formatTime(entry.modified)}</td>
                <td className="muted">{entry.permissions}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {listing && listing.entries.length === 0 && <p className="empty">这个目录是空的。</p>}
      </div>
      {prompt && (
        <div className="modalback" onClick={(event) => event.target === event.currentTarget && setPrompt(null)}>
          <div className="modal">
            <h3>{prompt.kind === "mkdir" ? "新建文件夹" : prompt.kind === "file" ? "新建文件" : prompt.kind === "compress" ? "压缩" : "重命名"}</h3>
            <div className="field">
              <label>名称</label>
              <input
                autoFocus
                value={prompt.value}
                onChange={(event) => setPrompt({ ...prompt, value: event.target.value })}
                onKeyDown={(event) => event.key === "Enter" && submitPrompt()}
              />
            </div>
            <div className="modal-actions">
              <button className="btn" onClick={() => setPrompt(null)}>取消</button>
              <button className="btn primary" disabled={busy} onClick={() => submitPrompt()}>确定</button>
            </div>
          </div>
        </div>
      )}
      {editor && (
        <div className="editorback" onClick={(event) => event.target === event.currentTarget && setEditor(null)}>
          <div className="editor">
            <header>
              <b>{editor.name}</b>
              {editor.mode === "view" ? (
                <button className="btn" onClick={() => setEditor({ ...editor, mode: "edit" })}>编辑</button>
              ) : (
                <button className="btn primary" disabled={busy} onClick={() => saveEditor()}>保存</button>
              )}
              <button className="btn" onClick={() => setEditor(null)}>关闭</button>
            </header>
            <textarea
              readOnly={editor.mode === "view"}
              value={editor.content}
              onChange={(event) => setEditor({ ...editor, content: event.target.value })}
              spellCheck={false}
            />
          </div>
        </div>
      )}
    </div>
  );
}

function isArchiveName(name: string) {
  return /\.(tar\.gz|tar\.bz2|tar\.xz|tgz|tbz2|txz|tar|zip|gz)$/i.test(name);
}

function formatSize(size: number | null) {
  if (size == null) return "—";
  if (size < 1024) return `${size} B`;
  if (size < 1024 * 1024) return `${(size / 1024).toFixed(1)} KB`;
  if (size < 1024 * 1024 * 1024) return `${(size / 1024 / 1024).toFixed(1)} MB`;
  return `${(size / 1024 / 1024 / 1024).toFixed(1)} GB`;
}

function formatTime(seconds: number | null) {
  if (!seconds) return "—";
  return new Date(seconds * 1000).toLocaleString();
}
