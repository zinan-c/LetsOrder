-- Request-triggered expiry is required on Cloud Run because background timers
-- are not guaranteed to run while the container is idle.
CREATE OR REPLACE FUNCTION public.letsorder_gathering_sync_expired(
  p_token text, p_identifier text, p_by_id boolean, p_log_id text
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text; v_role text; v_gathering gatherings%ROWTYPE;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.id, u.role INTO v_user_id, v_role FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_id IS NULL THEN RETURN jsonb_build_object('error', 'unauthorized'); END IF;
  SELECT * INTO v_gathering FROM gatherings
    WHERE (p_by_id AND id = p_identifier) OR (NOT p_by_id AND invite_code = p_identifier)
    FOR UPDATE;
  IF NOT FOUND THEN RETURN jsonb_build_object('error', 'not_found'); END IF;
  IF v_role != 'admin' AND NOT EXISTS (
    SELECT 1 FROM participants WHERE gathering_id = v_gathering.id AND user_id = v_user_id) THEN
    RETURN jsonb_build_object('error', 'not_found');
  END IF;
  IF v_gathering.status = 'active' AND NOT v_gathering.is_locked
     AND v_gathering.expires_at <= now() THEN
    UPDATE gatherings SET status = 'locked', is_locked = true,
      locked_at = COALESCE(locked_at, now()), updated_at = now()
      WHERE id = v_gathering.id RETURNING * INTO v_gathering;
    INSERT INTO activity_logs (id, gathering_id, action, target_type, target_id, detail)
      VALUES (p_log_id, v_gathering.id, 'gathering_auto_locked',
              'gathering', v_gathering.id, 'auto locked at ' || now()::text);
  END IF;
  RETURN to_jsonb(v_gathering);
END;
$$;
