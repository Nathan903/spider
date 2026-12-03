#!/usr/bin/env python3
"""Verify C6 using method bodies extracted from this worktree's Rust source."""

from __future__ import annotations

import argparse
import hashlib
import os
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
TASK_FILE = ROOT / "components/spider-storage/src/cache/task.rs"
STATE_FILE = ROOT / "components/spider-core/src/task/mod.rs"
ID_FILE = ROOT / "components/spider-core/src/types/id.rs"
TEMPLATE = Path(__file__).with_name("c6.rs.in")

# Hash of production task.rs with the verified bodies and parent-update snippet masked.
# A change anywhere else requires reviewing the model/lock boundary and updating this hash.
SOURCE_REMAINDER_SHA256 = "5fe987493f6f6d4877f822b8a91e7ebeef824b4ba76026922dd1d4b3c405e563"

METHODS = {
    ("InstancePool", "create"): "fn create(max_num_instances: usize) -> Self",
    ("InstancePool", "is_full"): "fn is_full(&self) -> bool",
    ("InstancePool", "add"): "fn add(&mut self, instance_id: TaskInstanceId)",
    ("InstancePool", "remove"): "fn remove(&mut self, instance_id: TaskInstanceId) -> bool",
    ("InstancePool", "contains"): "fn contains(&self, instance_id: TaskInstanceId) -> bool",
    ("InstancePool", "is_empty"): "fn is_empty(&self) -> bool",
    ("RetryCounter", "new"): "const fn new(max_num_retries_allowed: usize) -> Self",
    ("RetryCounter", "retry"): "const fn retry(&mut self) -> usize",
    ("TaskControlBlockBase", "register_task_instance"): "fn register_task_instance(&mut self, instance_id: TaskInstanceId) -> Result<(), CacheError>",
    ("TaskControlBlockBase", "ensure_registrable"): "fn ensure_registrable(&self) -> Result<(), CacheError>",
    ("TaskControlBlockBase", "add_task_instance"): "fn add_task_instance(&mut self, instance_id: TaskInstanceId)",
    ("TaskControlBlockBase", "admit_success"): "fn admit_success(&mut self, instance_id: TaskInstanceId) -> Result<(), CacheError>",
    ("TaskControlBlockBase", "succeed_task_instance"): "fn succeed_task_instance(&mut self, instance_id: TaskInstanceId) -> Result<(), CacheError>",
    ("TaskControlBlockBase", "fail_task_instance"): "fn fail_task_instance(&mut self, task_instance_id: TaskInstanceId, error_message: String,) -> Result<TaskState, CacheError>",
    ("TaskControlBlockBase", "force_remove_task_instance"): "fn force_remove_task_instance(&mut self, instance_id: TaskInstanceId) -> bool",
    ("TaskControlBlockBase", "cancel_non_terminal"): "fn cancel_non_terminal(&mut self)",
}


def die(message: str) -> None:
    raise SystemExit(f"C6 source correspondence check failed: {message}")


def closing_brace(text: str, opening: int) -> int:
    """Find the matching Rust brace, skipping comments, strings, and character literals."""
    if text[opening] != "{":
        die("expected an opening brace")
    i, depth = opening, 0
    while i < len(text):
        if text.startswith("//", i):
            end = text.find("\n", i + 2)
            i = len(text) if end == -1 else end + 1
        elif text.startswith("/*", i):
            i += 2
            nesting = 1
            while nesting and i < len(text):
                if text.startswith("/*", i):
                    nesting += 1
                    i += 2
                elif text.startswith("*/", i):
                    nesting -= 1
                    i += 2
                else:
                    i += 1
            if nesting:
                die("unterminated block comment")
        elif text[i] == '"':
            i += 1
            while i < len(text) and text[i] != '"':
                i += 2 if text[i] == "\\" else 1
            if i >= len(text):
                die("unterminated string")
            i += 1
        elif text[i] == "'" and re.match(r"'(?:[^'\\]|\\.)'", text[i:]):
            match = re.match(r"'(?:[^'\\]|\\.)'", text[i:])
            assert match is not None
            i += len(match.group())
        elif text[i] == "{":
            depth += 1
            i += 1
        elif text[i] == "}":
            depth -= 1
            if depth == 0:
                return i + 1
            i += 1
        else:
            i += 1
    die("unclosed brace")


def block(text: str, pattern: str, start: int = 0, end: int | None = None) -> tuple[int, int]:
    match = re.search(pattern, text[start:end], re.MULTILINE)
    if not match:
        die(f"missing {pattern}")
    opening = text.find("{", start + match.end(), end)
    if opening == -1:
        die(f"missing body for {pattern}")
    return opening, closing_brace(text, opening)


