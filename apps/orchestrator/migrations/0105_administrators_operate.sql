-- Compiling the updates below takes longer than running them.
SET LOCAL jit = off;

-- What an administrator may do to anyone's agent, next to the people who manage it: see its status,
-- usage and cost, cap its budget, and start, stop or retire it. Never its content: that takes a
-- grant in effective_human_grants, which being an administrator does not give.
CREATE FUNCTION may_operate(person uuid, agent uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS(SELECT 1 FROM human_accounts a WHERE a.id = $1 AND a.active AND a.role = 'administrator')
        OR EXISTS(SELECT 1 FROM effective_human_grants p
            WHERE p.actor_id = $1 AND p.scope_kind = 'agent' AND p.scope_id = $2 AND p.capability = 'agent.manage')
$$;

-- The turn whose request this one reports on, such as a finished login: it runs on that turn's authority.
ALTER TABLE chat_turns ADD COLUMN follows_id uuid REFERENCES chat_turns(id);

-- Whether a person was given something, directly or through a group, whether or not their account is
-- active: what a suspended person set up keeps working for the people it is shared with.
CREATE FUNCTION was_given(person uuid, kind text, scope uuid, wanted text) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS(
        SELECT 1 FROM access_grants p
        WHERE p.scope_kind = $2 AND p.scope_id = $3 AND p.capability = $4 AND p.revoked_at IS NULL
          AND (p.account_id = $1 OR EXISTS(
            SELECT 1 FROM human_team_members m JOIN human_teams t ON t.id = m.team_id AND t.active
            WHERE m.team_id = p.team_id AND m.account_id = $1)))
$$;
-- Managing an agent is enough to seat it in a team, whose room must then answer.
CREATE FUNCTION may_enlist(person uuid, agent uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS(SELECT 1 FROM agents g WHERE g.id = $2 AND g.created_by = $1)
        OR was_given($1, 'agent', $2, 'agent.manage')
$$;
CREATE FUNCTION may_seat(person uuid, agent uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT may_enlist($1, $2) OR was_given($1, 'conversation', $2, 'conversation.send')
$$;

-- Who seated the agent, and answers for it from then on. An earlier release did not say: for a team
-- its owner, and for a room its owner where they may ask the agent, or else someone who runs the room
-- and may, the agent's owner first.
ALTER TABLE team_members ADD COLUMN added_by uuid REFERENCES human_accounts(id);
UPDATE team_members m SET added_by = t.created_by FROM teams t WHERE t.id = m.team_id;
ALTER TABLE room_members ADD COLUMN added_by uuid REFERENCES human_accounts(id);
UPDATE room_members m SET added_by = CASE WHEN may_seat(r.created_by, m.agent_id) THEN r.created_by ELSE COALESCE((
    SELECT k.actor_id FROM effective_human_grants k
    WHERE k.scope_kind = 'room' AND k.scope_id = m.room_id AND k.capability = 'room.manage' AND may_seat(k.actor_id, m.agent_id)
    ORDER BY k.actor_id = (SELECT created_by FROM agents WHERE id = m.agent_id) DESC, k.actor_id LIMIT 1), r.created_by) END
FROM rooms r WHERE r.id = m.room_id;

-- An agent is told a team's text, and answers in a room, only while whoever seated it there still runs
-- that team or room and could ask the agent directly. Rooms and teams from when administrators could
-- seat anyone's agent stop reaching it, and so does one whose share was withdrawn; both work again
-- when shared. A new owner answers only for the seats they give, so none outlives the share it came
-- from. A team's room holds its agents and the managers of the teams under it, on their team's word.
CREATE FUNCTION sits_in_team(agent uuid, team uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS(
        SELECT 1 FROM teams t JOIN team_members b ON b.team_id = t.id AND b.agent_id = $1
        WHERE t.id = $2 AND t.deleted_at IS NULL AND b.added_by = t.created_by AND may_enlist(b.added_by, $1))
$$;
CREATE FUNCTION sits_in_room(agent uuid, room uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS(SELECT 1 FROM rooms r WHERE r.id = $2 AND r.task)
        OR EXISTS(
            SELECT 1 FROM rooms r JOIN room_members b ON b.room_id = r.id AND b.agent_id = $1
            WHERE r.id = $2 AND (b.added_by = r.created_by OR was_given(b.added_by, 'room', r.id, 'room.manage'))
              AND may_seat(b.added_by, $1))
        OR EXISTS(
            SELECT 1 FROM teams p
            JOIN teams t ON t.id = p.id OR t.parent_id = p.id
            JOIN team_members b ON b.team_id = t.id AND b.agent_id = $1 AND (t.id = p.id OR b.reports_to IS NULL)
            WHERE p.room_id = $2 AND p.deleted_at IS NULL AND sits_in_team($1, t.id))
$$;

-- The broadcast an agent was answering when it set itself this wake, on whose authority it then runs.
ALTER TABLE wakes ADD COLUMN follows_id uuid REFERENCES chat_turns(id);
UPDATE wakes w SET follows_id = (
    SELECT t.id FROM (
        SELECT * FROM chat_turns WHERE conversation_id = w.agent_id AND created_at <= w.created_at
        ORDER BY sequence DESC LIMIT 1) t
    WHERE t.actor_id = w.created_by AND t.broadcast_id IS NOT NULL)
WHERE w.set_by = 'agent';

-- Whoever signs in as an auditor reads everything, so only the owner resets one, as for administrators.
CREATE OR REPLACE FUNCTION reset_still_authorized(account uuid, maker uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS(SELECT 1 FROM human_accounts WHERE id = $2 AND active AND role = 'administrator')
       AND ((SELECT role NOT IN ('administrator', 'auditor') FROM human_accounts WHERE id = $1)
            OR $2 = (SELECT owner_id FROM installation WHERE singleton))
$$;
