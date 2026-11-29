"""A43 integrated CRUD + workflow acceptance on one packaged application."""
import hashlib,json,os,secrets,selectors,shutil,subprocess,tempfile,urllib.error,urllib.request
from pathlib import Path
from verify_sales_web_a22 import BIN,ROOT
with tempfile.TemporaryDirectory(prefix="sedrava-a43-") as t:
    root=Path(t);src=root/"project";shutil.copytree(ROOT/"examples/service_crud",src)
    data=root/"data";data.mkdir(mode=0o700);auth=root/"auth.json"
    tokens={n:secrets.token_hex(32) for n in ("writer","reader")}
    auth.write_text(json.dumps([{"id":n,"sha256":hashlib.sha256(v.encode()).hexdigest(),"role":"write" if n=="writer" else "read"} for n,v in tokens.items()]));auth.chmod(0o600)
    def run(*args,ok=True,cwd=src):
        p=subprocess.run([str(BIN),*map(str,args)],cwd=cwd,capture_output=True,text=True,timeout=30)
        assert (p.returncode==0)==ok,(args,p.stdout,p.stderr);return p.stdout
    run("test")
    build=Path(run("build").strip())
    assert (build/"app.sdr").read_text().count("\nservice ")==22
    assert (build/"api.sdr").read_text().count("\nroute ")==22
    assert len(json.loads((build/"migrations.json").read_text())["steps"])==13
    package=root/"bundle";run("package","--output",package);run("project","verify-package",package)
    run("migrate","--data",data,"--trusted","--apply")
    def start():
        p=subprocess.Popen([str(BIN),"serve","--data",str(data),"--trusted","--auth-file",str(auth),"--allow-write","--port","0","--max-requests","300"],cwd=package,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
        with selectors.DefaultSelector() as sel:
            sel.register(p.stdout,selectors.EVENT_READ);assert sel.select(15)
            line=p.stdout.readline().strip()
        assert line.startswith("LISTENING http://127.0.0.1:"),line
        return p,line.split(" ",1)[1]
    def stop(p):
        p.terminate();p.wait(timeout=8)
        lock=data/"app.log.lock"
        if lock.exists():assert lock.read_text().strip()==f"pid={p.pid}";lock.unlink()
    calls=0
    def call(path,body,session=None,key=None,status=200):
        global calls
        calls+=1
        h={"Content-Type":"application/json"}
        if session:h["Authorization"]=session
        if key:h["Idempotency-Key"]=key
        req=urllib.request.Request(url+path,data=json.dumps(body).encode(),headers=h,method="POST")
        try:r=urllib.request.urlopen(req,timeout=8)
        except urllib.error.HTTPError as e:r=e
        with r:
            raw=r.read();assert r.status==status,(path,r.status,status,raw);return json.loads(raw)
    def login(n):return "Session "+call("/session-login",{},"Bearer "+tokens[n])["token"]
    def listing(n,s):return call("/domain-"+n+"-list",{"after":""},s)["rows"]
    def write(n,op,b,s,status=200,key=None):return call("/domain-"+n+"-"+op,b,s,key or f"a43-{n}-{op}-{calls:05}",status)
    p,url=start()
    try:
        w,r=login("writer"),login("reader")
        records={
            "client":{"id":"c01","f_name":"Заказчик","f_contact":""},
            "site":{"id":"s01","f_client":"c01","f_name":"Объект","f_address":"Адрес"},
            "asset":{"id":"a01","f_site":"s01","f_name":"Контроллер","f_serial":"SN1"},
        }
        for n,b in records.items():
            write(n,"create",b,w)
            assert listing(n,r)[0][-1]==0
        ticket={"id":"t01","f_asset":"a01","f_issue":"Проверка","f_priority":1,"ev_day":"2026-11-29"}
        assert write("ticket","create",ticket,w)["affected"]==2
        for n,b in records.items():
            changed={**b,"f_name":b["f_name"]+" обновлён","expected":0,"next":1}
            write(n,"edit",changed,w)
            saved=(data/"app.log").read_bytes()
            write(n,"edit",changed,w,409)
            write(n,"delete",{"id":b["id"],"expected":1},w,409)
            write(n,"delete",{"id":b["id"],"expected":1},r,403)
            assert (data/"app.log").read_bytes()==saved
            assert listing(n,r)[0][-1]==1
        # A disposable branch of the directory can be deleted in dependency order.
        for n,b in records.items():
            disposable={**b,"id":b["id"].replace("01","02")}
            if n=="site":disposable["f_client"]="c02"
            if n=="asset":disposable["f_site"]="s02"
            write(n,"create",disposable,w)
        for n in ("asset","site","client"):
            b={"id":records[n]["id"].replace("01","02"),"expected":0}
            key="a43-disposable-"+n
            receipt=write(n,"delete",b,w,key=key)
            assert write(n,"delete",b,w,key=key)=={**receipt,"replayed":True}
            assert len(listing(n,r))==1
        work={"subject":"t01","expected":"t01","event":"event01","note":"Работа","ev_day":"2026-11-29","ev_minutes":45,"ev_cost":1500}
        assert call("/workflow-work",work,w,"a43-work-event01")["affected"]==2
        close={"subject":"t01","expected":"event01","event":"event02","note":"Закрытие","ev_day":"2026-11-29"}
        call("/workflow-close",close,w,"a43-close-event02")
        reopen={**close,"expected":"event02","event":"event03","note":"Возврат"}
        call("/workflow-reopen",reopen,w,"a43-reopen-event03")
        assert call("/view-totals",{"subject":"t01"},r)["rows"]==[["t01",4,45,1500]]
        assert call("/view-statuses",{"after":""},r)["rows"]==[["open",1]]
        assert len(call("/view-tickets",{"after":"","value":"open"},r)["rows"])==1
        assert len(call("/view-equipment",{"after":"","value":"a01"},r)["rows"])==1
        assert len(call("/workflow-history",{"subject":"t01","after":""},r)["rows"])==4
        assert listing("ticket",r)[0][-2:]==["open","event03"]
        # No generated edit/delete for lifecycle entities.
        call("/domain-ticket-delete",{"id":"t01","expected":0},w,"a43-ticket-forbidden",404)
        call("/domain-ticket-edit",{"id":"t01","expected":0},w,"a43-ticket-edit-denied",404)
        if os.environ.get("SEDRAVA_A43_BROWSER")=="1":
            subprocess.run(["node",str(ROOT/"scripts/verify_integrated_a43.cjs")],env={**os.environ,"A43_URL":url,"A43_WRITER":tokens["writer"]},check=True,timeout=150)
            assert call("/view-totals",{"subject":"t01"},r)["rows"]==[["t01",5,60,2000]]
        final={n:listing(n,r) for n in (*records,"ticket")}
        saved=(data/"app.log").read_bytes()
    finally:stop(p)
    p,url=start()
    try:
        r=login("reader")
        assert {n:listing(n,r) for n in final}==final
        assert (data/"app.log").read_bytes()==saved
    finally:stop(p)
    run("project","verify-package",package)
    print("PASS A43 integrated service journal:",calls,"direct HTTP; all 22 routes, protected CRUD, lifecycle, reports, restart and immutable package")
