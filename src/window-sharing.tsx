import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect, useState } from 'react';

type CaptureKind = 'display' | 'window';
type SharingStatus = { title: string | null; notice: string | null; kind: CaptureKind | null };
type ShareableSource = { id: string; title: string; kind: CaptureKind };
const off: SharingStatus = { title: null, notice: null, kind: null };

export function useWindowSharing(enabled = true) {
  const [sharing, setSharing] = useState<SharingStatus>(off);
  useEffect(() => {
    if (!enabled) return;
    let active = true;
    let received = false;
    const listening = listen<SharingStatus>('window-sharing', event => {
      received = true;
      if (active) setSharing(event.payload);
    });
    void listening.then(() => invoke<SharingStatus>('window_sharing_status')).then(result => {
      if (active && !received) setSharing(result);
    }).catch(console.error);
    return () => {
      active = false;
      void listening.then(stop => stop()).catch(console.error);
    };
  }, [enabled]);
  return sharing;
}

export function WindowSharingPanel({ sharing, connected, provider }: { sharing: SharingStatus; connected: boolean; provider: string }) {
  const [choices, setChoices] = useState<ShareableSource[] | null>(null);
  const [selected, setSelected] = useState('');
  const [pending, setPending] = useState(false);
  const [error, setError] = useState('');

  async function refresh() {
    setPending(true);
    setError('');
    try {
      const windows = await invoke<ShareableSource[]>('shareable_windows');
      setChoices(windows);
      setSelected('');
    } catch (error) {
      setError(String(error));
    } finally {
      setPending(false);
    }
  }

  async function change(action: 'start' | 'stop') {
    setPending(true);
    setError('');
    try {
      if (action === 'start') await invoke('start_window_sharing', { sourceId: selected });
      else await invoke('stop_window_sharing');
      setChoices(null);
      setSelected('');
    } catch (error) {
      setError(String(error));
    } finally {
      setPending(false);
    }
  }

  return <section className="sharing-panel" aria-labelledby="sharing-heading">
    <h2 id="sharing-heading">Screen sharing</h2>
    {sharing.title ? <>
      <p className="shared-window-title" role="status">Sharing {sharing.title}</p>
      <button className="quiet-button" disabled={pending} onClick={() => void change('stop')}>Stop sharing</button>
    </> : connected ? <>
      {choices === null ? <button className="quiet-button" disabled={pending} onClick={() => void refresh()}>Choose a display or window</button>
        : <form onSubmit={event => {
          event.preventDefault();
          if (selected && !pending) void change('start');
        }}>
          <p id="sharing-details">Lynn may send {provider} a snapshot about once a minute while the shared source is active. Ask about what you’re watching in chat, or share a display if you switch between apps. Snapshots stay out of chat history, and Quiet mode pauses sharing.</p>
          <label htmlFor="shared-window-select">What to share</label>
          <select aria-describedby="sharing-details" id="shared-window-select" value={selected}
            disabled={pending} onChange={event => setSelected(event.target.value)}>
            <option value="">{choices.length ? 'Select a source' : 'No sources available'}</option>
            {(['display', 'window'] as const).map(kind => {
              const group = choices.filter(source => source.kind === kind);
              return group.length > 0 && <optgroup key={kind} label={kind === 'display' ? 'Entire displays' : 'Windows'}>
                {group.map(source => <option key={source.id} value={source.id}>{source.title}</option>)}
              </optgroup>;
            })}
          </select>
          {choices.some(source => source.id === selected && source.kind === 'display') &&
            <p className="sharing-scope">Other visible content can be sent to {provider}, including notifications.</p>}
          {provider === 'Gemini' && <p className="sharing-scope">Google may use unpaid API inputs to improve its products. Share only content you’re comfortable sending.</p>}
          <div className="sharing-actions">
            <button className="primary" disabled={!selected || pending}>Start sharing</button>
            <button type="button" className="quiet-button" disabled={pending} onClick={() => void refresh()}>Refresh list</button>
          </div>
        </form>}
    </> : <p>Connect an AI provider to share a display or window.</p>}
    {sharing.notice && <p role="status">{sharing.notice}</p>}
    {error && <p role="alert">{error}</p>}
  </section>;
}
