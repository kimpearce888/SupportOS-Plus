#!/usr/bin/env python3
"""Standalone Help Scout mock for driving the REAL packaged binary.

Mirrors the JSON shapes of the end-to-end suite's embedded mock
(crates/app-shell/tests/e2e_full_workflow.rs) so the product's sync
engine, webhook reconciliation and docs sync all see a realistic API.
Every request is appended to /tmp/prod-e2e-mock-hits.jsonl as evidence.
"""
import json
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse, parse_qs, unquote

HITS_PATH = "/tmp/prod-e2e-mock-hits.jsonl"
PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 8800

LOCK = threading.Lock()

def record(method, path, query):
    with LOCK:
        with open(HITS_PATH, "a") as f:
            f.write(json.dumps({
                "ts": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
                "method": method, "path": path, "query": query,
            }) + "\n")

def page(items, key):
    return {
        "_embedded": {key: items},
        "page": {"number": 1, "size": 50, "totalElements": len(items), "totalPages": 1},
    }

CONVS = [
    {"id": 778, "number": 778, "subject": "Login broken", "status": "active",
     "channel": "email", "mailbox_id": 1, "assignee": 42, "customer_id": 900,
     "tags": ["login", "urgent"]},
    {"id": 779, "number": 779, "subject": "Billing address update", "status": "active",
     "channel": "email", "mailbox_id": 2, "assignee": None, "customer_id": 901,
     "tags": ["billing"]},
    {"id": 780, "number": 780, "subject": "Refund for duplicate charge", "status": "pending",
     "channel": "email", "mailbox_id": 2, "assignee": 43, "customer_id": 901,
     "tags": ["billing", "refund"]},
    {"id": 781, "number": 781, "subject": "Chat: login loop", "status": "closed",
     "channel": "chat", "mailbox_id": 1, "assignee": None, "customer_id": 900,
     "tags": ["login"]},
    {"id": 782, "number": 782, "subject": "Export broken", "status": "active",
     "channel": "email", "mailbox_id": 1, "assignee": 43, "customer_id": 900,
     "tags": ["export"]},
]

def conv_json(c):
    return {
        "id": c["id"], "number": c["number"], "type": c["channel"],
        "source": {"type": c["channel"], "via": "customer"},
        "subject": c["subject"],
        "preview": f"{c['subject']} — customer writes in",
        "status": c["status"], "state": "published", "mailboxId": c["mailbox_id"],
        "assignee": ({"id": c["assignee"], "type": "user"} if c["assignee"] else None),
        "primaryCustomer": {"id": c["customer_id"]},
        "createdAt": "2026-12-01T10:00:00Z", "userUpdatedAt": "2026-12-02T10:00:00Z",
        "threads": 2,
        "tags": [{"id": 7, "tag": t} for t in c["tags"]],
    }

def threads_json(conv_id):
    return {
        "_embedded": {"threads": [
            {"id": conv_id * 10 + 1, "type": "customer", "status": "active", "state": "published",
             "body": f"<p>Conversation {conv_id}: the customer describes the problem.</p>",
             "createdByCustomer": {"id": 901 if conv_id % 2 == 0 else 900},
             "createdAt": "2026-12-01T10:00:00Z",
             "to": [{"id": 900, "email": "grace@example.com"}]},
            {"id": conv_id * 10 + 2, "type": "message", "status": "active", "state": "published",
             "body": f"<p>Conversation {conv_id}: we are investigating this now.</p>",
             "createdBy": {"id": 43, "type": "user"},
             "createdAt": "2026-12-01T11:00:00Z"},
        ]},
        "page": {"number": 1, "size": 25, "totalElements": 2, "totalPages": 1},
    }

def customer_900():
    return {
        "id": 900, "firstName": "Grace", "lastName": "Hopper",
        "organization": "Analytical Engines", "organizationId": 5,
        "age": "30-35", "createdAt": "2026-09-01T00:00:00Z",
        "_embedded": {
            "emails": [{"id": 1, "value": "grace@example.com", "type": "home"}],
            "phones": [{"id": 2, "value": "+15550100", "type": "mobile"}],
            "websites": [{"id": 3, "value": "https://analytical.example"}],
            "social_profiles": [{"id": 4, "value": "@grace", "type": "twitter"}],
            "chats": [{"id": 5, "value": "grace.chat", "type": "googlechat"}],
            "address": {"id": 9, "city": "London", "lines": ["12 St James's Square"], "country": "GB"},
            "properties": [
                {"type": "text", "slug": "car", "name": "Car", "value": "Analytical Engine",
                 "text": "Analytical Engine", "source": {"name": "api"}}],
        },
    }

