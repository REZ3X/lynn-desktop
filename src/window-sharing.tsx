import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect, useState } from 'react';

type SharingStatus = { title: string | null; notice: string | null };
type ShareableWindow = { id: string; title: string };
const off: SharingStatus = { title: null, notice: null };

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

export function WindowSharingPanel({ sharing, connected }: { sharing: SharingStatus; connected: boolean }) {
  const [choices, setChoices] = useState<ShareableWindow[] | null>(null);
  const [selected, setSelected] = useState('');
  const [pending, setPending] = useState(false);
  const [error, setError] = useState('');

  async function refresh() {
    setPending(true);
    setError('');
    try {
      const windows = await invoke<ShareableWindow[]>('shareable_windows');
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
      if (action === 'start') await invoke('start_window_sharing', { windowId: selected });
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
    <h2 id="sharing-heading">Window sharing</h2>
    {sharing.title ? <>
      <p className="shared-window-title" role="status">Sharing {sharing.title}</p>
      <button className="quiet-button" disabled={pending} onClick={() => void change('stop')}>Stop sharing</button>
    </> : connected ? <>
      {choices === null ? <button className="quiet-button" disabled={pending} onClick={() => void refresh()}>Choose a window</button>
        : <form onSubmit={event => {
          event.preventDefault();
          if (selected && !pending) void change('start');
        }}>
          <p id="sharing-details">While your selected window is active, Lynn may send a snapshot of its visible contents to ChatGPT about once a minute. Snapshots stay out of chat history. Quiet mode pauses sharing.</p>
          <label htmlFor="shared-window-select">Window to share</label>
          <select aria-describedby="sharing-details" id="shared-window-select" value={selected}
            disabled={pending} onChange={event => setSelected(event.target.value)}>
            <option value="">{choices.length ? 'Select a window' : 'No windows available'}</option>
            {choices.map(window => <option key={window.id} value={window.id}>{window.title}</option>)}
          </select>
          <div className="sharing-actions">
            <button className="primary" disabled={!selected || pending}>Start sharing</button>
            <button type="button" className="quiet-button" disabled={pending} onClick={() => void refresh()}>Refresh list</button>
          </div>
        </form>}
    </> : <p>Connect ChatGPT to share a window.</p>}
    {sharing.notice && <p role="status">{sharing.notice}</p>}
    {error && <p role="alert">{error}</p>}
  </section>;
}
