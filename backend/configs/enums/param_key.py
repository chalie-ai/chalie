# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from enum import StrEnum


class Keys(StrEnum):

    action = "action"
    active_only = "active_only"
    agent_id = "agent_id"
    answers = "answers"
    archived = "archived"
    area = "area"
    args = "args"
    attachments = "attachments"
    audio = "audio"
    automation_id = "automation_id"
    body = "body"
    buffer_minutes = "buffer_minutes"
    calendar_name = "calendar_name"
    category = "category"
    cc = "cc"
    colour = "colour"
    command = "command"
    content = "content"
    contents = "contents"
    context_lines = "context_lines"
    convert_to_markdown = "convert_to_markdown"
    current_path = "current_path"
    date = "date"
    date_from = "date_from"
    date_time = "date_time"
    date_to = "date_to"
    day = "day"
    definition_of_done = "definition_of_done"
    degrees = "degrees"
    description = "description"
    destination = "destination"
    destination_location = "destination_location"
    direction = "direction"
    directory = "directory"
    domain = "domain"
    down_kbps = "down_kbps"
    dtend = "dtend"
    dtstart = "dtstart"
    duration_seconds = "duration_seconds"
    edits = "edits"
    end_line = "end_line"
    entity_id = "entity_id"
    file_path = "file_path"
    frequency = "frequency"
    glob = "glob"
    goal = "goal"
    goal_id = "goal_id"
    handover = "handover"
    headers = "headers"
    host = "host"
    hour = "hour"
    id = "id"  # noqa: A003 — member name mirrors the wire key (shadows builtin)
    identifier = "identifier"
    image = "image"
    include_subagent_transcripts = "include_subagent_transcripts"
    instructions = "instructions"
    item_id = "item_id"
    items = "items"
    key = "key"
    keyword = "keyword"
    keywords = "keywords"
    kind = "kind"
    label = "label"
    language = "language"
    limit = "limit"
    line = "line"
    list = "list"  # noqa: A003 — member name mirrors the wire key (shadows builtin)
    location = "location"
    message = "message"
    minute = "minute"
    minutes = "minutes"
    month = "month"
    multi_select = "multi_select"
    name_ = "name"
    new_path = "new_path"
    operation = "operation"
    page = "page"
    path = "path"
    pattern = "pattern"
    permission_code = "permission_code"
    permissions = "permissions"
    port_idx = "port_idx"
    project = "project"
    prompt = "prompt"
    provider = "provider"
    query = "query"
    question = "question"
    quota_mb = "quota_mb"
    reason = "reason"
    recurrence = "recurrence"
    replace_ = "replace"
    replaces = "replaces"
    role = "role"
    rule = "rule"
    rule_id = "rule_id"
    search = "search"
    section = "section"
    select = "select"
    sender = "sender"
    server_id = "server_id"
    service = "service"
    service_data = "service_data"
    size = "size"
    source = "source"
    start_at = "start_at"
    start_line = "start_line"
    status = "status"
    subject = "subject"
    subtitle = "subtitle"
    summary = "summary"
    tags = "tags"
    target = "target"
    task = "task"
    tasks = "tasks"
    thread_id = "thread_id"
    time_range = "time_range"
    timeout = "timeout"
    timeout_s = "timeout_s"
    title_ = "title"
    to = "to"
    tools = "tools"
    triage = "triage"
    uid = "uid"
    unanswered = "unanswered"
    up_kbps = "up_kbps"
    updates = "updates"
    url = "url"
    use_for = "use_for"
    value_ = "value"
    wait_for_reply = "wait_for_reply"
    weekday = "weekday"
    wlan_id = "wlan_id"


