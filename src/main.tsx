import { Channel, invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { lazy, Suspense, useEffect, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { idlePose, useOverlayMovement } from './overlay-movement.ts';
import { MemoryPanel } from './memory-panel.tsx';
import { ChatIcon } from './chat-icon.tsx';
import { type Attachment, attachmentLabels, attachmentPrompt, fileTypes, readAttachment } from './chat-attachment.ts';
import { useWindowSharing, WindowSharingPanel } from './window-sharing.tsx';
import { UpdatePanel } from './update-panel.tsx';
import { ReportPanel } from './report-panel.tsx';
import { TaskAccessPanel } from './task-access-panel.tsx';
import { AgentTaskCard, mergeChibiUpdate, mergeTaskProgress, taskActive, taskResumable, type AgentRun, type ChibiUpdate } from './agent-task.tsx';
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
  const [mounted, setMounted] = useState(visible);
  useEffect(() => {
    if (visible) {
      setMounted(true);
      return;
    }
    const unload = setTimeout(() => setMounted(false), 1500);
    return () => clearTimeout(unload);
  }, [visible]);
  if (!visible && !mounted) return null;
  if (error) return <span className="model-marker" role="alert">Could not load Lynn’s avatar.</span>;
  const loading = <span className="model-marker" role="status">Loading Lynn…</span>;
  return avatar ? <Suspense fallback={loading}><Avatar bytes={avatar} motion={motion} gesture={gesture} /></Suspense> : loading;
}

function useCompanionChatEnabled() {
  const [enabled, setEnabled] = useState(false);
  useEffect(() => {
    let active = true;
    let received = false;
    const subscription = listen<boolean>('companion-chat-enabled', event => {
      received = true;
      if (active) setEnabled(event.payload);
    });
    void subscription.then(() => invoke<boolean>('companion_chat_enabled')).then(connected => {
      if (active && !received) setEnabled(connected);
    }).catch(console.error);
    return () => {
      active = false;
      void subscription.then(stop => stop()).catch(console.error);
    };
  }, []);
  return enabled;
}

function Overlay() {
  const chatEnabled = useCompanionChatEnabled();
  const movement = useOverlayMovement(chatEnabled);
  const sharing = useWindowSharing(chatEnabled);
  const [tap, setTap] = useState<Gesture | null>(null);
  const [expression, setExpression] = useState<Gesture | null>(null);
  useEffect(() => {
    if (!chatEnabled) {
      setExpression(null);
      return;
    }
    const subscription = listen<string>('reply-expression', event => {
      const mood = event.payload;
      setExpression(mood === 'annoyed' || mood === 'shy' || mood === 'delighted'
        ? { kind: mood, at: performance.now() } : null);
    });
    return () => { void subscription.then(stop => stop()).catch(console.error); };
  }, [chatEnabled]);
  const gesture = [tap, movement.glance, expression].reduce<Gesture | null>(
    (latest, candidate) => candidate && (!latest || candidate.at > latest.at) ? candidate : latest, null);
  const openChat = () => {
    setTap({ kind: 'tap', at: performance.now() });
    if (chatEnabled) void invoke('show_chat').catch(console.error);
  };

  return <button className="companion" aria-label={chatEnabled ? (sharing.title ? 'Open Lynn, screen sharing active' : 'Open Lynn') : 'Lynn avatar preview'} data-grabbing={movement.grabbing}
    data-pose={movement.motion.pose}
    onPointerDown={movement.onPointerDown} onPointerMove={movement.onPointerMove}
    onPointerUp={event => { if (movement.release(event)) openChat(); }} onPointerCancel={event => movement.release(event, true)}
    onLostPointerCapture={event => movement.release(event, true)}
    onContextMenu={event => {
      event.preventDefault();
      if (chatEnabled) void invoke('show_chat', { options: true }).catch(console.error);
    }}
    onClick={event => { if (event.detail === 0) openChat(); }}>
    <BundledAvatar motion={movement.motion} visible={movement.visible} gesture={gesture} />
    {chatEnabled && sharing.title && <span className="sharing-indicator">Screen sharing</span>}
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

type AiProvider = 'chatgpt' | 'gemini';
type ConnectionStatus = { connected: boolean; account: string | null; registered: boolean;
  chatgpt: boolean; gemini: boolean; provider: AiProvider | null; screenSharing?: boolean };
type Turn = { id: number; prompt: string; reply: string | null; proactive?: boolean; sharedView?: boolean; attachmentKind?: Attachment['kind'] | null;
  follow_up?: 'share' | 'answer_with_view' | 'pick_video'; choice?: { question: string; options: string[]; cancelable?: boolean } };
type ChatRequest = { kind: 'send'; prompt: string; attachment?: Attachment; includeSharedView?: boolean } | { kind: 'retry'; id: number }
  | { kind: 'choose'; sourceTurn: number; number: number } | { kind: 'answer_with_view'; sourceTurn: number };

const offlineChatNotice = 'Aww, I can’t connect right now. I’m still here, though. Try again when you’re back online. ♡';
const offlineSetupNotice = 'Come back online to sign in. You can still preview Lynn on your desktop.';

function isOfflineReply(error: unknown) {
  if (navigator.onLine) return false;
  const message = String(error);
  return message.startsWith('Could not reach OpenAI.')
    || message.startsWith('Could not reach Gemini.')
    || message === 'The connection ended during the reply.'
    || message === 'The connection to Gemini ended during the reply.';
}

function Controls({ surface }: { surface: 'setup' | 'chat' | 'preview' }) {
  const isChat = surface === 'chat';
  const sharing = useWindowSharing(isChat);
  const [pose, setPose] = useState(idlePose);
  const [previewGesture, setPreviewGesture] = useState<Gesture | null>(null);
  const [status, setStatus] = useState('');
  const [connection, setConnection] = useState<ConnectionStatus | null>(null);
  const [savedConnectionError, setSavedConnectionError] = useState(false);
  const [addingGemini, setAddingGemini] = useState(false);
  const [pending, setPending] = useState(false);
  const [reply, setReply] = useState('');
  const [offlineTurn, setOfflineTurn] = useState<number | null>(null);
  const [turns, setTurns] = useState<Turn[]>([]);
  const [prompt, setPrompt] = useState('');
  const [taskMode, setTaskMode] = useState(false);
  const [agentRun, setAgentRun] = useState<AgentRun | null>(null);
  const [includeSharedView, setIncludeSharedView] = useState(false);
  const [attachment, setAttachment] = useState<{ name: string; value: Attachment } | null>(null);
  const [readingAttachment, setReadingAttachment] = useState(false);
  const filePicker = useRef<HTMLInputElement>(null);
  const [sending, setSending] = useState<ChatRequest | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);
  const [options, setOptions] = useState(false);
  const [sharingPicker, setSharingPicker] = useState<'start' | number | null>(null);
  const [dismissedShareTurn, setDismissedShareTurn] = useState<number | null>(null);
  const log = useRef<HTMLDivElement>(null);
  const composer = useRef<HTMLTextAreaElement>(null);
  const settingsButton = useRef<HTMLButtonElement>(null);
  const busy = useRef(false);
  const focusRequested = useRef(false);
  const dismiss = () => { setSharingPicker(null); void invoke('dismiss_chat').catch(console.error); };
  const promptBytes = new TextEncoder().encode(prompt.trim()).length;
  const lastUserTurn = turns.findLast(turn => !turn.proactive)?.id;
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
        if (result.connected && isChat) {
          const history = await invoke<Turn[]>('chat_history');
          if (canUpdate()) setTurns(history);
        }
      } catch (error) {
        if (canUpdate()) setStatus(String(error));
      } finally {
        if (canUpdate()) {
          setSavedConnectionError(false);
          setConnection(result);
          if (!result.connected) setTurns([]);
        }
      }
    };
    const ready = isChat ? listen<boolean>('chat-opened', event => {
      setSharingPicker(null);
      focusRequested.current = !event.payload;
      setOptions(event.payload);
      if (event.payload) settingsButton.current?.focus();
      else composer.current?.focus();
      void load();
    }) : surface === 'setup' ? listen('setup-opened', () => { void load(); }) : null;
    const proactive = isChat ? listen('proactive-chat', () => { void load(); }) : null;
    const providerChange = isChat ? listen('provider-changed', () => { void load(); }) : null;
    if (ready) void ready.then(load).catch(console.error);
    else void load();
    if (proactive) void proactive.catch(console.error);
    if (providerChange) void providerChange.catch(console.error);
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !event.isComposing) dismiss();
    };
    if (isChat) window.addEventListener('keydown', onKeyDown);
    return () => {
      active = false;
      window.removeEventListener('keydown', onKeyDown);
      if (ready) void ready.then(stop => stop()).catch(console.error);
      if (proactive) void proactive.then(stop => stop()).catch(console.error);
      if (providerChange) void providerChange.then(stop => stop()).catch(console.error);
    };
  }, [isChat, surface]);

  useEffect(() => {
    if (!native || !isChat || !connection?.connected) { setAgentRun(null); return; }
    let active = true;
    let progressRevision = 0;
    const load = () => {
      const requestedAt = progressRevision;
      void invoke<AgentRun | null>('agent_status').then(run => {
        if (!active || requestedAt !== progressRevision) return;
        setAgentRun(current => mergeTaskProgress(current, run));
        if (taskActive(run)) setTaskMode(true);
      }).catch(console.error);
    };
    const progress = listen<AgentRun>('agent-progress', event => {
      if (!active) return;
      progressRevision += 1;
      setAgentRun(current => mergeTaskProgress(current, event.payload));
    });
    const chibis = listen<ChibiUpdate>('agent-chibis', event => {
      if (active) setAgentRun(current => mergeChibiUpdate(current, event.payload));
    });
    const changed = listen('provider-changed', () => { progressRevision += 1; setAgentRun(null); load(); });
    void Promise.all([progress, chibis]).then(load).catch(console.error);
    return () => {
      active = false;
      void progress.then(stop => stop()).catch(console.error);
      void chibis.then(stop => stop()).catch(console.error);
      void changed.then(stop => stop()).catch(console.error);
    };
  }, [isChat, connection?.connected, connection?.provider, connection?.account]);

  useEffect(() => {
    if (focusRequested.current && !options && !pending && connection?.connected) {
      composer.current?.focus();
      focusRequested.current = false;
    }
  }, [connection, options, pending]);

  useEffect(() => {
    if (!sharing.title) setIncludeSharedView(false);
  }, [sharing.title]);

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
  const attach = async (file?: File) => {
    if (!file) return;
    setReadingAttachment(true);
    setStatus('');
    try {
      setAttachment(await readAttachment(file));
      setIncludeSharedView(false);
    } catch (error) {
      setStatus(error instanceof Error ? error.message : 'Could not read this attachment.');
    } finally {
      setReadingAttachment(false);
    }
  };
  const checkConnection = async (action: 'connect' | 'disconnect') => {
    if (busy.current) return;
    if (action === 'connect' && !navigator.onLine) {
      setStatus(offlineSetupNotice);
      return;
    }
    busy.current = true;
    setPending(true);
    setStatus(action === 'connect' ? 'Finish sign-in in your browser.' : '');
    setReply('');
    try {
      if (action === 'connect') {
        const result = await invoke<ConnectionStatus>('preview_connect');
        setConnection(result);
        if (isChat) setTurns(result.connected ? await invoke<Turn[]>('chat_history') : []);
        setStatus(result.chatgpt ? 'ChatGPT plan access granted.' : 'ChatGPT hasn’t granted Lynn plan access. Reconnect with an eligible Plus or Pro account and allow plan usage, or connect Gemini.');
        if (result.chatgpt) {
          if (isChat) {
            focusRequested.current = true;
            setOptions(false);
          } else await invoke('open_preview');
        }
      } else {
        const revoked = await invoke<boolean>('preview_disconnect');
        setSavedConnectionError(false);
        const result = await invoke<ConnectionStatus>('preview_status');
        setConnection(result);
        if (isChat) setTurns(result.connected ? await invoke<Turn[]>('chat_history') : []);
        setStatus(revoked ? 'ChatGPT disconnected.' : 'ChatGPT disconnected on this device. Review Lynn’s app access in ChatGPT settings.');
      }
    } catch (error) {
      setStatus(String(error));
    } finally {
      busy.current = false;
      setPending(false);
    }
  };
  const changeAi = async (command: 'gemini_connect' | 'gemini_disconnect' | 'select_provider', args?: { key: string } | { provider: AiProvider }) => {
    if (busy.current) return;
    if (command === 'gemini_connect' && !navigator.onLine) {
      setStatus(offlineSetupNotice);
      return;
    }
    busy.current = true;
    setPending(true);
    setStatus('');
    try {
      const result = await invoke<ConnectionStatus>(command, args);
      setConnection(result);
      setAddingGemini(false);
      setSavedConnectionError(false);
      setIncludeSharedView(false);
      if (isChat) {
        setTurns([]);
        if (result.connected) setTurns(await invoke<Turn[]>('chat_history'));
      } else if (result.connected) {
        await invoke('open_preview');
      }
    } catch (error) {
      setStatus(String(error));
    } finally {
      setPending(false);
      busy.current = false;
    }
  };
  const send = async (request: ChatRequest) => {
    if (busy.current) return;
    busy.current = true;
    setPending(true);
    focusRequested.current = true;
    setSending(request);
    setReply('');
    setStatus('');
    setOfflineTurn(null);
    try {
      const delta = new Channel<string>();
      delta.onmessage = text => setReply(previous => previous + text);
      setTurns(await invoke<Turn[]>('chat_reply', { request, delta }));
      if (request.kind === 'send') {
        setPrompt('');
        setAttachment(null);
        setIncludeSharedView(false);
      }
    } catch (error) {
      const offline = isOfflineReply(error);
      const history = await invoke<Turn[]>('chat_history').catch(() => null);
      const latest = history?.findLast(turn => !turn.proactive);
      const savedSend = request.kind === 'send' && latest && latest.id !== lastUserTurn
        && latest.prompt === request.prompt.trim();
      const failedTurn = latest?.reply === null && (savedSend || request.kind === 'retry' && latest.id === request.id
        || request.kind === 'answer_with_view' && latest.id === request.sourceTurn) ? latest.id : null;
      if (offline && failedTurn !== null) {
        setOfflineTurn(failedTurn);
      } else {
        setStatus(offline ? offlineChatNotice : String(error));
      }
      if (history) {
        if (savedSend) {
          setPrompt('');
          setAttachment(null);
          setIncludeSharedView(false);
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
  const runTask = async (resume = false) => {
    if (busy.current || !connection?.connected || taskActive(agentRun)) return;
    const objective = prompt.trim();
    if ((!resume && !objective) || (resume && !agentRun)) return;
    busy.current = true;
    setPending(true);
    setStatus('');
    setPrompt('');
    setTaskMode(true);
    try {
      setTurns(await invoke<Turn[]>('agent_start', { objective, resumeId: resume ? agentRun!.id : null }));
    } catch (error) {
      setStatus(String(error));
      const history = await invoke<Turn[]>('chat_history').catch(() => null);
      if (history) setTurns(history);
    } finally {
      const latest = await invoke<AgentRun | null>('agent_status').catch(() => null);
      if (latest) setAgentRun(latest);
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
      setAgentRun(null);
      setOfflineTurn(null);
      setConfirmClear(false);
    } catch (error) {
      setStatus(String(error));
    } finally {
      busy.current = false;
      setPending(false);
    }
  };

  const connectionPanel = <>
      {connection?.chatgpt && connection.gemini && <section className="connection-panel" aria-labelledby="provider-heading">
        <h2 id="provider-heading" className="mb-2 text-sm font-semibold">Active AI</h2>
        <div className="flex flex-wrap gap-2" role="group" aria-label="Choose an AI provider">
          {(['chatgpt', 'gemini'] as const).map(provider => <button key={provider} type="button"
            className={connection.provider === provider ? 'primary' : 'quiet-button'}
            aria-pressed={connection.provider === provider} disabled={pending || connection.provider === provider}
            onClick={() => { void changeAi('select_provider', { provider }); }}>{provider === 'chatgpt' ? 'ChatGPT' : 'Gemini'}</button>)}
        </div>
        <p className="mt-2 text-xs">Each connection has its own local conversation and saved note. Switching ends screen sharing.</p>
      </section>}
      <section className="connection-panel" aria-labelledby="connection-heading">
        <h2 id="connection-heading" className="mb-2 text-sm font-semibold">ChatGPT connection</h2>
        <p className="mb-3 text-sm">{connection?.chatgpt
          ? (connection.account ?? 'ChatGPT account connected')
          : connection || savedConnectionError ? 'Requires an eligible ChatGPT Plus or Pro account.' : 'Checking your connection…'}</p>
        <div className="flex flex-wrap gap-3">
          {connection?.chatgpt ? <button className="quiet-button" disabled={pending} onClick={() => { void checkConnection('disconnect'); }}>Disconnect ChatGPT</button>
            : savedConnectionError ? <button disabled={pending} onClick={() => { void checkConnection('disconnect'); }}>Remove saved connection</button>
            : <button className="primary" disabled={pending || connection === null} onClick={() => { void checkConnection('connect'); }}>
              {connection?.registered ? 'Reconnect to ChatGPT' : 'Continue with ChatGPT'}
            </button>}
        </div>
      </section>
      <section className="connection-panel" aria-labelledby="gemini-heading">
        <h2 id="gemini-heading" className="mb-2 text-sm font-semibold">Gemini connection</h2>
        <p className="mb-3 text-sm">{connection?.gemini ? 'Gemini Flash-Lite connected.' : 'Create an authorization key in Google AI Studio and paste it here. Standard keys with Gemini API restrictions also work while Google accepts them.'}</p>
        {addingGemini ? <form onSubmit={event => {
          event.preventDefault();
          const data = new FormData(event.currentTarget);
          const key = data.get('gemini-key');
          if (typeof key === 'string' && key.trim()) void changeAi('gemini_connect', { key });
        }}>
          <label className="block text-sm" htmlFor="gemini-key">Gemini API key</label>
          <input className="provider-key" id="gemini-key" name="gemini-key" type="password" required
            autoComplete="off" spellCheck={false} disabled={pending} aria-describedby="gemini-data-use" />
          <p id="gemini-data-use" className="my-2 text-xs">Google may use unpaid API inputs to improve its products. Keep sensitive content out of the unpaid tier.</p>
          <div className="flex flex-wrap gap-2">
            <button className="primary" disabled={pending}>Connect Gemini</button>
            <button className="quiet-button" type="button" disabled={pending} onClick={() => setAddingGemini(false)}>Cancel</button>
          </div>
        </form> : connection?.gemini
          ? <button className="quiet-button" disabled={pending} onClick={() => { void changeAi('gemini_disconnect'); }}>Disconnect Gemini</button>
          : <button className="quiet-button" disabled={pending} onClick={() => setAddingGemini(true)}>Add Gemini API key</button>}
      </section>
      {surface === 'setup' && !connection?.connected && <button className="setup-preview" disabled={pending}
        onClick={() => { void openOverlay(); }}>Preview Lynn on desktop</button>}
  </>;

  if (isChat) return <main className="floating-chat" aria-label="Chat with Lynn">
    <header className="chat-header">
      <h1>Lynn</h1>
      <button type="button" ref={settingsButton} className="chat-header-action" aria-label={options || sharingPicker !== null ? 'Back to chat' : 'Options'} title={options || sharingPicker !== null ? 'Back to chat' : 'Options'} aria-expanded={options || sharingPicker !== null}
        aria-controls="chat-options" onClick={() => {
          if (sharingPicker !== null) setSharingPicker(null);
          else {
            focusRequested.current = options;
            setOptions(!options);
          }
        }}><ChatIcon name={options || sharingPicker !== null ? 'back' : 'settings'} /></button>
      <button type="button" className="chat-close" aria-label="Close chat" title="Close chat" onClick={dismiss}><ChatIcon name="close" /></button>
    </header>
    {sharingPicker !== null ? <div className="chat-options" id="chat-options">
      <WindowSharingPanel sharing={sharing} connected={Boolean(connection?.connected)} provider={connection?.provider === 'gemini' ? 'Gemini' : 'ChatGPT'}
        onCancel={() => setSharingPicker(null)} answerAfterSharing={typeof sharingPicker === 'number'}
        onStarted={() => {
          const sourceTurn = sharingPicker;
          setSharingPicker(null);
          if (typeof sourceTurn === 'number') void send({ kind: 'answer_with_view', sourceTurn });
        }} />
    </div> : options ? <div className="chat-options" id="chat-options">
      <button className="spot-button" onClick={() => {
        void invoke('find_another_spot').catch(error => setStatus(String(error)));
      }}>Find another spot</button>
      {connectionPanel}
      {connection?.screenSharing === false ? <section className="sharing-panel">
        <h2>Screen sharing</h2><p>Live capture is available on Windows. You can attach a screenshot here.</p>
      </section> : <WindowSharingPanel sharing={sharing} connected={Boolean(connection?.connected)} provider={connection?.provider === 'gemini' ? 'Gemini' : 'ChatGPT'} />}
      <TaskAccessPanel />
      {connection?.connected && <MemoryPanel key={connection.provider + (connection.account ?? '')} pending={pending}
        setPending={value => { busy.current = value; setPending(value); }} />}
      {turns.length > 0 && <div className="chat-delete">
        {confirmClear ? <>
          <button className="quiet-button" disabled={pending} onClick={() => { void clearChat(); }}>Delete conversation</button>
          <button className="quiet-button" disabled={pending} onClick={() => setConfirmClear(false)}>Cancel</button>
        </> : <button className="quiet-button" disabled={pending} onClick={() => setConfirmClear(true)}>Clear conversation</button>}
      </div>}
    </div> : <section className={`chat-conversation${agentRun && (taskMode || taskActive(agentRun)) ? ' task-conversation' : ''}${taskActive(agentRun) ? ' task-running' : ''}`} aria-label="Conversation">
        <div ref={log} className="chat-log" role="log" aria-label="Lynn conversation">
          {!connection?.connected ? connectionPanel
            : !turns.length && !sending && <div className="chat-empty">
              <span>Hey, I’m here.</span><p>Say hello, share a file, or ask me to find something to watch.</p>
              <div className="chat-examples">
                {["What’s playing?", 'Find cozy videos on YouTube', 'List entertainment tabs', 'Play a surprise video'].map(example =>
                  <button key={example} type="button" disabled={pending || readingAttachment} onClick={() => {
                    setPrompt(example);
                    composer.current?.focus();
                  }}>{example}</button>)}
              </div>
            </div>}
          {turns.map(turn => <div className="chat-turn" key={turn.id}>
            {!turn.proactive && <p className="chat-user">{turn.sharedView && <span className="chat-image-label">Shared view</span>}{turn.attachmentKind && <span className="chat-image-label">{attachmentLabels[turn.attachmentKind]}</span>}{turn.prompt}</p>}
            {turn.choice ? <div className="chat-lynn chat-clarification">
              <p>{turn.choice.question}</p>
              <ol aria-label="Available actions">
                {turn.choice.options.map((label, index) => <li key={index}>
                  <button type="button" disabled={pending || !connection?.connected}
                    onClick={() => { void send({ kind: 'choose', sourceTurn: turn.id, number: index + 1 }); }}>
                    <span className="choice-number" aria-hidden="true">{index + 1}</span><span>{label}</span>
                  </button>
                </li>)}
              </ol>
              {turn.choice.cancelable && <button type="button" className="chat-action" disabled={pending || !connection?.connected}
                onClick={() => { void send({ kind: 'send', prompt: 'Cancel' }); }}>Cancel</button>}
            </div> : sending?.kind === 'answer_with_view' && sending.sourceTurn === turn.id ? <p className="chat-lynn">{reply || 'Lynn is looking at your shared view…'}</p>
              : turn.reply !== null ? <div className="chat-lynn"><p>{turn.proactive && <span className="chat-proactive-label">Lynn started the conversation</span>}{turn.reply}</p>
                {turn.id === lastUserTurn && turn.follow_up === 'pick_video' && <button type="button" className="chat-action" disabled={pending} onClick={() => { void send({ kind: 'send', prompt: 'Play a surprise video' }); }}>Surprise me</button>}
                {turn.id === lastUserTurn && dismissedShareTurn !== turn.id && (turn.follow_up === 'answer_with_view' || (turn.follow_up === 'share' && !sharing.title)) &&
                  <div className="flex flex-wrap items-baseline gap-2"><button type="button" className="chat-action" disabled={pending || !connection?.connected} onClick={() => {
                    if (turn.follow_up === 'answer_with_view' && sharing.title) void send({ kind: 'answer_with_view', sourceTurn: turn.id });
                    else setSharingPicker(turn.follow_up === 'answer_with_view' ? turn.id : 'start');
                  }}>{sharing.title ? 'Answer with shared view' : 'Choose what to share'}</button>
                  <button type="button" className="quiet-button" disabled={pending} onClick={() => setDismissedShareTurn(turn.id)}>Cancel</button></div>}
              </div>
              : sending?.kind === 'retry' && sending.id === turn.id ? <p className="chat-lynn">{reply || 'Lynn is replying…'}</p>
              : <p className="chat-interrupted" role={offlineTurn === turn.id ? 'status' : undefined}>
                {offlineTurn === turn.id ? offlineChatNotice : turn.sharedView ? 'Reply interrupted.' : 'Reply interrupted'}
                {turn.sharedView && ' Send a new message for a fresh view.'} {!turn.sharedView && turn.id === lastUserTurn &&
                <button className="quiet-button" disabled={pending || !connection?.connected} onClick={() => { void send({ kind: 'retry', id: turn.id }); }}>Retry</button>}</p>}
          </div>)}
          {sending?.kind === 'choose' && <p className="chat-lynn" role="status">Checking that choice…</p>}
          {sending?.kind === 'send' && <div className="chat-turn">
            <p className="chat-user">{sending.attachment && <span className="chat-image-label">{attachmentLabels[sending.attachment.kind]}</span>}{sending.prompt}</p>
            <p className="chat-lynn">{reply || 'Lynn is replying…'}</p>
          </div>}
        </div>
        {agentRun && (taskMode || taskActive(agentRun)) && <AgentTaskCard run={agentRun} onResume={() => void runTask(true)} onError={setStatus} onReview={setAgentRun} />}
        <form className="chat-composer" onSubmit={event => {
          event.preventDefault();
          if (taskMode && !attachment && !includeSharedView && connection?.connected && !pending && !taskActive(agentRun)) {
            if (promptBytes <= 4000) void runTask(Boolean(taskResumable(agentRun) && ['waiting_for_input', 'paused'].includes(agentRun!.status)));
            return;
          }
          if (connection?.connected && !pending && !readingAttachment && (promptBytes > 0 || attachment) && promptBytes <= 4000) {
            void send({ kind: 'send', prompt: prompt.trim() || (attachment && attachmentPrompt(attachment.value)) || '', attachment: attachment?.value, includeSharedView: includeSharedView && Boolean(sharing.title) });
          }
        }}>
          <div className="composer-field">
            <input ref={filePicker} type="file" hidden accept={fileTypes} onChange={event => {
              void attach(event.target.files?.[0]);
              event.target.value = '';
            }} />
            {attachment && <div className="compose-attachment">
              {attachment.value.kind === 'image' ? <img src={attachment.value.data} alt="" />
                : attachment.value.kind === 'video' ? <img src={attachment.value.frames[0]} alt="" /> : <ChatIcon name="file" />}
              <span title={attachment.name}>{attachment.name}{attachment.value.kind === 'video' ? ' · frames only' : ''}</span>
              <button type="button" className="compose-icon" aria-label="Remove file" title="Remove file"
                disabled={pending} onClick={() => setAttachment(null)}><ChatIcon name="close" /></button>
            </div>}
            <textarea ref={composer} className="chat-input" aria-label="Message Lynn" placeholder={taskMode ? "Give Lynn a task" : "Message Lynn"} rows={2} value={prompt}
              onKeyDown={event => {
                if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
                  event.preventDefault();
                  event.currentTarget.form?.requestSubmit();
                }
              }}
              disabled={pending || taskActive(agentRun) || !connection?.connected} onChange={event => setPrompt(event.target.value)} />
            <div className="chat-compose">
              <button type="button" className="agent-mode" aria-pressed={taskMode}
                disabled={pending || taskActive(agentRun) || Boolean(attachment) || includeSharedView || !connection?.connected}
                onClick={() => setTaskMode(!taskMode)} title="Work through a multi-step task">Task</button>
              <button type="button" className="compose-icon" aria-label="Attach file" title="Attach file"
                disabled={pending || taskMode || readingAttachment || !connection?.connected}
                onClick={() => filePicker.current?.click()}><ChatIcon name="attach" /></button>
              {connection?.screenSharing !== false && connection?.connected && <button type="button" className="compose-icon"
                aria-label={sharing.title ? 'Include shared view' : 'Choose what to share'} title={sharing.title ? 'Include shared view' : 'Choose what to share'}
                aria-pressed={sharing.title ? includeSharedView : undefined} disabled={pending || taskMode || Boolean(attachment)}
                onClick={() => { if (sharing.title) setIncludeSharedView(!includeSharedView); else setSharingPicker('start'); }}><ChatIcon name="screen" /></button>}
              {includeSharedView && <span className="view-included">Shared view</span>}
              {readingAttachment && <span className="view-included" role="status">Reading file…</span>}
              <button className="compose-send" aria-label="Send" title="Send" disabled={pending || taskActive(agentRun) || readingAttachment || !connection?.connected
                || (!attachment && promptBytes === 0) || promptBytes > 4000}><ChatIcon name="send" /></button>
            </div>
          </div>
        </form>
        {promptBytes > 4000 && <p className="panel-status" role="status">This message exceeds 4,000 bytes.</p>}
    </section>}
    {status && <p className="panel-status" role="status">{status}</p>}
  </main>;

  if (surface === 'setup') return <main className="setup">
    <header className="setup-header">
      <div>
        <p className="setup-brand">Entertainment Harness Research Project</p>
        <h1>Lynn</h1>
        <p className="setup-lede">A companion for whatever you’re watching next.</p>
      </div>
      <div className="setup-avatar" aria-hidden="true"><BundledAvatar motion={idlePose} /></div>
    </header>
    <div className="setup-content" aria-busy={pending}>
      {connectionPanel}
      <div className="setup-plan">
        <p>Choose ChatGPT or Gemini to enable AI chat.</p>
        <details>
          <summary>AI usage and media</summary>
          <p>ChatGPT uses your plan’s allowance. Gemini uses your API quota and can charge for paid usage. Lynn reads video clips as still frames. Playback and tab controls depend on your desktop and browser.</p>
        </details>
      </div>
      {!connection?.connected && <p className="setup-preview-note">Desktop preview is available without signing in. Lynn can roam and react to taps.</p>}
      <p className="setup-privacy">Your conversation lives on this device. Your active AI provider processes the recent context, messages, and attachments you send.</p>
      {status && <p className="setup-status" role="status">{status}</p>}
    </div>
  </main>;

  return <main className="workbench mx-auto grid min-h-screen max-w-2xl content-start px-6 py-6">
    <h1 className="mb-3 text-5xl font-semibold tracking-tight">Lynn</h1>
    <>
      <p className="text-sm">Browser preview. Use the Windows app to try perching on another window.</p>
      <section className="stage mt-5" aria-label="Avatar preview">
        <div className="preview-model"><BundledAvatar motion={pose} gesture={previewGesture} /></div>
        <div className="flex flex-wrap justify-center gap-2">{(['idle', 'walk', 'climb', 'rope', 'hang', 'perch', 'held', 'toss', 'land'] as const).map(state =>
          <button key={state} aria-pressed={pose.pose === state} onClick={() => setPose({ ...pose, pose: state })}>{state}</button>)}
          <button onClick={() => setPreviewGesture({ kind: 'tap', at: performance.now() })}>Tap</button>
        </div>
      </section>
    </>
    <p className="mt-3 text-sm" role="status">{status}</p>
  </main>;
}

const label = native ? getCurrentWindow().label : 'preview';
createRoot(document.getElementById('root')!).render(label === 'companion' ? <Overlay />
  : label === 'reply' ? <ReplyBubble />
    : label === 'update' ? <UpdatePanel />
    : label === 'report' ? <ReportPanel />
    : <Controls surface={label === 'chat' ? 'chat' : label === 'preview' ? 'preview' : 'setup'} />);