def customer_901():
    return {
        "id": 901, "firstName": "Ada", "lastName": "Customer",
        "organization": "Analytical Engines", "organizationId": 5,
        "createdAt": "2026-09-02T00:00:00Z",
        "_embedded": {
            "emails": [{"id": 11, "value": "ada@example.com", "type": "work"}],
            "phones": [], "websites": [], "social_profiles": [], "chats": [],
            "properties": [],
        },
    }

TOKEN = {"access_token": "cc-token", "token_type": "bearer",
         "expires_in": 7200, "scope": "read write"}

ME = {"id": 42, "firstName": "Kim", "lastName": "Pearce",
      "email": "kim@example.com", "role": "owner", "type": "user",
      "timezone": "Asia/Dhaka", "mention": "kim"}

WEBHOOK_LIST = {
    "_embedded": {"webhooks": [
        {"id": 700, "url": "https://relay.e2e.example/webhook", "state": "enabled",
         "events": [
             "convo.created", "convo.customer.reply.created", "convo.agent.reply.created",
             "customer.created", "customer.updated", "satisfaction.ratings",
             "beacon.chat.created", "beacon.chat.customer.replied", "user.status.changed"]}]},
    "page": {"number": 1, "totalPages": 1},
}

class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def _send(self, status, obj):
        body = json.dumps(obj).encode() if obj is not None else b""
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if body:
            self.wfile.write(body)

    def _read_body(self):
        length = int(self.headers.get("Content-Length") or 0)
        return self.rfile.read(length) if length else b""

    def handle_one(self, method):
        parsed = urlparse(self.path)
        path = parsed.path
        query = parsed.query
        record(method, path, query)
        body = self._read_body() if method in ("POST", "PUT", "PATCH") else b""

        def since():
            for pair in query.split("&"):
                if pair.startswith("modifiedSince="):
                    return unquote(pair[len("modifiedSince="):])
            return None

        if (method, path) == ("POST", "/v2/oauth2/token"):
            return self._send(200, TOKEN)
        if (method, path) == ("GET", "/v2/users/me"):
            return self._send(200, ME)
        if (method, path) == ("GET", "/v2/users"):
            return self._send(200, page([
                {"id": 42, "firstName": "Kim", "lastName": "Pearce",
                 "email": "kim@example.com", "role": "owner", "type": "user",
                 "mention": "kim", "initials": "KP"},
                {"id": 43, "firstName": "Ada", "lastName": "Lovelace",
                 "email": "ada@example.com", "role": "agent", "type": "user",
                 "mention": "ada", "initials": "AL"}], "users"))
        if method == "GET" and path.startswith("/v2/users/") and path.endswith("/status"):
            return self._send(200, {"email": {"status": "active",
                                              "updatedAt": "2026-12-01T00:00:00Z"},
                                    "chat": {"status": "active"}})
        if (method, path) == ("GET", "/v3/system-users"):
            return self._send(200, {"_embedded": {"system_users": [
                {"id": 71, "firstName": "Beacon", "type": "system_user"}]}})
        if (method, path) == ("GET", "/v2/mailboxes"):
            return self._send(200, {"_embedded": {"mailboxes": [
                {"id": 1, "name": "Support", "slug": "support", "email": "support@example.com"},
                {"id": 2, "name": "Billing", "slug": "billing", "email": "billing@example.com"}]}})
        if method == "GET" and path.startswith("/v2/mailboxes/") and path.endswith("/folders"):
            mb = path.split("/")[3]
            folders = [{"id": 11, "name": "Unassigned", "type": "unassigned",
                        "totalCount": 2, "activeCount": 2},
                       {"id": 12, "name": "Mine", "type": "mine",
                        "totalCount": 2, "activeCount": 1}] if mb == "1" else [
                {"id": 13, "name": "Unassigned", "type": "unassigned",
                 "totalCount": 1, "activeCount": 1}]
            return self._send(200, {"_embedded": {"folders": folders}})
        if method == "GET" and path.startswith("/v2/mailboxes/") and path.endswith("/fields"):
            return self._send(200, {"_embedded": {"fields": [
                {"id": 21, "name": "Severity", "type": "dropdown", "required": False,
                 "order": 0, "options": [{"id": 31, "label": "High", "order": 1},
                                          {"id": 32, "label": "Low", "order": 2}]}]},
                "page": {"number": 1, "size": 50, "totalElements": 1, "totalPages": 1}})
        if method == "GET" and path.startswith("/v2/mailboxes/") and path.endswith("/saved-replies"):
            return self._send(200, [
                {"id": 51, "name": "Hello", "preview": "Hi there"},
                {"id": 52, "name": "Chat only", "preview": "Hi from chat",
                 "chatPreview": "Hi from chat"}])
        if method == "GET" and "/saved-replies/" in path:
            rid = path.rsplit("/", 1)[1]
            item = ({"id": 51, "name": "Hello", "text": "Hi there!", "chatText": "Hi there!"}
                    if rid == "51" else
                    {"id": 52, "name": "Chat only", "text": "Hi from chat",
                     "chatText": "Hi from chat"})
            return self._send(200, item)
        if (method, path) == ("GET", "/v2/tags"):
            return self._send(200, page([
                {"id": 81, "slug": "login", "name": "login"},
                {"id": 82, "slug": "urgent", "name": "urgent"},
                {"id": 83, "slug": "billing", "name": "billing"}], "tags"))
        if (method, path) == ("GET", "/v2/teams"):
            return self._send(200, page([
                {"id": 61, "name": "Tier 1", "initials": "T1", "mention": "tier1"}], "teams"))
        if (method, path) == ("GET", "/v2/teams/61/members"):
            return self._send(200, page([{"id": 42}, {"id": 43}], "users"))
        if (method, path) == ("GET", "/v2/workflows"):
            return self._send(200, page([
                {"id": 91, "name": "Auto-tag VIP", "mailboxId": 1, "type": "manual",
                 "status": "active", "order": 0}], "workflows"))
        if (method, path) == ("GET", "/v3/conversations"):
            s = since()
            convs = [conv_json(c) for c in CONVS
                     if not s or "2026-12-02T10:00:00Z" > s]
            return self._send(200, {"_embedded": {"conversations": convs},
                                    "page": {"number": 1, "size": 50,
                                             "totalElements": len(convs), "totalPages": 1}})
        if method == "GET" and path.startswith("/v3/conversations/") and path.endswith("/threads"):
            cid = int(path[len("/v3/conversations/"):-len("/threads")] or 0)
            return self._send(200, threads_json(cid))
        if method == "GET" and path.startswith("/v3/conversations/"):
            cid = int(path[len("/v3/conversations/"):] or 0)
            for c in CONVS:
                if c["id"] == cid:
                    return self._send(200, conv_json(c))
            return self._send(404, {"error": "not found"})
        if (method, path) == ("GET", "/v3/customers"):
            s = since()
            if s and s >= "2026-09-01T00:00:00Z":
                customers = []
            else:
                customers = [
                    {"id": 900, "firstName": "Grace", "lastName": "Hopper", "emails": []},
                    {"id": 901, "firstName": "Ada", "lastName": "Customer", "emails": []}]
            return self._send(200, {"_embedded": {"customers": customers},
                                    "page": {"number": 1, "size": 50,
                                             "totalElements": len(customers),
                                             "totalPages": 1}})
        if (method, path) == ("GET", "/v2/customers/900"):
            return self._send(200, customer_900())
        if (method, path) == ("GET", "/v2/customers/901"):
            return self._send(200, customer_901())
        if method == "GET" and path.startswith("/v2/customers/") and path.count("/") == 3:
            sub = path.rsplit("/", 1)[1]
            key = {"social-profiles": "social_profiles"}.get(sub, sub)
            return self._send(200, {"_embedded": {key: []}})
        if (method, path) == ("GET", "/v2/customer-properties"):
            return self._send(200, {"_embedded": {"customer-properties": [
                {"type": "text", "slug": "car", "name": "Car"}]}})
        if (method, path) == ("GET", "/v2/organizations"):
            return self._send(200, page([
                {"id": 5, "name": "Analytical Engines", "domains": ["example.com"]}],
                "organizations"))
        if (method, path) == ("GET", "/v2/organizations/properties"):
            return self._send(200, {"_embedded": {"organization-properties": [
                {"type": "text", "slug": "region", "name": "Region"}]}})
        if (method, path) == ("GET", "/v2/organization-properties"):
            return self._send(404, {"error": "not found"})
        if method == "GET" and path.startswith("/v2/organizations/"):
            return self._send(200, {
                "id": int(path.rsplit("/", 1)[1] or 5),
                "name": "Analytical Engines", "domains": ["example.com"],
                "properties": [{"definitionId": 81, "slug": "region", "name": "Region",
                                "type": "text", "value": "EU"}]})
        if (method, path) == ("GET", "/v1/collections"):
            return self._send(200, {"collections": {"page": 1, "pages": 1, "count": 1,
                                                    "items": [{"id": "col-1", "name": "Docs",
                                                               "slug": "docs",
                                                               "articleCount": 1}]}})
        if method == "GET" and path.startswith("/v1/collections/") and path.endswith("/articles"):
            return self._send(200, {"articles": {"page": 1, "pages": 1, "count": 1,
                                                 "items": [{"id": "art-1", "name": "Getting started",
                                                            "slug": "getting-started",
                                                            "status": "published", "text": "body",
                                                            "collectionId": "col-1"}]}})
        if method == "GET" and path.startswith("/v1/collections/") and path.endswith("/categories"):
            return self._send(200, {"categories": {"page": 1, "pages": 1, "count": 1,
                                                   "items": [{"id": "cat-1",
                                                              "slug": "getting-started",
                                                              "name": "Getting started"}]}})
        if method == "GET" and path.startswith("/v1/articles/"):
            return self._send(200, {"article": {
                "id": "art-1", "number": 3, "slug": "getting-started", "status": "published",
                "hasDraft": False, "name": "Getting started", "text": "<p>body</p>",
                "collectionId": "col-1", "categories": [], "viewCount": 5,
                "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-02T00:00:00Z"}})
        if (method, path) == ("GET", "/v2/webhooks"):
            return self._send(200, WEBHOOK_LIST)
        if (method, path) == ("POST", "/v2/webhooks"):
            return self._send(201, {})
        if method == "DELETE" and path.startswith("/v2/webhooks/"):
            return self._send(204, None)
        if method == "POST" and path.startswith("/v2/conversations/") and path.endswith("/reply"):
            return self._send(201, {"id": 9501})
        if method == "POST" and path.startswith("/v2/conversations/") and path.endswith("/notes"):
            return self._send(201, {"id": 9502})
        if method == "PATCH" and path.startswith("/v2/conversations/"):
            return self._send(204, None)
        if method == "PUT" and path.startswith("/v2/conversations/") and path.endswith("/tags"):
            return self._send(204, None)
        if method == "PUT" and path.startswith("/v2/conversations/") and path.endswith("/fields"):
            return self._send(204, None)
        if method == "PUT" and path.startswith("/v2/conversations/") and path.endswith("/snooze"):
            return self._send(204, None)
        if method == "DELETE" and path.startswith("/v2/conversations/") and path.endswith("/snooze"):
            return self._send(204, None)
        if (method, path) == ("POST", "/webhook"):
            return self._send(200, {"ok": True})
        return self._send(404, {"error": f"unmatched {method} {path}"})

    def do_GET(self):
        self.handle_one("GET")

    def do_POST(self):
        self.handle_one("POST")

    def do_PUT(self):
        self.handle_one("PUT")

    def do_PATCH(self):
        self.handle_one("PATCH")

    def do_DELETE(self):
        self.handle_one("DELETE")

if __name__ == "__main__":
    server = ThreadingHTTPServer(("127.0.0.1", PORT), Handler)
    print(f"mock listening on 127.0.0.1:{PORT}", flush=True)
    server.serve_forever()
