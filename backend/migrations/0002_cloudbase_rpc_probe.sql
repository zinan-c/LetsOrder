-- Apply this to a CloudBase PG environment through its SQL editor before
-- running the HTTP RPC probe. The function does not read or modify business data.
-- CloudBase's RPC gateway may expose functions regardless of GRANT EXECUTE;
-- this probe deliberately returns only a fixed value and needs no role grants.
CREATE OR REPLACE FUNCTION public.letsorder_rpc_probe()
RETURNS jsonb
LANGUAGE sql
STABLE
AS $$
  SELECT jsonb_build_object('status', 'ok')
$$;
