"""A42: restrict deletion, stale revision and durable tombstones."""
import concurrent.futures,hashlib,json,os,secrets,selectors,shutil,subprocess,tempfile,urllib.error,urllib.request
from pathlib import Path
from verify_sales_web_a22 import BIN,ROOT
with tempfile.TemporaryDirectory(prefix="sedrava-a42-") as t:
    root=Path(t);src=root/"project";src.mkdir();data=root/"data";data.mkdir(mode=0o700)
    auth=root/"auth.json";tokens={n:secrets.token_hex(32) for n in ("reader","writer","engineer")}
    auth.write_text(json.dumps([{"id":n,"sha256":hashlib.sha256(v.encode()).hexdigest(),"role":"read" if n=="reader" else "write"} for n,v in tokens.items()]));auth.chmod(0o600)
    for f in ("domain.sdr","sedrava-project.json"):
        shutil.copy2(ROOT/"examples/crud_stock"/f,src/f)
    def run(*args,ok=True,cwd=src):
        p=subprocess.run([str(BIN),*map(str,args)],cwd=cwd,capture_output=True,text=True,timeout=30)
        assert (p.returncode==0)==ok,(args,p.stdout,p.stderr)
        return p.stdout
    run("test");package=root/"bundle";run("package","--output",package);run("project","verify-package",package)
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
        calls+=1;result=raw(path,body,session,key)
        assert result[0]==status,(path,result,status)
        return result[1]
    def login(n):return "Session "+call("/session-login",{},"Bearer "+tokens[n])["token"]
    def q(n,s):return call("/domain-"+n+"-list",{"after":""},s)["rows"]
    def product(id,category="c01"):
        return {"id":id,"f_category":category,"f_name":id,"f_quantity":5,"f_active":True}
    p,url=start()
    try:
        w,r,e=login("writer"),login("reader"),login("engineer")
        for id in ("c01","c02","c03"):call("/domain-category-create",{"id":id,"f_name":id},w,"a42-category-"+id)
        for id in ("p01","p02"):call("/domain-product-create",product(id),w,"a42-product-"+id)
        body={"id":"p01","expected":0}
        saved=(data/"app.log").read_bytes()
        for path,b,s,k,status in [
            ("/domain-category-delete",{"id":"c01","expected":0},w,"a42-fk-parent",409),
            ("/domain-product-delete",body,r,"a42-reader-deny",403),
            ("/domain-product-delete",body,None,"a42-no-auth",401),
            ("/domain-product-delete",body,w,None,428),
            ("/domain-product-delete",{**body,"expected":-1},w,"a42-negative-version",422),
            ("/domain-product-delete",{**body,"expected":True},w,"a42-invalid-bool",422),
            ("/domain-product-delete",{**body,"expected":1},w,"a42-stale-version",409),
            ("/domain-product-delete",{"id":"missing","expected":0},w,"a42-absent-record",409),
        ]:call(path,b,s,k,status)
        assert (data/"app.log").read_bytes()==saved
        # Competing edit/delete of the same revision: precisely one commits.
        contenders=[("/domain-product-edit",{**product("p01"),"expected":0,"next":1,"f_quantity":7},e,"a42-race-edit"),("/domain-product-delete",body,w,"a42-race-delete")]
        with concurrent.futures.ThreadPoolExecutor(2) as pool:results=list(pool.map(lambda args:raw(*args),contenders))
        calls+=2;assert sorted(x[0] for x in results)==[200,409],results
        if results[0][0]==200:
            assert q("product",r)[0][-1]==1
            call("/domain-product-delete",body,w,"a42-race-stale",409)
            body["expected"]=1
            key="a42-delete-after-edit";receipt=call("/domain-product-delete",body,w,key)
        else:key="a42-race-delete";receipt=results[1][1]
        assert receipt["affected"]==1
        saved=(data/"app.log").read_bytes()
        assert call("/domain-product-delete",body,w,key)=={**receipt,"replayed":True}
        call("/domain-product-delete",{**body,"id":"p02"},w,key,409)
        call("/domain-product-delete",body,w,"a42-repeat-new-key",409)
        call("/domain-product-create",product("p01"),w,"a42-reinsert-tombstone",409)
        call("/domain-product-edit",{**product("p01"),"expected":0,"next":1},w,"a42-old-edit",409)
        assert (data/"app.log").read_bytes()==saved
        assert q("product",r)==[["p02","c01","p02",5,True,0]]
        assert call("/view-products",{"after":"","value":"c01"},r)["rows"]==[["p02","c01","p02",5,True]]
        assert call("/view-activity",{"after":""},r)["rows"]==[[True,1]]
        if os.environ.get("SEDRAVA_A42_BROWSER")=="1":
            call("/domain-product-create",product("p03","c02"),w,"a42-browser-other")
            subprocess.run(["node",str(ROOT/"scripts/verify_deletion_a42.cjs")],env={**os.environ,"A42_URL":url,"A42_WRITER":tokens["writer"],"A42_READER":tokens["reader"]},check=True,timeout=120)
        else:
            call("/domain-product-delete",{"id":"p02","expected":0},w,"a42-remove-last-child")
            call("/domain-category-delete",{"id":"c01","expected":0},w,"a42-remove-parent")
        assert q("product",r)==[]
        assert q("category",r)==[["c02","c02",0],["c03","c03",0]]
        saved=(data/"app.log").read_bytes()
        call("/domain-product-create",product("p04"),w,"a42-deleted-parent-ref",409)
        call("/domain-category-create",{"id":"c01","f_name":"new"},w,"a42-parent-reuse",409)
        assert (data/"app.log").read_bytes()==saved
    finally:stop(p)
    p,url=start()
    try:
        w=login("writer")
        assert call("/domain-product-delete",body,w,key)=={**receipt,"replayed":True}
        call("/domain-product-create",product("p01","c02"),w,"a42-restart-reuse",409)
        call("/domain-category-create",{"id":"c01","f_name":"new"},w,"a42-restart-parent-reuse",409)
        assert q("product",w)==[]
        assert (data/"app.log").read_bytes()==saved
    finally:stop(p)
    run("project","verify-package",package)
    original=(src/"domain.sdr").read_text()
    (src/"domain.sdr").write_text(original.replace("    deletable\n",""))
    run("migrate","--data",data,"--trusted","--apply",ok=False)
    assert (data/"app.log").read_bytes()==saved
    print("PASS A42",calls,"direct HTTP; FK restrict, roles, stale revision, edit/delete race, durable replay/tombstone, refreshed reports, restart, semantic drift refusal")
