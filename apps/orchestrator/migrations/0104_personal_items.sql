-- MCP servers and vault items may belong to one person, as connections do: only agents their owner
-- manages and chose may use them. What exists stays shared.
ALTER TABLE mcp_servers
    ADD COLUMN personal boolean NOT NULL DEFAULT false,
    ADD COLUMN paused uuid[] NOT NULL DEFAULT '{}',
    ADD COLUMN paused_at timestamptz,
    -- An OAuth sign-in (docs/adr/identity.md#mcp-servers-sign-in-with-oauth): where it renews, which is
    -- not secret, and its tokens, sealed. Times are empty for a token that does not lapse or renew.
    ADD COLUMN oauth jsonb,
    ADD COLUMN oauth_credential bytea,
    ADD COLUMN expires_at timestamptz,
    ADD COLUMN refresh_after timestamptz,
    ADD COLUMN problem text,
    ADD CONSTRAINT mcp_servers_personal_explicit CHECK (NOT personal OR access->>'mode' = 'explicit_grants'),
    ADD CONSTRAINT mcp_servers_oauth CHECK (
        (oauth IS NULL) = (oauth_credential IS NULL) AND (oauth IS NULL OR transport = 'http')
        AND (oauth IS NOT NULL OR (expires_at IS NULL AND refresh_after IS NULL AND problem IS NULL))),
    DROP CONSTRAINT mcp_servers_name_key;
CREATE UNIQUE INDEX mcp_servers_shared_name ON mcp_servers (name) WHERE NOT personal;
CREATE UNIQUE INDEX mcp_servers_personal_name ON mcp_servers (created_by, name) WHERE personal;
CREATE INDEX mcp_servers_refresh ON mcp_servers (refresh_after) WHERE refresh_after IS NOT NULL;

ALTER TABLE vault_items
    ADD COLUMN personal boolean NOT NULL DEFAULT false,
    ADD COLUMN paused uuid[] NOT NULL DEFAULT '{}',
    ADD COLUMN paused_at timestamptz,
    ADD CONSTRAINT vault_items_personal_explicit CHECK (
        NOT personal OR (agent_id IS NULL AND created_by IS NOT NULL AND access->>'mode' = 'explicit_grants')),
    DROP CONSTRAINT vault_items_agent_id_name_key;
CREATE UNIQUE INDEX vault_items_agent_name ON vault_items (agent_id, name) WHERE agent_id IS NOT NULL;
CREATE UNIQUE INDEX vault_items_shared_name ON vault_items (name) WHERE agent_id IS NULL AND NOT personal;
CREATE UNIQUE INDEX vault_items_personal_name ON vault_items (created_by, name) WHERE personal;

-- The MCP servers an agent may use. Tools carry their server's name, so of several with one name only
-- one is used: the shared one, then the oldest.
CREATE FUNCTION agent_mcp_servers(agent uuid) RETURNS TABLE (id uuid, name text, used boolean)
LANGUAGE sql STABLE AS $$
    SELECT s.id, s.name, row_number() OVER (PARTITION BY s.name ORDER BY s.personal, s.created_at, s.id) = 1
    FROM mcp_servers s WHERE agent_may_use(s.access, s.personal, s.created_by, $1)
$$;

-- The vault items an agent may use: its own, the shared and people's personal ones. Apps ask for
-- secrets by name, so of several with one name only one is used, in that order.
CREATE FUNCTION agent_vault_items(agent uuid) RETURNS TABLE (id uuid, name text, kind text, used boolean)
LANGUAGE sql STABLE AS $$
    SELECT v.id, v.name, v.kind, v.kind <> 'secret' OR
        row_number() OVER (PARTITION BY v.kind, v.name ORDER BY v.agent_id IS NULL, v.personal, v.created_at, v.id) = 1
    FROM vault_items v
    WHERE v.agent_id = $1 OR (v.agent_id IS NULL AND agent_may_use(v.access, v.personal, v.created_by, $1))
$$;
