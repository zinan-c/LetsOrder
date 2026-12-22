-- Apply in CloudBase PostgreSQL SQL editor after 0009.
-- The API key must carry service_role; user authorization is checked from the session.

CREATE OR REPLACE FUNCTION public.letsorder_auth_update_account(
  p_token text, p_display_name text DEFAULT NULL, p_password_hash text DEFAULT NULL
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user users%ROWTYPE;
        v_name text;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.* INTO v_user FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now()) FOR UPDATE OF u;
  IF NOT FOUND THEN RETURN jsonb_build_object('error', 'unauthorized'); END IF;
  IF v_user.username = 'suite-admin' THEN RETURN to_jsonb(v_user) - 'password_hash'; END IF;
  v_name := COALESCE(NULLIF(btrim(p_display_name), ''), v_user.display_name);
  UPDATE users SET display_name = v_name,
    password_hash = COALESCE(p_password_hash, password_hash), updated_at = now()
    WHERE id = v_user.id;
  IF p_password_hash IS NOT NULL THEN
    DELETE FROM auth_sessions WHERE user_id = v_user.id AND token <> p_token;
  END IF;
  UPDATE participants SET display_name = v_name, updated_at = now() WHERE user_id = v_user.id;
  SELECT * INTO v_user FROM users WHERE id = v_user.id;
  RETURN to_jsonb(v_user) - 'password_hash';
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_auth_list_members(p_token text)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_role text;
        v_members jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.role INTO v_role FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_role IS DISTINCT FROM 'admin' THEN RETURN jsonb_build_object('error', 'forbidden'); END IF;
  SELECT COALESCE(jsonb_agg(to_jsonb(member) - 'password_hash' ORDER BY
    CASE WHEN member.role = 'admin' THEN 0 ELSE 1 END,
    lower(member.display_name), member.created_at DESC), '[]'::jsonb)
    INTO v_members FROM users member;
  RETURN v_members;
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_auth_update_member(
  p_token text, p_user_id text, p_display_name text DEFAULT NULL, p_password_hash text DEFAULT NULL
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_role text;
        v_target users%ROWTYPE;
        v_name text;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.role INTO v_role FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_role IS DISTINCT FROM 'admin' THEN RETURN jsonb_build_object('error', 'forbidden'); END IF;
  SELECT * INTO v_target FROM users WHERE id = p_user_id FOR UPDATE;
  IF NOT FOUND THEN RETURN jsonb_build_object('error', 'not_found'); END IF;
  IF v_target.username = 'suite-admin' THEN RETURN to_jsonb(v_target) - 'password_hash'; END IF;
  v_name := COALESCE(NULLIF(btrim(p_display_name), ''), v_target.display_name);
  UPDATE users SET display_name = v_name,
    password_hash = COALESCE(p_password_hash, password_hash), updated_at = now()
    WHERE id = p_user_id;
  IF p_password_hash IS NOT NULL THEN
    DELETE FROM auth_sessions WHERE user_id = p_user_id;
  END IF;
  UPDATE participants SET display_name = v_name, updated_at = now() WHERE user_id = p_user_id;
  SELECT * INTO v_target FROM users WHERE id = p_user_id;
  RETURN to_jsonb(v_target) - 'password_hash';
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_chef_recommendations(
  p_token text, p_chef_name text, p_limit integer DEFAULT 8
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text;
        v_role text;
        v_result jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.id, u.role INTO v_user_id, v_role FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_id IS NULL THEN RETURN jsonb_build_object('error', 'forbidden'); END IF;
  WITH candidate_items AS (
    SELECT m.*, lower(btrim(m.name)) AS dish_key
    FROM menu_items m
    WHERE m.owner_name = btrim(p_chef_name) AND m.status IN ('prepared', 'done')
      AND btrim(m.name) <> ''
      AND (v_role = 'admin' OR EXISTS (
        SELECT 1 FROM participants p WHERE p.gathering_id = m.gathering_id AND p.user_id = v_user_id
      ))
  ), rating_summary AS (
    SELECT c.dish_key, avg(r.rating)::double precision AS average_rating,
      count(r.id) AS rating_count, max(c.updated_at) AS last_made_at
    FROM candidate_items c LEFT JOIN menu_item_ratings r ON r.menu_item_id = c.id
    GROUP BY c.dish_key
  ), latest_items AS (
    SELECT c.*, row_number() OVER (PARTITION BY c.dish_key
      ORDER BY c.updated_at DESC, c.created_at DESC) AS row_number FROM candidate_items c
  ), ranked AS (
    SELECT l.dish_key, l.name, l.category, l.quantity, l.unit, l.reference_url, l.note,
      s.average_rating, s.rating_count, s.last_made_at
    FROM latest_items l JOIN rating_summary s ON s.dish_key = l.dish_key
    WHERE l.row_number = 1
    ORDER BY CASE WHEN s.average_rating IS NULL THEN 1 ELSE 0 END,
      s.average_rating DESC, s.rating_count DESC, s.last_made_at DESC
    LIMIT greatest(1, least(COALESCE(p_limit, 8), 24))
  )
  SELECT COALESCE(jsonb_agg(to_jsonb(ranked) ORDER BY
    CASE WHEN average_rating IS NULL THEN 1 ELSE 0 END,
    average_rating DESC, rating_count DESC, last_made_at DESC), '[]'::jsonb)
    INTO v_result FROM ranked;
  RETURN v_result;
END;
$$;
