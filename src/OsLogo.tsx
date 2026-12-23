export type SystemInfo = {
  id: string;
  name: string;
  version: string;
};

export default function OsLogo({ id }: { id?: string | null }) {
  const key = (id ?? "").toLowerCase();
  if (key.includes("ubuntu")) return <UbuntuMark />;
  if (key.includes("debian")) return <DebianMark />;
  if (key.includes("centos")) return <LetterMark label="C" color="#932279" />;
  if (key.includes("rocky")) return <LetterMark label="R" color="#10b981" />;
  if (key.includes("alma")) return <LetterMark label="A" color="#0f4266" />;
  if (key.includes("rhel") || key.includes("redhat")) return <LetterMark label="R" color="#ee0000" />;
  if (key.includes("fedora")) return <LetterMark label="F" color="#51a2da" />;
  if (key.includes("alpine")) return <LetterMark label="A" color="#0d597f" />;
  if (key.includes("arch")) return <LetterMark label="A" color="#1793d1" />;
  if (key.includes("suse")) return <LetterMark label="S" color="#30ba78" />;
  if (key.includes("amzn") || key.includes("amazon")) return <LetterMark label="A" color="#ff9900" />;
  return <LetterMark label="L" color="#68aef8" />;
}

function UbuntuMark() {
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <circle cx="12" cy="12" r="9" fill="none" stroke="#e95420" strokeWidth="2.2" />
      <circle cx="12" cy="5.2" r="1.7" fill="#e95420" />
      <circle cx="6.2" cy="15.4" r="1.7" fill="#e95420" />
      <circle cx="17.8" cy="15.4" r="1.7" fill="#e95420" />
    </svg>
  );
}

function DebianMark() {
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path d="M15.5 6.2c-3.4-1.8-7.4.2-8.2 3.8-.8 3.4 1.6 6.4 4.8 6.6 2.4.2 4.4-1.4 4.6-3.6.2-1.8-1.2-3.2-2.9-3.1-1.4.1-2.4 1.3-2.2 2.6" fill="none" stroke="#d70a53" strokeWidth="2" strokeLinecap="round" />
    </svg>
  );
}

function LetterMark({ label, color }: { label: string; color: string }) {
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <rect x="3" y="3" width="18" height="18" rx="5" fill={color} />
      <text x="12" y="16" textAnchor="middle" fontSize="11" fontWeight="700" fill="#fff">{label}</text>
    </svg>
  );
}
