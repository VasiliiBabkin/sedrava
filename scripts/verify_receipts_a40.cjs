"use strict";
const assert=require("node:assert/strict");
const {chromium}=require("playwright");
const url=process.env.A40_URL;
(async()=>{
 const browser=await chromium.launch({headless:true});
 try{
 const page=await browser.newPage(),writes=[],errors=[];
 let lose=false,hold=false,release=null,malformed=false;
 page.on("pageerror",e=>errors.push(e.message));
 await page.route("**/workflow-*",async route=>{
   const req=route.request(),path=new URL(req.url()).pathname;
   if(!["/workflow-work","/workflow-close","/workflow-reopen"].includes(path))return route.continue();
   const item={path,body:req.postDataJSON(),key:req.headers()["idempotency-key"]};
   writes.push(item);
   if(lose){lose=false;const res=await route.fetch();assert.equal(res.status(),200);await route.abort("failed");return;}
   if(hold){hold=false;const res=await route.fetch();assert.equal(res.status(),200);await new Promise(r=>release=r);await route.fulfill({response:res});return;}
   if(malformed){malformed=false;const res=await route.fetch();assert.equal(res.status(),200);const d=await res.json();await route.fulfill({response:res,json:{...d,affected:1}});return;}
   await route.continue();
 });
 const q=s=>page.locator(s),remote=n=>q('[data-remote="'+n+'"]');
 const rows=n=>remote(n).locator("[data-remote-results] article");
 async function ready(n,s="success"){await page.waitForFunction(([n,s])=>document.querySelector('[data-remote="'+n+'"]').dataset.status===s,[n,s]);}
 async function input(n,v){await q('[data-input="'+n+'"]').fill(String(v));}
 async function val(n){return q('[data-input="'+n+'"]').inputValue();}
 async function load(n,s="success"){await q('[data-request="'+n+'"]').click();await ready(n,s);}
 async function pick(id){await ready("list_ticket");await rows("list_ticket").filter({hasText:id}).first().locator('[data-remote-pick="id:wf_selected w_revision:wf_expected"]').click();}
 async function totals(v){await page.waitForFunction(e=>{const p=document.querySelector('[data-remote="vread_totals"]');return p.dataset.status==="success"&&JSON.stringify([...p.querySelectorAll("[data-row-field]")].map(x=>x.textContent))===JSON.stringify(e)},v);}
 async function login(role){await q("[data-session-key]").fill(process.env["A40_"+role.toUpperCase()]);await q("[data-session-login]").click();await page.waitForFunction(r=>document.querySelector("[data-session-status]").textContent.includes("Подключено: "+r),role);}
 async function draft(expected,event,note){assert.equal(await val("wf_expected"),expected);assert.equal(await val("wf_event"),event);assert.equal(await val("wf_note"),note);}
 const last=()=>writes.at(-1);
 async function external(path,data,auth,key,status=200){
   const headers={Authorization:auth};if(key)headers["Idempotency-Key"]=key;
   const res=await page.request.post(url+path,{data,headers});assert.equal(res.status(),status,await res.text());return res.json();
 }
 await page.goto(url);await login("writer");await ready("list_client");
 await q('[data-action="go_ticket"]').click();await pick("t01");
 await input("ev_day","2026-11-29");await input("ev_minutes",45);await input("ev_cost",1500);
 await input("wf_note","Диагностика");await load("wf_work");const work=last();
 assert.equal(work.body.expected,"t01");assert.match(work.body.event,/^g-/);
 await draft(work.body.event,"","");await totals(["t01","2","45","1500"]);
 // No list re-selection. Explicit ID is also cleared only on confirmation.
 await input("wf_event","close01");await input("wf_note","Закрытие");
 lose=true;await load("wf_close","error");const close=last();
 await draft(work.body.event,"close01","Закрытие");
 await input("wf_note","Другой черновик");const n=writes.length;await load("wf_close","error");assert.equal(writes.length,n);
 await input("wf_note","Закрытие");await load("wf_close");assert.deepEqual(last(),close);
 await draft("close01","","");await totals(["t01","3","45","1500"]);
 // Malformed receipt leaves retry and draft intact even though server committed.
 await input("wf_note","Повторное открытие");malformed=true;await load("wf_reopen","error");const reopen=last();
 await draft("close01","","Повторное открытие");
 await load("wf_reopen");assert.deepEqual(last(),reopen);await draft(reopen.body.event,"","");await totals(["t01","4","45","1500"]);
 // A draft edited while a committed response is delayed is not rewritten.
 await input("wf_note","Первая версия комментария");hold=true;await q('[data-request="wf_work"]').click();
 await page.waitForFunction(()=>document.querySelector('[data-remote="wf_work"]').dataset.status==="loading");
 for(let i=0;i<100&&!release;i++)await page.waitForTimeout(30);assert.ok(release);
 const delayed=last();await input("wf_note","Новый черновик");release();await ready("wf_work");
 await draft(reopen.body.event,"","Новый черновик");
 await totals(["t01","5","90","3000"]);
 // The next attempt with stale revision is rejected, not silently rebased.
 await load("wf_work","error");assert.match(await remote("wf_work").textContent(),/409/);
 await draft(reopen.body.event,"","Новый черновик");
 await load("list_ticket");await pick("t01");await draft(delayed.body.event,"","Новый черновик");
 // If a concurrent writer advances after our lost response, replay returns only
 // our confirmed token. The next operation must still conflict, never adopt
 // the other writer's revision automatically.
 await input("wf_note","Своя запись");lose=true;await load("wf_work","error");const lost=last();
 const engine="Session "+(await external("/session-login",{},"Bearer "+process.env.A40_ENGINEER)).token;
 await external("/workflow-close",{subject:"t01",expected:lost.body.event,event:"external-close",note:"Другой исполнитель",ev_day:"2026-11-29"},engine,"a40d-external-close");
 await load("wf_work");assert.deepEqual(last(),lost);await draft(lost.body.event,"","");
 await totals(["t01","7","135","4500"]);
 await input("wf_note","Устаревшая версия");await load("wf_close","error");
 assert.match(await remote("wf_close").textContent(),/409/);await draft(lost.body.event,"","Устаревшая версия");
 await load("list_ticket");await pick("t01");await draft("external-close","","Устаревшая версия");
 // A fresh record can use its own version without copying IDs.
 await pick("t02");await draft("t02","","Устаревшая версия");await totals(["t02","1","0","0"]);
 await input("wf_note","Работа по второй");await load("wf_work");await draft(last().body.event,"","");await totals(["t02","2","45","1500"]);
 await external("/session-logout",{},engine);
 await q("[data-session-logout]").click();await page.waitForFunction(()=>document.querySelector("[data-session-status]").textContent==="Не подключено");
 await draft("","","");assert.equal(await page.evaluate(()=>localStorage.length+sessionStorage.length),0);
 assert.deepEqual(errors,[]);
 console.log("PASS A40d Chromium: confirmed revisions without reselection, exact lost/malformed replay, draft edits preserved, stale and concurrent writer conflict, second subject and logout; mutation HTTP requests",writes.length);
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
