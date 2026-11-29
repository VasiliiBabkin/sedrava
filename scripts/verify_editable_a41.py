"""A41 real HTTP and Chromium acceptance, using isolated project data."""
import concurrent.futures,hashlib,json,os,secrets,selectors,shutil,subprocess,tempfile,urllib.error,urllib.request
from pathlib import Path
from verify_sales_web_a22 import BIN,ROOT
with tempfile.TemporaryDirectory(prefix="sedrava-a41-") as t:
    root=Path(t);src=root/"project";src.mkdir();data=root/"data";data.mkdir(mode=0o700)
    auth=root/"auth.json";tokens={n:secrets.token_hex(32) for n in ("reader","writer","engineer")}
    auth.write_text(json.dumps([{"id":n,"sha256":hashlib.sha256(v.encode()).hexdigest(),"role":"read" if n=="reader" else "write"} for n,v in tokens.items()]));auth.chmod(0o600)
    for f in ("domain.sdr","sedrava-project.json"):
        shutil.copy2(ROOT/"examples/editable_stock"/f,src/f)
    def run(*args,ok=True,cwd=src):
        p=subprocess.run([str(BIN),*map(str,args)],cwd=cwd,capture_output=True,text=True,timeout=30)
        assert (p.returncode==0)==ok,(args,p.stdout,p.stderr)
        return p.stdout
    run("test")
    built=Path(run("build").strip())
    assert len(json.loads((built/"migrations.json").read_text())["steps"])==4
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
        if lock.exists():
            assert lock.read_text().strip()==f"pid={p.pid}";lock.unlink()
    calls=0
    def raw(path,body,session=None,key=None):
        headers={"Content-Type":"application/json"}
        if session:headers["Authorization"]=session
        if key:headers["Idempotency-Key"]=key
        req=urllib.request.Request(url+path,data=json.dumps(body).encode(),headers=headers,method="POST")
        try:r=urllib.request.urlopen(req,timeout=8)
        except urllib.error.HTTPError as e:r=e
        with r:return r.status,json.loads(r.read())
    def call(path,body,session=None,key=None,status=200):
        global calls
        calls+=1
        result=raw(path,body,session,key)
        assert result[0]==status,(path,result,status)
        return result[1]
    def login(n):return "Session "+call("/session-login",{},"Bearer "+tokens[n])["token"]
    def q(n,s):return call("/domain-"+n+"-list",{"after":""},s)["rows"]
    p,url=start()
    try:
        w,r,e=login("writer"),login("reader"),login("engineer")
        for key in ("c01","c02"):call("/domain-category-create",{"id":key,"f_name":key},w,"a41-"+key+"-create")
        body={"id":"p01","f_category":"c01","f_name":"Товар","f_quantity":5,"f_active":True}
        call("/domain-product-create",body,w,"a41-product-create")
        assert q("product",r)==[["p01","c01","Товар",5,True,0]]
        edit={**body,"expected":0,"next":1,"f_name":"Новый товар","f_quantity":8,"f_active":False,"f_category":"c02"}
        saved=(data/"app.log").read_bytes()
        for i,patch,status in [(1,{"next":0},422),(2,{"next":2},422),(3,{"expected":-1,"next":0},422),(4,{"expected":2147483647,"next":2147483648},422),(5,{"f_quantity":-1},422),(6,{"f_name":" "},422),(7,{"f_active":1},422),(8,{"f_category":"missing"},409),(9,{"id":"absent"},409)]:
            call("/domain-product-edit",{**edit,**patch},w,f"a41-invalid-{i:04}",status)
        call("/domain-product-edit",edit,r,"a41-read-denied",403)
        call("/domain-product-edit",edit,status=401)
        call("/domain-product-edit",edit,w,status=428)
        assert (data/"app.log").read_bytes()==saved
        contenders=[(edit,w,"a41-race-one"),({**edit,"f_quantity":9},e,"a41-race-two")]
        with concurrent.futures.ThreadPoolExecutor(2) as pool:
            results=list(pool.map(lambda x:raw("/domain-product-edit",*x),contenders))
        calls+=2
        assert sorted(x[0] for x in results)==[200,409],results
        winner=next(i for i,x in enumerate(results) if x[0]==200)
        payload,owner,key=contenders[winner];receipt=results[winner][1]
        assert receipt["affected"]==1
        saved=(data/"app.log").read_bytes()
        assert call("/domain-product-edit",payload,owner,key)=={**receipt,"replayed":True}
        call("/domain-product-edit",{**payload,"f_name":"Другое"},owner,key,409)
        call("/domain-product-edit",edit,w,"a41-stale-version",409)
        assert (data/"app.log").read_bytes()==saved
        assert q("product",r)==[["p01","c02","Новый товар",payload["f_quantity"],False,1]]
        # A->B->A values cannot restore an old revision.
        back={**body,"expected":1,"next":2}
        call("/domain-product-edit",back,w,"a41-restore-values")
        assert q("product",r)==[["p01","c01","Товар",5,True,2]]
        saved=(data/"app.log").read_bytes()
        call("/domain-product-edit",edit,w,"a41-aba-refusal",409)
        assert (data/"app.log").read_bytes()==saved
        if os.environ.get("SEDRAVA_A41_BROWSER")=="1":
            subprocess.run(["node",str(ROOT/"scripts/verify_editable_a41.cjs")],env={**os.environ,"A41_URL":url,"A41_WRITER":tokens["writer"],"A41_READER":tokens["reader"]},check=True,timeout=120)
            assert q("product",r)==[["p01","c02","Исправлено в браузере",11,False,3]]
        else:assert q("product",r)==[["p01","c01","Товар",5,True,2]]
        final=q("product",r);saved=(data/"app.log").read_bytes()
    finally:stop(p)
    p,url=start()
    try:
        r=login("reader");assert q("product",r)==final
        assert (data/"app.log").read_bytes()==saved
    finally:stop(p)
    run("project","verify-package",package)
    # Removing opt-in changes the schema and is refused against existing data.
    original=(src/"domain.sdr").read_text()
    (src/"domain.sdr").write_text(original.replace("    editable\n",""))
    run("migrate","--data",data,"--trusted","--apply",ok=False)
    assert (data/"app.log").read_bytes()==saved
    print("PASS A41",calls,"direct HTTP; typed edit, successor guard, roles, FK, two-writer race, ABA refusal, replay, immutable package, restart, schema drift refusal")
