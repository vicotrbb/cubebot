-- Who wrote a turn's message, by login. Empty where nobody did as it stands: what an agent, a routine
-- or a wake sent for them, a report on an earlier request, and what someone without access to the
-- agent said in a meeting, which runs for the meeting's owner.
CREATE FUNCTION turn_sender(t chat_turns) RETURNS text
LANGUAGE sql STABLE AS $$
    SELECT CASE WHEN t.parent_turn_id IS NULL AND t.origin IS NULL AND t.follows_id IS NULL
            AND NOT t.meeting_summary AND NOT (t.meeting_id IS NOT NULL AND t.talk_only)
            AND NOT EXISTS(SELECT 1 FROM broadcasts b WHERE b.id = t.broadcast_id AND b.agent_id IS NOT NULL)
        THEN (SELECT login FROM human_accounts WHERE id = t.actor_id) ELSE '' END
$$;
