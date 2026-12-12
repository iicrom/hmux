import React from "react";

interface IconProps {
  className?: string;
  size?: number;
}

export const IconSun: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <circle cx="12" cy="12" r="4" />
    <path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41" />
  </svg>
);

export const IconMoon: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z" />
  </svg>
);

export const IconMonitor: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <rect width="20" height="14" x="2" y="3" rx="2" />
    <line x1="8" x2="16" y1="21" y2="21" />
    <line x1="12" x2="12" y1="17" y2="21" />
  </svg>
);

export const IconPlus: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M5 12h14M12 5v14" />
  </svg>
);

export const IconColumns: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <rect width="18" height="18" x="3" y="3" rx="2" />
    <path d="M12 3v18" />
  </svg>
);

export const IconPanelLeft: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <rect width="18" height="18" x="3" y="3" rx="2" />
    <path d="M9 3v18" />
  </svg>
);

export const IconSwap: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="m16 3 4 4-4 4M20 7H4M8 21l-4-4 4-4M4 17h16" />
  </svg>
);

export const IconShieldAlert: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z" />
    <path d="M12 8v4M12 16h.01" />
  </svg>
);

export const IconTerminal: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <polyline points="4 17 10 11 4 5" />
    <line x1="12" x2="20" y1="19" y2="19" />
  </svg>
);

export const IconSearch: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <circle cx="11" cy="11" r="8" />
    <path d="m21 21-4.3-4.3" />
  </svg>
);

export const IconCopy: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <rect width="14" height="14" x="8" y="8" rx="2" ry="2" />
    <path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" />
  </svg>
);

export const IconCheck: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M20 6 9 17l-5-5" />
  </svg>
);

export const IconX: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M18 6 6 18M6 6l12 12" />
  </svg>
);

export const IconStop: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" className={className}>
    <rect width="14" height="14" x="5" y="5" rx="2" />
  </svg>
);

export const IconFolder: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z" />
  </svg>
);

export const IconNetwork: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <rect x="16" y="16" width="6" height="6" rx="1" />
    <rect x="2" y="16" width="6" height="6" rx="1" />
    <rect x="9" y="2" width="6" height="6" rx="1" />
    <path d="M5 16v-3a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1v3M12 12V8" />
  </svg>
);

export const IconSparkles: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="m12 3-1.912 5.813a2 2 0 0 1-1.275 1.275L3 12l5.813 1.912a2 2 0 0 1 1.275 1.275L12 21l1.912-5.813a2 2 0 0 1 1.275-1.275L21 12l-5.813-1.912a2 2 0 0 1-1.275-1.275L12 3Z" />
  </svg>
);

export const IconSend: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M3.714 3.048a.498.498 0 0 0-.683.627l2.843 7.627a2 2 0 0 1 0 1.396l-2.842 7.627a.498.498 0 0 0 .682.627l18-8.5a.5.5 0 0 0 0-.904z" />
    <path d="M6 12h16" />
  </svg>
);

export const IconSlashCommand: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M13.5 4.5 7.5 19.5" strokeWidth="2.4" />
    <path d="M14.25 19.5h4.25" strokeWidth="2.2" opacity="0.65" />
  </svg>
);

export const IconBell: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9" />
    <path d="M10.3 21a1.94 1.94 0 0 0 3.4 0" />
  </svg>
);

export const IconChevronDown: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="m6 9 6 6 6-6" />
  </svg>
);

export const IconChevronRight: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="m9 18 6-6-6-6" />
  </svg>
);

export const IconCpu: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <rect width="16" height="16" x="4" y="4" rx="2" />
    <rect width="6" height="6" x="9" y="9" rx="1" />
    <path d="M15 2v2M15 20v2M2 15h2M2 9h2M20 15h2M20 9h2M9 2v2M9 20v2" />
  </svg>
);

export const IconSliders: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <line x1="4" x2="4" y1="21" y2="14" />
    <line x1="4" x2="4" y1="10" y2="3" />
    <line x1="12" x2="12" y1="21" y2="12" />
    <line x1="12" x2="12" y1="8" y2="3" />
    <line x1="20" x2="20" y1="21" y2="16" />
    <line x1="20" x2="20" y1="12" y2="3" />
    <line x1="2" x2="6" y1="14" y2="14" />
    <line x1="10" x2="14" y1="8" y2="8" />
    <line x1="18" x2="22" y1="16" y2="16" />
  </svg>
);

export const IconTrash: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M3 6h18" />
    <path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6" />
    <path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2" />
  </svg>
);

