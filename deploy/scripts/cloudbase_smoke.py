#!/usr/bin/env python3
"""Exercise the CloudBase RPC backend through its HTTP API.

Creates one uniquely named test gathering and account in the configured PG
environment. It intentionally prints no passwords or session tokens.
"""
import argparse
import datetime as dt
import json
import os
import struct
import urllib.error
import urllib.parse
import urllib.request
import uuid
import zlib


def request(base_url, method, path, body=None, token=None, expected=200):
    headers = {}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    data = None
    if body is not None:
        headers["Content-Type"] = "application/json"
        data = json.dumps(body).encode()
    req = urllib.request.Request(base_url + path, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=20) as response:
            status = response.status
            payload = response.read()
    except urllib.error.HTTPError as error:
        status = error.code
        payload = error.read()
    if status != expected:
        # Do not echo response bodies here; they can contain sensitive data.
        raise AssertionError(f"{method} {path}: expected HTTP {expected}, got {status}")
    return json.loads(payload) if payload else None


def photo_bytes():
    def chunk(kind, data):
        return (struct.pack(">I", len(data)) + kind + data +
                struct.pack(">I", zlib.crc32(kind + data) & 0xffffffff))
    ihdr = struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) +
            chunk(b"IDAT", zlib.compress(b"\x00\xff\x00\x00")) +
            chunk(b"IEND", b""))


