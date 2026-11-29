#!/usr/bin/env python3
"""Upgrade a populated, published alpha.5 application without rewriting history."""
import hashlib
import json
import os
from pathlib import Path
import secrets
import selectors
import shutil
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request

OLD, NEW, SQL = map(lambda x: str(Path(x).resolve()), sys.argv[1:4])
EXAMPLE = Path(__file__).resolve().parents[1] / 'examples' / 'service_crud'
EXTENSION = '''extend entity inspection "Осмотры":
    asset: ref asset label "Оборудование"
    note: text 1 128 label "Результат"

'''
with tempfile.TemporaryDirectory(prefix='sedrava-a45-') as temp:
    root = Path(temp)
    src = root / 'project'
    shutil.copytree(EXAMPLE, src)
    data = root / 'data'
    data.mkdir(mode=0o700)
    journal = data / 'app.log'
    auth = root / 'auth.json'
    tokens = {n: secrets.token_hex(32) for n in ('writer', 'reader')}
    auth.write_text(json.dumps([{'id': n, 'sha256': hashlib.sha256(t.encode()).hexdigest(), 'role': 'write' if n == 'writer' else 'read'} for n, t in tokens.items()]))
    auth.chmod(0o600)
    domain = src / 'domain.sdr'
    original = domain.read_text()
    upgraded = original.replace('workflow ticket:', EXTENSION + 'workflow ticket:')
    m = ['--data', str(data), '--trusted']
    serve = ['serve', *m, '--auth-file', str(auth), '--allow-write', '--port', '0']
    def run(bin, *args, ok=True):
        p = subprocess.run([bin, *args], cwd=src, capture_output=True, text=True, timeout=45)
        assert (p.returncode == 0) == ok, (args, p.stdout, p.stderr)
        return p.stdout
    def start(bin):
        p = subprocess.Popen([bin, *serve], cwd=src, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        try:
            with selectors.DefaultSelector() as sel:
                sel.register(p.stdout, selectors.EVENT_READ)
                assert sel.select(20)
                line = p.stdout.readline().strip()
            assert line.startswith('LISTENING http://127.0.0.1:'), line
            return p, line.split(' ', 1)[1]
        except BaseException:
            p.kill(); p.wait(); raise
    def stop(p):
        p.terminate(); p.wait(timeout=10)
        lock = data / 'app.log.lock'
        if lock.exists():
            assert lock.read_text().strip() == f'pid={p.pid}'
            lock.unlink()  # disposable test, subprocess has exited
    calls = 0
    def call(path, body, session=None, key=None, status=200):
        global calls
        calls += 1
        headers = {'Content-Type': 'application/json'}
        if session: headers['Authorization'] = session
        if key: headers['Idempotency-Key'] = key
        request = urllib.request.Request(url + '/' + path, data=json.dumps(body).encode(), headers=headers, method='POST')
        try: response = urllib.request.urlopen(request, timeout=10)
        except urllib.error.HTTPError as exc: response = exc
        with response:
            raw = response.read()
            assert response.status == status, (path, response.status, status, raw)
            return json.loads(raw)
    def login(n): return 'Session ' + call('session-login', {}, 'Bearer ' + tokens[n])['token']
    def rows(n, session): return call('domain-' + n + '-list', {'after': ''}, session)['rows']
    def snapshot(session):
        return {'entities': {n: rows(n, session) for n in ('client','site','asset','ticket')}, 'history': call('workflow-history', {'subject': 't01', 'after': ''}, session)['rows'], 'totals': call('view-totals', {'subject': 't01'}, session)['rows']}
    def plan(bin):
        output = Path(run(bin, 'build').strip())
        return json.loads((output/'migrations.json').read_text())['steps'], output
    old_steps, _ = plan(OLD)
    assert len(old_steps) == 13
    assert json.loads(run(OLD, 'migrate', *m, '--apply'))['current_version'] == 13
    p, url = start(OLD)
    records = {'client': {'id': 'c01', 'f_name': 'Заказчик', 'f_contact': ''}, 'site': {'id': 's01','f_client':'c01','f_name':'Объект','f_address':'Адрес'}, 'asset': {'id':'a01','f_site':'s01','f_name':'Контроллер','f_serial':'SN1'}, 'ticket': {'id':'t01','f_asset':'a01','f_issue':'Проверка','f_priority':1,'ev_day':'2026-11-29'}}
    try:
        w, r = login('writer'), login('reader')
        for n, record in records.items():
            call('domain-'+n+'-create', record, w, 'a45-seed-'+n)
        call('domain-client-edit', {**records['client'], 'f_name':'Новый заказчик','expected':0,'next':1}, w, 'a45-edit-client')
        work = {'subject':'t01','expected':'t01','event':'work01','note':'Осмотр','ev_day':'2026-11-29','ev_minutes':45,'ev_cost':1500}
        receipt = call('workflow-work', work, w, 'a45-seed-work01')
        old_state = snapshot(r)
        assert old_state['totals'] == [['t01',2,45,1500]]
    finally: stop(p)
    before = journal.read_bytes()
    # Existing source generates byte-equivalent migration steps.
    assert plan(NEW)[0] == old_steps
    domain.write_text(upgraded.replace('extend entity','entity'))
    run(NEW, 'migrate', *m, '--check', ok=False)
    assert journal.read_bytes() == before
    domain.write_text(upgraded)
    new_steps, output = plan(NEW)
    assert new_steps[:13] == old_steps and len(new_steps) == 16
    assert (output/'api.sdr').read_text().count('\nroute ') == 24
    assert (output/'app.sdr').read_text().count('\nservice ') == 24
    run(NEW, *serve, ok=False)  # pending migrations: server must refuse
    check = json.loads(run(NEW,'migrate',*m,'--check'))
    assert check['before']['current_version'] == 13 and check['projected']['current_version'] == 16
    assert journal.read_bytes() == before
    assert json.loads(run(NEW,'migrate',*m,'--apply')) == check['projected']
    assert journal.read_bytes().startswith(before)
    upgraded_bytes = journal.read_bytes()
    run(NEW,'migrate',*m,'--apply')
    assert journal.read_bytes() == upgraded_bytes
    p,url = start(NEW)
    try:
        w,r = login('writer'),login('reader')
        assert snapshot(r) == old_state
        assert call('workflow-work',work,w,'a45-seed-work01') == {**receipt, 'replayed':True}
        assert journal.read_bytes() == upgraded_bytes
        assert rows('inspection',r) == []
        record = {'id':'i01','f_asset':'a01','f_note':'Исправен'}
        call('domain-inspection-create', record,r,'a45-denied-reader',403)
        call('domain-inspection-create',{**record,'f_asset':'missing'},w,'a45-denied-orphan',409)
        assert journal.read_bytes() == upgraded_bytes
        call('domain-inspection-create', record,w,'a45-new-inspection')
        assert rows('inspection',r) == [['i01','a01','Исправен']]
        assert snapshot(r) == old_state
    finally: stop(p)
    final = journal.read_bytes()
    for invalid in (original, upgraded.replace('text 1 128 label "Результат"','text 1 64 label "Результат"'), upgraded.replace('ref asset label "Оборудование"','ref site label "Оборудование"',1)):
        domain.write_text(invalid)
        run(NEW,'migrate',*m,'--check',ok=False)
        run(NEW,'migrate',*m,'--apply',ok=False)
        assert journal.read_bytes() == final
    domain.write_text(upgraded)
    p,url = start(NEW)
    try:
        r = login('reader')
        assert snapshot(r) == old_state
        assert rows('inspection',r) == [['i01','a01','Исправен']]
    finally: stop(p)
    assert journal.read_bytes() == final
    assert json.loads(run(SQL,'verify',str(journal)))['verified']
    print(f'PASS A45: published alpha.5 -> candidate; {calls} HTTP; 13 -> 16 migrations, 22 -> 24 routes; old rows/history/totals/receipt and byte prefix preserved; FK/role/pending/downgrade/contract-change refused; restart and native integrity')