export const IconFolderPlus: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M12 10v6M9 13h6" />
    <path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z" />
  </svg>
);

export const IconArrowUp: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="m18 15-6-6-6 6" />
  </svg>
);

export const IconGauge: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="m12 14 4-4" />
    <path d="M3.34 19a10 10 0 1 1 17.32 0" />
  </svg>
);

export const IconBrain: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M12 5a3 3 0 1 0-5.997.125 4 4 0 0 0-2.526 5.77 4 4 0 0 0 .556 6.588A4 4 0 1 0 12 18Z" />
    <path d="M12 5a3 3 0 1 1 5.997.125 4 4 0 0 1 2.526 5.77 4 4 0 0 1-.556 6.588A4 4 0 1 1 12 18Z" />
    <path d="M15 13a4.5 4.5 0 0 1-3-4 4.5 4.5 0 0 1-3 4" />
    <path d="M17.599 6.5a3 3 0 0 0 .399-1.375" />
    <path d="M6.003 5.125A3 3 0 0 0 6.401 6.5" />
    <path d="M3.477 10.896a4 4 0 0 1 .585-.396" />
    <path d="M19.938 10.5a4 4 0 0 1 .585.396" />
    <path d="M6 18a4 4 0 0 1-1.967-.516" />
    <path d="M19.967 17.484A4 4 0 0 1 18 18" />
  </svg>
);

export const IconClipboardList: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <rect width="8" height="4" x="8" y="2" rx="1" ry="1" />
    <path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2" />
    <path d="M12 11h4M12 16h4M8 11h.01M8 16h.01" />
  </svg>
);

export const IconExternalLink: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M15 3h6v6" />
    <path d="M10 14 21 3" />
    <path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" />
  </svg>
);

export const IconHistory: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" />
    <path d="M3 3v5h5" />
    <path d="M12 7v5l3 2" />
  </svg>
);

export const IconRefresh: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8" />
    <path d="M21 3v5h-5" />
  </svg>
);

export const IconMenu: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M4 6h16M4 12h16M4 18h16" />
  </svg>
);

export const IconMoreHorizontal: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <circle cx="5" cy="12" r="1.4" />
    <circle cx="12" cy="12" r="1.4" />
    <circle cx="19" cy="12" r="1.4" />
  </svg>
);

export const IconChevronUp: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="m18 15-6-6-6 6" />
  </svg>
);

export const IconChevronLeft: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="m15 18-6-6 6-6" />
  </svg>
);

export const IconAlertTriangle: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3Z" />
    <path d="M12 9v4M12 17h.01" />
  </svg>
);

export const IconLoader: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M12 2v4M12 18v4M4.93 4.93l2.83 2.83M16.24 16.24l2.83 2.83M2 12h4M18 12h4M4.93 19.07l2.83-2.83M16.24 7.76l2.83-2.83" />
  </svg>
);

export const IconMaximize: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M8 3H5a2 2 0 0 0-2 2v3M21 8V5a2 2 0 0 0-2-2h-3M3 16v3a2 2 0 0 0 2 2h3M16 21h3a2 2 0 0 0 2-2v-3" />
  </svg>
);

export const IconMinimize: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M8 3v3a2 2 0 0 1-2 2H3M21 8h-3a2 2 0 0 1-2-2V3M3 16h3a2 2 0 0 1 2 2v3M16 21v-3a2 2 0 0 1 2-2h3" />
  </svg>
);

export const IconKeyboard: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <rect width="20" height="16" x="2" y="4" rx="2" />
    <path d="M6 8h.01M10 8h.01M14 8h.01M18 8h.01M8 12h.01M12 12h.01M16 12h.01M7 16h10" />
  </svg>
);

export const IconFile: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z" />
    <path d="M14 2v4a2 2 0 0 0 2 2h4" />
  </svg>
);

export const IconFileCode: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z" />
    <path d="M14 2v4a2 2 0 0 0 2 2h4" />
    <path d="m10 13-2 2 2 2M14 17l2-2-2-2" />
  </svg>
);

export const IconFileText: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z" />
    <path d="M14 2v4a2 2 0 0 0 2 2h4" />
    <path d="M10 9H8M16 13H8M16 17H8" />
  </svg>
);

export const IconImage: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <rect width="18" height="18" x="3" y="3" rx="2" ry="2" />
    <circle cx="9" cy="9" r="2" />
    <path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21" />
  </svg>
);

export const IconDownload: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
    <polyline points="7 10 12 15 17 10" />
    <line x1="12" x2="12" y1="15" y2="3" />
  </svg>
);