def upload_test_photo(base, gathering_id, guest_token, admin_token):
    boundary = f"letsorder-smoke-{uuid.uuid4().hex}"
    image = photo_bytes()
    body = (
        f"--{boundary}\r\nContent-Disposition: form-data; name=\"caption\"\r\n\r\n"
        "Smoke photo\r\n"
        f"--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; "
        "filename=\"smoke.png\"\r\nContent-Type: image/png\r\n\r\n"
    ).encode() + image + f"\r\n--{boundary}--\r\n".encode()
    req = urllib.request.Request(
        base + f"/api/gatherings/{gathering_id}/photos",
        data=body,
        headers={
            "Authorization": f"Bearer {guest_token}",
            "Content-Type": f"multipart/form-data; boundary={boundary}",
        },
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=20) as response:
        photo = json.load(response)["photo"]
    assert photo["caption"] == "Smoke photo"
    assert len(request(base, "GET", f"/api/gatherings/{gathering_id}/photos",
                       token=guest_token)["photos"]) == 1
    read_req = urllib.request.Request(base + photo["file_url"],
                                      headers={"Authorization": f"Bearer {guest_token}"})
    with urllib.request.urlopen(read_req, timeout=20) as response:
        assert response.read() == image
    updated = request(base, "PATCH", f"/api/photos/{photo['id']}",
                      {"caption": "Updated smoke photo"}, admin_token)["photo"]
    assert updated["caption"] == "Updated smoke photo"
    request(base, "DELETE", f"/api/photos/{photo['id']}", token=admin_token)
    request(base, "GET", photo["file_url"], token=guest_token, expected=404)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--base-url", default="http://127.0.0.1:18082")
    parser.add_argument("--photos", action="store_true", help="test mounted photo storage")
    args = parser.parse_args()
    password = os.environ["LETSORDER_ADMIN_PASSWORD"]
    base = args.base_url.rstrip("/")
    suffix = uuid.uuid4().hex[:8]
    request(base, "GET", "/ready")

    admin = request(base, "POST", "/api/auth/login", {
        "username": "suite-admin", "password": password,
    })
    admin_token = admin["token"]
    expires_at = (dt.datetime.now(dt.timezone.utc) + dt.timedelta(hours=2)).isoformat()
    created = request(base, "POST", "/api/gatherings", {
        "title": f"CloudBase Smoke {suffix}",
        "description": "Automated shared-PG integration check",
        "host_name": "Smoke Host",
        "starts_at": None,
        "expires_at": expires_at,
    }, admin_token)
    gathering = created["gathering"]
    invite = urllib.parse.quote(gathering["invite_code"], safe="")

    guest = request(base, "POST", "/api/auth/register", {
        "display_name": f"Smoke Guest {suffix}",
        "invite_code": gathering["invite_code"],
    })
    guest_token = guest["token"]
    assert request(base, "GET", "/api/auth/me", token=guest_token)["user"]["id"] == guest["user"]["id"]
    assert any(item["id"] == gathering["id"] for item in
               request(base, "GET", "/api/gatherings", token=guest_token)["gatherings"])
    joined = request(base, "POST", f"/api/gatherings/invite/{invite}/participants", {}, guest_token)
    assert joined["participant"]["id"] == guest["participant"]["id"]
    assert request(base, "GET", f"/api/gatherings/{invite}", token=guest_token)["gathering"]["id"] == gathering["id"]

    path = f"/api/gatherings/{gathering['id']}/menu-items"
    item = request(base, "POST", path, {
        "created_by": guest["participant"]["id"],
        "name": "Smoke test dish", "quantity": 2,
    }, guest_token)["menu_item"]
    assert item["revision"] == 1
    assert len(request(base, "GET", path, token=guest_token)["menu_items"]) == 1
    update = {
        "updated_by": guest["participant"]["id"],
        "expected_revision": 1,
        "name": "Updated smoke test dish",
        "owner_name": f"Smoke Chef {suffix}",
        "status": "done",
    }
    updated = request(base, "PATCH", f"/api/menu-items/{item['id']}", update, guest_token)["menu_item"]
    assert updated["revision"] == 2
    conflict = request(base, "PATCH", f"/api/menu-items/{item['id']}", update, guest_token, 409)
    assert conflict["latest_menu_item"]["revision"] == 2
    recommendations = request(base, "GET",
                              f"/api/chefs/{urllib.parse.quote(update['owner_name'], safe='')}/dish-recommendations",
                              token=guest_token)["recommendations"]
    assert len(recommendations) == 1
    assert recommendations[0]["name"] == update["name"]
    request(base, "GET", "/api/auth/members", token=guest_token, expected=403)
    members = request(base, "GET", "/api/auth/members", token=admin_token)["members"]
    assert any(member["id"] == guest["user"]["id"] for member in members)
    renamed = request(base, "PATCH", "/api/auth/account",
                      {"display_name": f"Smoke Guest Updated {suffix}"}, guest_token)["user"]
    assert renamed["display_name"] == f"Smoke Guest Updated {suffix}"
    managed = request(base, "PATCH", f"/api/auth/members/{guest['user']['id']}",
                      {"display_name": f"Smoke Guest Managed {suffix}"}, admin_token)["member"]
    assert managed["display_name"] == f"Smoke Guest Managed {suffix}"
    assert request(base, "GET", "/api/auth/me", token=guest_token)["user"]["display_name"] == managed["display_name"]
    request(base, "GET", f"/api/gatherings/{gathering['id']}/menu-ratings",
            token=guest_token, expected=403)
    assert len(request(base, "GET", f"/api/gatherings/{gathering['id']}/participants",
                       token=guest_token)["participants"]) == 2
    locked = request(base, "POST", f"/api/gatherings/{gathering['id']}/lock",
                     token=admin_token)["gathering"]
    assert locked["status"] == "locked"
    rating = request(base, "POST", f"/api/menu-items/{item['id']}/rating",
                     {"rating": 4}, guest_token)["rating"]
    assert rating["my_rating"] == 4
    ratings = request(base, "GET", f"/api/gatherings/{gathering['id']}/menu-ratings",
                      token=guest_token)["ratings"]
    assert ratings[0]["rating_count"] == 1
    assert len(request(base, "GET", f"/api/gatherings/{gathering['id']}/activity-logs",
                       token=guest_token)["activity_logs"]) >= 4
    if args.photos:
        upload_test_photo(base, gathering["id"], guest_token, admin_token)
    claimed = request(base, "POST", f"/api/gatherings/{gathering['id']}/host/claim",
                      {"claim_token": created["access_token"]}, guest_token)["participant"]
    assert claimed["role"] == "host"
    request(base, "POST", f"/api/gatherings/{gathering['id']}/host/claim",
            {"claim_token": created["access_token"]}, guest_token, 409)
    reopened = request(base, "PATCH", f"/api/gatherings/{gathering['id']}",
                       {"expires_at": expires_at}, guest_token)["gathering"]
    assert reopened["status"] == "active"
    archived = request(base, "DELETE", f"/api/gatherings/{gathering['id']}",
                       token=guest_token)["gathering"]
    assert archived["status"] == "archived"

    expired = request(base, "POST", "/api/gatherings", {
        "title": f"Expired Smoke {suffix}",
        "host_name": "Smoke Host",
        "expires_at": (dt.datetime.now(dt.timezone.utc) - dt.timedelta(minutes=1)).isoformat(),
    }, admin_token)["gathering"]
    expired_invite = urllib.parse.quote(expired["invite_code"], safe="")
    synced = request(base, "GET", f"/api/gatherings/{expired_invite}",
                     token=admin_token)["gathering"]
    assert synced["status"] == "locked"
    auto_logs = request(base, "GET", f"/api/gatherings/{expired['id']}/activity-logs",
                        token=admin_token)["activity_logs"]
    assert sum(log["action"] == "gathering_auto_locked" for log in auto_logs) == 1
    request(base, "DELETE", f"/api/gatherings/{expired['id']}", token=admin_token)

    logged_in = request(base, "POST", "/api/auth/login", {
        "username": guest["user"]["username"],
        "password": guest["generated_password"],
    })
    assert logged_in["user"]["id"] == guest["user"]["id"]
    request(base, "POST", "/api/auth/logout", token=logged_in["token"], expected=204)
    request(base, "GET", "/api/auth/me", token=logged_in["token"], expected=401)

    print("CloudBase shared-PG HTTP flow passed (auth, account, members, gathering, menu, recommendations, rating, lifecycle" +
          (", photos)" if args.photos else ")"))
    print(f"test gathering id: {gathering['id']}")
    print(f"test invite code: {gathering['invite_code']}")
    print(f"test account id: {guest['user']['id']}")


if __name__ == "__main__":
    main()
