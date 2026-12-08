use super::*;use crate::semantic::agent_types::*;
fn unavailable<T>(_: T) -> &'static str { "gateway_unavailable" }

impl Store {
    pub(crate) fn insight_tx<T>(&self, task: &TaskKey, write: bool,
        op: impl FnOnce(Transaction<'_>, u64) -> AgentResult<T>)
        -> AgentResult<T> {
        if task.store_id != self.store_id {
            return Err("gateway_unavailable");
        }
        let mut c = write_connection(&self.path).map_err(unavailable)?;
        let tx =
            c.transaction_with_behavior(if write {
                            TransactionBehavior::Immediate
                        } else {
                            TransactionBehavior::Deferred
                        }).map_err(unavailable)?;
        verify_identity(&tx, &task.store_id).map_err(unavailable)?;
        let last =
            tx.query_row("SELECT last_seq FROM sessions WHERE session=?1",
                                    [&task.session_id],
                                    |r|
                                        r.get(0)).optional().map_err(unavailable)?.ok_or("invalid_context")?;
        op(tx, last)
    }

    pub(crate) fn insight_candidate(tx: &Transaction<'_>, session: &str,
        last: u64) -> AgentResult<Option<Candidate>> {
        let row: Option<(u64, String)> =
            tx.query_row("SELECT seq,event_json FROM events WHERE session=?1 AND json_extract(event_json,'$.type')='task.workspace' ORDER BY seq DESC LIMIT 1",
                            [session],
                            |r|
                                Ok((r.get(0)?,
                                        r.get(1)?))).optional().map_err(unavailable)?;
        row.map(|(seq, s)|
                    {
                        let snap =
                            snapshot(tx,
                                                session).map_err(unavailable)?.ok_or("invalid_context")?;
                        let event = trusted(&snap, &s, seq, last)?;
                        Ok(Candidate {
                                seq,
                                root: event["payload"]["workspaceRoot"].as_str().ok_or("gateway_unavailable")?.to_owned(),
                            })
                    }).transpose()
    }

    pub(crate) fn insight_event_location(tx: &Transaction<'_>, session: &str,
        seq: u64, last: u64) -> AgentResult<Option<Location>> {
        if seq == 0 || seq > last { return Err("invalid_context"); }
        let snap = snapshot(tx, session).map_err(unavailable)?.ok_or("invalid_context")?;
        let json: String = tx.query_row(
            "SELECT event_json FROM events WHERE session=?1 AND seq=?2",
            params![session, seq], |row| row.get(0),
        ).map_err(unavailable)?;
        let event = trusted(&snap, &json, seq, last)?;
        let payload = &event["payload"];
        if payload["action"] == "delete" { return Ok(None); }
        let location = payload["path"].as_str().zip(payload["startLine"].as_u64())
            .map(|(path, start_line)| Location {
                path: path.to_owned(),
                start_line,
                end_line: payload["endLine"].as_u64().unwrap_or(start_line),
            });
        Ok(location)
    }

    pub(crate) fn insight_events(tx: &Transaction<'_>, ctx: &AgentContext,
        prefix: u64, last: u64) -> AgentResult<Vec<Value>> {
        if prefix == 0 || prefix > last { return Err("invalid_context"); }
        let snap =
            snapshot(tx,
                                &ctx.session_id).map_err(unavailable)?.ok_or("invalid_context")?;
        let count: u64 =
            tx.query_row("SELECT count(*) FROM events WHERE session=?1 AND seq BETWEEN 1 AND ?2",
                        params![ctx.session_id,prefix],
                        |r| r.get(0)).map_err(unavailable)?;
        if count != prefix { return Err("gateway_unavailable"); }
        let mut stmt =
            tx.prepare("WITH prefix AS (
            SELECT seq,event_json,json_extract(event_json,'$.type') AS kind,
            json_extract(event_json,'$.payload.id') AS node,
            json_extract(event_json,'$.payload.from') AS src,json_extract(event_json,'$.payload.to') AS dest
            FROM events WHERE session=?1 AND seq<=?2),
            connected AS (SELECT src FROM prefix WHERE kind='call.edge' AND dest=?3
                          UNION SELECT dest FROM prefix WHERE kind='call.edge' AND src=?3)
            SELECT seq,event_json FROM prefix WHERE node=?3 OR node IN connected
              OR (kind='call.edge' AND (src=?3 OR dest=?3))
              OR (?3='root' AND kind IN ('task.start','task.done'))
              ORDER BY seq").map_err(unavailable)?;
        let mut rows =
            stmt.query(params![ctx.session_id,prefix,ctx.node_id]).map_err(unavailable)?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().map_err(unavailable)? {
            let seq = row.get(0).map_err(unavailable)?;
            let json: String = row.get(1).map_err(unavailable)?;
            out.push(trusted(&snap, &json, seq, last)?);
        }
        Ok(out)
    }
    pub(crate) fn analyses(tx: &Transaction<'_>, ctx: &AgentContext)
        -> AgentResult<Vec<StoredAnalysis>> {
        let mut stmt =
            tx.prepare("SELECT result_json FROM interface_analyses WHERE session=?1 AND node=?2 AND trigger_seq<=?3 ORDER BY trigger_seq,generated_at,id").map_err(unavailable)?;
        let rows =
            stmt.query_map(params![ctx.session_id,ctx.node_id,ctx.prefix_seq],
                        |r| r.get::<_, String>(0)).map_err(unavailable)?;
        rows.map(|s|
                    serde_json::from_str(&s.map_err(unavailable)?).map_err(unavailable)).collect()
    }
    pub(crate) fn analysis_owner(tx: &Transaction<'_>, session: &str,
        id: &str) -> AgentResult<Option<StoredAnalysis>> {
        let row: Option<String> =
            tx.query_row("SELECT result_json FROM interface_analyses WHERE session=?1 AND id=?2",
                            params![session,id],
                            |r| r.get(0)).optional().map_err(unavailable)?;
        row.map(|s| serde_json::from_str(&s).map_err(unavailable)).transpose()
    }
    pub(crate) fn save(tx: &Transaction<'_>, ctx: &AgentContext,
        stored: &StoredAnalysis) -> AgentResult<()> {
        let a = &stored.analysis;
        tx.execute("INSERT INTO interface_analyses(id,session,node,trigger_seq,workspace_id,fingerprint,generated_at,result_json) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                    params![a.id,ctx.session_id,ctx.node_id,a.trigger_seq,stored.workspace,a.fingerprint,a.generated_at,serde_json::to_string(stored).map_err(unavailable)?]).map_err(unavailable)?;
        Ok(())
    }
}
fn trusted(snap: &Snapshot<'_, '_>, s: &str, seq: u64, last: u64)
    -> AgentResult<Value> {
    let event =
        checked_event(s, &snap.metadata.session, seq,
                    last).map_err(unavailable)?;
    if snap.metadata.mode == WriteMode::Append {
        let id: String =
            snap.tx.query_row("SELECT operation_id FROM event_owners WHERE session=?1 AND seq=?2",
                        params![snap.metadata.session,seq],
                        |r| r.get(0)).map_err(unavailable)?;
        if snap.operation(&id).map_err(unavailable)?.is_none_or(|(_, n)|
                    n != seq) {
            return Err("gateway_unavailable");
        }
    }
    Ok(event)
}
