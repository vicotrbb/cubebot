-- A secret may name the one host an agent's apps send it to.
ALTER TABLE vault_items DROP CONSTRAINT vault_items_check1;
ALTER TABLE vault_items ADD CHECK (kind = 'login' OR (username IS NULL AND (kind = 'secret' OR site IS NULL)));
