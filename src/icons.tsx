import type { ReactNode } from "react";

function Svg({ children }: { children: ReactNode }) {
  return (
    <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {children}
    </svg>
  );
}

export const Icon = {
  plus: () => (
    <Svg>
      <path d="M12 5v14M5 12h14" />
    </Svg>
  ),
  refresh: () => (
    <Svg>
      <path d="M20 12a8 8 0 1 1-2.2-5.5" />
      <path d="M20 5v5h-5" />
    </Svg>
  ),
  connect: () => (
    <Svg>
      <path d="M8 12h8" />
      <path d="M7 8H5a4 4 0 0 0 0 8h2" />
      <path d="M17 8h2a4 4 0 0 1 0 8h-2" />
    </Svg>
  ),
  disconnect: () => (
    <Svg>
      <path d="M8 12h3M13 12h3" />
      <path d="M7 8H5a4 4 0 0 0 0 8h2" />
      <path d="M17 8h2a4 4 0 0 1 0 8h-2" />
      <path d="M4 4l16 16" />
    </Svg>
  ),
  terminal: () => (
    <Svg>
      <path d="M5 7l5 5-5 5" />
      <path d="M12 17h7" />
    </Svg>
  ),
  folder: () => (
    <Svg>
      <path d="M3 7h6l2 2h10v10H3z" />
    </Svg>
  ),
  back: () => (
    <Svg>
      <path d="M15 6l-6 6 6 6" />
    </Svg>
  ),
  up: () => (
    <Svg>
      <path d="M12 19V5M6 11l6-6 6 6" />
    </Svg>
  ),
  mkdir: () => (
    <Svg>
      <path d="M3 7h6l2 2h10v10H3z" />
      <path d="M12 12v5M9.5 14.5h5" />
    </Svg>
  ),
  rename: () => (
    <Svg>
      <path d="M4 20h4l10-10-4-4L4 16z" />
      <path d="M13 7l4 4" />
    </Svg>
  ),
  trash: () => (
    <Svg>
      <path d="M5 7h14M9 7V5h6v2M8 7l1 12h6l1-12" />
    </Svg>
  ),
  download: () => (
    <Svg>
      <path d="M12 4v11M7 11l5 5 5-5" />
      <path d="M5 20h14" />
    </Svg>
  ),
  upload: () => (
    <Svg>
      <path d="M12 20V9M7 13l5-5 5 5" />
      <path d="M5 4h14" />
    </Svg>
  ),
  archive: () => (
    <Svg>
      <path d="M5 8h14v11H5z" />
      <path d="M5 8l2-3h10l2 3" />
      <path d="M10 12h4" />
    </Svg>
  ),
  extract: () => (
    <Svg>
      <path d="M5 8h14v11H5z" />
      <path d="M12 11v6" />
      <path d="M9 14l3 3 3-3" />
    </Svg>
  ),
  edit: () => (
    <Svg>
      <path d="M4 20h4l10-10-4-4L4 16z" />
    </Svg>
  ),
  minimize: () => (
    <Svg>
      <path d="M6 12h12" />
    </Svg>
  ),
  maximize: () => (
    <Svg>
      <rect x="6" y="6" width="12" height="12" rx="1" />
    </Svg>
  ),
  restore: () => (
    <Svg>
      <path d="M9 9h9v9H9z" />
      <path d="M6 15V6h9" />
    </Svg>
  ),
  close: () => (
    <Svg>
      <path d="M7 7l10 10M17 7L7 17" />
    </Svg>
  ),
};
