#!/usr/bin/env python3
"""Breaks a rule on purpose and says which tests notice. Run it from the repository."""
import pathlib
import re
import subprocess
import sys

CORE = pathlib.Path("crates/core/src")
MUTANTS = [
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

survivors = 0
for file, old, new in MUTANTS:
    path = CORE / file
    source = path.read_text()
    if old not in source:
        sys.exit(f"{file} no longer has: {old}")
    path.write_text(source.replace(old, new, 1))
    try:
        ran = subprocess.run(["cargo", "test", "--no-fail-fast", "-q"], capture_output=True, text=True)
    finally:
        path.write_text(source)
    output = ran.stdout + ran.stderr
    fallen = sorted(set(re.findall(r"^---- (\S+) stdout", output, re.M)))
    if "could not compile" in output:
        fallen = ["DOES NOT COMPILE"]
    survivors += not fallen or fallen == ["DOES NOT COMPILE"]
    print(f"{'killed  ' if fallen else 'SURVIVED'} {file}: {old[:60]} -> {', '.join(fallen)}", flush=True)
# Builds what is on disk again. Otherwise the last mutant stays built.
subprocess.run(["cargo", "test", "--no-run", "-q"], capture_output=True)
sys.exit(survivors)
