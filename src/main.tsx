import { Channel, invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { lazy, Suspense, useEffect, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { idlePose, useOverlayMovement } from './overlay-movement.ts';
import { MemoryPanel } from './memory-panel.tsx';
import { useWindowSharing, WindowSharingPanel } from './window-sharing.tsx';
import type { Gesture, Placement } from './movement.ts';
import avatarUrl from './assets/lynn.vrm?url';
import './styles.css';

const Avatar = lazy(async () => ({ default: (await import('./avatar.tsx')).Avatar }));
const native = isTauri();

function BundledAvatar({ motion, visible = true, gesture = null }: { motion: Placement; visible?: boolean; gesture?: Gesture | null }) {
  const [avatar, setAvatar] = useState<ArrayBuffer | null>(null);
  const [error, setError] = useState(false);
  useEffect(() => {
    const controller = new AbortController();
    void fetch(avatarUrl, { signal: controller.signal }).then(response => {
      if (!response.ok) throw new Error('Could not load the bundled avatar.');
      return response.arrayBuffer();
    }).then(setAvatar).catch(() => { if (!controller.signal.aborted) setError(true); });
    return () => controller.abort();
  }, []);
  if (!visible) return null;
  if (error) return <span className="model-marker" role="alert">Could not load Lynn’s avatar.</span>;
  const loading = <span className="model-marker" role="status">Loading Lynn…</span>;
  return avatar ? <Suspense fallback={loading}><Avatar bytes={avatar} motion={motion} gesture={gesture} /></Suspense> : loading;
}

function Overlay() {
  const movement = useOverlayMovement();
  const sharing = useWindowSharing();
  const [tap, setTap] = useState<Gesture | null>(null);
  const [expression, setExpression] = useState<Gesture | null>(null);
  useEffect(() => {
    const subscription = listen<string>('reply-expression', event => {
      const mood = event.payload;
      setExpression(mood === 'annoyed' || mood === 'shy' || mood === 'delighted'
        ? { kind: mood, at: performance.now() } : null);
    });
    return () => { void subscription.then(stop => stop()).catch(console.error); };
  }, []);
  const gesture = [tap, movement.glance, expression].reduce<Gesture | null>(
    (latest, candidate) => candidate && (!latest || candidate.at > latest.at) ? candidate : latest, null);

  return <button className="companion" aria-label={sharing.title ? 'Open Lynn, window sharing active' : 'Open Lynn'} data-grabbing={movement.grabbing}
    data-pose={movement.motion.pose}
    onPointerDown={movement.onPointerDown} onPointerMove={movement.onPointerMove}
    onPointerUp={event => movement.release(event)} onPointerCancel={event => movement.release(event, true)}
    onLostPointerCapture={event => movement.release(event, true)}
    onContextMenu={event => {
      event.preventDefault();
      void invoke('show_chat', { options: true }).catch(console.error);
    }}
    onClick={event => {
      if (event.detail === 0 || !movement.suppressClick.current) {
        setTap({ kind: 'tap', at: performance.now() });
        void invoke('show_chat').catch(console.error);
      }
    }}>
    <BundledAvatar motion={movement.motion} visible={movement.visible} gesture={gesture} />
    {sharing.title && <span className="sharing-indicator">Window sharing</span>}
  </button>;
}

function ReplyBubble() {
  const [text, setText] = useState('');
  useEffect(() => {
    let active = true;
    let received = false;
    const subscription = listen<string>('chat-bubble', event => {
      received = true;
      if (active) setText(event.payload);
    });
    void subscription.then(() => invoke<string>('reply_text')).then(reply => {
      if (active && !received) setText(reply);
    }).catch(console.error);
    return () => {
      active = false;
      void subscription.then(stop => stop()).catch(console.error);
    };
  }, []);
  return text && <div role="status" className="reply-surface">
    <button className="reply-note" aria-label={`${text} Open Lynn’s chat`}
      onClick={() => { void invoke('show_chat').catch(console.error); }}>
      <span>{text}</span>
    </button>
  </div>;
}

type ConnectionStatus = { connected: boolean; account: string | null; registered: boolean };
type Turn = { id: number; prompt: string; reply: string | null; hasImage?: boolean };
type ChatRequest = { kind: 'send'; prompt: string; image?: string } | { kind: 'retry'; id: number };

function Controls({ surface }: { surface: 'setup' | 'chat' | 'preview' }) {
  const isChat = surface === 'chat';
  const sharing = useWindowSharing(isChat);
  const [pose, setPose] = useState(idlePose);
  const [previewGesture, setPreviewGesture] = useState<Gesture | null>(null);
  const [status, setStatus] = useState('');
  const [connection, setConnection] = useState<ConnectionStatus | null>(null);
  const [savedConnectionError, setSavedConnectionError] = useState(false);
  const [pending, setPending] = useState(false);
  const [reply, setReply] = useState('');
  const [turns, setTurns] = useState<Turn[]>([]);
  const [prompt, setPrompt] = useState('');
  const [attachment, setAttachment] = useState<{ name: string; image: string } | null>(null);
  const [readingImage, setReadingImage] = useState(false);
  const imagePicker = useRef<HTMLInputElement>(null);
  const [sending, setSending] = useState<ChatRequest | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);
  const [options, setOptions] = useState(false);
  const log = useRef<HTMLDivElement>(null);
  const composer = useRef<HTMLTextAreaElement>(null);
  const settingsButton = useRef<HTMLButtonElement>(null);
  const busy = useRef(false);
  const focusRequested = useRef(false);
  const dismiss = () => { void invoke('dismiss_chat').catch(console.error); };
  const promptBytes = new TextEncoder().encode(prompt.trim()).length;
  useEffect(() => {
    if (!native) return;
    let active = true;
    let request = 0;
    const load = async () => {
      if (busy.current) return;
      const current = ++request;
      const canUpdate = () => active && current === request && !busy.current;
      let result: ConnectionStatus;
      try {
        result = await invoke<ConnectionStatus>('preview_status');
      } catch (error) {
        if (canUpdate()) {
          setSavedConnectionError(true);
          setStatus(String(error));
        }
        return;
      }
      try {
        if (result.registered && isChat) {
          const history = await invoke<Turn[]>('chat_history');
          if (canUpdate()) setTurns(history);
        }
      } catch (error) {
        if (canUpdate()) setStatus(String(error));
      } finally {
        if (canUpdate()) {
          setSavedConnectionError(false);
          setConnection(result);
          if (!result.registered) setTurns([]);
        }
      }
    };
    const ready = isChat ? listen<boolean>('chat-opened', event => {
      focusRequested.current = !event.payload;
      setOptions(event.payload);
      if (event.payload) settingsButton.current?.focus();
      else composer.current?.focus();
      void load();
    }) : null;
    if (ready) void ready.then(load).catch(console.error);
    else void load();
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !event.isComposing) dismiss();
    };
    if (isChat) window.addEventListener('keydown', onKeyDown);
    return () => {
      active = false;
      window.removeEventListener('keydown', onKeyDown);
      if (ready) void ready.then(stop => stop()).catch(console.error);
    };
  }, [isChat]);

  useEffect(() => {
    if (focusRequested.current && !options && !pending && connection?.connected) {
      composer.current?.focus();
      focusRequested.current = false;
    }
  }, [connection, options, pending]);

  useEffect(() => {
    if (log.current) log.current.scrollTop = log.current.scrollHeight;
  }, [turns, reply, sending]);
  const openOverlay = async () => {
    try {
      await invoke('open_preview');
      setStatus('');
    } catch (error) {
      setStatus(String(error));
    }
  };
  const attachImage = (file?: File) => {
    if (!file) return;
    if (!['image/png', 'image/jpeg', 'image/webp'].includes(file.type) || file.size > 5 * 1024 * 1024) {
      setStatus('Choose a PNG, JPEG, or WebP image up to 5 MB.');
      return;
    }
    setReadingImage(true);
    setStatus('');
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === 'string') setAttachment({ name: file.name, image: reader.result });
    };
    reader.onerror = () => setStatus('Could not read this image.');
    reader.onloadend = () => setReadingImage(false);
    reader.readAsDataURL(file);
  };
  const checkConnection = async (action: 'connect' | 'disconnect') => {
    busy.current = true;
    setPending(true);
    setStatus(action === 'connect' ? 'Finish sign-in in your browser.' : '');
    setReply('');
    try {
      if (action === 'connect') {
        const result = await invoke<ConnectionStatus>('preview_connect');
        setConnection(result);
        if (isChat) setTurns(await invoke<Turn[]>('chat_history'));
        setStatus(result.connected ? 'ChatGPT plan access granted.' : 'ChatGPT did not grant all permissions Lynn needs.');
        if (result.connected) {
          if (isChat) {
            focusRequested.current = true;
            setOptions(false);
          } else await invoke('open_preview');
        }
      } else {
        const revoked = await invoke<boolean>('preview_disconnect');
        setSavedConnectionError(false);
        setConnection(await invoke<ConnectionStatus>('preview_status'));
        if (isChat) setTurns([]);
        setStatus(revoked ? 'Disconnected from Lynn.' : 'Disconnected on this device. Review Lynn’s app access in ChatGPT settings.');
      }
    } catch (error) {
      setStatus(String(error));
    } finally {
      busy.current = false;
      setPending(false);
    }
  };
  const send = async (request: ChatRequest) => {
    busy.current = true;
    setPending(true);
    focusRequested.current = true;
    setSending(request);
    setReply('');
    setStatus('');
    try {
      const delta = new Channel<string>();
      delta.onmessage = text => setReply(previous => previous + text);
      setTurns(await invoke<Turn[]>('chat_reply', { request, delta }));
      if (request.kind === 'send') {
        setPrompt('');
        setAttachment(null);
      }
    } catch (error) {
      setStatus(String(error));
      const history = await invoke<Turn[]>('chat_history').catch(() => null);
      if (history) {
        if (request.kind === 'send' && history.at(-1)?.id !== turns.at(-1)?.id
          && history.at(-1)?.prompt === request.prompt.trim()) {
          setPrompt('');
          setAttachment(null);
        }
        setTurns(history);
      }
      const result = await invoke<ConnectionStatus>('preview_status').catch(() => null);
      if (result) setConnection(result);
    } finally {
      setReply('');
      setSending(null);
      busy.current = false;
      setPending(false);
    }
  };
  const clearChat = async () => {
    busy.current = true;
    setPending(true);
    setStatus('');
    try {
      await invoke('chat_clear');
      setTurns([]);
      setConfirmClear(false);
    } catch (error) {
      setStatus(String(error));
    } finally {
      busy.current = false;
      setPending(false);
    }
  };

  const connectionPanel = <>
      <section className="connection-panel" aria-labelledby="connection-heading">
        <h2 id="connection-heading" className="mb-2 text-sm font-semibold">ChatGPT connection</h2>
        <p className="mb-3 text-sm">{connection?.connected
          ? (connection.account ?? 'ChatGPT account connected')
          : connection || savedConnectionError ? 'Connect your ChatGPT account to chat with Lynn.' : 'Checking your connection…'}</p>
        <div className="flex flex-wrap gap-3">
          {connection?.connected ? <button className="quiet-button" disabled={pending} onClick={() => { void checkConnection('disconnect'); }}>Disconnect</button>
            : savedConnectionError ? <button disabled={pending} onClick={() => { void checkConnection('disconnect'); }}>Remove saved connection</button>
            : <button className="primary" disabled={pending || connection === null} onClick={() => { void checkConnection('connect'); }}>
              {connection?.registered ? 'Reconnect to ChatGPT' : 'Continue with ChatGPT'}
            </button>}
        </div>
      </section>
      {!isChat && !connection?.connected && <button className="quiet-button mt-3 w-fit" onClick={() => { void openOverlay(); }}>Preview Lynn on desktop</button>}
  </>;

  if (isChat) return <main className="floating-chat" aria-label="Chat with Lynn">
    <header className="chat-header">
      <h1>Lynn</h1>
      <button type="button" ref={settingsButton} className="chat-header-action" aria-expanded={options}
        aria-controls="chat-options" onClick={() => {
          focusRequested.current = options;
          setOptions(!options);
        }}>{options ? 'Back to chat' : 'Options'}</button>
      <button type="button" className="chat-close" aria-label="Close chat" onClick={dismiss}>×</button>
    </header>
    {options ? <div className="chat-options" id="chat-options">
      <button className="spot-button" onClick={() => {
        void invoke('find_another_spot').catch(error => setStatus(String(error)));
      }}>Find another spot</button>
      {connectionPanel}
      <WindowSharingPanel sharing={sharing} connected={Boolean(connection?.connected)} />
      {connection?.registered && <MemoryPanel key={connection.account ?? 'account'} pending={pending}
        setPending={value => { busy.current = value; setPending(value); }} />}
      {turns.length > 0 && <div className="chat-delete">
        {confirmClear ? <>
          <button className="quiet-button" disabled={pending} onClick={() => { void clearChat(); }}>Delete conversation</button>
          <button className="quiet-button" disabled={pending} onClick={() => setConfirmClear(false)}>Cancel</button>
        </> : <button className="quiet-button" disabled={pending} onClick={() => setConfirmClear(true)}>Clear conversation</button>}
      </div>}
    </div> : <section className="chat-conversation" aria-label="Conversation">
        <div ref={log} className="chat-log" role="log" aria-label="Lynn conversation">
          {!connection?.connected ? connectionPanel
            : !turns.length && !sending && <div className="chat-empty">
              <span>Hey, I’m here.</span><p>Say hello, share an image, or ask me to open something to watch.</p>
              <div className="chat-examples">
                {['Open YouTube', 'Open Netflix'].map(example => <button key={example} type="button"
                  disabled={pending || readingImage} onClick={() => {
                    if (attachment || prompt.trim()) {
                      setPrompt(example);
                      composer.current?.focus();
                    } else void send({ kind: 'send', prompt: example });
                  }}>{example}</button>)}
              </div>
            </div>}
          {turns.map((turn, index) => <div className="chat-turn" key={turn.id}>
            <p className="chat-user">{turn.hasImage && <span className="chat-image-label">Image attached</span>}{turn.prompt}</p>
            {turn.reply !== null ? <p className="chat-lynn">{turn.reply}</p>
              : sending?.kind === 'retry' && sending.id === turn.id ? <p className="chat-lynn">{reply || 'Lynn is replying…'}</p>
              : <p className="chat-interrupted">Reply interrupted {index === turns.length - 1 &&
                <button className="quiet-button" disabled={pending || !connection?.connected} onClick={() => { void send({ kind: 'retry', id: turn.id }); }}>Retry</button>}</p>}
          </div>)}
          {sending?.kind === 'send' && <div className="chat-turn">
            <p className="chat-user">{sending.image && <span className="chat-image-label">Image attached</span>}{sending.prompt}</p>
            <p className="chat-lynn">{reply || 'Lynn is replying…'}</p>
          </div>}
        </div>
        <form className="chat-composer" onSubmit={event => {
          event.preventDefault();
          if (connection?.connected && !pending && !readingImage && (promptBytes > 0 || attachment) && promptBytes <= 4000) {
            void send({ kind: 'send', prompt: prompt.trim() || 'What do you see in this image?', image: attachment?.image });
          }
        }}>
          <div className="compose-attachment">
            <input ref={imagePicker} type="file" hidden accept="image/png,image/jpeg,image/webp" onChange={event => {
              attachImage(event.target.files?.[0]);
              event.target.value = '';
            }} />
            {attachment ? <>
              <img src={attachment.image} alt="" />
              <span title={attachment.name}>{attachment.name}</span>
              <button type="button" className="quiet-button" disabled={pending}
                onClick={() => setAttachment(null)}>Remove image</button>
            </> : <button type="button" className="quiet-button" disabled={pending || readingImage || !connection?.connected}
              onClick={() => imagePicker.current?.click()}>{readingImage ? 'Reading image…' : 'Attach image'}</button>}
          </div>
          <div className="chat-compose">
          <textarea ref={composer} className="chat-input" aria-label="Message Lynn" placeholder="Message Lynn" rows={2} value={prompt}
            onKeyDown={event => {
              if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
                event.preventDefault();
                event.currentTarget.form?.requestSubmit();
              }
            }}
            disabled={pending || !connection?.connected} onChange={event => setPrompt(event.target.value)} />
          <button className="primary" disabled={pending || readingImage || !connection?.connected
            || (!attachment && promptBytes === 0) || promptBytes > 4000}>Send</button>
          </div>
        </form>
        {promptBytes > 4000 && <p className="panel-status" role="status">This message exceeds 4,000 bytes.</p>}
    </section>}
    {status && <p className="panel-status" role="status">{status}</p>}
  </main>;

  return <main className="workbench mx-auto grid min-h-screen max-w-2xl content-start px-6 py-6">
    <h1 className="mb-3 text-5xl font-semibold tracking-tight">Lynn</h1>
    {surface === 'setup' ? connectionPanel : <>
      <p className="text-sm">Browser preview. Use the Windows app to try perching on another window.</p>
      <section className="stage mt-5" aria-label="Avatar preview">
        <div className="preview-model"><BundledAvatar motion={pose} gesture={previewGesture} /></div>
        <div className="flex flex-wrap justify-center gap-2">{(['idle', 'walk', 'climb', 'rope', 'hang', 'perch', 'held', 'toss', 'land'] as const).map(state =>
          <button key={state} aria-pressed={pose.pose === state} onClick={() => setPose({ ...pose, pose: state })}>{state}</button>)}
          <button onClick={() => setPreviewGesture({ kind: 'tap', at: performance.now() })}>Tap</button>
        </div>
      </section>
    </>}
    <p className="mt-3 text-sm" role="status">{status}</p>
  </main>;
}

const label = native ? getCurrentWindow().label : 'preview';
createRoot(document.getElementById('root')!).render(label === 'companion' ? <Overlay />
  : label === 'reply' ? <ReplyBubble />
    : <Controls surface={label === 'chat' ? 'chat' : label === 'preview' ? 'preview' : 'setup'} />);