export const IconEye: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0" />
    <circle cx="12" cy="12" r="3" />
  </svg>
);

export const IconCode: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <polyline points="16 18 22 12 16 6" />
    <polyline points="8 6 2 12 8 18" />
  </svg>
);

export const IconWrapText: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <line x1="3" x2="21" y1="6" y2="6" />
    <path d="M3 12h15a3 3 0 1 1 0 6h-4" />
    <polyline points="16 16 14 18 16 20" />
    <line x1="3" x2="10" y1="18" y2="18" />
  </svg>
);

export const IconPanelRight: React.FC<IconProps> = ({ className = "", size = 15 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <rect width="18" height="18" x="3" y="3" rx="2" />
    <path d="M15 3v18" />
  </svg>
);

export const IconZoomIn: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <circle cx="11" cy="11" r="8" />
    <line x1="21" x2="16.65" y1="21" y2="16.65" />
    <line x1="11" x2="11" y1="8" y2="14" />
    <line x1="8" x2="14" y1="11" y2="11" />
  </svg>
);

export const IconZoomOut: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <circle cx="11" cy="11" r="8" />
    <line x1="21" x2="16.65" y1="21" y2="16.65" />
    <line x1="8" x2="14" y1="11" y2="11" />
  </svg>
);

export const IconGitBranch: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <line x1="6" x2="6" y1="3" y2="15" />
    <circle cx="18" cy="6" r="3" />
    <circle cx="6" cy="18" r="3" />
    <path d="M18 9a9 9 0 0 1-9 9" />
  </svg>
);

export const IconGitCommit: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <circle cx="12" cy="12" r="3" />
    <line x1="3" x2="9" y1="12" y2="12" />
    <line x1="15" x2="21" y1="12" y2="12" />
  </svg>
);

