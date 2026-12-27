import { invoke } from '@tauri-apps/api/core';

export type AgentRun = {
  id: string;
  turn: number;
  objective: string;
  status: 'running' | 'waiting_for_approval' | 'waiting_for_input' | 'paused'
    | 'succeeded' | 'partial' | 'failed' | 'cancelled' | 'interrupted';
  plan: { id: number; description: string; expected_result?: string; dependencies?: number[]; state?: string; evidence: number | null }[];
  records: { id: number; label: string; dispatched: boolean; observation: { effect: string; summary: string } | null }[];
  model_calls: number;
  tool_calls: number;
  message: string;
  approval: { id: string; label: string; detail?: string; repeat_scope?: string } | null;
  grants?: string[];
  chibis?: Chibi[];
  chibi_revision?: number;
};

type Chibi = {
  id: string;
  objective: string;
  status: AgentRun['status'];
  progress: string;
  result: string;
  last_follow_up?: string | null;
};

export type ChibiUpdate = {
  task: string;
  chibis: Chibi[];
  chibi_revision: number;
};

export function mergeChibiUpdate(run: AgentRun | null, update: ChibiUpdate) {
  if (run?.id !== update.task || (run.chibi_revision ?? 0) >= update.chibi_revision) return run;
  return { ...run, chibis: update.chibis, chibi_revision: update.chibi_revision };
}

export function mergeTaskProgress(current: AgentRun | null, incoming: AgentRun | null) {
  if (!current || !incoming || current.id !== incoming.id
      || (current.chibi_revision ?? 0) <= (incoming.chibi_revision ?? 0)) return incoming;
  return { ...incoming, chibis: current.chibis, chibi_revision: current.chibi_revision };
}

export function taskActive(run: AgentRun | null) {
  return run?.status === 'running' || run?.status === 'waiting_for_approval';
}

export function taskResumable(run: AgentRun | null) {
  return run?.status === 'paused' || run?.status === 'interrupted'
    || run?.status === 'waiting_for_input' || run?.status === 'partial';
}

const labels: Record<AgentRun['status'], string> = {
  running: 'Working', waiting_for_approval: 'Waiting for approval', waiting_for_input: 'Needs your input',
  paused: 'Paused', succeeded: 'Completed', partial: 'Partially completed', failed: 'Failed',
  cancelled: 'Stopped', interrupted: 'Interrupted',
};

export function AgentTaskCard({ run, onResume, onError, onReview }: {
  run: AgentRun; onResume: () => void; onError: (error: string) => void; onReview: (run: AgentRun) => void;
}) {
  const active = taskActive(run);
  const uncertain = !active && run.records.find(record => record.dispatched && !record.observation);
  const command = (name: string, params: Record<string, unknown>) =>
    void invoke(name, params).catch(error => onError(String(error)));
  const decision = (accept: boolean, repeat = false) => {
    if (run.approval) command('agent_decide', { task: run.id, approval: run.approval.id, accept, repeat });
  };
  return <section className="agent-card" aria-label="Lynn task">
    <div className="agent-heading">
      <span className="agent-state" role="status">{labels[run.status]}</span>
      {active && <div className="agent-controls">
        <button type="button" className="quiet-button" onClick={() => command('agent_stop', { task: run.id, pause: true })}>Pause</button>
        <button type="button" className="quiet-button" onClick={() => command('agent_stop', { task: run.id, pause: false })}>Stop</button>
      </div>}
    </div>
    <p className="agent-objective">{run.objective}</p>
    {run.plan.length > 0 && <ol className="agent-plan" aria-label="Task plan">
      {run.plan.map(step => <li key={step.id} className={step.evidence !== null ? 'agent-step-done' : ''}>
        <span aria-hidden="true">{step.evidence !== null ? '✓' : step.state === 'running' ? '…' : step.state === 'blocked' ? '!' : '○'}</span>
        <span title={step.expected_result}>{step.description}</span>
      </li>)}
    </ol>}
    {!!run.chibis?.length && <section className="agent-chibis" aria-label="Chibi Lynn assignments">
      <h3>Chibi Lynn</h3>
      <ul>{run.chibis.map((child, index) => <li key={child.id}>
        <div className="agent-chibi-heading">
          <strong>Chibi {index + 1}</strong>
          <span role="status">{child.status === 'waiting_for_input' ? 'Needs guidance' : labels[child.status]}</span>
          {active && child.status === 'running' && <button type="button" className="quiet-button"
            aria-label={`Stop Chibi ${index + 1}`}
            onClick={() => command('agent_stop_chibi', { task: run.id, child: child.id })}>Stop</button>}
        </div>
        <p>{child.last_follow_up || child.objective}</p>
        {!!(child.result || child.progress) && <small>{child.result || child.progress}</small>}
      </li>)}</ul>
    </section>}
    {run.approval && active && <div className="agent-approval">
      <p>{run.approval.label}</p>
      {run.approval.detail && <pre className="agent-approval-detail" tabIndex={0}>{run.approval.detail}</pre>}
      <div>
        <button type="button" className="primary" onClick={() => decision(true)}>Approve</button>
        {run.approval.repeat_scope && <button type="button" className="quiet-button" title={run.approval.repeat_scope}
          onClick={() => decision(true, true)}>Allow reads for 5 min</button>}
        <button type="button" className="quiet-button" onClick={() => decision(false)}>Deny</button>
      </div>
    </div>}
    {active && !!run.grants?.length && <div className="agent-approval">
      {run.grants.map(grant => <p key={grant}>{grant}</p>)}
      <button type="button" className="quiet-button" onClick={() => command('agent_stop', {task:run.id,pause:true})}>Revoke and pause</button>
    </div>}
    {run.records.length > 0 && <details className="agent-activity">
      <summary>Activity ({run.records.length})</summary>
      <ul>{run.records.slice(-6).map(record => <li key={record.id}>
        <span>{record.label}</span>
        <small>{record.observation?.summary ?? 'In progress · outcome pending'}</small>
        {record.observation && record.observation.effect !== 'verified' && <small className="agent-unverified">{record.observation.effect}</small>}
      </li>)}</ul>
    </details>}
    {run.message && <p className="agent-message">{run.message}</p>}
    {uncertain && <div className="agent-approval">
      <p>Check whether this action took effect before resuming: {uncertain.label}</p>
      {([['verified', 'Effect happened'], ['not_delivered', 'Did not happen'], ['unknown', 'Unsure']] as const).map(([outcome, label]) =>
        <button key={outcome} type="button" className="quiet-button" onClick={() => {
          void invoke<AgentRun>('agent_reconcile', { task: run.id, record: uncertain.id, outcome }).then(onReview).catch(error => onError(String(error)));
        }}>{label}</button>)}
    </div>}
    {taskResumable(run) && !uncertain && <button type="button" className="chat-action" onClick={onResume}>Resume task</button>}
  </section>;
}