def method(text: str, owner: str, name: str, signature: str | None = None) -> tuple[int, int]:
    impl_open, impl_end = block(text, rf"^impl {re.escape(owner)}\s*")
    method_re = rf"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:const\s+)?fn\s+{re.escape(name)}(?:<[^>]*>)?\s*\("
    match = re.search(method_re, text[impl_open:impl_end], re.MULTILINE)
    if not match:
        die(f"missing {owner}::{name}")
    start = impl_open + match.start()
    opening = text.find("{", impl_open + match.end(), impl_end)
    if opening == -1:
        die(f"missing body for {owner}::{name}")
    if signature is not None:
        actual = re.sub(r"\s+", "", text[start:opening])
        expected = re.sub(r"\s+", "", signature)
        if actual != expected:
            die(f"signature of {owner}::{name} changed: {text[start:opening].strip()}")
    return opening, closing_brace(text, opening)


def render() -> str:
    source = TASK_FILE.read_text()
    state_source = STATE_FILE.read_text()
    id_source = ID_FILE.read_text()
    if not re.search(r"(?m)^pub type TaskInstanceId\s*=\s*u64;", id_source):
        die("TaskInstanceId is no longer u64")
    template = TEMPLATE.read_text()
    masked: list[tuple[int, int]] = []

    def replace(marker: str, value: str) -> None:
        nonlocal template
        placeholder = "{{" + marker + "}}"
        if template.count(placeholder) != 1:
            die(f"template must contain exactly one {placeholder}")
        template = template.replace(placeholder, value)

    for (owner, name), signature in METHODS.items():
        start, end = method(source, owner, name, signature)
        replace(f"{owner}::{name}", source[start:end])
        masked.append((start, end))

    start, end = block(state_source, r"^pub enum TaskState\s*")
    replace("TaskState::enum", state_source[start:end])
    start, end = method(state_source, "TaskState", "is_terminal", "pub const fn is_terminal(&self) -> bool")
    replace("TaskState::is_terminal", state_source[start:end])

    # Extract the exact part of regular success that updates one successor.  The sole
    # `continue` advances the original for-loop; in this one-successor function it returns.
    start, end = method(source, "SharedTaskControlBlock", "succeed_task_instance")
    parent_start = source.find("if child_tcb.num_unfinished_parents == 0", start, end)
    tail = "child_tcb.base.state = TaskState::Ready;"
    parent_end = source.find(tail, parent_start, end)
    if parent_start < 0 or parent_end < 0:
        die("successor update no longer has the expected boundaries")
    parent_end += len(tail)
    parent = source[parent_start:parent_end]
    if parent.count("continue;") != 1:
        die("successor update must contain exactly one continue")
    parent = parent.replace("continue;", "return Ok(());")
    replace("parent_completion", parent)
    masked.append((parent_start, parent_end))

    # The digest guards assumptions about every non-extracted line in task.rs, including
    # constructors, outer async wrappers, lock scope and all other state write sites.
    tests = source.find("\n#[cfg(test)]\nmod tests {")
    if tests < 0 or any(end > tests for _, end in masked):
        die("could not separate production task.rs from its tests")
    remainder = source[:tests]
    for start, end in sorted(masked, reverse=True):
        remainder = remainder[:start] + "{ /* VERIFIED BODY */ }" + remainder[end:]
    digest = hashlib.sha256(remainder.encode()).hexdigest()
    if digest != SOURCE_REMAINDER_SHA256:
        die("unverified task.rs source changed; review correspondence and update "
            f"SOURCE_REMAINDER_SHA256 to {digest}")
    if "{{" in template or "}}" in template:
        die("unresolved template marker")
    return template


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verus", default=os.environ.get("VERUS", "verus"))
    parser.add_argument("--emit", type=Path, help="also write the generated proof here")
    args = parser.parse_args()
    generated = render()
    if args.emit:
        args.emit.write_text(generated)
        print(f"Generated proof written to {args.emit}", flush=True)
    with tempfile.TemporaryDirectory(prefix="spider-c6-") as directory:
        path = Path(directory) / "c6_generated.rs"
        path.write_text(generated)
        print("Checking extracted Spider methods with Verus (--no-cheating)", flush=True)
        # Verus may emit an erased executable in its working directory. Keep all generated
        # files in the temporary directory, not in the user's checkout.
        subprocess.run([args.verus, "--no-cheating", str(path)], cwd=directory, check=True)


if __name__ == "__main__":
    main()
