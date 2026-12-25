import { invoke } from "@tauri-apps/api/core";
import type {
  Group,
  Host,
  HostInput,
  ConnectionInfo,
  Snapshot,
  RemoteListing,
  StartTransfer,
  MetricsSnapshot,
} from "./types";

export function loadSnapshot() {
  return invoke<Snapshot>("snapshot");
}

export function saveGroup(name: string, id?: number) {
  return invoke<Group>("save_group", { id: id ?? null, name });
}

export function deleteGroup(id: number) {
  return invoke<void>("delete_group", { id });
}

export function saveHost(input: HostInput) {
  return invoke<Host>("save_host", { input });
}

export function deleteHost(id: number) {
  return invoke<void>("delete_host", { id });
}

export function connectHost(id: number) {
  return invoke<ConnectionInfo>("connect_host", { id });
}

export function disconnectHost(id: number) {
  return invoke<void>("disconnect_host", { id });
}

export function answerHostKey(requestId: string, accept: boolean) {
  return invoke<void>("answer_host_key", { requestId, accept });
}

export function openTerminal(hostId: number, cols: number, rows: number) {
  return invoke<{ terminalId: number; hostId: number }>("open_terminal", { hostId, cols, rows });
}

export function terminalInput(terminalId: number, data: string) {
  return invoke<void>("terminal_input", { terminalId, data });
}

export function terminalResize(terminalId: number, cols: number, rows: number) {
  return invoke<void>("terminal_resize", { terminalId, cols, rows });
}

export function closeTerminal(terminalId: number) {
  return invoke<void>("close_terminal", { terminalId });
}

export function sftpList(hostId: number, path?: string) {
  return invoke<RemoteListing>("sftp_list", { hostId, path: path ?? null });
}

export function hostSystem(hostId: number) {
  return invoke<{ id: string; name: string; version: string }>("host_system", { hostId });
}

export function sftpCreateFile(hostId: number, path: string, name: string) {
  return invoke<string>("sftp_create_file", { hostId, path, name });
}

export function sftpReadText(hostId: number, path: string) {
  return invoke<string>("sftp_read_text", { hostId, path });
}

export function sftpWriteText(hostId: number, path: string, content: string) {
  return invoke<void>("sftp_write_text", { hostId, path, content });
}

export function sftpMkdir(hostId: number, path: string, name: string) {
  return invoke<void>("sftp_mkdir", { hostId, path, name });
}

export function sftpRename(hostId: number, path: string, newName: string) {
  return invoke<void>("sftp_rename", { hostId, path, newName });
}

export function sftpRemove(hostId: number, path: string) {
  return invoke<void>("sftp_remove", { hostId, path });
}

export function sftpCompress(hostId: number, path: string, archiveName: string, overwrite: boolean) {
  return invoke<{ exists: boolean; name: string }>("sftp_compress", { hostId, path, archiveName, overwrite });
}

export function sftpExtract(hostId: number, path: string, overwrite: boolean) {
  return invoke<{ exists: boolean; name: string }>("sftp_extract", { hostId, path, overwrite });
}

export function pickUploadFiles() {
  return invoke<string[] | null>("pick_upload_files");
}

export function pickPrivateKey() {
  return invoke<string | null>("pick_private_key");
}

export function pickDownloadPath(suggestedName: string) {
  return invoke<string | null>("pick_download_path", { suggestedName });
}

export function sftpStartUpload(hostId: number, remoteDir: string, localPath: string, overwrite: boolean) {
  return invoke<StartTransfer>("sftp_start_upload", { hostId, remoteDir, localPath, overwrite });
}

export function sftpStartDownload(hostId: number, remotePath: string, localPath: string, overwrite: boolean) {
  return invoke<StartTransfer>("sftp_start_download", { hostId, remotePath, localPath, overwrite });
}

export function sftpCancel(transferId: number) {
  return invoke<void>("sftp_cancel", { transferId });
}

export function metricsSnapshot(hostId: number) {
  return invoke<MetricsSnapshot | null>("metrics_snapshot", { hostId });
}

export function hostLatency(hostId: number) {
  return invoke<number>("host_latency", { hostId });
}
