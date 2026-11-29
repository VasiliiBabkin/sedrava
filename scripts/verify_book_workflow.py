"""Exercise the book workflow using the exact published alpha.5 runtime."""
import hashlib,json,os,secrets,selectors,shutil,subprocess,tempfile,urllib.error,urllib.request
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
BIN=Path(os.environ["SEDRAVA_NATIVE_BIN"]).resolve()
assert subprocess.check_output([str(BIN),"--version"],text=True).strip()=="sedrava 0.12.0-alpha.5 (Rust alpha)"
with tempfile.TemporaryDirectory(prefix="book-workflow-") as t:
    root=Path(t);src=root/"tasks";shutil.copytree(ROOT/"book/examples/tasks",src)
    data=root/"data";data.mkdir(mode=0o700);auth=root/"auth.json"
    tokens={n:secrets.token_hex(32) for n in ("writer","reader")}
    auth.write_text(json.dumps([{"id":n,"sha256":hashlib.sha256(v.encode()).hexdigest(),"role":"write" if n=="writer" else "read"} for n,v in tokens.items()]));auth.chmod(0o600)
    subprocess.run([str(BIN),"migrate","--data",str(data),"--trusted","--apply"],cwd=src,check=True,capture_output=True,timeout=30)
    calls=0
    def start():
        p=subprocess.Popen([str(BIN),"serve","--data",str(data),"--trusted","--auth-file",str(auth),"--allow-write","--port","0"],cwd=src,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
        with selectors.DefaultSelector() as sel:
            sel.register(p.stdout,selectors.EVENT_READ);assert sel.select(15)
            line=p.stdout.readline().strip()
        assert line.startswith("LISTENING http://127.0.0.1:"),line
        return p,line.split(" ",1)[1]
    def stop(p):
        p.terminate();p.wait(timeout=8)
        lock=data/"app.log.lock"
        if lock.exists():
            assert lock.read_text().strip()==f"pid={p.pid}"
            lock.unlink()
    def call(path,body,session=None,key=None,status=200):
        global calls
        calls+=1
        headers={"Content-Type":"application/json"}
        if session:headers["Authorization"]=session
        if key:headers["Idempotency-Key"]=key
        req=urllib.request.Request(url+path,data=json.dumps(body).encode(),headers=headers,method="POST")
        try:r=urllib.request.urlopen(req,timeout=8)
        except urllib.error.HTTPError as e:r=e
        with r:
            raw=r.read();assert r.status==status,(path,r.status,status,raw)
            return json.loads(raw)
    def login(role):
        return "Session "+call("/session-login",{},"Bearer "+tokens[role])["token"]
    def rows(s):return call("/domain-task-list",{"after":""},s)["rows"]
    def history(s):return call("/workflow-history",{"subject":"task01","after":""},s)["rows"]
    p,url=start()
    try:
        w=login("writer");r=login("reader")
        assert call("/domain-task-create",{"id":"task01","f_name":"Отчёт"},w,"book-task-create-01")["affected"]==2
        assert rows(r)==[["task01","Отчёт","open","task01"]]
        body={"subject":"task01","expected":"task01","event":"event01","note":"Отчёт готов"}
        receipt=call("/workflow-finish",body,w,"book-task-finish-01")
        assert receipt["affected"]==2 and receipt["replayed"] is False
        saved=(data/"app.log").read_bytes()
        assert call("/workflow-finish",body,w,"book-task-finish-01")=={**receipt,"replayed":True}
        call("/workflow-finish",{**body,"note":"Изменение"},w,"book-task-finish-01",409)
        call("/workflow-finish",{**body,"event":"event02"},w,"book-task-stale-01",409)
        reopen={"subject":"task01","expected":"event01","event":"event02","note":"Повторная работа"}
        call("/workflow-reopen",reopen,r,"book-task-reader-01",403)
        assert (data/"app.log").read_bytes()==saved
        assert call("/workflow-reopen",reopen,w,"book-task-reopen-01")["affected"]==2
        saved=(data/"app.log").read_bytes()
        call("/workflow-finish",{**body,"expected":"event02","event":"event01"},w,"book-task-duplicate-01",409)
        assert (data/"app.log").read_bytes()==saved
        assert rows(r)==[["task01","Отчёт","open","event02"]]
        assert len(history(r))==3
    finally:stop(p)
    p,url=start()
    try:
        r=login("reader")
        assert rows(r)==[["task01","Отчёт","open","event02"]]
        assert len(history(r))==3
        assert (data/"app.log").read_bytes()==saved
    finally:stop(p)
print("PASS book alpha.5 workflow:",calls,"HTTP requests, atomic transitions, replay, stale revision, duplicate rollback, read-only role, restart")
