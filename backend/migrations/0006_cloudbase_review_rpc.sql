-- Shared PG lifecycle and review operations. Every function validates the
-- gateway role and the LetsOrder session before accessing business rows.

CREATE OR REPLACE FUNCTION public.letsorder_gathering_lock(
  p_token text, p_gathering_id text, p_log_id text
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text; v_role text; v_gathering gatherings%ROWTYPE;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.id, u.role INTO v_user_id, v_role FROM auth_sessions s
    JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_id IS NULL THEN RETURN jsonb_build_object('error', 'unauthorized'); END IF;
  SELECT * INTO v_gathering FROM gatherings WHERE id = p_gathering_id FOR UPDATE;
  IF NOT FOUND THEN RETURN jsonb_build_object('error', 'not_found'); END IF;
  IF v_role != 'admin' AND NOT EXISTS (
    SELECT 1 FROM participants WHERE gathering_id = p_gathering_id
      AND user_id = v_user_id AND role = 'host') THEN
    RETURN jsonb_build_object('error', 'forbidden');
  END IF;
  IF v_gathering.status = 'archived' THEN
    RETURN jsonb_build_object('error', 'archived_gathering');
  END IF;
  IF v_gathering.status != 'active' OR v_gathering.is_locked THEN
    RETURN jsonb_build_object('error', 'already_locked');
  END IF;
  UPDATE gatherings SET status = 'locked', is_locked = true, expires_at = now(),
    locked_at = now(), updated_at = now() WHERE id = p_gathering_id
    RETURNING * INTO v_gathering;
  INSERT INTO activity_logs (id, gathering_id, action, target_type, target_id)
    VALUES (p_log_id, p_gathering_id, 'gathering_locked', 'gathering', p_gathering_id);
  RETURN to_jsonb(v_gathering);
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_gathering_participants(
  p_token text, p_gathering_id text
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text; v_role text; v_result jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.id, u.role INTO v_user_id, v_role FROM auth_sessions s
    JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_id IS NULL THEN RETURN jsonb_build_object('error', 'unauthorized'); END IF;
  IF NOT EXISTS (SELECT 1 FROM gatherings WHERE id = p_gathering_id) THEN
    RETURN jsonb_build_object('error', 'not_found');
  END IF;
  IF v_role != 'admin' AND NOT EXISTS (
    SELECT 1 FROM participants WHERE gathering_id = p_gathering_id AND user_id = v_user_id) THEN
    RETURN jsonb_build_object('error', 'forbidden');
  END IF;
  SELECT COALESCE(jsonb_agg(to_jsonb(p) - 'access_token_hash'
    ORDER BY COALESCE(p.last_menu_activity_at, p.joined_at) DESC), '[]'::jsonb)
    INTO v_result FROM participants p LEFT JOIN users u ON u.id = p.user_id
    WHERE p.gathering_id = p_gathering_id AND p.display_name != 'suite-admin'
      AND COALESCE(u.role, '') != 'admin';
  RETURN v_result;
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_gathering_activity_logs(
  p_token text, p_gathering_id text
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text; v_role text; v_result jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.id, u.role INTO v_user_id, v_role FROM auth_sessions s
    JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_id IS NULL THEN RETURN jsonb_build_object('error', 'unauthorized'); END IF;
  IF NOT EXISTS (SELECT 1 FROM gatherings WHERE id = p_gathering_id) THEN
    RETURN jsonb_build_object('error', 'not_found');
  END IF;
  IF v_role != 'admin' AND NOT EXISTS (
    SELECT 1 FROM participants WHERE gathering_id = p_gathering_id AND user_id = v_user_id) THEN
    RETURN jsonb_build_object('error', 'forbidden');
  END IF;
  SELECT COALESCE(jsonb_agg(to_jsonb(a) ORDER BY a.created_at DESC), '[]'::jsonb)
    INTO v_result FROM activity_logs a WHERE a.gathering_id = p_gathering_id;
  RETURN v_result;
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_rating_list(p_token text, p_gathering_id text)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text; v_role text; v_participant_id text;
        v_gathering gatherings%ROWTYPE; v_result jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.id, u.role INTO v_user_id, v_role FROM auth_sessions s
    JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_id IS NULL THEN RETURN jsonb_build_object('error', 'unauthorized'); END IF;
  SELECT * INTO v_gathering FROM gatherings WHERE id = p_gathering_id;
  IF NOT FOUND THEN RETURN jsonb_build_object('error', 'not_found'); END IF;
  SELECT id INTO v_participant_id FROM participants
    WHERE gathering_id = p_gathering_id AND user_id = v_user_id;
  IF v_role != 'admin' AND v_participant_id IS NULL THEN
    RETURN jsonb_build_object('error', 'forbidden');
  END IF;
  IF v_gathering.status != 'archived'
     AND NOT (v_gathering.status = 'locked' AND v_gathering.is_locked) THEN
    RETURN jsonb_build_object('error', 'forbidden');
  END IF;
  SELECT COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.created_at), '[]'::jsonb)
    INTO v_result FROM (
      SELECT m.id AS menu_item_id, m.created_at,
             avg(r.rating)::double precision AS average_rating,
             count(r.id) AS rating_count,
             max(CASE WHEN r.participant_id = v_participant_id THEN r.rating END) AS my_rating
        FROM menu_items m LEFT JOIN menu_item_ratings r ON r.menu_item_id = m.id
        WHERE m.gathering_id = p_gathering_id
        GROUP BY m.id
    ) x;
  RETURN (SELECT COALESCE(jsonb_agg(value - 'created_at'), '[]'::jsonb)
          FROM jsonb_array_elements(v_result) value);
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_rating_rate(
  p_token text, p_item_id text, p_rating bigint, p_rating_id text, p_log_id text
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text; v_participant_id text; v_item menu_items%ROWTYPE;
        v_gathering gatherings%ROWTYPE; v_result jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  IF p_rating < 1 OR p_rating > 5 THEN
    RETURN jsonb_build_object('error', 'invalid_rating');
  END IF;
  SELECT u.id INTO v_user_id FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_id IS NULL THEN RETURN jsonb_build_object('error', 'unauthorized'); END IF;
  SELECT * INTO v_item FROM menu_items WHERE id = p_item_id;
  IF NOT FOUND THEN RETURN jsonb_build_object('error', 'not_found'); END IF;
  SELECT * INTO v_gathering FROM gatherings WHERE id = v_item.gathering_id FOR UPDATE;
  SELECT id INTO v_participant_id FROM participants
    WHERE gathering_id = v_item.gathering_id AND user_id = v_user_id;
  IF v_participant_id IS NULL OR v_gathering.status != 'locked'
     OR NOT v_gathering.is_locked THEN
    RETURN jsonb_build_object('error', 'forbidden');
  END IF;
  INSERT INTO menu_item_ratings (id, menu_item_id, participant_id, rating)
    VALUES (p_rating_id, p_item_id, v_participant_id, p_rating)
    ON CONFLICT (menu_item_id, participant_id) DO UPDATE
      SET rating = EXCLUDED.rating, updated_at = now();
  INSERT INTO activity_logs (id, gathering_id, actor_id, action, target_type, target_id, detail)
    VALUES (p_log_id, v_item.gathering_id, v_participant_id,
            'menu_item_rated', 'menu_item', p_item_id,
            jsonb_build_object('rating', p_rating)::text);
  SELECT jsonb_build_object('menu_item_id', p_item_id,
    'average_rating', avg(rating)::double precision,
    'rating_count', count(*),
    'my_rating', max(CASE WHEN participant_id = v_participant_id THEN rating END))
    INTO v_result FROM menu_item_ratings WHERE menu_item_id = p_item_id;
  RETURN v_result;
END;
$$;
