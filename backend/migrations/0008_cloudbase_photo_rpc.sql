-- Photo metadata and access checks for CloudBase shared PostgreSQL. Binary
-- files live in the private persistent upload mount, never in public storage.

CREATE OR REPLACE FUNCTION public.letsorder_photo_list(p_token text, p_gathering_id text)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text; v_role text; v_gathering gatherings%ROWTYPE; v_result jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.id, u.role INTO v_user_id, v_role FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_id IS NULL THEN RETURN jsonb_build_object('error', 'unauthorized'); END IF;
  SELECT * INTO v_gathering FROM gatherings WHERE id = p_gathering_id;
  IF NOT FOUND THEN RETURN jsonb_build_object('error', 'not_found'); END IF;
  IF v_role != 'admin' AND NOT EXISTS (
    SELECT 1 FROM participants WHERE gathering_id = p_gathering_id AND user_id = v_user_id) THEN
    RETURN jsonb_build_object('error', 'forbidden');
  END IF;
  IF v_gathering.status NOT IN ('locked', 'archived') THEN
    RETURN jsonb_build_object('error', 'forbidden');
  END IF;
  SELECT COALESCE(jsonb_agg(to_jsonb(p) - 'deleted_at' ORDER BY p.created_at DESC), '[]'::jsonb)
    INTO v_result FROM photos p WHERE p.gathering_id = p_gathering_id AND p.deleted_at IS NULL;
  RETURN v_result;
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_photo_create(
  p_token text, p_gathering_id text, p_photo_id text, p_file_url text,
  p_caption text, p_log_id text
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text; v_participant_id text; v_gathering gatherings%ROWTYPE; v_photo jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.id INTO v_user_id FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_id IS NULL THEN RETURN jsonb_build_object('error', 'unauthorized'); END IF;
  SELECT * INTO v_gathering FROM gatherings WHERE id = p_gathering_id FOR UPDATE;
  IF NOT FOUND THEN RETURN jsonb_build_object('error', 'not_found'); END IF;
  SELECT id INTO v_participant_id FROM participants
    WHERE gathering_id = p_gathering_id AND user_id = v_user_id;
  IF v_participant_id IS NULL OR v_gathering.status != 'locked'
     OR NOT v_gathering.is_locked THEN
    RETURN jsonb_build_object('error', 'forbidden');
  END IF;
  IF p_file_url !~ '^/resources/uploads/[0-9a-f]{32}\.(jpg|jpeg|png|webp|gif)$' THEN
    RETURN jsonb_build_object('error', 'invalid_input');
  END IF;
  INSERT INTO photos (id, gathering_id, uploaded_by, file_url, caption)
    VALUES (p_photo_id, p_gathering_id, v_participant_id, p_file_url, p_caption)
    RETURNING to_jsonb(photos.*) - 'deleted_at' INTO v_photo;
  INSERT INTO activity_logs (id, gathering_id, actor_id, action, target_type, target_id, detail)
    VALUES (p_log_id, p_gathering_id, v_participant_id, 'photo_uploaded',
            'photo', p_photo_id, jsonb_build_object('file_url', p_file_url)::text);
  RETURN v_photo;
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_photo_access(p_token text, p_file_url text)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text; v_role text; v_gathering_id text;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.id, u.role INTO v_user_id, v_role FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_id IS NULL THEN RETURN false; END IF;
  SELECT gathering_id INTO v_gathering_id FROM photos
    WHERE file_url = p_file_url AND deleted_at IS NULL;
  IF v_gathering_id IS NULL THEN RETURN false; END IF;
  RETURN v_role = 'admin' OR EXISTS (
    SELECT 1 FROM participants WHERE gathering_id = v_gathering_id AND user_id = v_user_id);
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_photo_update_caption(
  p_token text, p_photo_id text, p_caption text, p_log_id text
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_role text; v_photo photos%ROWTYPE; v_after jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.role INTO v_role FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_role IS DISTINCT FROM 'admin' THEN RETURN jsonb_build_object('error', 'forbidden'); END IF;
  SELECT * INTO v_photo FROM photos WHERE id = p_photo_id AND deleted_at IS NULL FOR UPDATE;
  IF NOT FOUND THEN RETURN jsonb_build_object('error', 'not_found'); END IF;
  UPDATE photos SET caption = COALESCE(nullif(btrim(p_caption), ''), 'Image'), updated_at = now()
    WHERE id = p_photo_id RETURNING to_jsonb(photos.*) - 'deleted_at' INTO v_after;
  INSERT INTO activity_logs (id, gathering_id, action, target_type, target_id, detail)
    VALUES (p_log_id, v_photo.gathering_id, 'photo_caption_updated',
            'photo', p_photo_id, 'caption: ' || COALESCE(v_photo.caption, 'Image') ||
            ' -> ' || (v_after->>'caption'));
  RETURN v_after;
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_photo_delete(
  p_token text, p_photo_id text, p_log_id text
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_role text; v_photo photos%ROWTYPE;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.role INTO v_role FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_role IS DISTINCT FROM 'admin' THEN RETURN jsonb_build_object('error', 'forbidden'); END IF;
  SELECT * INTO v_photo FROM photos WHERE id = p_photo_id AND deleted_at IS NULL FOR UPDATE;
  IF NOT FOUND THEN RETURN jsonb_build_object('error', 'not_found'); END IF;
  UPDATE photos SET deleted_at = now(), updated_at = now() WHERE id = p_photo_id;
  INSERT INTO activity_logs (id, gathering_id, action, target_type, target_id, detail)
    VALUES (p_log_id, v_photo.gathering_id, 'photo_deleted', 'photo', p_photo_id,
            'caption: ' || COALESCE(v_photo.caption, 'Image'));
  RETURN to_jsonb(v_photo) - 'deleted_at';
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_photo_deleted_files(p_limit integer)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_result jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT COALESCE(jsonb_agg(to_jsonb(x)), '[]'::jsonb) INTO v_result
    FROM (SELECT id, file_url FROM photos WHERE deleted_at IS NOT NULL
          ORDER BY deleted_at LIMIT LEAST(GREATEST(p_limit, 0), 100)) x;
  RETURN v_result;
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_photo_purge_deleted(p_photo_id text)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  DELETE FROM photos WHERE id = p_photo_id AND deleted_at IS NOT NULL;
  RETURN FOUND;
END;
$$;