VARIANTS: "dict[str, frozenset[str]]" = {
    Keys.source: frozenset({
        Keys.url, "uri", "link", "href", Keys.path, "file", "filepath", "file_path",
    }),
    Keys.url: frozenset({
        "uri", "link", "href", Keys.source, "address", "file_url", "download_url",
    }),
    Keys.list: frozenset({Keys.id}),
    Keys.instructions: frozenset({Keys.goal, Keys.query}),
    Keys.action: frozenset({"method"}),
    Keys.query: frozenset({"keyword", "q", "search_query", "search_term", "term"}),
    Keys.limit: frozenset({"count", "max", "max_results", "n", "num", "top"}),
    Keys.name_: frozenset({"filename", "label", "title"}),
    Keys.content: frozenset({Keys.body, "text"}),
    Keys.value_: frozenset({"input", "text"}),
    Keys.date_from: frozenset({"begin_date", "from_date", "since"}),
    Keys.date_time: frozenset({"anchor_time", "time", "timestamp"}),
    Keys.date_to: frozenset({"to_date", "until"}),
    Keys.key: frozenset({"field", Keys.name_}),
    Keys.location: frozenset({"city", "loc", "place", "region"}),
    Keys.path: frozenset({"directory", "filepath", "location"}),
    Keys.uid: frozenset({"email_id", "event_id", Keys.id, "identifier", "message_id", "uuid"}),
    Keys.use_for: frozenset({"description", "purpose", "when_to_use"}),
    Keys.active_only: frozenset({"connected_only"}),
    Keys.area: frozenset({"location", "room", "zone"}),
    Keys.automation_id: frozenset({"automation", "rule_id"}),
    Keys.body: frozenset({"message", "msg", "text"}),
    Keys.buffer_minutes: frozenset({"window"}),
    Keys.category: frozenset({"tag", "topic"}),
    Keys.command: frozenset({"bash", "cmd", "script", "shell"}),
    Keys.context_lines: frozenset({"surrounding_lines"}),
    Keys.destination_location: frozenset({"dest", "end_location"}),
    Keys.direction: frozenset({"orientation", "way"}),
    Keys.directory: frozenset({"base_path", "dir", "folder", Keys.path}),
    Keys.domain: frozenset({"category", "device_type", "entity_type"}),
    Keys.down_kbps: frozenset({"bandwidth_down", "download_speed"}),
    Keys.dtend: frozenset({"end_date", "end_datetime", "end_time"}),
    Keys.dtstart: frozenset({"start_date", "start_datetime", "start_time"}),
    Keys.duration_seconds: frozenset({"duration", "length", "seconds"}),
    Keys.entity_id: frozenset({"device", "device_id", "entity", "ha_id"}),
    Keys.headers: frozenset({"auth_headers", "extra_headers", "http_headers", "request_headers"}),
    Keys.host: frozenset({"address", "endpoint", "server_url", Keys.url}),
    Keys.id: frozenset({"doc_id", "document_id", "item_id", Keys.uid}),
    Keys.image: frozenset({"doc_id", "document_id", "file_id", "img", "photo"}),
    Keys.include_subagent_transcripts: frozenset({"include_agents", "show_subagents", "with_subagents"}),
    Keys.item_id: frozenset({Keys.id, "reminder_id", "schedule_id"}),
    Keys.items: frozenset({"entries", "values"}),
    Keys.keyword: frozenset({"q", Keys.query, "search_query", "search_term", "term"}),
    Keys.message: frozenset({Keys.body, "msg", "note", "text"}),
    Keys.minutes: frozenset({"duration", "mins"}),
    Keys.operation: frozenset({"op", "task"}),
    Keys.permissions: frozenset({"chmod", "perms"}),
    Keys.port_idx: frozenset({"port_id", "port_number"}),
    Keys.recurrence: frozenset({"frequency", "repeat", "rrule", "schedule"}),
    Keys.replaces: frozenset({"old_value", "previous_value"}),
    Keys.sender: frozenset({"author", "from", "from_address", "from_email"}),
    Keys.to: frozenset({"dest", "recipient", "recipients"}),
    Keys.triage: frozenset({"category", "label"}),
    Keys.unanswered: frozenset({"pending", "unread"}),
    Keys.up_kbps: frozenset({"uplink", "upload_bandwidth", "upload_limit", "upload_speed"}),
    Keys.updates: frozenset({"changes", "fields"}),
    Keys.wlan_id: frozenset({"network", "network_id", "wifi_id"}),
}
