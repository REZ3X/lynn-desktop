import { invoke } from '@tauri-apps/api/core';
import { useState } from 'react';

type MemoryPanelProps = {
  pending: boolean;
  setPending: (pending: boolean) => void;
};

export function MemoryPanel({ pending, setPending }: MemoryPanelProps) {
  const [saved, setSaved] = useState<string | null>(null);
  const [draft, setDraft] = useState('');
  const [status, setStatus] = useState('');
  const [open, setOpen] = useState(false);
  const trimmed = draft.trim();
  const limitExceeded = new TextEncoder().encode(trimmed).length > 1200;

  async function update(note?: string) {
    setPending(true);
    setStatus('');
    try {
      const next = await invoke<string>('chat_memory', note === undefined ? {} : { note });
      setSaved(next);
      setDraft(next);
      if (note !== undefined) setStatus(next ? 'Note saved.' : 'Note cleared.');
    } catch (error) {
      setStatus(String(error));
    } finally {
      setPending(false);
    }
  }

  return <section className="mt-4 border-t border-[#d0c6e0] pt-3" aria-labelledby="memory-heading">
    <div className="flex items-center justify-between gap-2">
      <h2 id="memory-heading" className="font-semibold">Memory</h2>
      <button className="quiet-button" aria-expanded={open} aria-controls="memory-editor" disabled={pending}
        onClick={() => {
          setOpen(!open);
          if (!open) {
            setSaved(null);
            void update();
          }
        }}>{open ? 'Close memory' : 'Edit memory'}</button>
    </div>
    {open && <div id="memory-editor" className="mt-2">
      <p id="memory-description" className="mb-2 text-sm">Lynn sends your saved note to ChatGPT as context for replies.</p>
      <form onSubmit={event => {
        event.preventDefault();
        if (!pending && saved !== null && trimmed && trimmed !== saved && !limitExceeded) void update(trimmed);
      }}>
        <textarea className="chat-input" aria-label="Saved memory note" aria-describedby="memory-description"
          rows={3} value={draft} disabled={pending || saved === null} onChange={event => setDraft(event.target.value)} />
        <div className="mt-2 flex items-center gap-2">
          <button className="primary" disabled={pending || saved === null || !trimmed || trimmed === saved || limitExceeded}>Save note</button>
          <button type="button" className="quiet-button" disabled={pending || !saved} onClick={() => { void update(''); }}>Clear note</button>
        </div>
      </form>
      {limitExceeded && <p className="mt-2 text-sm">This note exceeds 1,200 bytes.</p>}
      {status && <p className="mt-2 text-sm" role="status">{status}</p>}
    </div>}
  </section>;
}
