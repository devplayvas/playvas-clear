const PATHS = {
  home: <path d="M3 11l9-7 9 7v9a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z" />,
  map: (
    <>
      <rect x="3" y="3" width="18" height="18" rx="2" />
      <path d="M3 13h10V3M13 13v8M13 17h8" />
    </>
  ),
  clean: <path d="M4 20h16M7 20l1-9h8l1 9M10 11V4h4v7" />,
  big: (
    <>
      <path d="M6 3h8l4 4v14H6z" />
      <path d="M14 3v4h4M9 17v-5M12 17v-8M15 17v-3" />
    </>
  ),
  dup: (
    <>
      <rect x="8" y="8" width="12" height="12" rx="2" />
      <path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2" />
    </>
  ),
  folder: (
    <>
      <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
      <path d="M9 13h6M13 11l2 2-2 2" />
    </>
  ),
  app: (
    <>
      <rect x="3" y="3" width="7" height="7" rx="1.5" />
      <rect x="14" y="3" width="7" height="7" rx="1.5" />
      <rect x="3" y="14" width="7" height="7" rx="1.5" />
      <rect x="14" y="14" width="7" height="7" rx="1.5" />
    </>
  ),
  boot: <path d="M13 3L5 13h6l-1 8 8-10h-6z" />,
  log: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7v5l3 2" />
    </>
  ),
  set: (
    <>
      <circle cx="12" cy="12" r="3" />
      <path d="M12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.1 2.1M16.3 16.3l2.1 2.1M5.6 18.4l2.1-2.1M16.3 7.7l2.1-2.1" />
    </>
  ),
  scan: (
    <>
      <circle cx="11" cy="11" r="7" />
      <path d="M20 20l-4-4" />
    </>
  ),
  open: <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />,
  up: <path d="M12 19V5M6 11l6-6 6 6" />,
  save: <path d="M12 4v11M7 10l5 5 5-5M5 20h14" />,
  back: <path d="M19 12H5M11 6l-6 6 6 6" />,
  play: <path d="M8 5l11 7-11 7z" />,
  check: (
    <>
      <rect x="4" y="4" width="16" height="16" rx="3" />
      <path d="M8 12l3 3 5-6" />
    </>
  ),
  checks: (
    <>
      <rect x="4" y="4" width="16" height="16" rx="3" />
      <path d="M8 9h8M8 13h8M8 17h5" />
    </>
  ),
  x: <path d="M6 6l12 12M18 6L6 18" />,
  trash: <path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13" />,
  star: <path d="M12 3l2.6 5.6 6 .7-4.5 4.1 1.2 6L12 16.4l-5.3 3 1.2-6L3.4 9.3l6-.7z" />,
  gauge: <path d="M4 18a8 8 0 1 1 16 0M12 18l4-6" />,
  ext: <path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5" />,
  paste: (
    <>
      <rect x="6" y="4" width="12" height="17" rx="2" />
      <path d="M9 4h6v3H9z" />
    </>
  ),
  tab: (
    <>
      <rect x="3" y="6" width="18" height="14" rx="2" />
      <path d="M3 10h18M8 6V4h6v2" />
    </>
  ),
  sort: <path d="M7 4v16M3 16l4 4 4-4M17 20V4M13 8l4-4 4 4" />,
  plus: <path d="M12 5v14M5 12h14" />,
  undo: <path d="M9 14L4 9l5-5M4 9h10a6 6 0 0 1 0 12h-3" />,
  undoAll: <path d="M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5" />,
  lock: (
    <>
      <rect x="5" y="11" width="14" height="10" rx="2" />
      <path d="M8 11V8a4 4 0 0 1 8 0v3" />
    </>
  ),
  sun: <path d="M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM12 2v2M12 20v2M2 12h2M20 12h2" />,
  shield: <path d="M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6z" />,
  info: <path d="M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 11v6M12 7.5v.5" />,
  down: <path d="M12 5v14M6 13l6 6 6-6" />,
  chev: <path d="M9 6l6 6-6 6" />,
  chevDown: <path d="M6 9l6 6 6-6" />,
  lab: <path d="M9 3h6M10 3v6l-5 9a2 2 0 0 0 2 3h10a2 2 0 0 0 2-3l-5-9V3M8 15h8" />,
};

export type IconName = keyof typeof PATHS;

export function Icon({ name }: { name: IconName }) {
  return (
    <svg className="ic" viewBox="0 0 24 24" aria-hidden="true">
      {PATHS[name]}
    </svg>
  );
}

/** The darker part of the drawings of the menu, over their white shapes. */
const DIM = "rgba(0,0,0,.28)";

/**
 * Filled drawings of the menu, centred in a 20 by 20 box so that nothing
 * touches its edge at small sizes.
 */
