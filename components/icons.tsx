interface IconProps {
  size?: number;
}

function base(props: IconProps, children: React.ReactNode, viewBox = '0 0 24 24') {
  return (
    <svg
      width={props.size ?? 18}
      height={props.size ?? 18}
      viewBox={viewBox}
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      {children}
    </svg>
  );
}

export const IconBolt = (p: IconProps) =>
  base(p, <path d="M13 2L4.5 13.5H11L10 22l8.5-11.5H12L13 2z" fill="currentColor" stroke="none" />);
export const IconPlus = (p: IconProps) =>
  base(p, <>
    <path d="M12 5v14" /><path d="M5 12h14" />
  </>);
export const IconSearch = (p: IconProps) =>
  base(p, <>
    <circle cx="11" cy="11" r="7" /><path d="m20 20-3.5-3.5" />
  </>);
export const IconGauge = (p: IconProps) =>
  base(p, <>
    <path d="M12 15l4.5-5.5" /><path d="M20.5 15.5a9 9 0 1 0-17 0" />
  </>);
export const IconLayers = (p: IconProps) =>
  base(p, <>
    <path d="m12 3 9 5-9 5-9-5 9-5z" /><path d="m3 13 9 5 9-5" />
  </>);
export const IconCheck = (p: IconProps) =>
  base(p, <path d="M20 6 9 17l-5-5" />);
export const IconClock = (p: IconProps) =>
  base(p, <>
    <circle cx="12" cy="12" r="9" /><path d="M12 7v5l3 3" />
  </>);
export const IconDatabase = (p: IconProps) =>
  base(p, <>
    <ellipse cx="12" cy="5.5" rx="8" ry="3" />
    <path d="M4 5.5v6c0 1.66 3.58 3 8 3s8-1.34 8-3v-6" />
    <path d="M4 11.5v6c0 1.66 3.58 3 8 3s8-1.34 8-3v-6" />
  </>);
export const IconSettings = (p: IconProps) =>
  base(p, <>
    <circle cx="12" cy="12" r="3" />
    <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
  </>);
export const IconSun = (p: IconProps) =>
  base(p, <>
    <circle cx="12" cy="12" r="4" />
    <path d="M12 2v2m0 16v2M4.9 4.9l1.4 1.4m11.4 11.4 1.4 1.4M2 12h2m16 0h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" />
  </>);
export const IconMoon = (p: IconProps) =>
  base(p, <path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z" />);
export const IconPause = (p: IconProps) =>
  base(p, <>
    <rect x="6" y="4" width="4" height="16" rx="1.2" fill="currentColor" stroke="none" />
    <rect x="14" y="4" width="4" height="16" rx="1.2" fill="currentColor" stroke="none" />
  </>);
export const IconPlay = (p: IconProps) =>
  base(p, <path d="M7 4.5v15l12-7.5-12-7.5z" fill="currentColor" stroke="none" />);
export const IconX = (p: IconProps) =>
  base(p, <>
    <path d="M18 6 6 18" /><path d="m6 6 12 12" />
  </>);
export const IconRetry = (p: IconProps) =>
  base(p, <>
    <path d="M21 12a9 9 0 1 1-2.64-6.36" /><path d="M21 3v6h-6" />
  </>);
export const IconTrash = (p: IconProps) =>
  base(p, <>
    <path d="M3 6h18" /><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />
    <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
  </>);
export const IconSave = (p: IconProps) =>
  base(p, <>
    <path d="M12 3v12" /><path d="m7 10 5 5 5-5" /><path d="M4 21h16" />
  </>);
export const IconFolder = (p: IconProps) =>
  base(p, <path d="M3 7a2 2 0 0 1 2-2h4l2 3h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7z" />);
export const IconLink = (p: IconProps) =>
  base(p, <>
    <path d="M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7" />
    <path d="M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7" />
  </>);
export const IconFilm = (p: IconProps) =>
  base(p, <>
    <rect x="3" y="4" width="18" height="16" rx="2.5" />
    <path d="M7 4v16M17 4v16M3 9h4M3 15h4M17 9h4M17 15h4" />
  </>);
export const IconMusic = (p: IconProps) =>
  base(p, <>
    <circle cx="7" cy="18" r="3" /><circle cx="18" cy="15.5" r="3" />
    <path d="M10 18V6l11-2v11.5" />
  </>);
export const IconImage = (p: IconProps) =>
  base(p, <>
    <rect x="3" y="4" width="18" height="16" rx="2.5" />
    <circle cx="9" cy="10" r="1.8" /><path d="m4 18 5-5 4 4 3-3 4 4" />
  </>);
export const IconDoc = (p: IconProps) =>
  base(p, <>
    <path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8l-5-5z" />
    <path d="M14 3v5h5" /><path d="M9 13h6M9 17h6" />
  </>);
export const IconArchive = (p: IconProps) =>
  base(p, <>
    <rect x="3" y="4" width="18" height="5" rx="1.5" />
    <path d="M5 9v10a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V9" /><path d="M10 13h4" />
  </>);
export const IconProgram = (p: IconProps) =>
  base(p, <>
    <rect x="3" y="4" width="18" height="16" rx="2.5" />
    <path d="m9 10-2 2 2 2M15 10l2 2-2 2M13 9l-2 6" />
  </>);
export const IconCube = (p: IconProps) =>
  base(p, <>
    <path d="m12 2.5 8.5 4.8v9.4L12 21.5l-8.5-4.8V7.3L12 2.5z" />
    <path d="M12 11.9 3.6 7.3M12 11.9l8.4-4.6M12 11.9v9.4" />
  </>);
export const IconAlert = (p: IconProps) =>
  base(p, <>
    <path d="M12 3 2.5 20h19L12 3z" /><path d="M12 10v4.5" /><path d="M12 17.4v.1" />
  </>);
export const IconSpinner = (p: IconProps) => (
  <span className="icon-spin" style={{ display: 'inline-flex' }}>
    {base(p, <path d="M12 3a9 9 0 1 0 9 9" />)}
  </span>
);

export const CATEGORY_ICONS: Record<string, (p: IconProps) => React.ReactNode> = {
  video: IconFilm,
  musik: IconMusic,
  gambar: IconImage,
  dokumen: IconDoc,
  arsip: IconArchive,
  program: IconProgram,
  lainnya: IconCube,
};
