-- Sends and destructive connector calls, and pushes through shell git, wait for a person unless the
-- connection runs freely (docs/adr/identity.md#a-person-approves-sends-and-deletes). Existing
-- connections ask too: the user chose approval by default on 2026-12-05.
ALTER TABLE connections ADD COLUMN free boolean NOT NULL DEFAULT false;

CREATE TABLE connection_actions (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    agent_id uuid NOT NULL REFERENCES agents(id),
    connection_id uuid NOT NULL REFERENCES connections(id) ON DELETE CASCADE,
    turn_id uuid NOT NULL REFERENCES chat_turns(id),
    call_id uuid NOT NULL UNIQUE,
    -- A connector tool's name, or git_push.
    tool text NOT NULL CHECK (octet_length(tool) BETWEEN 1 AND 64),
    input jsonb NOT NULL CHECK (jsonb_typeof(input) = 'object'),
    status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'approved', 'declined', 'used')),
    settled_by uuid REFERENCES human_accounts(id),
    settled_at timestamptz,
    reason text CHECK (octet_length(reason) <= 2048),
    approved_until timestamptz,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK ((status = 'pending') = (settled_at IS NULL)),
    CHECK ((status IN ('approved', 'used')) = (approved_until IS NOT NULL))
);
CREATE INDEX connection_actions_open ON connection_actions(agent_id, status) WHERE status IN ('pending', 'approved');
CREATE INDEX connection_actions_turn ON connection_actions(turn_id);
