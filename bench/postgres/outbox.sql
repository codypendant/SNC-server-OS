-- The B2 transactional outbox (docs/DIRECTION_COMPARISON_PLAN.md 4.3), on top
-- of schema.sql. A transfer debits the source and queues the credit in one
-- transaction; workers move queued credits into the accounts, each batch in
-- one transaction, so a credit is applied exactly once.
CREATE TABLE outbox (id bigserial PRIMARY KEY, dst bytea NOT NULL, amt bigint NOT NULL);
-- A worker's CALL never ends, so its deletes are never reported to the
-- statistics; vacuum on the clients' inserts instead, so the queue stays small.
ALTER TABLE outbox SET (autovacuum_vacuum_insert_threshold = 1000, autovacuum_vacuum_insert_scale_factor = 0,
                        autovacuum_vacuum_threshold = 1000, autovacuum_vacuum_scale_factor = 0);

CREATE FUNCTION xfer_outbox(src bytea, dst bytea, amt bigint) RETURNS text LANGUAGE plpgsql AS $$
BEGIN
  IF src = dst THEN
    RETURN 'SAMEACCOUNT';
  END IF;
  PERFORM 1 FROM acct WHERE k = dst;
  IF NOT FOUND THEN
    RETURN 'NOACCOUNT';
  END IF;
  UPDATE acct SET bal = bal - amt WHERE k = src AND bal >= amt;
  IF NOT FOUND THEN
    PERFORM 1 FROM acct WHERE k = src;
    RETURN CASE WHEN FOUND THEN 'NOFUNDS' ELSE 'NOACCOUNT' END;
  END IF;
  INSERT INTO outbox (dst, amt) VALUES (dst, amt);
  RETURN 'OK';
END
$$;

-- Runs until cancelled: takes up to batch queued credits (SKIP LOCKED, so
-- workers never wait on each other's rows), applies them in key order (no
-- deadlock between workers), commits; sleeps idle_ms when nothing was queued.
-- Only a synchronous commit keeps a credit invisible until its WAL is flushed
-- (xact.c RecordTransactionCommit), which the settlement probe relies on.
CREATE PROCEDURE outbox_worker(batch int, idle_ms int) LANGUAGE plpgsql AS $$
DECLARE
  ds bytea[];
  am bigint[];
BEGIN
  IF current_setting('synchronous_commit') <> 'on' THEN
    RAISE EXCEPTION 'outbox_worker needs synchronous_commit = on, not %', current_setting('synchronous_commit');
  END IF;
  LOOP
    WITH b AS (
      DELETE FROM outbox WHERE id IN (SELECT id FROM outbox ORDER BY id LIMIT batch FOR UPDATE SKIP LOCKED)
      RETURNING dst, amt)
    SELECT array_agg(dst ORDER BY dst), array_agg(s ORDER BY dst) INTO ds, am
    FROM (SELECT dst, sum(amt)::bigint AS s FROM b GROUP BY dst) g;
    FOR i IN 1 .. coalesce(array_length(ds, 1), 0) LOOP
      UPDATE acct SET bal = bal + am[i] WHERE k = ds[i];
    END LOOP;
    COMMIT;
    IF ds IS NULL THEN
      PERFORM pg_sleep(idle_ms / 1000.0);
    END IF;
  END LOOP;
END
$$;
