//! Hard ceilings on one turn and on the run it belongs to. Past one the turn pauses with its
//! progress kept; a person's retry gives the turn and its run a fresh allowance.
use sqlx::{Postgres, Transaction};
use std::sync::LazyLock;
use uuid::Uuid;

struct Ceilings {
    calls: f64,
    seconds: f64,
    tokens: f64,
    cost: f64,
    run_tokens: f64,
    run_cost: f64,
}

/// Generous by default: above every turn and run the first installation recorded, so only a
/// runaway reaches them.
static CEILINGS: LazyLock<Ceilings> = LazyLock::new(|| Ceilings {
    calls: limit("CUBEBOT_TURN_MODEL_CALLS", 200.0),
    seconds: limit("CUBEBOT_TURN_MINUTES", 120.0) * 60.0,
    tokens: limit("CUBEBOT_TURN_TOKENS", 40e6),
    cost: limit("CUBEBOT_TURN_COST_USD", 15.0),
    run_tokens: limit("CUBEBOT_RUN_TOKENS", 100e6),
    run_cost: limit("CUBEBOT_RUN_COST_USD", 40.0),
});

fn limit(name: &str, default: f64) -> f64 {
    let Ok(set) = std::env::var(name) else {
        return default;
    };
    match set.parse::<f64>() {
        Ok(value) if value.is_finite() && value > 0.0 => value,
        _ => {
            tracing::warn!(
                name,
                set,
                default,
                "ignored a ceiling that is not a positive number"
            );
            default
        }
    }
}

/// The turn's use since it last started running, and its run's since the run's last retry.
#[derive(Default)]
struct Spent {
    calls: i64,
    seconds: f64,
    tokens: i64,
    cost: f64,
    run_tokens: i64,
    run_cost: f64,
}

/// The waiting reason for the first ceiling reached, if any.
fn over(ceilings: &Ceilings, spent: &Spent) -> Option<&'static str> {
    [
        (spent.calls as f64 >= ceilings.calls, "turn_calls"),
        (spent.seconds >= ceilings.seconds, "turn_time"),
        (spent.tokens as f64 >= ceilings.tokens, "turn_tokens"),
        (spent.cost >= ceilings.cost, "turn_cost"),
        (spent.run_tokens as f64 >= ceilings.run_tokens, "run_tokens"),
        (spent.run_cost >= ceilings.run_cost, "run_cost"),
    ]
    .into_iter()
    .find_map(|(reached, reason)| reached.then_some(reason))
}

/// A run is the root turn and every turn delegated or messaged under it. Each usage event is one
/// model call. Checked as each one is recorded, so a turn inside a long tool call pauses after it.
pub(super) async fn reached(
    tx: &mut Transaction<'_, Postgres>,
    turn: Uuid,
) -> Result<Option<&'static str>, sqlx::Error> {
    let spent = sqlx::query_as!(
        Spent,
        r#"
        WITH RECURSIVE up AS (
            SELECT id, parent_turn_id FROM chat_turns WHERE id=$1
            UNION ALL
            SELECT t.id, t.parent_turn_id FROM chat_turns t JOIN up ON t.id=up.parent_turn_id
        ), run AS (
            SELECT id FROM up WHERE parent_turn_id IS NULL
            UNION ALL
            SELECT t.id FROM chat_turns t JOIN run ON t.parent_turn_id=run.id
        ), retried AS (
            SELECT COALESCE(max(r.created_at), '-infinity') AS at
            FROM chat_retries r WHERE r.turn_id IN (SELECT id FROM run)
        ), used AS (
            SELECT u.*, u.turn_id=$1 AND u.created_at >= t.status_at AS mine
            FROM usage_events u, chat_turns t, retried
            WHERE t.id=$1 AND u.turn_id IN (SELECT id FROM run) AND u.created_at > retried.at
        )
        SELECT count(*) FILTER (WHERE mine) AS "calls!",
            extract(epoch FROM clock_timestamp() - (SELECT status_at FROM chat_turns WHERE id=$1))::float8 AS "seconds!",
            COALESCE(sum(input_tokens + output_tokens) FILTER (WHERE mine), 0)::bigint AS "tokens!",
            COALESCE(sum(cost_usd) FILTER (WHERE mine), 0)::float8 AS "cost!",
            COALESCE(sum(input_tokens + output_tokens), 0)::bigint AS "run_tokens!",
            COALESCE(sum(cost_usd), 0)::float8 AS "run_cost!"
        FROM used
        "#,
        turn,
    )
    .fetch_one(&mut **tx)
    .await?;
    Ok(over(&CEILINGS, &spent))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CEILINGS: Ceilings = Ceilings {
        calls: 200.0,
        seconds: 7200.0,
        tokens: 40e6,
        cost: 15.0,
        run_tokens: 100e6,
        run_cost: 40.0,
    };

    #[test]
    fn each_ceiling_pauses_with_its_own_reason() {
        let cases = [
            (
                Spent {
                    calls: 200,
                    ..Spent::default()
                },
                "turn_calls",
            ),
            (
                Spent {
                    seconds: 7200.0,
                    ..Spent::default()
                },
                "turn_time",
            ),
            (
                Spent {
                    tokens: 40_000_000,
                    ..Spent::default()
                },
                "turn_tokens",
            ),
            (
                Spent {
                    cost: 15.0,
                    ..Spent::default()
                },
                "turn_cost",
            ),
            (
                Spent {
                    run_tokens: 100_000_000,
                    ..Spent::default()
                },
                "run_tokens",
            ),
            (
                Spent {
                    run_cost: 40.0,
                    ..Spent::default()
                },
                "run_cost",
            ),
        ];
        for (spent, reason) in cases {
            assert_eq!(over(&CEILINGS, &spent), Some(reason));
        }
    }

    #[test]
    fn work_under_every_ceiling_goes_on() {
        let busy = Spent {
            calls: 199,
            seconds: 7199.0,
            tokens: 39_999_999,
            cost: 14.99,
            run_tokens: 99_999_999,
            run_cost: 39.99,
        };
        assert_eq!(over(&CEILINGS, &busy), None);
    }
}
