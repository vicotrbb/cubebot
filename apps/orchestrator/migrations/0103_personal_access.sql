-- Auditors read everything and change nothing: a share or a group they were in before gives them
-- only what reads. Everyone else's grants are unchanged.
CREATE OR REPLACE VIEW effective_human_grants AS
SELECT a.id AS actor_id, g.id, g.scope_kind, g.scope_id, g.capability, g.team_id, 'grant'::text AS source
FROM human_accounts a JOIN access_grants g ON g.account_id = a.id
WHERE a.active AND g.revoked_at IS NULL
  AND (a.role <> 'auditor' OR g.capability IN ('conversation.read', 'memory.read', 'workspace.read', 'browser.view'))
UNION ALL
SELECT a.id, g.id, g.scope_kind, g.scope_id, g.capability, g.team_id, 'group'
FROM human_accounts a
JOIN human_team_members m ON m.account_id = a.id
JOIN human_teams t ON t.id = m.team_id AND t.active
JOIN access_grants g ON g.team_id = t.id
WHERE a.active AND g.revoked_at IS NULL
  AND (a.role <> 'auditor' OR g.capability IN ('conversation.read', 'memory.read', 'workspace.read', 'browser.view'))
UNION ALL
SELECT a.id, NULL::uuid, c.kind, g.id, c.capability, NULL::uuid, 'owner'
FROM human_accounts a
JOIN agents g ON g.created_by = a.id
CROSS JOIN (VALUES
    ('agent', 'agent.manage'), ('agent', 'memory.read'), ('agent', 'memory.edit'),
    ('agent', 'workspace.read'), ('agent', 'workspace.write'), ('agent', 'browser.view'),
    ('agent', 'browser.control'), ('conversation', 'conversation.read'),
    ('conversation', 'conversation.send')
) c(kind, capability)
WHERE a.active AND a.role IN ('administrator', 'member')
UNION ALL
SELECT a.id, NULL::uuid, 'room', r.id, c.capability, NULL::uuid, 'owner'
FROM human_accounts a
JOIN rooms r ON r.created_by = a.id AND NOT r.task
CROSS JOIN (VALUES ('conversation.read'), ('conversation.send'), ('room.manage')) c(capability)
WHERE a.active AND a.role IN ('administrator', 'member')
UNION ALL
SELECT a.id, NULL::uuid, c.kind, g.id, c.capability, NULL::uuid, 'auditor'
FROM human_accounts a
JOIN agents g ON a.role = 'auditor'
CROSS JOIN (VALUES
    ('agent', 'memory.read'), ('agent', 'workspace.read'), ('agent', 'browser.view'),
    ('conversation', 'conversation.read')
) c(kind, capability)
WHERE a.active
UNION ALL
SELECT a.id, NULL::uuid, 'room', r.id, 'conversation.read', NULL::uuid, 'auditor'
FROM human_accounts a
JOIN rooms r ON a.role = 'auditor' AND NOT r.task
WHERE a.active;

-- Whether a person's own accounts may serve an agent: they own it or hold a Manage share of it.
-- Being an administrator does not count.
CREATE FUNCTION personal_usable(owner uuid, agent uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS(SELECT 1 FROM human_accounts o WHERE o.id = $1 AND o.active AND o.role IN ('administrator', 'member'))
       AND EXISTS(SELECT 1 FROM effective_human_grants p
            WHERE p.actor_id = $1 AND p.scope_kind = 'agent' AND p.scope_id = $2 AND p.capability = 'agent.manage')
$$;

-- The one rule for whether an agent may use a connection: every query that lists, picks or hands
-- out a credential asks it.
CREATE FUNCTION agent_may_use(access jsonb, personal boolean, owner uuid, agent uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT ($1->>'mode' = 'all_agents' OR $1->'agents' @> jsonb_build_array($4))
       AND (NOT $2 OR personal_usable($3, $4))
$$;

-- The agents a personal connection was granted to and no longer serves, for its owner to see.
CREATE FUNCTION paused_agents(access jsonb, personal boolean, owner uuid) RETURNS uuid[]
LANGUAGE sql STABLE AS $$
    SELECT CASE WHEN $2 THEN ARRAY(
        SELECT g.id FROM jsonb_array_elements_text($1->'agents') granted(id) JOIN agents g ON g.id = granted.id::uuid
        WHERE g.desired_state <> 'retired' AND NOT personal_usable($3, g.id) ORDER BY g.name, g.id
    ) ELSE '{}' END
$$;

-- The paused agents the owner was last told about, and when; the orchestrator's upkeep compares
-- them with `paused_agents` and Activity shows what it recorded. The grants themselves stay.
ALTER TABLE connections
    ADD COLUMN paused uuid[] NOT NULL DEFAULT '{}',
    ADD COLUMN paused_at timestamptz;
