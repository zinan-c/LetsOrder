-- Remaining gathering lifecycle operations for shared PostgreSQL.

CREATE OR REPLACE FUNCTION public.letsorder_gathering_update_deadline(
  p_token text, p_gathering_id text, p_expires_at timestamptz,
  p_log_id text, p_reopen_log_id text
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text; v_role text; v_before gatherings%ROWTYPE;
        v_after gatherings%ROWTYPE; v_should_lock boolean;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.id, u.role INTO v_user_id, v_role FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_id IS NULL THEN RETURN jsonb_build_object('error', 'unauthorized'); END IF;
  SELECT * INTO v_before FROM gatherings WHERE id = p_gathering_id FOR UPDATE;
  IF NOT FOUND THEN RETURN jsonb_build_object('error', 'not_found'); END IF;
  IF v_role != 'admin' AND NOT EXISTS (
    SELECT 1 FROM participants WHERE gathering_id = p_gathering_id
      AND user_id = v_user_id AND role = 'host') THEN
    RETURN jsonb_build_object('error', 'forbidden');
  END IF;
  IF v_before.status = 'archived' THEN
    RETURN jsonb_build_object('error', 'archived_gathering');
  END IF;
  v_should_lock := p_expires_at <= now();
  UPDATE gatherings SET expires_at = p_expires_at,
    status = CASE WHEN v_should_lock THEN 'locked' ELSE 'active' END,
    is_locked = v_should_lock,
    locked_at = CASE WHEN v_should_lock THEN COALESCE(locked_at, now()) ELSE NULL END,
    updated_at = now()
    WHERE id = p_gathering_id RETURNING * INTO v_after;
  IF v_before.is_locked AND NOT v_should_lock THEN
    INSERT INTO activity_logs (id, gathering_id, action, target_type, target_id, detail)
      VALUES (p_reopen_log_id, p_gathering_id, 'menu_reopened', 'gathering', p_gathering_id,
        jsonb_build_object('before', to_jsonb(v_before), 'after', to_jsonb(v_after))::text);
  END IF;
  INSERT INTO activity_logs (id, gathering_id, action, target_type, target_id, detail)
    VALUES (p_log_id, p_gathering_id, 'gathering_deadline_updated', 'gathering', p_gathering_id,
      jsonb_build_object('before', to_jsonb(v_before), 'after', to_jsonb(v_after))::text);
  RETURN to_jsonb(v_after);
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_gathering_archive(
  p_token text, p_gathering_id text, p_log_id text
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
  SELECT * INTO v_gathering FROM gatherings WHERE id = p_gathering_id FOR UPDATE;
  IF NOT FOUND THEN RETURN jsonb_build_object('error', 'not_found'); END IF;
  IF v_role != 'admin' AND NOT EXISTS (
    SELECT 1 FROM participants WHERE gathering_id = p_gathering_id
      AND user_id = v_user_id AND role = 'host') THEN
    RETURN jsonb_build_object('error', 'forbidden');
  END IF;
  UPDATE gatherings SET status = 'archived', archived_at = COALESCE(archived_at, now()),
    updated_at = now() WHERE id = p_gathering_id RETURNING * INTO v_gathering;
  INSERT INTO activity_logs (id, gathering_id, action, target_type, target_id)
    VALUES (p_log_id, p_gathering_id, 'gathering_archived', 'gathering', p_gathering_id);
  RETURN to_jsonb(v_gathering);
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_gathering_claim_host(
  p_token text, p_gathering_id text, p_claim_hash text, p_log_id text
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text; v_role text; v_display_name text;
        v_placeholder participants%ROWTYPE; v_existing participants%ROWTYPE;
        v_result jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.id, u.role, u.display_name INTO v_user_id, v_role, v_display_name
    FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_id IS NULL THEN RETURN jsonb_build_object('error', 'unauthorized'); END IF;
  IF v_role = 'admin' OR p_claim_hash IS NULL OR p_claim_hash = '' THEN
    RETURN jsonb_build_object('error', 'forbidden');
  END IF;
  PERFORM 1 FROM gatherings WHERE id = p_gathering_id FOR UPDATE;
  IF NOT FOUND THEN RETURN jsonb_build_object('error', 'not_found'); END IF;
  SELECT * INTO v_placeholder FROM participants WHERE gathering_id = p_gathering_id
    AND role = 'host' AND user_id IS NULL AND access_token_hash = p_claim_hash FOR UPDATE;
  IF NOT FOUND THEN RETURN jsonb_build_object('error', 'invalid_claim'); END IF;
  SELECT * INTO v_existing FROM participants WHERE gathering_id = p_gathering_id
    AND user_id = v_user_id FOR UPDATE;
  IF FOUND THEN
    UPDATE participants SET role = 'host', display_name = v_display_name, updated_at = now()
      WHERE id = v_existing.id RETURNING to_jsonb(participants.*) - 'access_token_hash' INTO v_result;
    UPDATE activity_logs SET actor_id = v_existing.id WHERE actor_id = v_placeholder.id;
    DELETE FROM participants WHERE id = v_placeholder.id;
  ELSE
    UPDATE participants SET user_id = v_user_id, display_name = v_display_name,
      access_token_hash = '', updated_at = now() WHERE id = v_placeholder.id
      RETURNING to_jsonb(participants.*) - 'access_token_hash' INTO v_result;
  END IF;
  INSERT INTO activity_logs (id, gathering_id, actor_id, action, target_type, target_id)
    VALUES (p_log_id, p_gathering_id, v_result->>'id', 'host_claimed',
            'participant', v_result->>'id');
  RETURN v_result;
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_gathering_lock_expired(p_limit integer)
RETURNS integer LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_gathering_id text; v_count integer := 0;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  FOR v_gathering_id IN
    SELECT id FROM gatherings WHERE status = 'active' AND NOT is_locked
      AND expires_at <= now() ORDER BY expires_at LIMIT LEAST(GREATEST(p_limit, 0), 100)
      FOR UPDATE SKIP LOCKED
  LOOP
    UPDATE gatherings SET status = 'locked', is_locked = true,
      locked_at = COALESCE(locked_at, now()), updated_at = now()
      WHERE id = v_gathering_id AND status = 'active' AND NOT is_locked;
    IF FOUND THEN
      INSERT INTO activity_logs (id, gathering_id, action, target_type, target_id, detail)
        VALUES (gen_random_uuid()::text, v_gathering_id, 'gathering_auto_locked',
                'gathering', v_gathering_id, 'auto locked at ' || now()::text);
      v_count := v_count + 1;
    END IF;
  END LOOP;
  RETURN v_count;
END;
$$;
