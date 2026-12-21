-- Menu writes stay atomic in the database, including revision checks and logs.

CREATE OR REPLACE FUNCTION public.letsorder_menu_list(p_token text, p_gathering_id text)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text;
        v_role text;
        v_items jsonb;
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
  IF NOT EXISTS (SELECT 1 FROM gatherings WHERE id = p_gathering_id) THEN
    RETURN jsonb_build_object('error', 'not_found');
  END IF;
  IF v_role != 'admin' AND NOT EXISTS (
    SELECT 1 FROM participants WHERE gathering_id = p_gathering_id AND user_id = v_user_id) THEN
    RETURN jsonb_build_object('error', 'forbidden');
  END IF;
  SELECT COALESCE(jsonb_agg(to_jsonb(m) ORDER BY m.created_at), '[]'::jsonb)
    INTO v_items FROM menu_items m WHERE m.gathering_id = p_gathering_id;
  RETURN v_items;
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_menu_create(
  p_token text, p_gathering_id text, p_item_id text, p_name text,
  p_category text, p_quantity bigint, p_unit text, p_owner_name text,
  p_reference_url text, p_note text, p_status text, p_log_id text
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text;
        v_participant_id text;
        v_gathering gatherings%ROWTYPE;
        v_item jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.id INTO v_user_id FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_id IS NULL THEN
    RETURN jsonb_build_object('error', 'unauthorized');
  END IF;
  SELECT * INTO v_gathering FROM gatherings WHERE id = p_gathering_id FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('error', 'not_found');
  END IF;
  SELECT id INTO v_participant_id FROM participants
    WHERE gathering_id = p_gathering_id AND user_id = v_user_id;
  IF v_participant_id IS NULL OR v_gathering.status != 'active'
     OR v_gathering.is_locked OR v_gathering.expires_at <= now() THEN
    RETURN jsonb_build_object('error', 'forbidden');
  END IF;
  IF btrim(p_name) = '' OR p_quantity <= 0
     OR p_status NOT IN ('planned', 'prepared', 'done', 'cancelled') THEN
    RETURN jsonb_build_object('error', 'invalid_input');
  END IF;
  INSERT INTO menu_items (id, gathering_id, created_by, name, category, quantity,
                          unit, owner_name, reference_url, note, status)
    VALUES (p_item_id, p_gathering_id, v_participant_id, btrim(p_name),
            nullif(btrim(p_category), ''), p_quantity, nullif(btrim(p_unit), ''),
            nullif(btrim(p_owner_name), ''), nullif(btrim(p_reference_url), ''),
            nullif(btrim(p_note), ''), p_status)
    RETURNING to_jsonb(menu_items.*) INTO v_item;
  INSERT INTO activity_logs (id, gathering_id, actor_id, action, target_type, target_id)
    VALUES (p_log_id, p_gathering_id, v_participant_id,
            'menu_item_created', 'menu_item', p_item_id);
  UPDATE participants SET last_menu_activity_at = now(), updated_at = now()
    WHERE id = v_participant_id;
  RETURN v_item;
END;
$$;

CREATE OR REPLACE FUNCTION public.letsorder_menu_update(
  p_token text, p_item_id text, p_expected_revision bigint,
  p_name text, p_category text, p_quantity bigint, p_unit text,
  p_owner_name text, p_reference_url text, p_note text, p_status text,
  p_log_id text
)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
DECLARE v_user_id text;
        v_participant_id text;
        v_current menu_items%ROWTYPE;
        v_gathering gatherings%ROWTYPE;
        v_item jsonb;
BEGIN
  IF current_setting('request.jwt.claims', true)::jsonb->>'role' IS DISTINCT FROM 'service_role' THEN
    RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
  END IF;
  SELECT u.id INTO v_user_id FROM auth_sessions s JOIN users u ON u.id = s.user_id
    WHERE s.token = p_token AND (s.expires_at IS NULL OR s.expires_at > now());
  IF v_user_id IS NULL THEN
    RETURN jsonb_build_object('error', 'unauthorized');
  END IF;
  SELECT * INTO v_current FROM menu_items WHERE id = p_item_id;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('error', 'not_found');
  END IF;
  SELECT * INTO v_gathering FROM gatherings WHERE id = v_current.gathering_id FOR UPDATE;
  SELECT * INTO v_current FROM menu_items WHERE id = p_item_id FOR UPDATE;
  SELECT id INTO v_participant_id FROM participants
    WHERE gathering_id = v_current.gathering_id AND user_id = v_user_id;
  IF v_participant_id IS NULL OR v_gathering.status != 'active'
     OR v_gathering.is_locked OR v_gathering.expires_at <= now() THEN
    RETURN jsonb_build_object('error', 'forbidden');
  END IF;
  IF p_expected_revision IS NULL THEN
    RETURN jsonb_build_object('error', 'expected_revision_required');
  END IF;
  IF v_current.revision != p_expected_revision THEN
    RETURN jsonb_build_object('error', 'revision_conflict',
                              'latest_menu_item', to_jsonb(v_current));
  END IF;
  IF btrim(COALESCE(p_name, v_current.name)) = ''
     OR COALESCE(p_quantity, v_current.quantity) <= 0
     OR COALESCE(p_status, v_current.status) NOT IN
        ('planned', 'prepared', 'done', 'cancelled') THEN
    RETURN jsonb_build_object('error', 'invalid_input');
  END IF;
  UPDATE menu_items SET updated_by = v_participant_id,
    name = btrim(COALESCE(p_name, v_current.name)),
    category = COALESCE(nullif(btrim(p_category), ''), category),
    quantity = COALESCE(p_quantity, quantity),
    unit = COALESCE(nullif(btrim(p_unit), ''), unit),
    owner_name = COALESCE(nullif(btrim(p_owner_name), ''), owner_name),
    reference_url = COALESCE(nullif(btrim(p_reference_url), ''), reference_url),
    note = COALESCE(nullif(btrim(p_note), ''), note),
    status = COALESCE(p_status, status),
    revision = revision + 1, updated_at = now()
    WHERE id = p_item_id RETURNING to_jsonb(menu_items.*) INTO v_item;
  INSERT INTO activity_logs (id, gathering_id, actor_id, action, target_type, target_id,
                             detail)
    VALUES (p_log_id, v_current.gathering_id, v_participant_id,
            'menu_item_updated', 'menu_item', p_item_id,
            jsonb_build_object('before', to_jsonb(v_current), 'after', v_item)::text);
  UPDATE participants SET last_menu_activity_at = now(), updated_at = now()
    WHERE id = v_participant_id;
  RETURN v_item;
END;
$$;
