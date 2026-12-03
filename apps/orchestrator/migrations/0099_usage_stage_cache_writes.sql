-- Which model call of a turn a response paid for, and how much of its input the provider wrote to
-- its prompt cache (docs/adr/agents.md#agent-usage-and-monthly-budgets). Writes are already part of
-- input_tokens. Dream and coordinator rows have no stage; their kind says what they were.
ALTER TABLE usage_events
    ADD COLUMN stage text CHECK (stage IN ('reply', 'review', 'memory', 'summary')),
    ADD COLUMN cache_write_tokens bigint NOT NULL DEFAULT 0 CHECK (cache_write_tokens >= 0);

-- Earlier turns named their stage in the ledger; usage from before stages existed was a reply.
UPDATE usage_events u
SET stage = COALESCE(e.payload->>'stage', 'reply')
FROM turn_events e
WHERE u.kind = 'turn' AND e.turn_id = u.turn_id AND e.sequence = u.event_sequence;
