#!/usr/bin/env python3
"""Breaks a rule on purpose and says which tests notice. Run it from the repository."""
import pathlib
import re
import subprocess
import sys

CORE = pathlib.Path("crates/core/src")
PAGE = pathlib.Path("page/src")
MUTANTS = [
    ("application/live.rs", "if another && self.live.is_some() {", "if self.live.is_some() {"),
    ("application/live.rs", "if another && self.live.is_some() {", "if another {"),
    ("application/live.rs", "if seq < *expected {", "if false {"),
    ("application/live.rs", "if seq > *expected {", "if false {"),
    ("application/live.rs", "&& !self.stopped_by_user", ""),
    ("application/live.rs", "now - asked >= CLOSING_MS", "now - asked >= 10 * CLOSING_MS"),
    ("application/live.rs", "(ended_at - live.recording.started_at).max(0)", "(self.ports.clock.now() - live.recording.started_at).max(0)"),
    ("application/live.rs", "self.settings.own_name.is_empty() && ", ""),
    ("application/live.rs", "self.presence.lost(now);", "self.presence = CallPresence::default();"),
    ("application/recover.rs", "recording.duration = recording.duration.max(last_event);", ""),
    ("application/complete.rs", "if !recording.seekable {", "if true {"),
    ("application/library.rs", "if store.load(id)?.state == RecordingState::Open {", "if false {"),
    ("adapters/driven/recording_store/folder.rs", "if whole < length {", "if false {"),
    ("adapters/driven/recording_store/memory.rs", "media.truncate(whole as usize);", ""),
    ("adapters/driven/schedule/google/mod.rs", "self.clock.now() < access.until", "false"),
    ("adapters/driven/schedule/google/mod.rs", "if let Some(refresh) = &granted.refresh_token {", "if let Some(refresh) = granted.refresh_token.as_ref().filter(|_| self.refresh_token().is_none()) {"),
    ("adapters/driven/schedule/google/events.rs", 'self.status == "cancelled" || declined', 'self.status == "cancelled"'),
    ("adapters/driven/schedule/google/events.rs", 'self.status == "cancelled" || declined', "declined"),
    ("adapters/driven/schedule/google/consent.rs", 'if value("state").as_deref() != Some(state) {', "if false {"),
    ("adapters/driven/backup/folder.rs", "if self.target.is_dir() {", "if true {"),
    ("domain/fragments.rs", 'if &kind != b"moof" {', "if true {"),
]

PAGE_MUTANTS = [
    ("meet/call.ts", "ICONS.captionsOn, ICONS.captionsMenu) !== null", "ICONS.captionsOn) !== null"),
    ("meet/call.ts", "if (!connected) this.#seen = false;", ""),
    ("meet/call.ts", "if (owner !== null && tile.contains(owner)) continue;", ""),
    ("meet/call.ts", "ICONS.microphone, ICONS.microphoneOff", '"videocam"'),
    ("meet/captions.ts", "if (this.#shown.get(row) === now) continue;", ""),
    ("meet/captions.ts", "rows.length <= MOST_ROWS", "true"),
    ("meet/captions.ts", "&& !isFurniture(el, row),", ","),
    ("meet/captions.ts", "(first === null || fields(first) === null)", "true"),
    ("meet/captionLanguage.ts", ".length > 1) ?? null", ".length > -1) ?? null"),
    ("meet/captionLanguage.ts", "filter((dialog) => !before.has(dialog))", "slice()"),
    ("meet/captionLanguage.ts", "focused?.focus?.();", ""),
    ("meet/captionLanguage.ts", "if (around.querySelector(`[${PARTICIPANT}]`) !== null) return null;", ""),
    ("meet/captionLanguage.ts", "return !tells || (await", "return true || (await"),
    ("meet/captionLanguage.ts", 'if (leave === null) return "waiting";', 'if (leave === null) return "failed";'),
    ("page.ts", "if (this.#choosing) return;", ""),
    ("page.ts", 'state === "on" && this.#language', "this.#language"),
    ("meet/captionsSwitch.ts", "this.#hideNext = !this.hidden;", ""),
    ("meet/captionsSwitch.ts", 'if (on === null) return this.#wasOn ? "on" : "waiting";', 'if (on === null) return "failed";'),
    ("meet/captionsSwitch.ts", 'menu.getAttribute("aria-expanded") === "true")) return;', "false)) return;"),
    ("meet/captionsSwitch.ts", "if (this.#presses >= PRESSES)", "if (false)"),
    ("page.ts", "this.#told.clear();", ""),
    ("page.ts", "this.#captions.forget();", ""),
    ("page.ts", "now - this.#lastPresence < SIGN_OF_LIFE_MS", "true"),
    ("page.ts", "else if (!this.#captionsDue) {", "else if (false) {"),
    ("bridge.ts", "if (tries >= TRIES) throw error;", "throw error;"),
]
CARGO = ["cargo", "test", "--no-fail-fast", "-q"]
NODE = ["bash", "-c", "cd page && node --test --test-reporter=tap test/*.test.ts"]

survivors = 0
runs = [(CORE, CARGO, m) for m in MUTANTS] + [(PAGE, NODE, m) for m in PAGE_MUTANTS]
for root, command, (file, old, new) in runs:
    path = root / file
    source = path.read_text()
    if old not in source:
        sys.exit(f"{file} no longer has: {old}")
    path.write_text(source.replace(old, new, 1))
    try:
        ran = subprocess.run(command, capture_output=True, text=True)
    finally:
        path.write_text(source)
    output = ran.stdout + ran.stderr
    fallen = sorted(set(re.findall(r"^---- (\S+) stdout", output, re.M)) | set(re.findall(r"^ {4}not ok \d+ - (.+)$", output, re.M)))
    if "could not compile" in output:
        fallen = ["DOES NOT COMPILE"]
    survivors += not fallen or fallen == ["DOES NOT COMPILE"]
    print(f"{'killed  ' if fallen else 'SURVIVED'} {file}: {old[:60]} -> {', '.join(fallen)}", flush=True)
# Builds what is on disk again. Otherwise the last mutant stays built.
subprocess.run(["cargo", "test", "--no-run", "-q"], capture_output=True)
sys.exit(survivors)
