-- The B1 accounts for resp_bench --pg (docs/DIRECTION_COMPARISON_PLAN.md 4.2):
-- 16-byte keys, 200-byte values (8-byte balance + 192 bytes of padding).
CREATE TABLE acct (k bytea PRIMARY KEY, bal bigint NOT NULL, pad bytea NOT NULL);

-- Locks both rows in key order, so concurrent transfers cannot deadlock.
CREATE FUNCTION xfer(src bytea, dst bytea, amt bigint) RETURNS text LANGUAGE plpgsql AS $$
DECLARE
  b bigint;
  n int;
BEGIN
  IF src = dst THEN
    RETURN 'SAMEACCOUNT';
  END IF;
  PERFORM 1 FROM acct WHERE k IN (src, dst) ORDER BY k FOR UPDATE;
  GET DIAGNOSTICS n = ROW_COUNT;
  IF n < 2 THEN
    RETURN 'NOACCOUNT';
  END IF;
  SELECT bal INTO b FROM acct WHERE k = src;
  IF b < amt THEN
    RETURN 'NOFUNDS';
  END IF;
  UPDATE acct SET bal = bal - amt WHERE k = src;
  UPDATE acct SET bal = bal + amt WHERE k = dst;
  RETURN 'OK';
END
$$;
