-- CloudBase shared PG gathering operations. All calls originate in the Rust
-- backend with a server API Key; the browser and mini program never get it.

CREATE OR REPLACE FUNCTION public.letsorder_gathering_create(
  p_token text, p_id text, p_title text, p_description text,
  p_invite_code_base text, p_starts_at timestamptz, p_expires_at timestamptz,
  p_host_id text, p_host_name text, p_host_token_hash text, p_host_token text,
  p_log_id text
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_role text;
        v_invite_code text;
        v_attempt integer;
        v_inserted boolean := false;
        v_gathering jsonb;
        v_host jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.role INTO v_user_role
    FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_role IS DISTINCT FROM 'admin' THEN
    RETURN jsonb_build_object('error', 'forbidden');
  END IF;
  IF btrim(p_title) = '' OR btrim(p_host_name) = '' OR p_invite_code_base = '' THEN
    RETURN jsonb_build_object('error', 'invalid_input');
  END IF;
  FOR v_attempt IN 1..5 LOOP
    v_invite_code := CASE WHEN v_attempt = 1 THEN p_invite_code_base
                          ELSE p_invite_code_base || '-' || v_attempt END;
    INSERT INTO gatherings (id, title, description, invite_code, status, is_locked,
                            starts_at, expires_at)
      VALUES (p_id, btrim(p_title), nullif(btrim(p_description), ''), v_invite_code,
              'active', false, p_starts_at, p_expires_at)
      ON CONFLICT (invite_code) DO NOTHING;
    IF FOUND THEN
      v_inserted := true;
      EXIT;
    END IF;
  END LOOP;
  IF NOT v_inserted THEN
    RETURN jsonb_build_object('error', 'invite_code_conflict');
  END IF;
  INSERT INTO participants (id, gathering_id, display_name, role, access_token_hash)
    VALUES (p_host_id, p_id, btrim(p_host_name), 'host', p_host_token_hash);
  INSERT INTO activity_logs (id, gathering_id, actor_id, actor_name, action, target_type, target_id)
    VALUES (p_log_id, p_id, p_host_id, btrim(p_host_name), 'gathering_created', 'gathering', p_id);
  SELECT to_jsonb(g) INTO v_gathering FROM gatherings g WHERE id = p_id;
  SELECT to_jsonb(p) - 'access_token_hash' INTO v_host FROM participants p WHERE id = p_host_id;
  RETURN jsonb_build_object('gathering', v_gathering, 'host', v_host,
                            'access_token', p_host_token);
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_gathering_list(p_token text, p_active_only boolean)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text;
        v_role text;
        v_result jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.id, u.role INTO v_user_id, v_role
    FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_id IS NULL THEN
    RETURN jsonb_build_object('error', 'unauthorized');
  END IF;
  SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.created_at DESC), '[]'::jsonb)
    INTO v_result FROM (
    SELECT g.id, g.title, g.description, g.invite_code, g.status, g.is_locked,
           g.expires_at, g.created_at, g.updated_at,
           (SELECT count(*) FROM menu_items m WHERE m.gathering_id = g.id) AS item_count,
           (SELECT count(*) FROM menu_items m WHERE m.gathering_id = g.id
             AND m.status = 'prepared') AS prepared_count,
           (SELECT count(*) FROM participants p WHERE p.gathering_id = g.id) AS participant_count
      FROM gatherings g
      WHERE g.status != 'archived'
        AND (NOT p_active_only OR (g.status = 'active' AND NOT g.is_locked
                                   AND g.expires_at > now()))
        AND (v_role = 'admin' OR p_active_only OR EXISTS (
          SELECT 1 FROM participants p WHERE p.gathering_id = g.id AND p.user_id = v_user_id))
    ) x;
  RETURN v_result;
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_gathering_get(p_token text, p_invite_code text)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text;
        v_role text;
        v_gathering jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.id, u.role INTO v_user_id, v_role
    FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_id IS NULL THEN
    RETURN jsonb_build_object('error', 'unauthorized');
  END IF;
  SELECT to_jsonb(g) INTO v_gathering FROM gatherings g
    WHERE g.invite_code = p_invite_code
      AND (v_role = 'admin' OR EXISTS (
        SELECT 1 FROM participants p WHERE p.gathering_id = g.id AND p.user_id = v_user_id));
  IF v_gathering IS NULL THEN
    RETURN jsonb_build_object('error', 'not_found');
  END IF;
  RETURN v_gathering;
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_gathering_join(
  p_token text, p_invite_code text, p_participant_id text
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text;
        v_user_role text;
        v_display_name text;
        v_gathering gatherings%ROWTYPE;
        v_participant jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.id, u.role, u.display_name INTO v_user_id, v_user_role, v_display_name
    FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_id IS NULL THEN
    RETURN jsonb_build_object('error', 'unauthorized');
  END IF;
  SELECT * INTO v_gathering FROM gatherings WHERE invite_code = p_invite_code;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('error', 'not_found');
  END IF;
  IF v_user_role != 'admin' THEN
    INSERT INTO participants (id, gathering_id, user_id, display_name, role, access_token_hash)
      VALUES (p_participant_id, v_gathering.id, v_user_id, v_display_name, 'participant', '')
      ON CONFLICT (gathering_id, user_id) WHERE user_id IS NOT NULL DO NOTHING;
    SELECT to_jsonb(p) - 'access_token_hash' INTO v_participant
      FROM participants p WHERE p.gathering_id = v_gathering.id AND p.user_id = v_user_id;
  END IF;
  RETURN jsonb_build_object('gathering', to_jsonb(v_gathering),
                            'participant', v_participant, 'access_token', '');
END;
$$;
