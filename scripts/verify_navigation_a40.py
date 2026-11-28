"""A40 browser test: cursor navigation and selected history on a fresh format 2 project."""
import hashlib,json,os,secrets,selectors,shutil,subprocess,tempfile
from pathlib import Path
from verify_sales_web_a22 import BIN,ROOT
with tempfile.TemporaryDirectory(prefix="sedrava-a40c-") as t:
    root=Path(t);src=root/"project";src.mkdir();data=root/"data";data.mkdir(mode=0o700)
    auth=root/"auth.json";tokens={n:secrets.token_hex(32) for n in ("reader","writer")}
    auth.write_text(json.dumps([{"id":n,"sha256":hashlib.sha256(v.encode()).hexdigest(),"role":"read" if n=="reader" else "write"} for n,v in tokens.items()]));auth.chmod(0o600)
    for f in ("domain.sdr","sedrava-project.json"):
        shutil.copy2(ROOT/"examples/service_complete"/f,src/f)
    def run(*args):
        p=subprocess.run([str(BIN),*map(str,args)],cwd=src,capture_output=True,text=True,check=True,timeout=30);return p.stdout
    run("test")
    run("migrate","--data",data,"--trusted","--apply")
    p=subprocess.Popen([str(BIN),"serve","--data",str(data),"--trusted","--auth-file",str(auth),"--allow-write","--port","0","--max-requests","200"],cwd=src,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
    try:
        with selectors.DefaultSelector() as sel:
            sel.register(p.stdout,selectors.EVENT_READ);assert sel.select(15)
            line=p.stdout.readline().strip()
        assert line.startswith("LISTENING http://127.0.0.1:"),line
        # Seed through actual authenticated HTTP, outside the browser request budget.
        import urllib.request
        url=line.split(" ",1)[1]
        def call(path,body,auth,key=None):
            h={"Authorization":auth,"Content-Type":"application/json"}
            if key:h["Idempotency-Key"]=key
            with urllib.request.urlopen(urllib.request.Request(url+path,data=json.dumps(body).encode(),headers=h,method="POST"),timeout=8) as r:return json.load(r)
        session="Session "+call("/session-login",{},"Bearer "+tokens["writer"])["token"]
        for n,b in [("client",{"id":"c01","f_name":"Клиент","f_contact":""}),("site",{"id":"s01","f_client":"c01","f_name":"Объект","f_address":"Адрес"}),("asset",{"id":"a01","f_site":"s01","f_name":"Контроллер","f_serial":""})]:
            call("/domain-"+n+"-create",b,session,"a40c-"+n+"-0001")
        for i in range(1,41):
            call("/domain-ticket-create",{"id":f"t{i:02}","f_asset":"a01","f_issue":f"Заявка {i}","f_priority":1,"ev_day":"2026-11-28"},session,f"a40c-ticket-{i:04}")
        rev="t01"
        for i in range(1,23):
            event=f"x{i:02}"
            call("/workflow-work",{"subject":"t01","expected":rev,"event":event,"note":"Работа","ev_day":"2026-11-28","ev_minutes":2,"ev_cost":3},session,f"a40c-event-{i:04}")
            rev=event
        call("/session-logout",{},session)
        subprocess.run(["node",str(ROOT/"scripts/verify_navigation_a40.cjs")],env={**os.environ,"A40_URL":line.split(" ",1)[1],"A40_WRITER":tokens["writer"],"A40_READER":tokens["reader"]},check=True,timeout=150)
    finally:
        p.terminate();p.wait(timeout=8)
