-- When the running attempt took the turn, so an exported agent run starts where the work did.
ALTER TABLE chat_turns ADD COLUMN claimed_at timestamptz;
