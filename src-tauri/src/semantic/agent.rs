use super::{
    agent_evidence::{self, Evidence},
    agent_model::{self, Answer, ModelScope},
    agent_types::*, service::ProviderConfig, source::worktree::Worktree,
};
use crate::gateway::{desktop::DesktopState, http::ReadService, store::Store};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{watch, Semaphore};

#[derive(Clone)]
struct Binding {
    tree: Worktree,
    revision: String,
}
#[derive(Clone)]
struct Chat {
    turn: Turn,
    revision: Option<String>,
    workspace: Option<String>,
    hashes: BTreeMap<String, String>,
}
struct Slot {
    ctx: AgentContext,
    fingerprint: Option<String>,
    stop: watch::Sender<bool>,
    deadline: Instant,
    published: Option<Analysis>,
}
#[derive(Default)]
struct State {
    config: Option<ProviderConfig>,
    epoch: u64,
    bindings: HashMap<TaskKey, Binding>,
    turns: HashMap<TaskKey, Vec<Chat>>,
    slots: HashMap<String, Slot>,
    early: VecDeque<(Instant, String, AgentContext)>,
}
pub struct AgentService {
    state: Mutex<State>,
    workers: Arc<Semaphore>,
}
impl Default for AgentService {
    fn default() -> Self {
        Self { state: Mutex::default(), workers: Arc::new(Semaphore::new(4)) }
    }
}
fn reader(db: &DesktopState, task: &TaskKey) -> AgentResult<ReadService> {
    let (reader, id) = db.snapshot().map_err(|_| "gateway_unavailable")?;
    if id != task.store_id { return Err("gateway_unavailable"); }
    Ok(reader)
}
fn check_id(id: &str) -> AgentResult<()> {
    if id.is_empty() || id.len() > 128 || id.chars().any(char::is_control) {
        Err("invalid_context")
    } else { Ok(()) }
}
fn stamp() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis()
        as u64
}
struct Guard {
    agent: Arc<AgentService>,
    id: String,
    ctx: AgentContext,
    reservation: watch::Sender<bool>,
    token: watch::Receiver<bool>,
    authorization: AgentResult<(ProviderConfig, Binding)>,
    deadline: Instant,
}
impl Drop for Guard {
    fn drop(&mut self) {
        let mut s = self.agent.lock();
        if s.slots.get(&self.id).is_none_or(|slot|
                    !slot.stop.same_channel(&self.reservation)) {
            return;
        }
        if let Some(slot) = s.slots.remove(&self.id) {
            slot.stop.send_replace(true);
        }
        if let Some(chat) =
                chat_mut(&mut s, &self.ctx,
                        &self.id).filter(|c| c.turn.status == TurnStatus::Running) {
            chat.turn.status = TurnStatus::Cancelled;
            chat.turn.error = Some("cancelled".into());
        }
    }
}
fn chat_mut<'a>(s: &'a mut State, ctx: &AgentContext, id: &str)
    -> Option<&'a mut Chat> {
    s.turns.get_mut(&ctx.task())?.iter_mut().find(|c|
            c.turn.request_id == id && c.turn.context == *ctx)
}

impl AgentService {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn configure(&self, config: Option<ProviderConfig>) {
        let mut s = self.lock();
        for slot in s.slots.values().filter(|slot| slot.published.is_none()) {
            slot.stop.send_replace(true);
        }
        s.epoch += 1;
        s.config = config;
        for (_, binding) in s.bindings.drain() { binding.tree.revoke(); }
    }
    pub(crate) fn forget_sessions(&self, store_id: &str, sessions: &[String]) {
        let mut state = self.lock();
        for session in sessions {
            let task = TaskKey { store_id: store_id.to_owned(), session_id: session.clone() };
            if let Some(binding) = state.bindings.remove(&task) { binding.tree.revoke(); }
            state.turns.remove(&task);
            for slot in state.slots.values().filter(|slot| slot.ctx.task() == task) {
                slot.stop.send_replace(true);
            }
        }
    }