export const IconFileDiff: React.FC<IconProps> = ({ className = "", size = 14 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className={className}>
    <path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z" />
    <path d="M14 2v4a2 2 0 0 0 2 2h4" />
    <path d="M9 13h6" />
    <path d="M12 10v6" />
    <path d="M9 19h6" />
  </svg>
);

export const IconHmuxLogo: React.FC<IconProps> = ({ className = "", size = 24 }) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 512 512"
    fill="currentColor"
    aria-hidden="true"
    className={className}
  >
    <path fillRule="evenodd" d="M260 508c-32 0-64-6-94-18-37-14-71-40-97-70-106-125-63-324 89-389 30-13 63-20 96-21s63 6 92 18c203 81 207 371 8 459-30 12-62 20-94 21zm4-12c224-11 308-301 126-431-2-2-29-26-36-29-5-3-8 3-14 2-25-4-43-13-71-15-31-2-63 3-92 13s-54 26-76 45c-132 115-91 336 72 399 29 11 60 17 91 16zm-23-16c-2-7 5-11 11-14-9-7-6-3-10-12-6 10-2 6-11 12 7 3 6 4 8 12-8 8-6-7-14-7-3 0-25 9-30-1-8 2-3 2-16-3-11-4-2-24 0-31 6-12 23-36 28-44 8-13 12-32 12-48s3-25-10-32c-9 8-5 28-8 43 5-7 2-6 6-7 6 12-24 35-28 39-8 9 0 5-15 18 3 9 7 19 9 29 0 3-2 6-2 10 0 6 6 14 1 20-16-7-11-3-17-9 13-23 10-15 2-45-5-1-3 0-5-3 6-9 1-2 18-18-1-3-3-8-7-8-2 10-9 17-16 24 2 4 2 2 1 6h3c2 6-14 19-11 2-4 1-9 4-11-1 22-19 1 10 24-22-2-2-5-4-8-5-5-2-17 13-17-8l-14-6c-5 6 4 17 4 26h-2c-1 0-2-1-2-2-8 10-13 22-23 10 6-7 2-2 14-11-6-7-17-14-17-24 0-7 9-10 13-14 6-5-1-3 7-8 6-3 8-1 15 0 7-26 15-19 30-36 4-5 6-12 9-17 1-3-5-4-8-7-7-6-8-12-13-21-1 8-1 2 2 17l-3 1-6-7c-4 8-15 17-16 22l5-1c6 10 2 2-10 25 23-20 12-9 30-32h3c0 20-40 47-54 55-3 2-19 13-27 11-1-12 21-14 28-22 4-4 7-9 10-13 6-9 7-6 5-10-4 2-26 15-29 15v-3c-12 3-16 27-21 26-13-1 6-24 7-24 14-14 25-21 42-33-6-19-1-33 5-51-3 0-29 6-28-3 1-3 7-1 10-2s7-5 10-8c-12-5-8-5-17-12-7-6-16-9-13-21s5-6 10-17-2-7 7-16c5-7 15-7 23-10-2-7-5-14-6-20-2-9-4-17-5-26-2-19-1-28 19-26 10 1 42 4 57 8 6 2 11 6 16 6s6-3 9-5c-6-7-10-10-11-19-5-30 36-46 59-46 15 1 29 14 20 28-2 3-14 14-17 8 15-15-11-26-20-18-5 5-9 13-11 20s-2 19 2 20c10 2 19-6 30-7 6-1 14 4 20 1 14-6 25-17 39-24 30-16 41-28 51 11l5 22 1 23c9-1 19-5 28-2s5 8 14 15c6 5 12 1 18 10s0 14-1 24c-1 3 1 7 2 10 2 18-14 26-27 35 2 13 0 27 4 40 2 4 6 8 10 11 16 18 46 39 35 67-3 10-8 14-14 22 1 1 21 18 7 20l-19-20c44-51 1-55-29-100-7-11-12-24-15-37 0-3 1-5 0-8s-5-4-7-7 2-5 4-6c5 4 7 7 14 8 17 3 29-15 28-30-1-3-6 8-6 8-3 6-26 26-30 14 4-4 11-4 18-10-12 2-16 3-27-1 0 10-2 10-11 7-1 1 3 37 8 41 3 2 9 0 11 5 1 3-6 7-6 9-2 8 10 18-10 10l-2 3c5 20 1 11 11 27-11 6-15-10-22-10-8 22-3 13-14 29 5 7-2 24-3 29 8-12 15-23 18-38s-2-10 5-14c5 8-2 27-6 35-12 27-59 75-58 105 3-5 12-24 19-24 0 10 0 0-11 21-8 16-11 34-7 52 0-4-2-20 5-21 4 5 2 12 5 18s12 7 14 12c-9 6-19 6-28 7s4 5-8 3c-14-3-20-8-34-8-9 1-3 11-14 9zm30-450c7-7 50 7 60 10-3 12-27 0-29 0-8-2-17-1-26-4-2-1-3-4-5-6zm-156 47c23-17 46-31 74-39 19-6 14-8 22-4-1 4 0 4-9 7-22 10-37 12-60 26-4 2-19 19-27 10zm152-27c7-14-5-16-16-14 9 4 10 5 16 14zm-43 46c-14-25-8-43 13-61-36 13-53 38-13 61zm-28 185c-30-26 10 9-18-19-2-2-4 1-5-3-3-12-8-20-11-33-1-5-4-25 2-28 2 2 3 24 4 27 3 13 4 13 9 23-1-11 1-21 3-33-1 1-3 2-5 2l-2-1c3-3 7-6 8-10 2-8-5-17 2-23 6 4 2 0 3 18 3-1 7-2 8-4 2-5 6-46 13-49 4 9-1-2-1 22 0 10 1 13 4 22 11 1 14 5 2 7 6 10 9 20 20 25-3-15-4-9-3-17h3c11 13 16 20 31 27-6-15-15-40-8-40 2 0 6 20 10 30 2-9 11-31 2-40 5-11-11-41-9-44 5-6 4 3 12 15 10 16 13 18 30 17-3-13-5-9-2-13 6 0 9 13 10 14s14 2 15 7c-4 3-1 1-10 0 8 11 4 6 13 16l4-1c-2-13 1 4-4-8-2-7-8-23-8-27-35-17-5-11 8-25 3-3 2-8 2-12-5-4-23-16-25-21 1-1 3 0 4-2 8-10 26-49 41-49l1 3c-13 13-6 5-22 26 16-6 16-7 14 10 17 3 19 2 9 16 7 6 5 3 7 9l-7 6c7 10 3 9 9 9 4-29 5-58-9-84-18 9-36 17-54 28-10 6-22 29-28 13-9-1-18-2-27 2s-3 4-11 4c21 21-15 4-19 4-10 0-21 19-30 15-1-4-1-1 5-8-23-10-49-11-74-14-2 30 7 55 22 81 8-4 3-14 3-19-17-2-7-12-2-22-8-8-5-4-9-12 6-6 1-2 16-6-9-5-29-8-27-18 9-3 52 23 52 32 0 13-14 24-19 36-12 28-18 49-37 72 7-4 13-6 17-14 1-2 6-26 14-28 5 6-4 15-6 22-4 19-5 30-2 49 4-4 1-21 10-26 3 6 1 16 3 23 2 9 3 11 8 18 0-4-2-15 3-19 6 4 5 10 12 15 4 2 7-17 16 6l10 1zm-97-190c5 10-9 19-14 24-16 20-30 43-38 67-27 80-10 167 46 229 102 113 286 89 358-45 33-64 35-140 4-206-13-27-32-52-55-72-7-6-38-23-31-29 4-3 33 21 34 22 29 24 51 55 65 90 37 88 12 196-59 260-139 125-364 41-381-148-5-58 9-115 43-161 4-6 22-31 28-31zm247 24l2-1c-9-9-9-6-1-17-12-1-17 4-13-12-33 20-23 15-4 30 6-10 8-6 16 0zm-46 20c-2-1-25-18-33-22l-16-4c-2 0-12 2-8-3 16-22 50 14 58 27l-1 2zm-129 33h-2c0-15 22-46 33-56 6-4 15-7 20 0-3 5-12 7-16 11-6 4-11 9-15 14-9 10-11 22-20 31zm229-48c-8-6-18-7-22 4 7 0 15-4 22-4zm-256 33c12-18 6-10 19-23-11-13-9-12-27-9 11 10 8 7 0 22 6 0 4 0 8 2v8zm191 25l16-14 18 7c-8-21-9-15 3-30-43-25 2 26-34-22-13 30 9 14-23 30l17 7c9 4-3 15 3 22zm69-50c-10-2-17-1-25 4 10 9-2 8-6 24-2 10 10 14 17 12 13-2 18-29 14-40zm8 3c-1 0-1 0-1 1 3 14-2 25-11 35 4 1 4 1 11-5 10-8 9-21 1-31zm-289 44c-1-8 0-3-5-13-7 2-10 7-13 14 5 3 12-2 18-1zm-30 9c7-7 3-2 6-17-5 3-8 10-6 17zm208-4c-7-1-3-1-10 0 2 6 2 17 8 17 4 0 2-8 2-17zm-202 8c3 12 7 18 18 24-7 11-20-11-23-15-1 9-2 25 12 25 3-1 6-1 8-3 7-6 16-23 16-33 0-1-2-2-2-2-15-9-19 5-29 4zm240 103c4-6 7-10 10-18 13-33 5-29 10-21 9 14-1 2 7 12-1-6-5-11-6-17 0-3 1-6 0-9s-7-4-9-7c10-14 0 7 9-7 5-6 6-30 0-35-6 9-7 2-16-8l-9 8c2 7-1 21 7 22 10 1 6-3 10 2-3 3-8 5-9 9-2 6-1 13-1 19-2 15-8 26-16 39 9-2 15-17 21-18 2 7-4 9-6 15s-2 9-2 14zm-7-7c-5 2-16 8-22 2 11-9 30-34 25-50l-3 2c0-1-1-1-2-2 2-12 3-16-8-21 2 6 9 18 2 24 5 15-8 11-16 12-2 0-5 2-8 2-13-2-12-21-12-30-1 1-5 6-8 4-1-1 0-9 1-10 6-8 6-7 13-13-2 1-5 2-7 4-4 3-6 10-10 5 3-8 8-10 15-15-6-11-2-6-10-16l-6 2c0 18-2 34-11 51l5 2v2c-11 2-19-4-28-10l5 10c-1 1-2 1-2 2l-5-2-2 3c7 22 6 24-14 33-2 0-5 1-6 0-9-8 4 2-6-6l2-3c-12 2-10-16-10-25-21 22-2 16-2 28-5 2-9-5-13-3 5 9 13 11 21 15-3 8-11 1-6 11 13-5 14 1 11 12 7 6 15 8 23 9s29 5 38 5c17-1 43-23 56-34zm-12-84v-1l-12-13c-1 10-2 6 1 12-1 0-1 1-2 2h13zm-235 6c2-12 3-7-1-15-2 5-5 10 1 15zm314 16l-3-20-5-2c-2 4 7 19 8 22zm-197 5c0 0 1 0 1-1l-1-2c5-4 1-1 14-4l-12-19-3 1c-2 8-1 17 0 25h1zm-5 3c-1-3-2-27-3-27-11 6-10 4-3 18 2 6 2 6 6 9zm108-8c5-1 8-9 1-9s-11 10-1 9zm-110 11l-9-14c-1 5-5 16-2 21 6 0 7-2 11-7zm179 5c0-7-1-4 3-9-7-2-4 0-9-6-3 7 0 4-6 8 5 4 4 2 4 8 2 1 5-2 8-1zm-63-10c-1 12-7 16-10 2-11 4-6 20 0 19s11-1 16-3 1-5 2-8l2-3c2-6-6-7-10-7zm-198 40c9-17 11-13 11-32-9 20-5 9-11 32zm113-23c-1-3 4-13-6-9s2 8 3 10 1 1 3-1zm9 18c0-2 2-13-3-12-2 14-7 11-13 2-2 2-6 4-5 7s5 8 9 8 8-3 12-5zm192 74c-12-5-22-50-24-60-1-3-5-23-3-25 8 3 0-1 12 12 5 6 11 11 17 17 14 14 15 43-2 56zm-311-49c9-8 12-15 9-28-5 7-13 20-9 28zm168 14l-2-1c5-10 7-13 4-23l-3 2-6-5c-7-1-20 8-16 16s9 9 16 12v1c-12 9-33-26-27-28l27-6c4-1 6-3 10-3s12 29-3 35zm-138 76c5-18-7-10 16-21l-6-5c-4 5-9 10-16 8 0-5-1 2 7-7 4-3 5-13 12-9s5 2 5 6c5 1 3 2 6 0 3-19-16-16-11-22 3-4 16 10 17 12l1 6c16-12-8-21-12-28 2-3 0-2 5-2 2-14 11-24 8-39-8 11-8 27-17 37-29 31-23 9-34 54 7 6 10 5 7 13 3 1 8-2 12-3zm283-54c6-22 0-32-16-47 4 16 7 33 16 47zm-264-36l3-6-6-5c0 1 0 10 3 11zm168 178c-2-6-1-1 5-15-45-21 15-91 23-114l4-14c4-15 0-26 1-41 0-1 1-2 2-2 7 6-1-2 8 19 7 16 18 28 30 41-5 7-29-23-32-27-5 28-1 14-12 42 25-6 21 12 18 31 20-2 28-2 17 21-4 6-10 10-11 17-1 4 6 9 3 11-10 8-45 32-56 31zm-153-157l16-11-4-10h-6c-6 21-11 15-6 21zm30-13c-25 17-13 10-35 24l5 4c6 3 29-17 30-28zm117 42c7-13 11-26 15-41l-13 9-2-1 2-7-4 3c4 24 3 11 2 37zm-10 4c3-13 5-24 3-37-12 7-27 14-16 17 4 1 5 0 8 3s-5 17 5 17zm-71-6c3-11 0-7 7-12l-29-6 2 23c9 1 2 1 20-5zm25 1c10-10 3-4 23-11l1-7c-17 9-31 6-24 18zm-83 32c6-16 10-30 10-48l-10 8c3 12-2 20-12 28 7 3 7 5 11 12h1zm242 24c-5-2-5-19-7-23-3-8-16-21-11-23 8-3 27 20 31 26-3 7-1 5-5 7l-6-7c3 17 5 10-2 20zm-356-13c-13-5 5-27 14-27 1 3-14 26-14 27zm37 8l-3-12c-1-7-1-16 3-15l7 4 3-9c-8-5-8-1-13 4-18 15 4-7-13 10l16 18zm261-4c3-14 3-7 1-23-17 2-24 16-32 29 20 14 10-16 31-6zm-196-2c2-1 4-3 5-5l-3-10-6 11c1 2 3 3 4 4zm-20 2c7-11 1-7 5-14l-2-1c-4 4-10 11-3 15zm92 31c18-21 7-13 32-22-18-12-12-4-17-24-17 17-7 11-29 19 8 6 6 21 14 27zm50-30l-11 3c11 15-11 10-20 17-6 4-15 22-21 21-9-1-3-17-7-26-2-6-12-7-14-13-1-1-1-2 0-2 7-6 10-2 3-10-12 7-13 17-20 29 14 12 22 25 33 39 2 4 7-3 15-8 10-8 25-9 34-18s5-22 8-32zm42 61c3-8-6-16-4-26 7-1 10 13 11 17 8-9 22-27 36-24 8-14 5-7 10-20l-9 1c-12 2-15 8-18-3-6-2-24 25-28 28-7-5 1-12 5-18-4-3-2-3-6-3-5 15-13 38 3 48zm-221-40c0 1 5 3 4 5-3 4-10 0-11-3s5-8 8-9c5-2-1 7-1 7z" />
  </svg>
);
