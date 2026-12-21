import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useRef, useState } from 'react';

type UpdateOffer = { id: string; version: string; currentVersion: string; notes: string };

function noteText(line: string) {
  return line.replace(/\[([^\]]+)\]\([^)]+\)/g, '$1').replace(/\*\*([^*]+)\*\*/g, '$1');
}

export function UpdatePanel() {
  const [offer, setOffer] = useState<UpdateOffer | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState('');
  const notes = useRef<HTMLElement>(null);

  useEffect(() => {
    let active = true;
    let received = false;
    const show = (value: UpdateOffer | null) => {
      if (!active) return;
      setOffer(value);
      setPending(false);
      setError('');
      notes.current?.scrollTo({ top: 0 });
    };
    const subscription = listen<UpdateOffer>('update-offer', event => {
      received = true;
      show(event.payload);
    });
    void subscription.then(() => invoke<UpdateOffer | null>('update_offer')).then(value => {
      if (!received) show(value);
    }).catch(error => { if (active) setError(String(error)); });
    return () => { active = false; void subscription.then(stop => stop()).catch(console.error); };
  }, []);

  const decide = useCallback(async (install: boolean) => {
    if (!offer || pending) return;
    setPending(true);
    setError('');
    try {
      await invoke('update_decision', { id: offer.id, install });
    } catch (error) {
      setPending(false);
      setError(String(error));
    }
  }, [offer, pending]);

  useEffect(() => {
    const dismiss = (event: KeyboardEvent) => {
      if (event.key === 'Escape') { event.preventDefault(); void decide(false); }
    };
    document.addEventListener('keydown', dismiss);
    return () => document.removeEventListener('keydown', dismiss);
  }, [decide]);

  return <main className="update-panel" aria-busy={pending}>
    <header className="update-header">
      <h1>What's new in Lynn</h1>
      {offer && <p className="update-version">Version {offer.version} <span>· Installed {offer.currentVersion}</span></p>}
    </header>
    <section ref={notes} className="update-notes" aria-label="Release notes" tabIndex={0}>
      {offer ? (offer.notes.trim() ? offer.notes.split(/\r?\n/).map((raw, index) => {
        const line = raw.trim();
        if (!line) return <div className="update-note-gap" key={index} />;
        const heading = /^#{1,6}\s+(.+)$/.exec(line);
        if (heading) return <h2 key={index}>{noteText(heading[1])}</h2>;
        const bullet = /^[-*+]\s+(.+)$/.exec(line);
        return <p key={index} className={bullet ? 'update-note-bullet' : undefined}>{noteText(bullet?.[1] ?? line)}</p>;
      }) : <p>Release notes are unavailable for this version.</p>) : <p>{error || 'Loading release notes…'}</p>}
    </section>
    <footer className="update-actions">
      {offer && error && <p className="update-error" role="alert">{error}</p>}
      <div>
        <button className="update-later" disabled={!offer || pending} onClick={() => void decide(false)}>Later</button>
        <button className="primary" disabled={!offer || pending} onClick={() => void decide(true)}>Download and restart</button>
      </div>
    </footer>
  </main>;
}
