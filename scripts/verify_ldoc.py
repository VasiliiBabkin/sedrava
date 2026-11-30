#!/usr/bin/env python3
"""Real Sedrava native CLI: UTF-8 input -> actions -> persisted snapshot -> reopen."""
import hashlib,json,pathlib,subprocess,sys,tempfile
binary=str(pathlib.Path(sys.argv[1]).resolve()); source=pathlib.Path(__file__).resolve().parents[1]/'examples/documents/writer.sdr'
unit='Русский English 漢字 العربية 👩‍👩‍👦 е\u0301\r\n\n'.encode()
raw=unit*(1024*1024//len(unit)+1)+b'MARKER\n'
assert len(raw)>=1024*1024
with tempfile.TemporaryDirectory(prefix='sedrava-ldoc-') as tmp:
    snap=pathlib.Path(tmp)/'writer.json'
    base=[binary,'run',str(source),'--state-file',str(snap)]
    def run(*args, data=None, ok=True):
        p=subprocess.run([*base,*args],input=data,capture_output=True,timeout=90)
        assert (p.returncode==0)==ok,(args,p.returncode,p.stderr[:1000]);return p.stdout
    result=run('--document-input','body','add_heading','replace_marker','--document-output','body',data=raw)
    expected='Заголовок\n'.encode()+raw.replace(b'MARKER','Проверено'.encode())
    assert result==expected
    saved=snap.read_bytes(); decoded=json.loads(saved)
    assert decoded['schema']==2 and decoded['state']['body'].encode()==expected
    assert run('--document-output','body')==expected
    for actions,data in [(['reject'],None),(['overflow'],None),(['--document-input','body'],b'\xc0\x80'),(['--document-input','body'],b'\xed\xa0\x80'),(['--document-input','body'],b'x'*(2*1024*1024+1)),(['--document-input','allowed'],b'test'),(['--document-output','absent'],None)]:
        run(*actions,data=data,ok=False);assert snap.read_bytes()==saved
    # Malformed snapshots cannot be accepted or rewritten.
    snap.write_bytes(saved.replace(b'"schema":2',b'"schema":2,"schema":2',1));broken=snap.read_bytes();run('--document-output','body',ok=False);assert snap.read_bytes()==broken;snap.write_bytes(saved)
    assert run('clear','--document-output','body')==b'' and run('--document-output','body')==b''
    # Full byte budget is accepted; old short Text limit is unchanged elsewhere.
    cap=b'a'*(2*1024*1024);assert run('--document-input','body','--document-output','body',data=cap)==cap
    assert run('--document-output','body')==cap
    print(f'PASS L-DOC CLI: input {len(raw)} bytes, output {len(expected)} bytes, exact SHA256 {hashlib.sha256(expected).hexdigest()}, two actions, snapshot/reopen, 8 negative cases, empty, 2 MiB limit')
source=source.with_name('structured.sdr')
with tempfile.TemporaryDirectory(prefix='sedrava-blocks-') as tmp:
    snap=pathlib.Path(tmp)/'blocks.json'
    base=[binary,'run',str(source),'--state-file',str(snap)]
    def run(*args, data=None, ok=True):
        p=subprocess.run([*base,*args],input=data,capture_output=True,timeout=60)
        assert (p.returncode==0)==ok,(args,p.returncode,p.stderr[:1000]);return p.stdout
    first=json.loads(run('create','--document-output','page'))
    second=json.loads(run('edit','--document-output','page'))
    assert first['blocks'][0]==second['blocks'][0] and first['blocks'][2]==second['blocks'][2]
    assert second['blocks'][1]['text']=='Первый абзац обновлён'
    assert second['blocks'][1]['links']==['h1'] and second['metadata']==first['metadata']
    saved=snap.read_bytes();run('reject',ok=False);assert snap.read_bytes()==saved
    assert json.loads(run('--document-output','page'))==second
    exported=json.dumps(second,ensure_ascii=False).encode();snap.unlink()
    assert json.loads(run('--document-input','page','--document-output','page',data=exported))==second
    saved=snap.read_bytes();bad=dict(second);bad['blocks']=second['blocks']+[second['blocks'][0]]
    run('--document-input','page',data=json.dumps(bad).encode(),ok=False);assert snap.read_bytes()==saved
    assert json.loads(run('--document-output','page'))==second
    print('PASS L-DOC Blocks CLI: stable IDs, links, metadata, edit one block, invariant refusal, strict structured import/export and reopen')
# End-to-end resource accounting: every operation fits the per-value bound,
# but repeated bounded pure transformations must exhaust the action budget.
with tempfile.TemporaryDirectory(prefix='sedrava-ldoc-budget-') as tmp:
    root=pathlib.Path(tmp); source=root/'budget.sdr'; snap=root/'state.json'
    source.write_text('app "Budget"\nstate body = document("")\npersist body\nstate other = document("")\npersist other\naction expensive:\n'+('    body = doc_concat(body, doc_slice(body,0,0))\n'*40))
    base=[binary,'run',str(source),'--state-file',str(snap)]
    raw=b'x'*(1024*1024+1)
    p=subprocess.run([*base,'--document-input','body','--document-output','body'],input=raw,capture_output=True,timeout=60);assert p.returncode==0 and p.stdout==raw,p.stderr
    saved=snap.read_bytes()
    p=subprocess.run([*base,'expensive'],capture_output=True,timeout=90);assert p.returncode!=0 and b'work budget exceeded' in p.stderr,p.stderr
    assert snap.read_bytes()==saved
    p=subprocess.run([*base,'--document-input','other'],input=raw,capture_output=True,timeout=60);assert p.returncode!=0 and snap.read_bytes()==saved,p.stderr
    # A small malformed body with a highly amplified JSON array is rejected
    # before general JSON tree decoding, and never written over.
    oversized_structure=b'['+b'0,'*200001+b'0]';snap.write_bytes(oversized_structure)
    p=subprocess.run([*base],capture_output=True,timeout=30);assert p.returncode!=0 and b'structure budget' in p.stderr,p.stderr
    assert snap.read_bytes()==oversized_structure
    print('PASS L-DOC budgets CLI: repeated pure operations, aggregate document limit, JSON structure budget, unchanged snapshot')
