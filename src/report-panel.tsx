import { invoke } from '@tauri-apps/api/core';
import { useEffect, useRef, useState } from 'react';

type Environment = { version: string; platform: string; provider: string };
type Fields = Environment & { id: string; title: string; steps: string; actual: string; expected: string; diagnostics: string };
type Receipt = { number: number; url: string };
type Draft = { fields: Fields; submitted: boolean; submittedAt?: number };

function storage(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open('lynn-issue-reporter', 1);
    request.onupgradeneeded = () => request.result.createObjectStore('draft');
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

async function loadDraft(): Promise<Draft | undefined> {
  const database = await storage();
  try {
    return await new Promise((resolve, reject) => {
      const request = database.transaction('draft').objectStore('draft').get('current');
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
  } finally { database.close(); }
}

async function saveDraft(draft: Draft | null) {
  const database = await storage();
  try {
    await new Promise<void>((resolve, reject) => {
      const transaction = database.transaction('draft', 'readwrite');
      if (draft) transaction.objectStore('draft').put(draft, 'current');
      else transaction.objectStore('draft').delete('current');
      transaction.oncomplete = () => resolve();
      transaction.onerror = () => reject(transaction.error);
      transaction.onabort = () => reject(transaction.error);
    });
  } finally { database.close(); }
}

function emptyDraft(environment: Environment): Draft {
  return { fields: { ...environment, id: crypto.randomUUID(), title: '', steps: '', actual: '', expected: '', diagnostics: '' }, submitted: false };
}

export function ReportPanel() {
  const [environment, setEnvironment] = useState<Environment | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [consent, setConsent] = useState(false);
  const [pending, setPending] = useState(false);
  const [status, setStatus] = useState('');
  const [receipt, setReceipt] = useState<Receipt | null>(null);
  const [copied, setCopied] = useState(false);
  const writes = useRef(Promise.resolve());

  useEffect(() => {
    let active = true;
    void Promise.all([invoke<Environment>('report_environment'), loadDraft().catch(() => undefined)])
      .then(([result, saved]) => {
        if (active) {
          setEnvironment(result);
          if (saved) {
            const draft = { fields: saved.fields, submitted: saved.submitted, submittedAt: saved.submittedAt };
            setDraft(draft);
            if ('files' in saved) writes.current = saveDraft(draft).catch(() => {});
          } else setDraft(emptyDraft(result));
        }
      }).catch(error => { if (active) setStatus(String(error)); });
    return () => {
      active = false;
    };
  }, []);

  function persist(value: Draft | null) {
    setDraft(value);
    writes.current = writes.current.catch(() => {}).then(() => saveDraft(value));
    return writes.current.then(() => true).catch(() => {
      setStatus('Your draft could not be saved on this device.');
      return false;
    });
  }

  function update(key: keyof Fields, value: string) {
    if (draft && !draft.submitted) void persist({ ...draft, fields: { ...draft.fields, [key]: value } });
  }

  async function submit() {
    if (!draft || !consent || pending || receipt) return;
    const current = { ...draft, submitted: true, submittedAt: draft.submittedAt ?? Date.now() };
    setPending(true);
    setStatus('');
    if (!await persist(current)) {
      setPending(false);
      return;
    }
    try {
      const result = await invoke<Receipt>('report_submit', {
        report: { ...current.fields, submittedAt: current.submittedAt, publicConsent: true },
      });
      setReceipt(result);
      await persist(null);
    } catch (error) {
      setStatus(String(error));
    } finally { setPending(false); }
  }

  function reset() {
    if (draft?.submitted && !confirm('Start a different report? Your previous submission may already be on GitHub.')) return;
    if (environment) void persist(emptyDraft(environment));
    setConsent(false);
    setReceipt(null);
    setCopied(false);
    setStatus('');
  }

  async function fallback() {
    if (draft) {
      const fields = draft.fields;
      const text = [fields.title, 'Lynn version: ' + fields.version, 'Platform: ' + fields.platform,
        'AI provider: ' + fields.provider, 'Steps: ' + fields.steps, 'What happened: ' + fields.actual,
        'Expected: ' + fields.expected, 'Diagnostics: ' + fields.diagnostics].join('\n\n');
      try { await navigator.clipboard.writeText(text); setCopied(true); } catch { setCopied(false); }
    }
    try { await invoke('report_open', { number: null }); }
    catch (error) { setStatus(String(error)); }
  }

  return <main className="report-panel">
    <header className="report-heading">
      <h1>Report an issue</h1>
      <p>Help us understand what went wrong.</p>
    </header>
    {receipt ? <section className="report-success">
      <h2>Issue #{receipt.number} submitted</h2>
      <p>Your report is now on GitHub.</p>
      <button className="primary" onClick={() => void invoke('report_open', { number: receipt.number }).catch(error => setStatus(String(error)))}>View issue on GitHub</button>
      <button className="report-secondary" onClick={reset}>Report another issue</button>
    </section> : draft ? <form className="report-form" onSubmit={event => { event.preventDefault(); void submit(); }}>
      <p className="report-public">Your report will be publicly visible on GitHub. Remove private information, credentials and private conversations before sending.</p>
      <fieldset disabled={pending || draft.submitted}>
        <label>Issue title<input required maxLength={120} value={draft.fields.title} onChange={event => update('title', event.target.value)} placeholder="Briefly describe the issue" /></label>
        <div className="report-environment">
          <label>Lynn version<input value={draft.fields.version} readOnly /></label>
          <label>Operating system<input value={draft.fields.platform} readOnly /></label>
        </div>
        <label>AI provider<select value={draft.fields.provider} onChange={event => update('provider', event.target.value)}>
          {['ChatGPT', 'Gemini', 'Signed-out preview', 'Unrelated to AI'].map(provider => <option key={provider}>{provider}</option>)}
        </select></label>
        <label>Steps to reproduce<textarea required maxLength={4096} rows={4} value={draft.fields.steps} onChange={event => update('steps', event.target.value)} /></label>
        <label>What happened?<textarea required maxLength={4096} rows={3} value={draft.fields.actual} onChange={event => update('actual', event.target.value)} /></label>
        <label>What did you expect?<textarea required maxLength={4096} rows={3} value={draft.fields.expected} onChange={event => update('expected', event.target.value)} /></label>
        <label>Relevant diagnostics (optional)<textarea maxLength={4096} rows={3} value={draft.fields.diagnostics} onChange={event => update('diagnostics', event.target.value)} /></label>
        <p className="report-help">For screenshots or recordings, use Open GitHub form below.</p>
      </fieldset>
      <label className="report-consent"><input type="checkbox" checked={consent} disabled={pending} onChange={event => setConsent(event.target.checked)} />
        I reviewed the report and agree to publish it publicly on GitHub.
      </label>
      {pending && <p role="status">Publishing to GitHub…</p>}
      {status && <p className="report-status" role="alert">{status}</p>}
      <div className="report-actions">
        <button className="primary" disabled={!consent || pending} type="submit">{draft.submitted ? 'Retry submission' : 'Submit report'}</button>
        <button className="report-secondary" type="button" disabled={pending} onClick={() => void fallback()}>Open GitHub form</button>
        <button className="report-secondary" type="button" disabled={pending} onClick={reset}>Clear draft</button>
      </div>
      {copied && <p role="status">Report text copied. Paste it into the GitHub form and attach your files there.</p>}
    </form> : <p className="report-status" role="status">{status || 'Loading report form…'}</p>}
  </main>;
}
