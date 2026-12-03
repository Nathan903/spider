#!/usr/bin/env python3
"""Verify the working-tree cache methods against the sibling model.rs, offline."""

import hashlib
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
COMPONENTS = HERE.parents[1] / 'components'
CACHE = COMPONENTS / 'spider-storage/src/cache'
CORE = COMPONENTS / 'spider-core/src'
OWNERS = ('TaskState', 'InstancePool', 'RetryCounter', 'TaskControlBlockBase')


def one(pattern, text):
    hits = list(re.finditer(pattern, text, re.MULTILINE | re.DOTALL))
    if len(hits) != 1:
        raise ValueError(f'expected one source match for {pattern!r}; found {len(hits)}')
    return hits[0]


def generate():
    cache = (CACHE / 'task.rs').read_text()
    core = (CORE / 'task/mod.rs').read_text()
    ids = (CORE / 'types/id.rs').read_text()
    errors = (CACHE / 'error.rs').read_text()
    items = {'TaskInstanceId': one(r'^pub type TaskInstanceId = u64;$', ids)[0]}
    impls = {}
    for owner in OWNERS:
        source = core if owner == 'TaskState' else cache
        kind = (r'#\[derive\(Debug, Clone, Eq, PartialEq\)\]\npub enum' if owner == 'TaskState' else 'struct')
        items[owner] = one(rf'^{kind} {owner} \{{.*?^\}}', source)[0]
        impls[owner] = one(rf'^impl {owner} \{{.*?^\}}', source)[0]

    # These imports and thiserror's two #[from] constructors define the external glue.
    for line in ('use std::cmp::max;', 'use std::collections::HashSet;',
                 'use spider_core::types::id::TaskInstanceId;', 'use spider_core::task::TaskState;',
                 *(f'use crate::cache::error::{name};' for name in ('CacheError', 'InternalError', 'StaleStateError'))):
        one('^' + re.escape(line) + '$', cache)
    wrappers = one(r'^#\[derive\(thiserror::Error, Debug\)\]\npub enum CacheError \{.*?^\}', errors)[0]
    for name, variant, cases in (
        ('InternalError', 'Internal', ('TaskNotReady', 'TaskNotRunning')),
        ('StaleStateError', 'StaleState', ('TaskAlreadyTerminated(TaskState)',
                                           'TaskInstanceLimitExceeded', 'InvalidTaskInstanceId')),
    ):
        one(rf'^    {variant}\(#\[from\] {name}\),$', wrappers)
        definition = one(rf'^pub enum {name} \{{.*?^\}}', errors)[0]
        for case in cases:
            one('^    ' + re.escape(case) + ',$', definition)

    # Fail closed before applying the layout-based extractor to an unfamiliar source.
    fingerprint = hashlib.sha256('\n'.join([*items.values(), *impls.values()]).encode()).hexdigest()
    if fingerprint != '3f3cfb2b212c687f85ee7232d2b74f61973a00d83d246cac4d96244676f421af':
        raise ValueError(f'source drift in C6 declarations/impls: {fingerprint}; review extraction')

    def port(text, original, replacement, reason):
        return text.replace(original, f'/* {reason}\n         * Origin Rust: {original}\n         */ {replacement}')

    # The derived Clone is expanded in the template; unit-variant comparisons need
    # no String equality. Keep the actual Failed(String) payload throughout.
    items['TaskState'] = port(items['TaskState'], '#[derive(Debug, Clone, Eq, PartialEq)]',
                              '#[derive(Debug)]', 'Verus cannot verify these generated trait impls.')
    seen = set()

    def method(match):
        owner, name, annotation = match.groups()
        sig, body = one(rf'^    ((?:pub )?(?:const )?fn {name}\(.*?\)(?: -> [^{{\n]+)?) \{{\n(.*?)^    \}}', impls[owner]).groups()
        seen.add((owner, name))
        sig = re.sub(r' -> (.*)$', r' -> (r: \1)', sig)
        body = port(body, 'max(max_num_instances, 1)', 'max_num_instances.max(1)',
                    'vstd specifies Ord::max, not std::cmp::max.')
        for op, negate in [('==', ''), ('!=', '!')]:
            body = port(body, f'self.state {op} TaskState::Running',
                        f'{negate}matches!(self.state, TaskState::Running)',
                        'Verus does not specify derived PartialEq; Running has no fields.')
        contract, _, proof = annotation.partition('    // @proof\n')
        return '    ' + sig + '\n' + contract + '    {\n' + proof + body + '    }'

    template = (HERE / 'base.rs.in').read_text()
    for name, item in items.items():
        marker = f'// @item {name}\n'
        if template.count(marker) != 1:
            raise ValueError(f'missing or duplicate declaration marker for {name}')
        template = template.replace(marker, item + '\n')
    output = re.sub(r'^    // @method (\w+)::(\w+)\n(.*?)^    // @end$', method, template, flags=re.M | re.S)
    expected = {(owner, name) for owner, impl in impls.items()
                for name in re.findall(r'^    (?:pub )?(?:const )?fn (\w+)\(', impl, re.M)}
    if seen != expected:
        raise ValueError(f'method coverage differs: {seen ^ expected}')
    # Pin the whole loop, not just the slice: new guards before the first check or
    # additional updates after Ready would otherwise be invisible to this proof.
    loop = one(r'^            for child in &tcb\.children \{.*?^            \}$', cache)[0]
    if hashlib.sha256(loop.encode()).hexdigest() != '6b8db2feb10d502524858542ce6f2e820b93442f52cf9d86eb28ba4ffeaf865c':
        raise ValueError('source drift in successor loop; review the per-iteration extraction')
    child_update = one(r'^                (if child_tcb.num_unfinished_parents == 0 \{.*?'
                       r'^                child_tcb.base.state = TaskState::Ready;)$', loop)[1]
    if child_update.count('continue;') != 1:
        raise ValueError('unexpected successor loop control flow')
    child_update = port(child_update, 'continue;', 'return Ok(());',
                        'The extracted function models a single loop iteration.')
    successor = (HERE / 'successor.rs.in').read_text()
    if successor.count('// @child_update') != 1:
        raise ValueError('expected one successor update marker')
    return output + successor.replace('// @child_update', child_update)


def main():
    source = generate()
    with tempfile.TemporaryDirectory(prefix='c6-', dir=HERE) as tmp:
        folder = Path(tmp)
        (folder / 'base.rs').write_text(source)
        shutil.copyfile(HERE / 'model.rs', folder / 'model.rs')
        shutil.copyfile(HERE / 'c6.rs', folder / 'c6.rs')
        for entry in ('base.rs', 'c6.rs'):
            print(f'Verifying {entry}', flush=True)
            subprocess.run(['verus', '--no-cheating', '--crate-type=lib', entry], cwd=folder, check=True)


if __name__ == '__main__':
    main()
