-- What an administrator may do to anyone's agent, next to the people who manage it: see its status,
-- usage and cost, cap its budget, and start, stop or retire it. Never its content: that takes a
-- grant in effective_human_grants, which being an administrator does not give.
CREATE FUNCTION may_operate(person uuid, agent uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS(SELECT 1 FROM human_accounts a WHERE a.id = $1 AND a.active AND a.role = 'administrator')
        OR EXISTS(SELECT 1 FROM effective_human_grants p
            WHERE p.actor_id = $1 AND p.scope_kind = 'agent' AND p.scope_id = $2 AND p.capability = 'agent.manage')
$$;

-- Who put the agent in the room. Making its owner run the room must not vouch for a seat they never
-- gave, so only this person and the room's owner do.
ALTER TABLE room_members ADD COLUMN added_by uuid REFERENCES human_accounts(id);
UPDATE room_members m SET added_by = (
    SELECT k.actor_id FROM effective_human_grants k
    JOIN effective_human_grants s ON s.actor_id = k.actor_id AND s.scope_kind = 'conversation'
        AND s.scope_id = m.agent_id AND s.capability = 'conversation.send'
    WHERE k.scope_kind = 'room' AND k.scope_id = m.room_id AND k.capability = 'room.manage'
    ORDER BY k.actor_id = (SELECT created_by FROM agents WHERE id = m.agent_id) DESC, k.actor_id LIMIT 1);

-- The turn whose request this one reports on, such as a finished login: it runs on that turn's authority.
ALTER TABLE chat_turns ADD COLUMN follows_id uuid REFERENCES chat_turns(id);

-- An agent answers in a room, and is told a team's text, only while the owner of that room or team,
-- or whoever seated it and still runs the room, could ask it directly. Rooms and teams from when
-- administrators could seat anyone's agent stop reaching it, and so does one whose share was
-- withdrawn; both work again when shared.
CREATE FUNCTION sits_in_room(agent uuid, room uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS(
        SELECT 1 FROM rooms r JOIN agents g ON g.id = $1
        LEFT JOIN room_members b ON b.room_id = r.id AND b.agent_id = g.id
        WHERE r.id = $2 AND (r.task OR g.created_by = r.created_by OR EXISTS(
            SELECT 1 FROM effective_human_grants m
            JOIN effective_human_grants s ON s.actor_id = m.actor_id AND s.scope_kind = 'conversation'
                AND s.scope_id = g.id AND s.capability = 'conversation.send'
            WHERE m.actor_id IN (r.created_by, b.added_by)
                AND m.scope_kind = 'room' AND m.scope_id = r.id AND m.capability = 'room.manage')))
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
