-- Apply this to a CloudBase PG environment through its SQL editor before
-- running the HTTP RPC probe. The function does not read or modify business data.
CREATE OR REPLACE FUNCTION public.letsorder_rpc_probe()
RETURNS jsonb
LANGUAGE sql
STABLE
AS $$
  SELECT jsonb_build_object('status', 'ok')
$$;

REVOKE EXECUTE ON FUNCTION public.letsorder_rpc_probe() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.letsorder_rpc_probe() TO service_role;
