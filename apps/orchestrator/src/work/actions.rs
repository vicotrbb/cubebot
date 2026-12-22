//! Sends and destructive connector calls, and pushes through shell git, wait for a person unless the
//! connection runs freely (docs/adr/identity.md#a-person-approves-sends-and-deletes). A connector
//! call's approval covers that exact call once for 15 minutes, run by its request; a push's
//! approval lets pushes to that repository through for 15 minutes.
use super::Work;
use crate::{
    agents::{AgentId, runtime::RuntimeActor},
    identity::{
        IdentityError,
        audit::{Event, record},
    },
};
use cubebot_protocol::runtime::{ActionAsk, ApprovedAction};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

const APPROVAL_MINUTES: i32 = 15;
/// Enough for a burst of sends without letting one agent flood the console.
const PENDING: i64 = 20;
pub const PUSH: &str = "git_push";

#[derive(Debug, PartialEq, Eq)]
pub enum ActionGate {
    Approved,
    Asked,
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct DeclineAction {
    /// Returned to the agent; empty when the person gave none.
    pub reason: String,
}

type Gated = Result<ActionGate, String>;

impl Work {
    #[tracing::instrument(skip_all, fields(agent = %actor.agent.0, call = %ask.call, tool = %ask.tool))]
    pub async fn action_gate(
        &self,
        actor: &RuntimeActor,
        ask: &ActionAsk,
    ) -> Result<Gated, IdentityError> {
        if !ask.input.is_object() || ask.tool.is_empty() || ask.tool.len() > 64 {
            return Ok(Err("the call needs a tool name and object arguments".into()));
        }
        let mut tx = self.pool.begin().await?;
        sqlx::query!(
            "SELECT id FROM agents WHERE id=$1 FOR NO KEY UPDATE",
            actor.agent.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(IdentityError::NotFound)?;
        let granted = crate::connections::granted(&mut *tx, actor.agent).await?;
        if !granted
            .iter()
            .any(|connection| connection.id == ask.connection)
        {
            return Ok(Err("this connection is not available to you".into()));
        }
        if use_approved(&mut tx, actor.agent, ask).await? {
            tx.commit().await?;
            return Ok(Ok(ActionGate::Approved));
        }
        let asked = ask_person(&mut tx, actor, ask).await?;
        if asked == Ok(true) {
            tx.commit().await?;
        }
        Ok(asked.map(|_| ActionGate::Asked))
    }

    /// The approved connector call `request` stands for, used up by this answer.
    #[tracing::instrument(skip_all, fields(agent = %actor.agent.0, request = %request))]
    pub async fn run_approved(
        &self,
        actor: &RuntimeActor,
        request: Uuid,
    ) -> Result<Result<ApprovedAction, String>, IdentityError> {
        let mut tx = self.pool.begin().await?;
        let used = sqlx::query!(
            "
            UPDATE connection_actions SET status='used'
            WHERE id=$1 AND agent_id=$2 AND status='approved' AND approved_until > clock_timestamp() AND tool<>$3
            RETURNING connection_id, tool, input
            ",
            request,
            actor.agent.0,
            PUSH,
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some(used) = used else {
            return Ok(Err("no approved call waits under this request: it may be used, declined, expired or a push, which runs by pushing again".into()));
        };
        record(
            &mut *tx,
            &Event::by_agent(actor.agent.0, "connection.action_run")
                .on(used.connection_id)
                .detail(json!({"agent": actor.agent.0, "tool": used.tool, "request": request})),
        )
        .await?;
        tx.commit().await?;
        Ok(Ok(ApprovedAction {
            connection: used.connection_id,
            tool: used.tool,
            input: used.input,
        }))
    }

    #[tracing::instrument(skip_all, fields(agent = %agent.0, request = %request))]
    pub async fn settle_action(
        &self,
        person: Uuid,
        agent: AgentId,
        request: Uuid,
        declined: Option<&str>,
    ) -> Result<(), IdentityError> {
        if declined.is_some_and(|reason| reason.len() > 2048) {
            return Err(IdentityError::InvalidInput);
        }
        let mut tx = self.pool.begin().await?;
        let settled = sqlx::query!(
            "
            UPDATE connection_actions a
            SET status=CASE WHEN $4::text IS NULL THEN 'approved' ELSE 'declined' END,
                settled_by=$3, settled_at=clock_timestamp(), reason=NULLIF($4, ''),
                approved_until=CASE WHEN $4::text IS NULL THEN clock_timestamp() + make_interval(mins => $5) END
            FROM chat_turns t, connections c
            WHERE a.id=$1 AND a.agent_id=$2 AND a.status='pending' AND t.id=a.turn_id AND c.id=a.connection_id
            RETURNING a.connection_id, a.tool, a.input, c.slug, c.personal, t.actor_id, COALESCE(t.follows_id, t.id) AS \"asked!\"
            ",
            request,
            agent.0,
            person,
            declined,
            APPROVAL_MINUTES,
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(IdentityError::NotFound)?;
        let what = described(&settled.slug, &settled.tool, &settled.input);
        let (kind, message) = match declined {
            None if settled.tool == PUSH => (
                "connection.action_approve",
                format!(
                    "A person approved {what}. Run git push again now; pushes to that repository go through for the next {APPROVAL_MINUTES} minutes."
                ),
            ),
            None => (
                "connection.action_approve",
                format!(
                    "A person approved {what} (request {request}). Run it now with run_approved and that request: it makes exactly the call they approved, once, within the next {APPROVAL_MINUTES} minutes."
                ),
            ),
            Some(reason) => (
                "connection.action_decline",
                format!(
                    "A person declined {what}{}. Do not try it again unless they ask.",
                    Some(reason.trim())
                        .filter(|reason| !reason.is_empty())
                        .map_or_else(String::new, |reason| format!(": {reason}"))
                ),
            ),
        };
        let mut detail = json!({"agent": agent.0, "tool": settled.tool, "request": request});
        if !settled.personal {
            detail["reason"] = json!(declined);
        }
        record(
            &mut *tx,
            &Event::by(person, kind)
                .on(settled.connection_id)
                .detail(detail),
        )
        .await?;
        super::wake(&mut tx, agent).await?;
        sqlx::query!(
            "
            INSERT INTO chat_turns (conversation_id, actor_id, request_id, message, follows_id)
            VALUES ($1, $2, gen_random_uuid(), $3, $4)
            ",
            agent.0,
            settled.actor_id,
            message,
            settled.asked,
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

/// Uses up an unused approval of exactly this call, or finds a push's still-open approval; jsonb
/// equality ignores key order.
async fn use_approved(
    tx: &mut Transaction<'_, Postgres>,
    agent: AgentId,
    ask: &ActionAsk,
) -> Result<bool, sqlx::Error> {
    let used = sqlx::query_scalar!(
        "
        UPDATE connection_actions SET status=CASE WHEN tool=$5 THEN status ELSE 'used' END
        WHERE id=(
            SELECT id FROM connection_actions
            WHERE agent_id=$1 AND connection_id=$2 AND tool=$3 AND input=$4 AND status='approved'
              AND approved_until > clock_timestamp()
            ORDER BY created_at LIMIT 1 FOR UPDATE
        )
        RETURNING id
        ",
        agent.0,
        ask.connection,
        ask.tool,
        ask.input,
        PUSH,
    )
    .fetch_optional(&mut **tx)
    .await?;
    let Some(used) = used else {
        return Ok(false);
    };
    record(
        &mut **tx,
        &Event::by_agent(agent.0, "connection.action_run")
            .on(ask.connection)
            .detail(json!({"agent": agent.0, "tool": ask.tool, "request": used})),
    )
    .await?;
    Ok(true)
}

/// Records the request; `Ok(true)` when it is new and needs committing.
async fn ask_person(
    tx: &mut Transaction<'_, Postgres>,
    actor: &RuntimeActor,
    ask: &ActionAsk,
) -> Result<Result<bool, String>, IdentityError> {
    let previous = sqlx::query_scalar!(
        "SELECT agent_id FROM connection_actions WHERE call_id=$1",
        ask.call
    )
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(agent) = previous {
        return Ok((agent == actor.agent.0)
            .then_some(false)
            .ok_or_else(|| "this call id was already used".into()));
    }
    let Some(turn) = running_turn(tx, actor, ask).await? else {
        return Ok(Err(match ask.turn {
            Some(_) => "this turn is no longer running".into(),
            None => "this push is not from a bash call of a running turn".into(),
        }));
    };
    if let Some(refusal) = crowded(tx, actor.agent, ask).await? {
        return Ok(Err(refusal));
    }
    let id = sqlx::query_scalar!(
        "
        INSERT INTO connection_actions (agent_id, connection_id, turn_id, call_id, tool, input)
        VALUES ($1, $2, $3, $4, $5, $6)
        RETURNING id
        ",
        actor.agent.0,
        ask.connection,
        turn,
        ask.call,
        ask.tool,
        ask.input,
    )
    .fetch_one(&mut **tx)
    .await?;
    record(
        &mut **tx,
        &Event::by_agent(actor.agent.0, "connection.action_request")
            .on(ask.connection)
            .detail(json!({"agent": actor.agent.0, "tool": ask.tool, "request": id})),
    )
    .await?;
    Ok(Ok(true))
}

/// Why no more requests may wait: this exact call already does, or too many do.
async fn crowded(
    tx: &mut Transaction<'_, Postgres>,
    agent: AgentId,
    ask: &ActionAsk,
) -> Result<Option<String>, sqlx::Error> {
    let waiting = sqlx::query!(
        "
        SELECT count(*) AS \"all!\", count(*) FILTER (WHERE connection_id=$2 AND tool=$3 AND input=$4) AS \"same!\"
        FROM connection_actions WHERE agent_id=$1 AND status='pending'
        ",
        agent.0,
        ask.connection,
        ask.tool,
        ask.input,
    )
    .fetch_one(&mut **tx)
    .await?;
    if waiting.same > 0 {
        return Ok(Some(
            "this exact call already waits for a person to approve it".into(),
        ));
    }
    if waiting.all >= PENDING {
        return Ok(Some(format!(
            "{PENDING} calls already wait for a person; end this turn and let them settle those first"
        )));
    }
    Ok(None)
}

/// The running turn the call belongs to: the one named, or for a push the turn whose bash call it is.
async fn running_turn(
    tx: &mut Transaction<'_, Postgres>,
    actor: &RuntimeActor,
    ask: &ActionAsk,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "
        SELECT t.id
        FROM chat_turns t
        WHERE t.conversation_id=$1 AND t.status='running' AND t.attempt_id=$2
          AND ($3::uuid = t.id OR ($3::uuid IS NULL AND EXISTS(
              SELECT 1 FROM turn_events e
              WHERE e.turn_id=t.id AND e.payload->>'kind'='tool_call' AND e.payload->>'id'=$4::uuid::text)))
        ",
        actor.agent.0,
        actor.attempt.0,
        ask.turn,
        ask.call,
    )
    .fetch_optional(&mut **tx)
    .await
}

/// What the agent asked for, in its own terms.
fn described(slug: &str, tool: &str, input: &Value) -> String {
    if tool != PUSH {
        return format!("your {slug}__{tool} call");
    }
    format!("pushing to {}", input["repo"].as_str().unwrap_or("GitHub"))
}
