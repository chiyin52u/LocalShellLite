export type Group = {
  id: number;
  name: string;
};

export type Host = {
  id: number;
  groupId: number | null;
  name: string;
  host: string;
  port: number;
  username: string;
  authMethod: "password" | "private_key";
  privateKeyPath: string | null;
  hasPassword: boolean;
  hasPassphrase: boolean;
  hasPrivateKey: boolean;
};

export type HostInput = {
  id?: number;
  groupId: number | null;
  name: string;
  host: string;
  port: number;
  username: string;
  authMethod: "password" | "private_key";
  privateKeyPath: string | null;
  password: string | null;
  passphrase: string | null;
};

export type ConnectionInfo = {
  hostId: number;
  fingerprint: string;
};

export type Snapshot = {
  groups: Group[];
  hosts: Host[];
  connections: ConnectionInfo[];
};

export type TerminalChunk = {
  terminalId: number;
  data: string;
};

export type TerminalClosed = {
  terminalId: number;
  hostId: number;
  reason: string;
};

export type HostKeyChallenge = {
  requestId: string;
  host: string;
  port: number;
  keyType: string;
  fingerprint: string;
  changed: boolean;
  previousFingerprint: string | null;
};

export type RemoteEntry = {
  name: string;
  path: string;
  kind: "dir" | "file" | "symlink" | "other";
  size: number | null;
  modified: number | null;
  permissions: string;
};

export type RemoteListing = {
  path: string;
  entries: RemoteEntry[];
};

export type StartTransfer = {
  started: boolean;
  exists: boolean;
  transferId: number | null;
  name: string;
};

export type MetricPoint = {
  t: number;
  cpu: number;
  memory: number;
};

export type ProcessUsage = {
  name: string;
  cpu: number;
  memory: number;
};

export type MetricsSnapshot = {
  startedAt: number;
  cpu: number | null;
  memory: number | null;
  cpuCores: number | null;
  memoryGb: number | null;
  diskGb: number | null;
  processes: ProcessUsage[];
  samples: MetricPoint[];
};

export type TransferProgress = {
  transferId: number;
  hostId: number;
  direction: "upload" | "download";
  name: string;
  remotePath: string;
  localPath: string;
  transferred: number;
  total: number;
  speed: number;
  status: "running" | "done" | "failed" | "cancelled";
  error: string | null;
};
