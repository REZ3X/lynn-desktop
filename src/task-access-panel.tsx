import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useRef, useState } from 'react';

type Configuration = { label: string; executable: string; arguments: string[] };
type Connector = {
  id: string;
  configuration: Configuration;
  status: 'connecting' | 'connected' | 'disconnected';
  tools: string[];
};
type Folder = { id: string; label: string; path: string; writable: boolean };
type Overview = { connectors: Connector[]; folders: Folder[] };

export function TaskAccessPanel() {
  const [overview, setOverview] = useState<Overview>({ connectors: [], folders: [] });
  const [error, setError] = useState('');
  const [adding, setAdding] = useState(false);
  const [saving, setSaving] = useState(false);
  const [picking, setPicking] = useState(false);
  const [writable, setWritable] = useState(false);
  const [connecting, setConnecting] = useState<string[]>([]);
  const [label, setLabel] = useState('');
  const [executable, setExecutable] = useState('');
  const [argumentsText, setArguments] = useState('');
  const refreshVersion = useRef(0);

  const refresh = useCallback(async () => {
    const version = ++refreshVersion.current;
    try {
      const status = await invoke<Overview>('task_access_status');
      if (version === refreshVersion.current) setOverview(status);
    } catch (failure) {
      if (version === refreshVersion.current) setError(String(failure));
    }
  }, []);
  useEffect(() => { void refresh(); }, [refresh]);

  async function run(action: () => Promise<unknown>) {
    setError('');
    try {
      await action();
    } catch (failure) {
      setError(String(failure));
    } finally {
      await refresh();
    }
  }

  async function connect(id: string) {
    setConnecting(active => [...active, id]);
    await run(() => invoke('task_connector_connect', { id }));
    setConnecting(active => active.filter(entry => entry !== id));
  }

  return <section className="sharing-panel task-access-panel" aria-labelledby="task-access-title">
    <h2 id="task-access-title">Task access</h2>
    {error && <p role="alert">{error}</p>}
    <h3>Connectors</h3>
    <ul className="task-access-list">
      {overview.connectors.map(connector => {
        const busy = connecting.includes(connector.id) || connector.status === 'connecting';
        const connected = connector.status === 'connected';
        return <li key={connector.id}>
          <strong>{connector.configuration.label}</strong>
          <p>{busy ? 'Connecting…' : connected ? 'Connected' : 'Disconnected'}</p>
          {connected && <details>
            <summary>{connector.tools.length === 1 ? '1 available tool' : `${connector.tools.length} available tools`}</summary>
            <ul>{connector.tools.map(name => <li key={name}>{name}</li>)}</ul>
          </details>}
          <div className="task-access-actions">
            {!busy && <button type="button" className="quiet-button" onClick={() => void connect(connector.id)}>
              {connected ? 'Refresh tools' : 'Connect'}
            </button>}
            {(busy || connected) && <button type="button" className="quiet-button" onClick={() => {
              void run(() => invoke('task_connector_disconnect', { id: connector.id, remove: false }));
            }}>Disconnect</button>}
            {!busy && !connected && <button type="button" className="quiet-button" onClick={() => {
              void run(() => invoke('task_connector_disconnect', { id: connector.id, remove: true }));
            }}>Remove</button>}
          </div>
        </li>;
      })}
    </ul>
    {adding ? <form className="task-access-form" onSubmit={event => {
      event.preventDefault();
      setSaving(true);
      void run(async () => {
        const configuration = { label, executable, arguments: argumentsText.split('\n').filter(line => line.length > 0) };
        await invoke('task_connector_add', { configuration });
        setLabel('');
        setExecutable('');
        setArguments('');
        setAdding(false);
      }).finally(() => setSaving(false));
    }}>
      <p>Connect software you trust. It runs with your user account. Keep API keys out of the arguments.</p>
      <label>Name<input required maxLength={64} value={label} onChange={event => setLabel(event.target.value)} /></label>
      <label>Executable path<input required spellCheck={false} value={executable} onChange={event => setExecutable(event.target.value)} /></label>
      <label>Arguments, one per line<textarea rows={3} spellCheck={false} value={argumentsText} onChange={event => setArguments(event.target.value)} /></label>
      <div className="task-access-actions">
        <button className="primary" disabled={saving}>Save connector</button>
        <button className="quiet-button" disabled={saving} type="button" onClick={() => setAdding(false)}>Cancel</button>
      </div>
    </form> : <button type="button" className="quiet-button" onClick={() => setAdding(true)}>Add MCP connector</button>}

    <h3>Folders</h3>
    <ul className="task-access-list">
      {overview.folders.map(folder => <li key={folder.id}>
        <strong>{folder.label}</strong>
        <p className="task-access-path">{folder.path}</p>
        <div className="task-access-actions">
          <span>{folder.writable ? 'Read and write' : 'Read only'}</span>
          <button type="button" className="quiet-button" aria-label={`Revoke access to ${folder.label}`} onClick={() => {
            void run(() => invoke('task_folder_revoke', { id: folder.id }));
          }}>Revoke access</button>
        </div>
      </li>)}
    </ul>
    <label className="task-access-check">
      <input type="checkbox" checked={writable} disabled={picking} onChange={event => setWritable(event.target.checked)} /> Allow writing
    </label>
    <button type="button" className="quiet-button" disabled={picking} onClick={() => {
      setPicking(true);
      void run(() => invoke('task_folder_pick', { writable })).finally(() => setPicking(false));
    }}>Choose folder</button>
  </section>;
}