const MENU_SHAPES = {
  map: (
    <>
      <rect x="3" y="3" width="7.6" height="14" rx="1.7" fill="#fff" />
      <rect x="11.6" y="3" width="5.4" height="6.6" rx="1.7" fill="#fff" fillOpacity=".78" />
      <rect x="11.6" y="10.6" width="5.4" height="6.4" rx="1.7" fill="#fff" fillOpacity=".5" />
    </>
  ),
  clean: (
    <>
      <rect x="8.6" y="2.4" width="2.8" height="7.2" rx="1.4" fill="#fff" fillOpacity=".72" />
      <path d="M5.1 9.8h9.8a1.1 1.1 0 0 1 1.1 1.2l-.6 5.4a1.2 1.2 0 0 1-1.2 1H5.8a1.2 1.2 0 0 1-1.2-1L4 11a1.1 1.1 0 0 1 1.1-1.2z" fill="#fff" />
      <path d="M7.8 13v2.6M10 13v2.6M12.2 13v2.6" stroke={DIM} strokeWidth="1.3" strokeLinecap="round" />
    </>
  ),
  star: <path d="M10 2.4l2.3 4.7 5.1.7-3.7 3.6.9 5.1L10 14.1l-4.6 2.4.9-5.1-3.7-3.6 5.1-.7z" fill="#fff" />,
  folder: (
    <>
      <path d="M2.6 5.6A1.6 1.6 0 0 1 4.2 4h3.9l1.7 1.9h6a1.6 1.6 0 0 1 1.6 1.6v7.9a1.6 1.6 0 0 1-1.6 1.6H4.2a1.6 1.6 0 0 1-1.6-1.6z" fill="#fff" />
      <path d="M7 11.4h5.6M10.8 9.4l2 2-2 2" stroke={DIM} strokeWidth="1.5" fill="none" strokeLinecap="round" strokeLinejoin="round" />
    </>
  ),
  app: (
    <>
      <rect x="3" y="3" width="6.2" height="6.2" rx="1.7" fill="#fff" />
      <rect x="10.8" y="3" width="6.2" height="6.2" rx="1.7" fill="#fff" fillOpacity=".55" />
      <rect x="3" y="10.8" width="6.2" height="6.2" rx="1.7" fill="#fff" />
      <rect x="10.8" y="10.8" width="6.2" height="6.2" rx="1.7" fill="#fff" />
    </>
  ),
  boot: <path d="M11.4 2.2L4.6 11h4.5l-.8 6.8 7.1-9.2h-4.6z" fill="#fff" stroke="#fff" strokeWidth=".6" strokeLinejoin="round" />,
  gauge: (
    <>
      <path d="M2.6 13.4a7.4 7.4 0 0 1 14.8 0h-2.6a4.8 4.8 0 0 0-9.6 0z" fill="#fff" fillOpacity=".55" />
      <path d="M2.6 13.4a7.4 7.4 0 0 1 4.1-6.6l1.2 2.3a4.8 4.8 0 0 0-2.7 4.3z" fill="#fff" />
      <path d="M10 13.4l3.3-4.4" stroke="#fff" strokeWidth="2" strokeLinecap="round" />
      <circle cx="10" cy="13.4" r="1.9" fill="#fff" />
      <rect x="5" y="15.6" width="10" height="1.8" rx=".9" fill="#fff" fillOpacity=".55" />
    </>
  ),
  log: (
    <>
      <circle cx="10" cy="10" r="7.4" fill="#fff" />
      <path d="M10 5.8v4.4l2.9 1.8" stroke={DIM} strokeWidth="1.8" fill="none" strokeLinecap="round" strokeLinejoin="round" />
    </>
  ),
  set: (
    <>
      {[0, 45, 90, 135, 180, 225, 270, 315].map((angle) => (
        <rect key={angle} x="8.4" y="1.8" width="3.2" height="4" rx=".9" fill="#fff" transform={`rotate(${angle} 10 10)`} />
      ))}
      <circle cx="10" cy="10" r="5.7" fill="#fff" />
      <circle cx="10" cy="10" r="2.2" fill={DIM} />
    </>
  ),
  lab: (
    <>
      <path d="M7.4 2.6h5.2" stroke="#fff" strokeWidth="1.6" strokeLinecap="round" />
      <path d="M8.3 3v4.6L4 15.3a1.6 1.6 0 0 0 1.4 2.3h9.2a1.6 1.6 0 0 0 1.4-2.3L11.7 7.6V3z" fill="#fff" fillOpacity=".6" />
      <path d="M5.6 12.6h8.8l1.6 2.7a1.6 1.6 0 0 1-1.4 2.3H5.4A1.6 1.6 0 0 1 4 15.3z" fill="#fff" />
    </>
  ),
};

export type MenuIconName = keyof typeof MENU_SHAPES;

/** An icon of the menu: a filled drawing on a box of two colours. */
export function MenuIcon({ name, from, to }: { name: MenuIconName; from: string; to: string }) {
  return (
    <i className="mi" style={{ background: `linear-gradient(150deg, ${from}, ${to})` }}>
      <svg className="mic" viewBox="0 0 20 20" aria-hidden="true">
        {MENU_SHAPES[name]}
      </svg>
    </i>
  );
}
