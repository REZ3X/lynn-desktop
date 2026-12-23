import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect, useRef, useState } from 'react';

type Environment = { version: string; platform: string; provider: string };
type Fields = Environment & { id: string; title: string; steps: string; actual: string; expected: string; diagnostics: string };
type Receipt = { number: number; url: string };
type Draft = { fields: Fields; files: File[]; submitted: boolean; submittedAt?: number };
const maxSize = 10 * 1024 * 1024;
const accepted = /\.(png|jpe?g|gif|mp4|mov|webm)$/i;
const video = /\.(mp4|mov|webm)$/i;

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
  return { fields: { ...environment, id: crypto.randomUUID(), title: '', steps: '', actual: '', expected: '', diagnostics: '' }, files: [], submitted: false };
}

function Preview({ file }: { file: File }) {
  const [url, setUrl] = useState('');
  useEffect(() => {
    const objectUrl = URL.createObjectURL(file);
    setUrl(objectUrl);
    return () => URL.revokeObjectURL(objectUrl);
  }, [file]);
  if (!url) return null;
  return video.test(file.name)
    ? <video src={url} controls preload="metadata" />
    : <img src={url} alt={file.name} />;
}

export function ReportPanel() {
  const [environment, setEnvironment] = useState<Environment | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [consent, setConsent] = useState(false);
  const [pending, setPending] = useState(false);
  const [progress, setProgress] = useState(0);
  const [status, setStatus] = useState('');
  const [receipt, setReceipt] = useState<Receipt | null>(null);
  const [copied, setCopied] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const writes = useRef(Promise.resolve());

  useEffect(() => {
    let active = true;
    const subscription = listen<number>('report-progress', event => {
      if (active) setProgress(event.payload);
    });
    void subscription.catch(() => {});
    void Promise.all([invoke<Environment>('report_environment'), loadDraft().catch(() => undefined)])
      .then(([result, saved]) => {
        if (active) {
          setEnvironment(result);
          setDraft(saved ?? emptyDraft(result));
        }
      }).catch(error => { if (active) setStatus(String(error)); });
    return () => {
      active = false;
      void subscription.then(stop => stop()).catch(() => {});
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

  function addFiles(files: FileList | File[]) {
    if (!draft || draft.submitted || pending) return;
    const next = [...draft.files];
    let warning = '';
    for (const file of files) {
      if (!accepted.test(file.name) || !file.size || file.size > maxSize) {
        warning = 'Choose images or videos up to 10 MB each.';
        continue;
      }
      if (next.some(item => item.name === file.name && item.size === file.size && item.lastModified === file.lastModified)) continue;
      if (next.length === 3) {
        warning = 'You can attach up to three files.';
        break;
      }
      next.push(file);
    }
    setStatus(warning);
    void persist({ ...draft, files: next });
  }

  async function submit() {
    if (!draft || !consent || pending || receipt) return;
    const current = { ...draft, submitted: true, submittedAt: draft.submittedAt ?? Date.now() };
    setPending(true);
    setStatus('');
    setProgress(0);
    if (!await persist(current)) {
      setPending(false);
      return;
    }
    try {
      const form = new FormData();
      form.append('report', JSON.stringify({ ...current.fields, submittedAt: current.submittedAt, publicConsent: true }));
      for (const file of current.files) form.append('attachments', file, file.name);
      const request = new Request('https://growing-lynn.rejaka.id/v1/reports', { method: 'POST', body: form });
      const bytes = await request.arrayBuffer();
      const result = await invoke<Receipt>('report_submit', bytes, { headers: { 'x-lynn-report-content-type': request.headers.get('content-type')! } });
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
      <p className="report-public">Your report and any attached files will be publicly visible on GitHub. Remove private information, credentials and private conversations before sending.</p>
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
        <section className="report-attachments" aria-label="Attachments">
          <h2>Screenshots or recordings</h2>
          <div className="report-drop" onDragOver={event => event.preventDefault()} onDrop={event => {
            event.preventDefault(); addFiles(event.dataTransfer.files);
          }}>
            <button type="button" className="report-secondary" onClick={() => input.current?.click()}>Choose files</button>
            <span>or drag and drop here · up to 3 files, 10 MB each</span>
            <input ref={input} type="file" accept=".png,.jpg,.jpeg,.gif,.mp4,.mov,.webm" multiple hidden
              onChange={event => { if (event.target.files) addFiles(event.target.files); event.target.value = ''; }} />
          </div>
          {draft.files.map((file, index) => <div className="report-file" key={file.name + file.lastModified + index}>
            <Preview file={file} />
            <div><strong>{file.name}</strong><span>{(file.size / 1024 / 1024).toFixed(2)} MB</span></div>
            <button type="button" className="report-secondary" aria-label={'Remove ' + file.name}
              onClick={() => void persist({ ...draft, files: draft.files.filter((_, i) => i !== index) })}>Remove</button>
          </div>)}
        </section>
      </fieldset>
      <label className="report-consent"><input type="checkbox" checked={consent} disabled={pending} onChange={event => setConsent(event.target.checked)} />
        I reviewed the report and agree to publish it and its attachments publicly on GitHub.
      </label>
      {pending && <div className="report-progress" role="status"><progress max={100} value={progress} />
        <span>{progress < 100 ? `Uploading… ${progress}%` : 'Publishing to GitHub…'}</span></div>}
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