    pub fn cancel_all(&self) {
        for slot in
            self.lock().slots.values().filter(|slot| slot.published.is_none())
            {
            slot.stop.send_replace(true);
        }
    }
    pub fn cancel(&self, ctx: AgentContext, id: String) -> AgentResult<()> {
        check_id(&id)?;
        let mut s = self.lock();
        if let Some(slot) = s.slots.get(&id) {
            if slot.ctx != ctx { return Err("invalid_context"); }
            if slot.published.is_none() { slot.stop.send_replace(true); }
        } else {
            s.early.retain(|(t, i, previous)| {
                t.elapsed() < Duration::from_secs(60) && (i != &id || previous != &ctx)
            });
            if s.early.len() >= 256 { s.early.pop_front(); }
            s.early.push_back((Instant::now(), id, ctx));
        }
        Ok(())
    }
    fn reserve(self: &Arc<Self>, ctx: &AgentContext, id: &str,
        fingerprint: Option<&str>, message: Option<&str>)
        -> AgentResult<Guard> {
        check_id(id)?;
        if ctx.prefix_seq == 0 { return Err("invalid_context"); }
        let mut s = self.lock();
        let task = ctx.task();
        s.early.retain(|(t, _, _)| t.elapsed() < Duration::from_secs(60));
        if let Some(i) =
                s.early.iter().position(|(_, i, c)| i == id && c == ctx) {
            s.early.remove(i);
            return Err("cancelled");
        }
        if s.slots.len() >= 16 || s.slots.contains_key(id) ||
                s.slots.values().any(|v|
                        v.ctx.task() == task &&
                                v.fingerprint.as_deref() == fingerprint &&
                            (fingerprint.is_none() || v.ctx.node_id == ctx.node_id)) {
            return Err("busy");
        }
        let authorization =
            s.config.clone().ok_or("not_configured").and_then(|config|
                    s.bindings.get(&task).cloned().map(|b|
                                (config, b)).ok_or("workspace_required"));
        if let Some(message) = message {
            if message.trim().is_empty() || message.chars().count() > 2000 {
                return Err("invalid_context");
            }
            let binding = s.bindings.get(&task).cloned();
            let chats = s.turns.entry(task).or_default();
            if chats.iter().any(|c| c.turn.request_id == id) {
                return Err("invalid_context");
            }
            chats.push(Chat {
                    turn: Turn {
                        request_id: id.into(),
                        context: ctx.clone(),
                        user: message.into(),
                        status: TurnStatus::Running,
                        answer: None,
                        references: vec![],
                        error: None,
                    },
                    revision: binding.as_ref().map(|b| b.revision.clone()),
                    workspace: binding.map(|b| b.tree.identity),
                    hashes: BTreeMap::new(),
                });
        }
        let (stop, token) = watch::channel(false);
        let timeout = authorization.as_ref().map_or(Duration::from_secs(60),
            |(config, _)| config.implementation.tool_timeout());
        let deadline = Instant::now() + timeout;
        s.slots.insert(id.into(),
            Slot {
                ctx: ctx.clone(),
                fingerprint: fingerprint.map(str::to_owned),
                stop: stop.clone(),
                deadline,
                published: None,
            });
        Ok(Guard {
                agent: self.clone(),
                ctx: ctx.clone(),
                id: id.into(),
                reservation: stop,
                token,
                authorization,
                deadline,
            })
    }
    async fn binding(&self, task: &TaskKey) -> Option<Binding> {
        let b = self.lock().bindings.get(task).cloned()?;
        let valid = self.valid(&b).await;
        let mut s = self.lock();
        if s.bindings.get(task).is_none_or(|current| current.revision != b.revision) {
            return None;
        }
        if valid {
            return Some(b);
        }
        b.tree.revoke();
        s.bindings.remove(task);
        for slot in s.slots.values().filter(|slot| slot.published.is_none() && slot.ctx.task() == *task) {
            slot.stop.send_replace(true);
        }
        None
    }
    async fn valid(&self, b: &Binding) -> bool {
        let tree = b.tree.clone();
        let Ok(permit) =
            self.workers.clone().acquire_owned().await else { return false };
        tokio::task::spawn_blocking(move ||
                        { let _p = permit; tree.valid() }).await.unwrap_or(false)
    }
    fn view(candidate: Option<Candidate>, binding: Option<&Binding>)
        -> WorkspaceView {
        WorkspaceView {
            candidate,
            confirmed: binding.map(|b|
                    Confirmed {
                        root: b.tree.root.clone(),
                        revision: b.revision.clone(),
                    }),
        }
    }
    pub async fn workspace(&self, db: &DesktopState, task: TaskKey)
        -> AgentResult<WorkspaceView> {
        let r = reader(db, &task)?;
        let key = task.clone();
        let candidate =
            r.insight(move |s|
                            s.insight_tx(&key, false,
                                |tx, last|
                                    Store::insight_candidate(&tx, &key.session_id,
                                        last))).await?;
        let binding = self.binding(&task).await;
        Ok(Self::view(candidate, binding.as_ref()))
    }
    pub async fn confirm(self: &Arc<Self>, db: &Arc<DesktopState>, task: TaskKey,
        root: String, seq: Option<u64>) -> AgentResult<WorkspaceView> {
        let r = reader(db, &task)?;
        let epoch =
            {
                let s = self.lock();
                s.config.as_ref().ok_or("not_configured")?;
                s.epoch
            };
        let agent = self.clone();
        let db = db.clone();
        r.insight(move |s|
                    {
                        let tree = Worktree::confirm(&root)?;
                        s.insight_tx(&task, true,
                            |tx, last|
                                {
                                    let candidate =
                                        Store::insight_candidate(&tx, &task.session_id, last)?;
                                    if seq.is_some() &&
                                            candidate.as_ref().is_none_or(|c|
                                                    Some(c.seq) != seq || c.root != root) {
                                        return Err("invalid_workspace");
                                    }
                                    db.with_current_store(&task.store_id, || {
                                        let mut st = agent.lock();
                                        if st.epoch != epoch || st.config.is_none() {
                                            return Err("not_configured");
                                        }
                                        let binding = Binding { tree, revision: opaque_id()? };
                                        for slot in st.slots.values().filter(|slot| slot.published.is_none() && slot.ctx.task() == task) {
                                            slot.stop.send_replace(true);
                                        }
                                        let view = Self::view(candidate, Some(&binding));
                                        if let Some(old) = st.bindings.insert(task.clone(), binding) {
                                            old.tree.revoke();
                                        }
                                        Ok(view)
                                    })
                                })
                    }).await
    }
    pub async fn inspect(&self, db: &DesktopState, ctx: AgentContext)
        -> AgentResult<Inspection> {
        let task = ctx.task();
        let r = reader(db, &task)?;
        let binding = self.binding(&task).await;
        let key = task.clone();
        let tree = binding.as_ref().map(|b| b.tree.clone());
        let (_stop, token) = watch::channel(false);
        let deadline = Instant::now() + Duration::from_secs(60);
        let read =
            r.insight(move |s|
                    {
                        let (events, rows, candidate) =
                            s.insight_tx(&key, false,
                                    |tx, last|
                                        Ok((Store::insight_events(&tx, &ctx, ctx.prefix_seq, last)?,
                                                Store::analyses(&tx, &ctx)?,
                                                Store::insight_candidate(&tx, &ctx.session_id, last)?)))?;
                        agent_evidence::check_budget(&token, deadline)?;
                        let mut ev =
                            agent_evidence::project(&ctx.node_id, &events, true,
                                    agent_evidence::location_check(tree.as_ref(), &token,
                                        deadline))?;
                        if tree.as_ref().is_some_and(|t| !t.valid()) {
                            ev =
                                agent_evidence::project(&ctx.node_id, &events, true,
                                        |_| Ok(true))?;
                        }
                        agent_evidence::check_budget(&token, deadline)?;
                        Ok((ev, rows, candidate))
                    });
        let (ev, rows, candidate) =
            tokio::time::timeout_at(deadline.into(),
                                read).await.map_err(|_| "timeout")??;
        let cached = binding.as_ref().is_some_and(|b| rows.iter().any(|row|
            row.workspace == b.tree.identity && row.analysis.fingerprint == ev.fingerprint));
        let analyses =
            rows.into_iter().map(|row|
                        {
                            let mut a = row.analysis;
                            a.updated = a.fingerprint != ev.fingerprint;
                            a
                        }).collect();
        let state = self.lock();
        let binding =
            binding.as_ref().filter(|b|
                    state.bindings.get(&task).is_some_and(|v|
                            v.revision == b.revision));
        Ok(Inspection {
                cached: cached && binding.is_some(),
                fingerprint: ev.fingerprint,
                trigger_seq: ev.trigger,
                missing: ev.missing,
                analyses,
                configured: state.config.is_some(),
                workspace: Self::view(candidate, binding),
            })
    }
    pub async fn turns(&self, db: &DesktopState, task: TaskKey)
        -> AgentResult<Vec<Turn>> {
        let r = reader(db, &task)?;
        let key = task.clone();
        r.insight(move |s| s.insight_tx(&key, false, |_, _| Ok(()))).await?;
        Ok(self.lock().turns.get(&task).into_iter().flatten().map(|c|
                        c.turn.clone()).collect())
    }
    fn current<'a>(state: &'a mut State, ctx: &AgentContext, id: &str,
        binding: &Binding, reservation: &watch::Sender<bool>)
        -> AgentResult<&'a mut Slot> {
        let slot =
            state.slots.get_mut(id).filter(|slot|
                            slot.ctx == *ctx &&
                                slot.stop.same_channel(reservation)).ok_or("cancelled")?;
        if Instant::now() >= slot.deadline { return Err("timeout"); }
        if *slot.stop.borrow() ||
                state.bindings.get(&ctx.task()).is_none_or(|current|
                        current.revision != binding.revision) {
            return Err("cancelled");
        }
        Ok(slot)
    }

    fn commit_analysis(&self, ctx: &AgentContext, id: &str, binding: &Binding,
        reservation: &watch::Sender<bool>, tx: rusqlite::Transaction<'_>,
        analysis: Analysis) -> AgentResult<Analysis> {
        let mut state = self.lock();
        let slot = Self::current(&mut state, ctx, id, binding, reservation)?;
        tx.commit().map_err(|_| "gateway_unavailable")?;
        slot.published = Some(analysis.clone());
        Ok(analysis)
    }
    async fn evidence(r: ReadService, ctx: AgentContext, b: Binding,
        api: bool, token: watch::Receiver<bool>, deadline: Instant)
        -> AgentResult<(Evidence, Vec<StoredAnalysis>, Option<Candidate>)> {
        r.insight(move |s|
                    {
                        agent_evidence::check_budget(&token, deadline)?;
                        if !b.tree.valid() { return Err("workspace_required"); }
                        let (events, latest, rows, candidate) =
                            s.insight_tx(&ctx.task(), false,
                                    |tx, last|
                                        Ok((Store::insight_events(&tx, &ctx, ctx.prefix_seq, last)?,
                                                if api && last > ctx.prefix_seq {
                                                    Some(Store::insight_events(&tx, &ctx, last, last)?)
                                                } else { None },
                                                if api { Store::analyses(&tx, &ctx)? } else { vec![] },
                                                Store::insight_candidate(&tx, &ctx.session_id, last)?)))?;
                        agent_evidence::check_budget(&token, deadline)?;
                        let mut valid =
                            agent_evidence::location_check(Some(&b.tree), &token,
                                deadline);
                        let evidence =
                            agent_evidence::project(&ctx.node_id, &events, api,
                                    &mut valid)?;
                        if let Some(latest) = latest &&
                                agent_evidence::project(&ctx.node_id, &latest, true,
                                                &mut valid)?.fingerprint != evidence.fingerprint {
                            return Err("stale_evidence");
                        }
                        agent_evidence::check_budget(&token, deadline)?;
                        Ok((evidence, rows, candidate))
                    }).await
    }
    pub async fn analyze(self: &Arc<Self>, db: &Arc<DesktopState>,
        ctx: AgentContext, fp: String, id: String) -> AgentResult<Analysis> {
        if fp.len() != 64 { return Err("stale_evidence"); }
        let guard = self.reserve(&ctx, &id, Some(&fp), None)?;
        let mut stop = guard.token.clone();
        let future =
            async {
                let r = reader(db, &ctx.task())?;
                let (cfg, b) = guard.authorization.clone()?;
                Self::current(&mut self.lock(), &ctx, &id, &b,
                        &guard.reservation)?;
                let (ev, rows, candidate) =
                    Self::evidence(r.clone(), ctx.clone(), b.clone(), true,
                                guard.token.clone(), guard.deadline).await?;
                if ev.fingerprint != fp { return Err("stale_evidence"); }
                if let Some(a) =
                        rows.into_iter().find(|v|
                                v.workspace == b.tree.identity &&
                                    v.analysis.fingerprint == fp) {
                    Self::current(&mut self.lock(), &ctx, &id, &b,
                            &guard.reservation)?;
                    return Ok(a.analysis);
                }
                if ev.missing.is_empty() { return Err("stale_evidence"); }
                let scope =
                    ModelScope {
                        db,
                        reader: &r,
                        context: &ctx,
                        tree: &b.tree,
                        candidate_root: candidate.as_ref().map(|value|
                                value.root.as_str()),
                        cancel: &guard.token,
                        workers: self.workers.clone(),
                    };
                let out =
                    agent_model::answer(cfg.implementation.as_ref(), scope, &ev,
                                None, vec![]).await?;
                let a =
                    Analysis {
                        id: opaque_id()?,
                        trigger_seq: ev.trigger,
                        fingerprint: fp.clone(),
                        generated_at: stamp(),
                        text: out.text,
                        references: out.references,
                        updated: false,
                    };
                let stored =
                    StoredAnalysis {
                        analysis: a,
                        workspace: b.tree.identity.clone(),
                        hashes: out.hashes,
                    };
                let r = reader(db, &ctx.task())?;
                let db = db.clone();
                let agent = self.clone();
                let ctx = ctx.clone();
                let id = id.clone();
                let reservation = guard.reservation.clone();
                let token = guard.token.clone();
                let deadline = guard.deadline;
                r.insight(move |s|
                            {
                                agent_evidence::check_budget(&token, deadline)?;
                                if !b.tree.valid() { return Err("workspace_required"); }
                                let valid =
                                    agent_evidence::checked_locations(&b.tree, &ev.locations,
                                            &token, deadline)?;
                                s.insight_tx(&ctx.task(), true,
                                    |tx, last|
                                        {
                                            let latest = Store::insight_events(&tx, &ctx, last, last)?;
                                            let evidence =
                                                agent_evidence::project(&ctx.node_id, &latest, true,
                                                        |loc| Ok(valid.contains(loc)))?;
                                            if evidence.fingerprint != stored.analysis.fingerprint {
                                                return Err("stale_evidence");
                                            }
                                            Store::save(&tx, &ctx, &stored)?;
                                            db.with_current_store(&ctx.store_id,
                                                ||
                                                    {
                                                        agent.commit_analysis(&ctx, &id, &b, &reservation, tx,
                                                            stored.analysis)
                                                    })
                                        })
                            }).await
            };
        let result =
            tokio::select! {
                    biased;
                    _=stop.wait_for(|v|*v)=>Err("cancelled"),r=tokio::time::timeout_at(guard.deadline.into(),future)=>r.unwrap_or(Err("timeout"))
                };
        if result.is_err() {
            let s = self.lock();
            if let Some(slot) =
                    s.slots.get(&id).filter(|slot|
                            slot.stop.same_channel(&guard.reservation)) {
                if let Some(saved) = &slot.published {
                    return Ok(saved.clone());
                }
                slot.stop.send_replace(true);
            }
        }
        result
    }
    pub async fn send(self: &Arc<Self>, db: &DesktopState, ctx: AgentContext,
        id: String, message: String) -> AgentResult<Turn> {
        let guard = self.reserve(&ctx, &id, None, Some(&message))?;
        let mut stop = guard.token.clone();
        let future =
            async {
                let r = reader(db, &ctx.task())?;
                let (cfg, b) = guard.authorization.clone()?;
                Self::current(&mut self.lock(), &ctx, &id, &b,
                        &guard.reservation)?;
                let (ev, _, candidate) =
                    Self::evidence(r.clone(), ctx.clone(), b.clone(), false,
                                guard.token.clone(), guard.deadline).await?;
                let mut history: Vec<_> =
                    self.lock().turns.get(&ctx.task()).into_iter().flatten().rev().filter(|c|
                                        c.turn.status == TurnStatus::Done &&
                                            c.revision.as_ref() ==
                                                Some(&b.revision)).take(4).map(|c|
                                serde_json::json!({"nodeId":c.turn.context.node_id,"user":c.turn.user.chars().take(750).collect::<String>(),"answer":c.turn.answer.as_deref().unwrap_or("").chars().take(1500).collect::<String>()})).collect();
                history.reverse();
                let scope =
                    ModelScope {
                        db,
                        reader: &r,
                        context: &ctx,
                        tree: &b.tree,
                        candidate_root: candidate.as_ref().map(|value|
                                value.root.as_str()),
                        cancel: &guard.token,
                        workers: self.workers.clone(),
                    };
                let out =
                    agent_model::answer(cfg.implementation.as_ref(), scope, &ev,
                                Some(&message), history).await?;
                if !self.valid(&b).await { return Err("workspace_required"); }
                let task = ctx.task();
                reader(db,
                                    &task)?.insight(move |s|
                                s.insight_tx(&task, false, |_, _| Ok(()))).await?;
                Ok((out, b))
            };
        let result =
            tokio::select! {
                    biased;
                    _=stop.wait_for(|v|*v)=>Err("cancelled"),r=tokio::time::timeout_at(guard.deadline.into(),future)=>r.unwrap_or(Err("timeout"))
                };
        let finish =
            |result: AgentResult<(Answer, Binding)>|
                {
                    let mut s = self.lock();
                    let result =
                        result.and_then(|(out, b)|
                                {
                                    Self::current(&mut s, &ctx, &id, &b, &guard.reservation)?;
                                    Ok(out)
                                });
                    let c =
                        chat_mut(&mut s, &ctx, &id).ok_or("invalid_context")?;
                    match result {
                        Ok(Answer { text, references, hashes }) => {
                            c.turn.status = TurnStatus::Done;
                            c.turn.answer = Some(text);
                            c.turn.references = references;
                            c.hashes = hashes;
                        }
                        Err(e) => {
                            c.turn.status =
                                if e == "cancelled" {
                                    TurnStatus::Cancelled
                                } else { TurnStatus::Failed };
                            c.turn.error = Some(e.into());
                        }
                    }
                    Ok(c.turn.clone())
                };
        match result {
            Ok(answer) =>
                db.with_current_store(&ctx.store_id,
                        || finish(Ok(answer))).or_else(|error| finish(Err(error))),
            Err(error) => finish(Err(error)),
        }
    }
    pub async fn event_source(&self, db: &DesktopState, task: TaskKey,
        seq: u64) -> AgentResult<OpenReference> {
        let reader = reader(db, &task)?;
        let key = task.clone();
        let location = reader.insight(move |store| {
            store.insight_tx(&key, false, |tx, last| {
                Store::insight_event_location(&tx, &key.session_id, seq, last)
            })
        }).await?;
        let Some(location) = location else { return Ok(OpenReference::Unavailable); };
        let Some(binding) = self.binding(&task).await else {
            return Ok(OpenReference::WorkspaceRequired);
        };
        let tree = binding.tree.clone();
        let permit = self.workers.clone().acquire_owned().await.map_err(|_| "busy")?;
        let read = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            tree.read(&location)
        }).await.map_err(|_| "source_unavailable")?;
        db.with_current_store(&task.store_id, || {
            if self.lock().bindings.get(&task).is_none_or(|current|
                current.revision != binding.revision) {
                return Ok(OpenReference::WorkspaceRequired);
            }
            match read {
                Ok((text, location)) => Ok(OpenReference::Source { location, text }),
                Err(_) => Ok(OpenReference::Unavailable),
            }
        })
    }

    pub async fn reference(&self, db: &DesktopState, task: TaskKey,
        owner: Owner, id: String) -> AgentResult<OpenReference> {
        let r = reader(db, &task)?;
        let key = task.clone();
        let record =
            match owner {
                Owner::Analysis { id } =>
                    r.insight(move |s|
                                    s.insight_tx(&key, false,
                                        |tx, _|
                                            Ok(Store::analysis_owner(&tx, &key.session_id,
                                                            &id)?.map(|a|
                                                        (a.analysis.references, a.hashes,
                                                            Some(a.workspace)))))).await?,
                Owner::Turn { id } => {
                    r.insight(move |s|
                                    s.insight_tx(&key, false, |_, _| Ok(()))).await?;
                    self.lock().turns.get(&task).and_then(|v|
                                v.iter().find(|c|
                                        c.turn.request_id ==
                                            id)).map(|c|
                            (c.turn.references.clone(), c.hashes.clone(),
                                c.workspace.clone()))
                }
            };
        let Some((refs, hashes, workspace)) =
            record else { return Ok(OpenReference::Unavailable); };
        match refs.into_iter().find(|r| r.id() == id) {
            Some(Reference::Event { seq, .. }) =>
                Ok(OpenReference::Event { seq }),
            Some(Reference::Source { location, .. }) => {
                let Some(b) =
                    self.binding(&task).await.filter(|b|
                            Some(&b.tree.identity) ==
                                workspace.as_ref()) else {
                        return Ok(OpenReference::WorkspaceRequired)
                    };
                let tree = b.tree.clone();
                let original = location.clone();
                let permit =
                    self.workers.clone().acquire_owned().await.map_err(|_|
                                "busy")?;
                let read =
                    tokio::task::spawn_blocking(move ||
                                        {
                                            let _p = permit;
                                            tree.read(&original)
                                        }).await.map_err(|_| "source_unavailable")?;
                let st = self.lock();
                if st.bindings.get(&task).is_none_or(|current|
                            current.revision != b.revision) {
                    return Ok(OpenReference::WorkspaceRequired);
                }
                match read {
                    Ok((text, actual)) if
                        actual == location &&
                            hashes.get(&id) == Some(&digest(text.as_bytes())) =>
                        Ok(OpenReference::Source { location, text }),
                    Ok(_) => Ok(OpenReference::SourceChanged),
                    Err(_) => Ok(OpenReference::Unavailable),
                }
            }
            None => Ok(OpenReference::Unavailable),
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::semantic::{
        provider::SemanticProvider, types::{SemanticError, SemanticInput},
    };
    use serde_json::{json, Value};
    use std::{
        path::PathBuf, fs, future::Future, pin::Pin,
        sync::atomic::{AtomicBool, Ordering},
    };

    struct Fake {
        gate: AtomicBool,
        entered: tokio::sync::Notify,
        release: tokio::sync::Notify,
        bad: AtomicBool,
        messages: Mutex<Vec<Vec<Value>>>,
    }
    impl SemanticProvider for Fake {
        fn generate<'a>(&'a self, _: &'a SemanticInput)
            ->
                Pin<Box<dyn Future<Output = Result<String, SemanticError>> +
                Send + 'a>> {
            Box::pin(async { unreachable!() })
        }
        fn tool_round<'a>(&'a self, m: &'a [Value], _: &'a Value)
            ->
                Pin<Box<dyn Future<Output = Result<Value, SemanticError>> +
                Send + 'a>> {
            Box::pin(async move
                    {
                    self.messages.lock().unwrap().push(m.to_vec());
                    if self.gate.load(Ordering::SeqCst) {
                        self.entered.notify_one();
                        self.release.notified().await;
                    }
                    let initial: Value =
                        serde_json::from_str(m[1]["content"].as_str().unwrap()).unwrap();
                    let last = m.last().unwrap();
                    if last["role"] != "tool" {
                        Ok(json!({"finish_reason":"tool_calls","message":{"role":"assistant","tool_calls":[{"id":"c1","type":"function","function":{"name":"read_source","arguments":json!({"path":"route.rs","startLine":1,"endLine":2}).to_string()}}]}}))
                    } else {
                        let tool: Value =
                            serde_json::from_str(last["content"].as_str().unwrap()).unwrap();
                        assert_eq!(last["tool_call_id"],"c1");
                        let src =
                            if self.bad.load(Ordering::SeqCst) {
                                json!("made-up")
                            } else { tool["referenceId"].clone() };
                        Ok(json!({"finish_reason":"stop","message":{"role":"assistant","content":json!({"text":"分析完成","referenceIds":[initial["events"][0]["referenceId"],src,src]}).to_string()}}))
                    }
                })
        }
    }
    pub(in crate::semantic) struct Fixture {
        pub(in crate::semantic) root: PathBuf,
        store: Arc<Store>,
        pub(in crate::semantic) db: Arc<DesktopState>,
        pub(in crate::semantic) ctx: AgentContext,
        pub(in crate::semantic) agent: Arc<AgentService>,
        model: Arc<Fake>,
    }
    impl Fixture {
        pub(in crate::semantic) fn new() -> Self {
            let root =
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join(opaque_id().unwrap());
            fs::create_dir(&root).unwrap();
            let store =
                Arc::new(Store::open(&root.join("events.db")).unwrap());
            let db = Arc::new(DesktopState::insight_fixture(store.clone()));
            let ctx =
                AgentContext {
                    store_id: store.store_id().into(),
                    session_id: "s".into(),
                    node_id: "api-a".into(),
                    prefix_seq: 2,
                };
            let model =
                Arc::new(Fake {
                        gate: AtomicBool::new(false),
                        entered: Default::default(),
                        release: Default::default(),
                        bad: AtomicBool::new(false),
                        messages: Mutex::default(),
                    });
            let f =
                Self {
                    root,
                    store,
                    db,
                    ctx,
                    agent: Default::default(),
                    model,
                };
            f.push(1, "task.start",
                json!({"project":"p","goal":"g","title":"t"}));
            f.push(2, "api.expose",
                json!({"id":"api-a","kind":"fn","signature":"A()"}));
            fs::write(f.root.join("route.rs"),
                    "unique fixture implementation\nline two\n").unwrap();
            f
        }
        fn config(&self) {
            self.agent.configure(Some(ProviderConfig {
                        provider: "fake".into(),
                        model: "fixture".into(),
                        endpoint: "local".into(),
                        origin: "local".into(),
                        epoch: 1,
                        implementation: self.model.clone(),
                    }));
        }
        pub(in crate::semantic) async fn bind(&self) {
            self.agent.confirm(&self.db, self.ctx.task(),
                        self.root.to_str().unwrap().into(), None).await.unwrap();
        }
        fn push(&self, seq: u64, k: &str, p: Value) {
            let batch =
                json!([{"v":1,"session":"s","seq":seq,"ts":"2026-12-07T00:00:00Z","type":k,"payload":p}]);
            self.store.write_explicit(&crate::protocol::decode_explicit(batch.to_string().as_bytes()).unwrap()).unwrap();
        }
        async fn inspect(&self) -> Inspection {
            self.agent.inspect(&self.db, self.ctx.clone()).await.unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.root); }
    }
    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
    }

    #[test]
    fn committed_event_source_uses_bound_workspace_without_model_analysis() {
        runtime().block_on(async {
            let f = Fixture::new();
            f.push(3, "api.expose", json!({
                "id": "api-a", "kind": "fn", "signature": "A()",
                "path": "route.rs", "startLine": 2
            }));
            assert!(matches!(f.agent.event_source(&f.db, f.ctx.task(), 3).await.unwrap(),
                OpenReference::WorkspaceRequired));
            f.config();
            f.bind().await;
            assert!(matches!(f.agent.event_source(&f.db, f.ctx.task(), 2).await.unwrap(),
                OpenReference::Unavailable));
            assert!(matches!(f.agent.event_source(&f.db, f.ctx.task(), 3).await.unwrap(),
                OpenReference::Source { location, text }
                    if location.start_line == 2 && location.end_line == 2 && text == "line two"));
            assert_eq!(f.agent.event_source(&f.db, f.ctx.task(), 4).await.err(), Some("invalid_context"));
            assert!(f.model.messages.lock().unwrap().is_empty());
        });
    }

    #[test]
    fn persisted_card_authorization_changed_source_and_restart() {
        runtime().block_on(async {
                let mut f = Fixture::new();
                let empty = f.inspect().await;
                assert!(!empty.configured);
                assert_eq!(empty.missing.len(),2);
                assert_eq!(f.agent.analyze(&f.db,f.ctx.clone(),empty.fingerprint.clone(),"no-model".into()).await.unwrap_err(),"not_configured");
                f.config();
                let failed =
                    f.agent.send(&f.db, f.ctx.clone(), "no-root".into(),
                                "问题".into()).await.unwrap();
                assert_eq!(failed.status,TurnStatus::Failed);
                assert_eq!(failed.error.as_deref(),Some("workspace_required"));
                assert!(f.model.messages.lock().unwrap().is_empty());
                f.bind().await;
                let a =
                    f.agent.analyze(&f.db, f.ctx.clone(),
                                empty.fingerprint.clone(),
                                "analysis".into()).await.unwrap();
                let history = f.model.messages.lock().unwrap().clone();
                assert_eq!(history.len(),2);
                assert!(!history[0][1].to_string().contains("fixture implementation"));
                assert!(!history[0][1].to_string().contains(f.root.to_str().unwrap()));
                assert!(history[1].last().unwrap().to_string().contains("unique fixture implementation"));
                assert_eq!(f.agent.analyze(&f.db,f.ctx.clone(),empty.fingerprint,"reuse".into()).await.unwrap().id,a.id);
                let src = a.references[1].id();
                let owner = || Owner::Analysis { id: a.id.clone() };
                assert!(matches!(f.agent.reference(&f.db,f.ctx.task(),owner(),src.into()).await.unwrap(),OpenReference::Source{..}));
                fs::write(f.root.join("route.rs"),
                        "changed\nsecond\n").unwrap();
                assert!(matches!(f.agent.reference(&f.db,f.ctx.task(),owner(),src.into()).await.unwrap(),OpenReference::SourceChanged));
                f.push(3, "api.expose",
                    json!({"id":"api-a","kind":"fn","signature":"A()","summary":"intent","path":"route.rs","startLine":1}));
                f.ctx.prefix_seq = 3;
                let fresh: Arc<AgentService> = Default::default();
                let restored =
                    fresh.inspect(&f.db, f.ctx.clone()).await.unwrap();
                assert!(restored.missing.is_empty());
                assert_eq!(restored.analyses.len(),1);
                assert!(restored.analyses[0].updated);
                assert_eq!(restored.analyses[0].trigger_seq,2);
                assert!(fresh.turns(&f.db,f.ctx.task()).await.unwrap().is_empty());
                assert!(matches!(fresh.reference(&f.db,f.ctx.task(),owner(),src.into()).await.unwrap(),OpenReference::WorkspaceRequired));
                assert!(matches!(fresh.reference(&f.db,f.ctx.task(),owner(),a.references[0].id().into()).await.unwrap(),OpenReference::Event{seq:2}));
            });
    }

    #[test]
    fn stale_result_exact_cancellation_rebinding_chat_history() {
        runtime().block_on(async {
                let mut f = Fixture::new();
                f.config();
                f.bind().await;
                let fp = f.inspect().await.fingerprint;
                f.model.gate.store(true, Ordering::SeqCst);
                let a = f.agent.clone();
                let ctx = f.ctx.clone();
                let db = f.db.clone();
                let pending =
                    tokio::spawn(async move
                            { a.analyze(&db, ctx, fp, "pending".into()).await });
                f.model.entered.notified().await;
                f.push(3, "api.expose",
                    json!({"id":"api-a","kind":"fn","signature":"A()","summary":"intent","path":"route.rs","startLine":1}));
                f.model.gate.store(false, Ordering::SeqCst);
                f.model.release.notify_one();
                assert_eq!(pending.await.unwrap().unwrap_err(),"stale_evidence");
                f.ctx.prefix_seq = 3;
                assert!(f.inspect().await.analyses.is_empty());
                f.model.gate.store(true, Ordering::SeqCst);
                let a = f.agent.clone();
                let ctx = f.ctx.clone();
                let db = f.db.clone();
                let pending =
                    tokio::spawn(async move
                            { a.send(&db, ctx, "chat".into(), "first".into()).await });
                f.model.entered.notified().await;
                let mut wrong = f.ctx.clone();
                wrong.node_id = "b".into();
                assert_eq!(f.agent.cancel(wrong,"chat".into()),Err("invalid_context"));
                assert_eq!(f.agent.send(&f.db,f.ctx.clone(),"overlap".into(),"overlap".into()).await.unwrap_err(),"busy");
                f.agent.cancel(f.ctx.clone(), "chat".into()).unwrap();
                assert_eq!(pending.await.unwrap().unwrap().status,TurnStatus::Cancelled);
                f.model.gate.store(false, Ordering::SeqCst);
                f.model.bad.store(true, Ordering::SeqCst);
                let bad =
                    f.agent.send(&f.db, f.ctx.clone(), "bad".into(),
                                "bad ref".into()).await.unwrap();
                assert_eq!(bad.status, TurnStatus::Done);
                assert_eq!(bad.references.len(), 1);
                assert!(bad.answer.unwrap().contains("部分引用无法核实"));
                f.model.bad.store(false, Ordering::SeqCst);
                let ok =
                    f.agent.send(&f.db, f.ctx.clone(), "retry".into(),
                                "try again".into()).await.unwrap();
                assert_eq!(ok.status,TurnStatus::Done);
                assert_eq!(ok.references.len(), 2);
                f.push(4, "api.expose",
                    json!({"id":"api-b","kind":"fn","signature":"B()"}));
                f.ctx.node_id = "api-b".into();
                f.ctx.prefix_seq = 4;
                assert_eq!(f.agent.send(&f.db,f.ctx.clone(),"next".into(),"next interface".into()).await.unwrap().status,TurnStatus::Done);
                let history = f.model.messages.lock().unwrap().clone();
                let last = &history.last().unwrap()[1];
                let initial: Value =
                    serde_json::from_str(last["content"].as_str().unwrap()).unwrap();
                assert_eq!(initial["history"][0]["nodeId"],"api-a");
                f.model.gate.store(true, Ordering::SeqCst);
                let a = f.agent.clone();
                let ctx = f.ctx.clone();
                let db = f.db.clone();
                let pending =
                    tokio::spawn(async move
                            {
                            a.send(&db, ctx, "old-binding".into(),
                                    "question".into()).await
                        });
                f.model.entered.notified().await;
                f.bind().await;
                assert_eq!(pending.await.unwrap().unwrap().status,TurnStatus::Cancelled);
                f.agent.cancel(f.ctx.clone(), "early".into()).unwrap();
                assert_eq!(f.agent.send(&f.db,f.ctx.clone(),"early".into(),"stop".into()).await.unwrap_err(),"cancelled");
            });
    }

    #[test]
    fn long_prefix_gaps_future_nodes_and_store_replacement() {
        runtime().block_on(async {
                let mut f = Fixture::new();
                let first = f.inspect().await;
                let mut conn =
                    rusqlite::Connection::open(&f.store.path).unwrap();
                let tx = conn.transaction().unwrap();
                for seq in 3..=2010 {
                    let event =
                        json!({"v":1,"session":"s","seq":seq,"ts":"2026-12-07T00:00:00Z","type":"task.workspace","payload":{"workspaceRoot":"D:/reported","context":"x".repeat(140)}});
                    tx.execute("INSERT INTO events VALUES('s',?1,?2)",
                            rusqlite::params![seq,event.to_string()]).unwrap();
                }
                tx.execute("UPDATE sessions SET last_seq=2010 WHERE session='s'",
                        []).unwrap();
                tx.commit().unwrap();
                f.ctx.prefix_seq = 2010;
                let large = f.inspect().await;
                assert_eq!(first.fingerprint,large.fingerprint);
                assert_eq!(large.trigger_seq,2);
                assert_eq!(large.workspace.candidate.unwrap().seq,2010);
                let mut wrong = f.ctx.clone();
                wrong.node_id = "missing".into();
                assert!(f.agent.inspect(&f.db,wrong).await.is_err());
                f.ctx.prefix_seq = 2011;
                assert!(f.agent.inspect(&f.db,f.ctx.clone()).await.is_err());
                f.ctx.prefix_seq = 2010;
                conn.execute("DELETE FROM events WHERE session='s' AND seq=32",
                        []).unwrap();
                assert!(f.agent.inspect(&f.db,f.ctx.clone()).await.is_err());
                let another = Fixture::new();
                assert!(f.agent.inspect(&another.db,f.ctx.clone()).await.is_err());
            });
    }

    #[test]
    fn workspace_candidate_does_not_rebind_or_authorize_another_task() {
        runtime().block_on(async {
                let f = Fixture::new();
                f.config();
                let path = f.root.to_str().unwrap();
                f.push(3, "task.workspace", json!({"workspaceRoot":path}));
                let b =
                    f.agent.confirm(&f.db, f.ctx.task(), path.into(),
                                        Some(3)).await.unwrap().confirmed.unwrap();
                f.push(4, "task.workspace",
                    json!({"workspaceRoot":"D:/different"}));
                let view =
                    f.agent.workspace(&f.db, f.ctx.task()).await.unwrap();
                assert_eq!(view.candidate.unwrap().seq,4);
                assert_eq!(view.confirmed.unwrap().revision,b.revision);
                assert!(f.agent.confirm(&f.db,f.ctx.task(),path.into(),Some(3)).await.is_err());
                let events =
                    json!([{"v":1,"session":"other","seq":1,"ts":"2026-12-07T00:00:00Z","type":"task.start","payload":{"project":"p","goal":"g","title":"t"}}]);
                f.store.write_explicit(&crate::protocol::decode_explicit(events.to_string().as_bytes()).unwrap()).unwrap();
                let other =
                    TaskKey {
                        store_id: f.ctx.store_id.clone(),
                        session_id: "other".into(),
                    };
                assert!(f.agent.workspace(&f.db,other.clone()).await.unwrap().confirmed.is_none());
                assert!(f.agent.turns(&f.db,other).await.unwrap().is_empty());
                f.config();
                assert!(f.agent.workspace(&f.db,f.ctx.task()).await.unwrap().confirmed.is_none());
            });
    }

    #[test]
    fn cancelled_analysis_cannot_commit_through_a_reused_request_id() {
        runtime().block_on(async {
                let f = Fixture::new();
                f.config();
                f.bind().await;
                let fingerprint = f.inspect().await.fingerprint;
                let id = "reused-request";
                let original =
                    f.agent.reserve(&f.ctx, id, Some(&fingerprint),
                            None).unwrap();
                let reservation = original.reservation.clone();
                let (_, binding) = original.authorization.clone().unwrap();
                let analysis =
                    Analysis {
                        id: opaque_id().unwrap(),
                        trigger_seq: 2,
                        fingerprint: fingerprint.clone(),
                        generated_at: stamp(),
                        text: "discarded result".into(),
                        references: vec![],
                        updated: false,
                    };
                let stored =
                    StoredAnalysis {
                        analysis,
                        workspace: binding.tree.identity.clone(),
                        hashes: BTreeMap::new(),
                    };
                let (staged_tx, staged) = tokio::sync::oneshot::channel();
                let (resume, resume_rx) = std::sync::mpsc::channel();
                let r = reader(&f.db, &f.ctx.task()).unwrap();
                let (db, agent, ctx) =
                    (f.db.clone(), f.agent.clone(), f.ctx.clone());
                let worker =
                    tokio::spawn(async move
                            {
                            r.insight(move |store|
                                        store.insight_tx(&ctx.task(), true,
                                            |tx, _|
                                                {
                                                    Store::save(&tx, &ctx, &stored)?;
                                                    staged_tx.send(()).unwrap();
                                                    resume_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                                                    db.with_current_store(&ctx.store_id,
                                                        ||
                                                            {
                                                                agent.commit_analysis(&ctx, id, &binding, &reservation, tx,
                                                                    stored.analysis)
                                                            })
                                                })).await
                        });
                tokio::time::timeout(Duration::from_secs(5),
                                staged).await.unwrap().unwrap();
                f.agent.cancel(f.ctx.clone(), id.into()).unwrap();
                drop(original);
                let replacement =
                    f.agent.reserve(&f.ctx, id, Some(&fingerprint),
                            None).unwrap();
                resume.send(()).unwrap();
                assert_eq!(worker.await.unwrap().unwrap_err(), "cancelled");
                assert!(f.inspect().await.analyses.is_empty());
                assert!(f.agent.lock().slots.get(id).unwrap().published.is_none());
                drop(replacement);
                assert!(f.agent.analyze(&f.db, f.ctx.clone(), fingerprint,
                id.into()).await.is_ok());
            });
    }

    #[test]
    fn gateway_replacement_aborts_pending_model_and_rechecks_disk_identity() {
        runtime().block_on(async {
                for replace_gateway in [true, false] {
                    let f = Fixture::new();
                    f.config();
                    f.bind().await;
                    f.model.gate.store(true, Ordering::SeqCst);
                    let (agent, db, ctx) =
                        (f.agent.clone(), f.db.clone(), f.ctx.clone());
                    let pending =
                        tokio::spawn(async move
                                {
                                agent.send(&db, ctx, "replaced".into(),
                                        "Read the route".into()).await
                            });
                    tokio::time::timeout(Duration::from_secs(5),
                                f.model.entered.notified()).await.unwrap();
                    let successor = Fixture::new();
                    if replace_gateway {
                        f.db.replace_insight_fixture(successor.store.clone());
                    } else {
                        let conn =
                            rusqlite::Connection::open(&f.store.path).unwrap();
                        conn.execute("UPDATE store_meta SET store_id=?1",
                                [successor.store.store_id()]).unwrap();
                        f.model.release.notify_one();
                    }
                    let turn =
                        tokio::time::timeout(Duration::from_secs(5),
                                            pending).await.unwrap().unwrap().unwrap();
                    assert_eq!(turn.status, TurnStatus::Failed);
                    assert_eq!(turn.error.as_deref(),
                    Some("gateway_unavailable"));
                    assert_eq!(f.model.messages.lock().unwrap().len(), 1);
                    assert!(turn.references.is_empty());
                }
            });
    }

    #[test]
    fn outbound_reports_hide_known_roots_and_preserve_committed_node_ids() {
        runtime().block_on(async {
                let mut f = Fixture::new();
                f.config();
                f.bind().await;
                let (candidate, reported_variant) = if cfg!(windows) {
                    ("D:\\Résumé\\candidate-root-sentinel", "d:/rÉSUMÉ\\CANDIDATE-ROOT-SENTINEL")
                } else {
                    ("/candidate-root-sentinel", "/candidate-root-sentinel")
                };
                let raw_root = f.root.to_str().unwrap();
                let canonical = f.root.canonicalize().unwrap();
                let canonical_root = canonical.to_str().unwrap();
                f.push(3, "task.workspace",
                    json!({"workspaceRoot": candidate}));
                let node = format!(" {} ", "focused-node".repeat(12));
                f.push(4, "api.expose",
                    json!({"id": node, "kind": "fn", "signature": "B()",
                            "summary": format!("root {raw_root} and {reported_variant}"),
                            "quote": format!("canonical {canonical_root}")}));
                f.ctx.node_id = node.clone();
                f.ctx.prefix_seq = 4;
                let inspected = f.inspect().await;
                assert_eq!(inspected.workspace.candidate.unwrap().root,
                candidate);
                let analysis =
                    f.agent.analyze(&f.db, f.ctx.clone(),
                                inspected.fingerprint.clone(),
                                "redaction".into()).await.unwrap();
                assert_eq!(analysis.fingerprint, inspected.fingerprint);
                let messages = f.model.messages.lock().unwrap();
                let initial = messages[0][1]["content"].as_str().unwrap();
                assert!(!initial.contains("candidate-root-sentinel"));
                let initial: Value = serde_json::from_str(initial).unwrap();
                assert_eq!(initial["nodeId"], node);
                assert_eq!(initial["events"][0]["report"]["payload"]["id"],
                node);
                assert_eq!(initial["events"][0]["report"]["payload"]["summary"],
                "root [workspace] and [workspace]");
                assert_eq!(initial["events"][0]["report"]["payload"]["quote"],
                "canonical [workspace]");
                assert!(f.store.events("s", 3,
                5).unwrap().events[0]["payload"]["summary"].as_str().unwrap().contains(raw_root));
            });
    }

    #[test]
    fn cancel_while_waiting_for_tools_releases_the_slot_and_never_resumes() {
        runtime().block_on(async {
                let f = Fixture::new();
                f.config();
                f.bind().await;
                let permits =
                    f.agent.workers.clone().acquire_many_owned(4).await.unwrap();
                let agent = f.agent.clone();
                let db = f.db.clone();
                let ctx = f.ctx.clone();
                let pending =
                    tokio::spawn(async move
                            {
                            agent.send(&db, ctx, "toolwait".into(), "read".into()).await
                        });
                tokio::time::timeout(Duration::from_secs(3),
                            async {
                                while f.model.messages.lock().unwrap().is_empty() {
                                    tokio::task::yield_now().await;
                                }
                            }).await.unwrap();
                f.agent.cancel(f.ctx.clone(), "toolwait".into()).unwrap();
                assert_eq!(pending.await.unwrap().unwrap().status,TurnStatus::Cancelled);
                drop(permits);
                assert_eq!(f.model.messages.lock().unwrap().len(),1);
                f.model.gate.store(true, Ordering::SeqCst);
                let agent = f.agent.clone();
                let db = f.db.clone();
                let ctx = f.ctx.clone();
                let pending =
                    tokio::spawn(async move
                            {
                            agent.send(&db, ctx, "epoch".into(), "read".into()).await
                        });
                f.model.entered.notified().await;
                f.config();
                assert_eq!(pending.await.unwrap().unwrap().status,TurnStatus::Cancelled);
                assert!(f.agent.workspace(&f.db,f.ctx.task()).await.unwrap().confirmed.is_none());
            });
    }
}

