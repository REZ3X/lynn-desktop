//! Coordinates one user-directed task and its target-specific approvals.
use crate::agent_runtime::{Approval, Run, Status};
use crate::chibi::Children;
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Condvar, Mutex,
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Controller {
    active: Mutex<Option<Active>>,
    changed: Condvar,
    chatting: AtomicBool,
}

struct Active {
    account: String,
    run: Run,
    decision: Option<(bool, bool)>,
    grants: HashMap<String, (String, Instant)>,
    stopped: bool,
    paused: bool,
    cancelled: Arc<AtomicBool>,
    children: Arc<Children>,
}

pub struct ChatLease<'a>(&'a AtomicBool);

impl Drop for ChatLease<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub struct Lease<'a> {
    controller: &'a Controller,
    id: String,
}

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        if let Ok(mut active) = self.controller.active.lock() {
            if active.as_ref().is_some_and(|run| run.run.id == self.id) {
                if let Some(entry) = active.take() {
                    entry.children.close();
                }
            }
        }
        self.controller.changed.notify_all();
    }
}

impl Controller {
    pub fn begin(&self, account: &str, run: &Run) -> Result<Lease<'_>, String> {
        let mut active = self
            .active
            .lock()
            .map_err(|_| "Lynn’s task controller is unavailable.")?;
        if active.is_some() || self.chatting.load(Ordering::Acquire) {
            return Err(
                "Lynn is already working on a task. Stop it or wait for it to finish.".into(),
            );
        }
        *active = Some(Active {
            account: account.into(),
            run: run.clone(),
            decision: None,
            grants: HashMap::new(),
            stopped: false,
            paused: false,
            cancelled: Arc::new(AtomicBool::new(false)),
            children: Arc::new(Children::new(run)),
        });
        Ok(Lease {
            controller: self,
            id: run.id.clone(),
        })
    }

    pub fn begin_chat(&self) -> Result<ChatLease<'_>, String> {
        let active = self
            .active
            .lock()
            .map_err(|_| "Lynn’s task controller is unavailable.")?;
        if active.is_some() || self.chatting.swap(true, Ordering::AcqRel) {
            return Err("Lynn is already working on a reply or task.".into());
        }
        Ok(ChatLease(&self.chatting))
    }

    pub fn running(&self) -> bool {
        self.active.lock().is_ok_and(|active| active.is_some())
    }

    pub fn allowed(&self, id: &str) -> bool {
        self.active.lock().is_ok_and(|active| {
            active
                .as_ref()
                .is_some_and(|a| a.run.id == id && !a.stopped && !a.paused)
        })
    }

    pub fn cancellation(&self, id: &str) -> Arc<AtomicBool> {
        self.active
            .lock()
            .ok()
            .and_then(|active| {
                active
                    .as_ref()
                    .filter(|a| a.run.id == id)
                    .map(|a| a.cancelled.clone())
            })
            .unwrap_or_else(|| Arc::new(AtomicBool::new(true)))
    }

    pub fn paused(&self, id: &str) -> bool {
        self.active.lock().is_ok_and(|active| {
            active
                .as_ref()
                .is_some_and(|a| a.run.id == id && a.paused && !a.stopped)
        })
    }

    pub fn publish(&self, run: &Run) -> Result<(), String> {
        let mut active = self
            .active
            .lock()
            .map_err(|_| "Lynn’s task controller is unavailable.")?;
        let entry = active
            .as_mut()
            .filter(|a| a.run.id == run.id)
            .ok_or("This task is no longer running.")?;
        if entry.run.approval.as_ref().map(|a| &a.id) != run.approval.as_ref().map(|a| &a.id) {
            entry.decision = None;
        }
        entry.run = run.clone();
        self.changed.notify_all();
        Ok(())
    }

    pub fn snapshot(&self, account: &str) -> Option<Run> {
        let active = self.active.lock().ok()?;
        active.as_ref().filter(|a| a.account == account).map(|a| {
            let mut run = a.run.clone();
            a.children.snapshot(&mut run);
            run.grants = a
                .grants
                .values()
                .filter(|(_, expires)| *expires > Instant::now())
                .map(|(label, _)| label.clone())
                .collect();
            run
        })
    }

    pub fn children(&self, account: &str, task: &str) -> Result<Arc<Children>, String> {
        self.active
            .lock()
            .map_err(|_| "Lynn’s task controller is unavailable.")?
            .as_ref()
            .filter(|entry| {
                entry.account == account && entry.run.id == task && !entry.stopped && !entry.paused
            })
            .map(|entry| entry.children.clone())
            .ok_or_else(|| "This task is no longer running.".into())
    }

    pub fn decide(
        &self,
        account: &str,
        task: &str,
        approval: &str,
        accept: bool,
    ) -> Result<(), String> {
        self.decide_scoped(account, task, approval, accept, false)
    }

    pub fn decide_scoped(
        &self,
        account: &str,
        task: &str,
        approval: &str,
        accept: bool,
        repeat: bool,
    ) -> Result<(), String> {
        let mut active = self
            .active
            .lock()
            .map_err(|_| "Lynn’s task controller is unavailable.")?;
        let entry = active
            .as_mut()
            .filter(|a| {
                a.account == account
                    && a.run.id == task
                    && !a.stopped
                    && !a.paused
                    && a.decision.is_none()
                    && a.run.approval.as_ref().is_some_and(|p| p.id == approval)
            })
            .ok_or("This approval is no longer valid.")?;
        if repeat
            && (!accept
                || entry
                    .run
                    .approval
                    .as_ref()
                    .and_then(|approval| approval.repeat_scope.as_ref())
                    .is_none())
        {
            return Err("This action cannot receive a repeated-read grant.".into());
        }
        entry.decision = Some((accept, repeat));
        self.changed.notify_all();
        Ok(())
    }

    pub fn stop(&self, account: &str, task: &str, pause: bool) -> Result<(), String> {
        let mut active = self
            .active
            .lock()
            .map_err(|_| "Lynn’s task controller is unavailable.")?;
        let entry = active
            .as_mut()
            .filter(|a| a.account == account && a.run.id == task)
            .ok_or("This task is no longer running.")?;
        entry.cancelled.store(true, Ordering::Release);
        entry.children.close();
        entry.grants.clear();
        if pause && !entry.stopped {
            entry.paused = true;
        } else {
            entry.stopped = true;
            entry.paused = false;
        }
        self.changed.notify_all();
        Ok(())
    }

    pub fn stop_current(&self) {
        if let Ok(mut active) = self.active.lock() {
            if let Some(entry) = active.as_mut() {
                entry.stopped = true;
                entry.paused = false;
                entry.cancelled.store(true, Ordering::Release);
                entry.children.close();
                entry.grants.clear();
            }
        }
        self.changed.notify_all();
    }

    pub fn approve(
        &self,
        run: &mut Run,
        label: String,
        allowed: &impl Fn() -> bool,
        save: &mut dyn FnMut(&Run) -> Result<(), String>,
    ) -> Result<bool, String> {
        self.approve_scoped(run, label, None, allowed, save)
    }

    pub fn approve_scoped(
        &self,
        run: &mut Run,
        label: String,
        scope: Option<(String, String)>,
        allowed: &impl Fn() -> bool,
        save: &mut dyn FnMut(&Run) -> Result<(), String>,
    ) -> Result<bool, String> {
        self.approve_with(run, label, None, scope, allowed, save)
    }

    pub(crate) fn approve_detail(
        &self,
        run: &mut Run,
        label: String,
        detail: String,
        allowed: &impl Fn() -> bool,
        save: &mut dyn FnMut(&Run) -> Result<(), String>,
    ) -> Result<bool, String> {
        self.approve_with(run, label, Some(detail), None, allowed, save)
    }

    fn approve_with(
        &self,
        run: &mut Run,
        label: String,
        detail: Option<String>,
        scope: Option<(String, String)>,
        allowed: &impl Fn() -> bool,
        save: &mut dyn FnMut(&Run) -> Result<(), String>,
    ) -> Result<bool, String> {
        if !allowed() {
            return Ok(false);
        }
        {
            let mut active = self
                .active
                .lock()
                .map_err(|_| "Lynn’s task controller is unavailable.")?;
            let entry = active
                .as_mut()
                .filter(|entry| entry.run.id == run.id && !entry.stopped && !entry.paused)
                .ok_or("This task is no longer running.")?;
            entry
                .grants
                .retain(|_, (_, expires)| *expires > Instant::now());
            run.grants = entry
                .grants
                .values()
                .map(|(label, _)| label.clone())
                .collect();
            if scope
                .as_ref()
                .is_some_and(|(key, _)| entry.grants.contains_key(key))
            {
                drop(active);
                return Ok(allowed());
            }
        }
        let approval = Approval {
            id: uuid::Uuid::new_v4().to_string(),
            label,
            detail,
            repeat_scope: scope.as_ref().map(|(_, label)| label.clone()),
        };
        run.status = Status::WaitingForApproval;
        run.approval = Some(approval.clone());
        save(run)?;
        let start = Instant::now();
        let answer = loop {
            if !allowed() || start.elapsed() >= Duration::from_secs(120) {
                break (false, false);
            }
            let mut active = self
                .active
                .lock()
                .map_err(|_| "Lynn’s task controller is unavailable.")?;
            let Some(entry) = active.as_mut().filter(|a| {
                a.run.id == run.id && a.run.approval.as_ref().is_some_and(|p| p.id == approval.id)
            }) else {
                break (false, false);
            };
            if entry.stopped || entry.paused {
                break (false, false);
            }
            if let Some(answer) = entry.decision.take() {
                break answer;
            }
            let _guard = self
                .changed
                .wait_timeout(active, Duration::from_millis(250))
                .map_err(|_| "Lynn’s task controller is unavailable.")?;
        };
        run.approval_wait_ms = run
            .approval_wait_ms
            .saturating_add(start.elapsed().as_millis().min(u64::MAX as u128) as u64);
        let (answer, repeat) = answer;
        if answer && repeat && allowed() {
            if let Some((key, label)) = scope {
                let mut active = self
                    .active
                    .lock()
                    .map_err(|_| "Lynn’s task controller is unavailable.")?;
                if let Some(entry) = active
                    .as_mut()
                    .filter(|entry| entry.run.id == run.id && !entry.stopped && !entry.paused)
                {
                    entry
                        .grants
                        .insert(key, (label, Instant::now() + Duration::from_secs(300)));
                    run.grants = entry
                        .grants
                        .values()
                        .map(|(label, _)| label.clone())
                        .collect();
                }
            }
        }
        run.approval = None;
        run.status = Status::Running;
        save(run)?;
        Ok(answer && allowed())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_interrupts_pending_approval_and_revokes_the_token() {
        let controller = Controller::default();
        let mut run = Run::new(1, "Test".into());
        let id = run.id.clone();
        let _lease = controller.begin("owner", &run).unwrap();
        let cancellation = controller.cancellation(&id);
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| {
                controller
                    .approve(
                        &mut run,
                        "Click".into(),
                        &|| controller.allowed(&id),
                        &mut |run| controller.publish(run),
                    )
                    .unwrap()
            });
            let start = Instant::now();
            loop {
                if controller
                    .snapshot("owner")
                    .is_some_and(|run| run.approval.is_some())
                {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(2));
                std::thread::sleep(Duration::from_millis(10));
            }
            controller.stop("owner", &id, false).unwrap();
            assert!(!worker.join().unwrap());
            assert!(cancellation.load(Ordering::Acquire));
        });
        assert!(run.approval.is_none());
    }

    #[test]
    fn repeated_read_grants_are_scoped_expiring_and_revocable() {
        let controller = Controller::default();
        let mut run = Run::new(1, "Read the approved target".into());
        let id = run.id.clone();
        let _lease = controller.begin("owner", &run).unwrap();
        let allowed = || controller.allowed(&id);
        let scope = || Some(("window-one:read".into(), "Read window one".into()));
        let mut offered = 0;
        let mut save = |state: &Run| {
            controller.publish(state)?;
            if let Some(approval) = &state.approval {
                offered += 1;
                controller.decide_scoped("owner", &state.id, &approval.id, true, true)?;
            }
            Ok(())
        };
        assert!(controller
            .approve_scoped(&mut run, "Read target".into(), scope(), &allowed, &mut save)
            .unwrap());
        assert_eq!(run.grants, vec!["Read window one"]);
        assert!(controller
            .approve_scoped(&mut run, "Read again".into(), scope(), &allowed, &mut save)
            .unwrap());
        assert!(controller
            .approve_scoped(
                &mut run,
                "Read different target".into(),
                Some(("window-two:read".into(), "Read window two".into())),
                &allowed,
                &mut save
            )
            .unwrap());
        controller
            .active
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .grants
            .get_mut("window-one:read")
            .unwrap()
            .1 = Instant::now();
        assert!(controller
            .approve_scoped(
                &mut run,
                "Read expired target".into(),
                scope(),
                &allowed,
                &mut save
            )
            .unwrap());
        drop(save);
        assert_eq!(offered, 3);
        controller.stop("owner", &id, true).unwrap();
        assert!(controller.snapshot("owner").unwrap().grants.is_empty());
        assert!(!controller
            .approve_scoped(
                &mut run,
                "Read revoked target".into(),
                scope(),
                &allowed,
                &mut |_| Ok(())
            )
            .unwrap());
    }

    #[test]
    fn approval_is_bound_to_account_and_task_and_can_be_consumed_once() {
        let controller = Controller::default();
        let mut run = Run::new(1, "Test".into());
        let _lease = controller.begin("local-account", &run).unwrap();
        run.approval = Some(Approval {
            id: "one".into(),
            label: "Click".into(),
            detail: None,
            repeat_scope: None,
        });
        controller.publish(&run).unwrap();
        assert!(controller.decide("other", &run.id, "one", true).is_err());
        assert!(controller
            .decide("local-account", &run.id, "old", true)
            .is_err());
        controller
            .decide("local-account", &run.id, "one", true)
            .unwrap();
        assert!(controller
            .decide("local-account", &run.id, "one", true)
            .is_err());
        controller.stop_current();
        assert!(!controller.allowed(&run.id));
    }
}
