type Name = 'attach' | 'send' | 'close' | 'settings' | 'back' | 'screen' | 'file';

const paths: Record<Name, string> = {
  attach: 'M17.5 10.5 10.4 17.6a3 3 0 0 1-4.2-4.2l7.2-7.2a2 2 0 1 1 2.8 2.8L9 16.2a.9.9 0 0 1-1.3-1.3l6.2-6.2',
  send: 'M12 19V5m-6 6 6-6 6 6',
  close: 'm6 6 12 12M18 6 6 18',
  settings: 'M4 7h6m4 0h6M4 17h10m4 0h2M10 4v6m4 4v6',
  back: 'M19 12H5m6 6-6-6 6-6',
  screen: 'M5 5h14a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1Zm7 12v3m-4 0h8',
  file: 'M7 3h6l5 5v13H7a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1Zm6 0v6h5M9 13h6m-6 4h6',
};

export function ChatIcon({ name }: { name: Name }) {
  return <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor"
    strokeWidth="1.65" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
    <path d={paths[name]} />
  </svg>;
}
