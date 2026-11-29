#!/usr/bin/env python3
"""A44: CLI rehearsal on synthetic data; no persistent application mutation."""
import hashlib
import json
import pathlib
import shutil
import subprocess
import sys
import tempfile

binary = str(pathlib.Path(sys.argv[1]).resolve())
example = pathlib.Path(__file__).resolve().parents[1] / 'examples' / 'service_crud'
with tempfile.TemporaryDirectory(prefix='a44-cli-') as scratch:
    root = pathlib.Path(scratch)
    project = root / 'project'
    shutil.copytree(example, project)
    data = root / 'data'
    data.mkdir(mode=0o700)
    log = data / 'app.log'
    base = [binary, 'migrate', '--data', str(data), '--trusted']
    def invoke(*args, ok=True):
        result = subprocess.run([*base, *args], cwd=project, capture_output=True, text=True, timeout=60)
        assert (result.returncode == 0) == ok, (args, result.stdout, result.stderr)
        return json.loads(result.stdout) if ok else None
    checked = invoke('--check')
    assert checked['before']['current_version'] == 0
    assert checked['projected']['current_version'] == 13
    assert not list(data.iterdir())
    invoke('--check', '--apply', ok=False)
    assert not list(data.iterdir())
    applied = invoke('--apply')
    assert applied == checked['projected']
    digest = hashlib.sha256(log.read_bytes()).hexdigest()
    existing = invoke('--check')
    assert existing['before'] == existing['projected'] == applied
    assert hashlib.sha256(log.read_bytes()).hexdigest() == digest
    manifest = project / 'sedrava-project.json'
    spec = json.loads(manifest.read_text())
    spec['name'] = 'other-project'
    manifest.write_text(json.dumps(spec))
    invoke('--check', ok=False)
    assert hashlib.sha256(log.read_bytes()).hexdigest() == digest
    assert list(data.iterdir()) == [log]
print('PASS A44: new/existing DB rehearsal, identical projected history, mutually exclusive flags, foreign identity refusal and byte equality')
