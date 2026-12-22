-- What an administrator may do to anyone's agent, next to the people who manage it: see its status,
-- usage and cost, cap its budget, and start, stop or retire it. Never its content: that takes a
-- grant in effective_human_grants, which being an administrator does not give.
CREATE FUNCTION may_operate(person uuid, agent uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS(SELECT 1 FROM human_accounts a WHERE a.id = $1 AND a.active AND a.role = 'administrator')
        OR EXISTS(SELECT 1 FROM effective_human_grants p
            WHERE p.actor_id = $1 AND p.scope_kind = 'agent' AND p.scope_id = $2 AND p.capability = 'agent.manage')
$$;

-- An agent answers in a room, and is told a team's text, only while somebody who runs that room or
-- team could still ask it directly. Rooms and teams from when administrators could seat anyone's
-- agent stop reaching it, and so does one whose share was withdrawn; both work again when shared.
CREATE FUNCTION sits_in_room(agent uuid, room uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS(
        SELECT 1 FROM rooms r JOIN agents g ON g.id = $1
        WHERE r.id = $2 AND (r.task OR g.created_by = r.created_by OR EXISTS(
            SELECT 1 FROM effective_human_grants m
            JOIN effective_human_grants s ON s.actor_id = m.actor_id AND s.scope_kind = 'conversation'
                AND s.scope_id = g.id AND s.capability = 'conversation.send'
            WHERE m.scope_kind = 'room' AND m.scope_id = r.id AND m.capability = 'room.manage')))
$$;
CREATE FUNCTION sits_in_team(agent uuid, team uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS(
        SELECT 1 FROM teams t JOIN agents g ON g.id = $1
        WHERE t.id = $2 AND (g.created_by = t.created_by OR EXISTS(
            SELECT 1 FROM effective_human_grants m
            WHERE m.actor_id = t.created_by AND m.scope_kind = 'agent' AND m.scope_id = g.id
                AND m.capability = 'agent.manage')))
$$;

-- Whoever signs in as an auditor reads everything, so only the owner resets one, as for administrators.
CREATE OR REPLACE FUNCTION reset_still_authorized(account uuid, maker uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS(SELECT 1 FROM human_accounts WHERE id = $2 AND active AND role = 'administrator')
       AND ((SELECT role NOT IN ('administrator', 'auditor') FROM human_accounts WHERE id = $1)
            OR $2 = (SELECT owner_id FROM installation WHERE singleton))
$$;
