-- CloudBase shared PG: apply through the SQL editor or migration CLI.
-- All functions are callable through the gateway regardless of GRANT EXECUTE.
-- Each function explicitly requires the server API Key's service_role claim.

CREATE OR REPLACE FUNCTION public.letsorder_rpc_role_probe()
RETURNS text LANGUAGE sql STABLE SECURITY INVOKER AS $$
  SELECT current_setting('request.jwt.claims', true)::jsonb->>'role'
$$;

CREATE OR REPLACE FUNCTION public.letsorder_auth_lookup(p_username text)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_result jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT jsonb_build_object('id', id, 'password_hash', password_hash)
    INTO v_result FROM users WHERE username = p_username;
  RETURN v_result;
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_auth_create_session(
  p_user_id text, p_token text, p_expires_at timestamptz
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  INSERT INTO auth_sessions (token, user_id, expires_at)
    VALUES (p_token, p_user_id, p_expires_at);
  SELECT to_jsonb(u) - 'password_hash' INTO v_user FROM users u WHERE id = p_user_id;
  RETURN v_user;
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_auth_user_from_token(p_token text)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT to_jsonb(u) - 'password_hash' INTO v_user
    FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  RETURN v_user;
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_auth_logout(p_token text)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  DELETE FROM auth_sessions WHERE token = p_token;
  RETURN true;
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_auth_reconcile_admin(p_password_hash text)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_admin_id text;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  PERFORM pg_advisory_xact_lock(78141001);
  SELECT id INTO v_admin_id FROM users WHERE username = 'suite-admin' FOR UPDATE;
  IF v_admin_id IS NULL THEN
    v_admin_id := '00000000-0000-0000-0000-000000000001';
    INSERT INTO users (id, username, display_name, password_hash, role)
      VALUES (v_admin_id, 'suite-admin', 'suite-admin', p_password_hash, 'admin');
    RETURN false;
  END IF;
  UPDATE users SET display_name = 'suite-admin', password_hash = p_password_hash,
    role = 'admin', updated_at = now() WHERE id = v_admin_id;
  DELETE FROM auth_sessions WHERE user_id = v_admin_id;
  RETURN true;
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_auth_register(
  p_user_id text, p_username_base text, p_display_name text, p_password_hash text,
  p_token text, p_expires_at timestamptz, p_participant_id text,
  p_gathering_id text DEFAULT NULL, p_invite_code text DEFAULT NULL
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_username text := p_username_base;
        v_suffix integer := 2;
        v_gathering_id text := p_gathering_id;
        v_user jsonb;
        v_participant jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  IF btrim(p_display_name) = '' OR p_username_base = '' OR p_username_base = 'suite-admin' THEN
    RAISE EXCEPTION 'invalid registration' USING ERRCODE = '22023';
  END IF;
  IF v_gathering_id IS NULL AND p_invite_code IS NOT NULL THEN
    SELECT id INTO v_gathering_id FROM gatherings WHERE invite_code = p_invite_code;
    IF v_gathering_id IS NULL THEN
      RETURN jsonb_build_object('error', 'gathering_not_found');
    END IF;
  END IF;
  IF v_gathering_id IS NOT NULL
     AND NOT EXISTS (SELECT 1 FROM gatherings WHERE id = v_gathering_id) THEN
    RETURN jsonb_build_object('error', 'gathering_not_found');
  END IF;
  LOOP
    INSERT INTO users (id, username, display_name, password_hash, role)
      VALUES (p_user_id, v_username, p_display_name, p_password_hash, 'user')
      ON CONFLICT (username) DO NOTHING;
    EXIT WHEN FOUND;
    v_username := p_username_base || '-' || v_suffix;
    v_suffix := v_suffix + 1;
  END LOOP;
  IF v_gathering_id IS NOT NULL THEN
    INSERT INTO participants (id, gathering_id, user_id, display_name, role, access_token_hash)
      VALUES (p_participant_id, v_gathering_id, p_user_id, p_display_name, 'participant', '')
      RETURNING to_jsonb(participants.*) - 'access_token_hash' INTO v_participant;
  END IF;
  INSERT INTO auth_sessions (token, user_id, expires_at)
    VALUES (p_token, p_user_id, p_expires_at);
  SELECT to_jsonb(u) - 'password_hash' INTO v_user FROM users u WHERE id = p_user_id;
  RETURN jsonb_build_object('user', v_user, 'token', p_token, 'participant', v_participant);
END;
$$;
