"use strict";
const assert=require("node:assert/strict");
const {chromium}=require("playwright");
const url=process.env.A40_URL;
(async()=>{
 const browser=await chromium.launch({headless:true});
 try{
 const page=await browser.newPage();
 const errors=[], writes=[], paths=[];
 const uuid=/^g-[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
 let lose=null;
 page.on("pageerror",e=>errors.push(e.message));
 page.on("request",r=>{if(r.url().startsWith(url+"/"))paths.push(new URL(r.url()).pathname);});
 await page.route("**/*",async route=>{
   const req=route.request(),p=new URL(req.url()).pathname;
   if(!req.url().startsWith(url+"/")||!(/-create$/.test(p)||/^\/workflow-(work|close|reopen)$/.test(p)))return route.continue();
   const body=req.postDataJSON(),key=req.headers()["idempotency-key"];
   writes.push({p,body,key});
   if(lose===p){lose=null;const res=await route.fetch();assert.equal(res.status(),200);await route.abort("failed");return;}
   await route.continue();
 });
 const q=s=>page.locator(s),remote=n=>q('[data-remote="'+n+'"]');
 async function ready(n,s="success"){await page.waitForFunction(([n,s])=>document.querySelector('[data-remote="'+n+'"]').dataset.status===s,[n,s]);}
 async function login(role){await q("[data-session-key]").fill(process.env["A40_"+role.toUpperCase()]);await q("[data-session-login]").click();await page.waitForFunction(r=>document.querySelector("[data-session-status]").textContent.includes("Подключено: "+r),role);}
 async function logout(){await q("[data-session-logout]").click();await page.waitForFunction(()=>document.querySelector("[data-session-status]").textContent==="Не подключено");}
 async function input(n,v){await q('[data-input="'+n+'"]').fill(String(v));}
 async function val(n){return q('[data-input="'+n+'"]').inputValue();}
 async function load(n,s="success"){await q('[data-request="'+n+'"]').click();await ready(n,s);}
 async function row(n,id){await page.waitForFunction(([n,id])=>[...document.querySelectorAll('[data-remote="'+n+'"] article')].some(x=>x.textContent.includes(id)),[n,id]);return remote(n).locator("article").filter({hasText:id}).first();}
 async function pick(n,id,binding){await (await row(n,id)).locator('[data-remote-pick="'+binding+'"]').click();}
 async function totals(v){await page.waitForFunction(e=>{const r=document.querySelector('[data-remote="vread_totals"]');return r.dataset.status==="success"&&JSON.stringify([...r.querySelectorAll("[data-remote-results] article [data-row-field]")].map(x=>x.textContent))===JSON.stringify(e)},v);}
 function last(){return writes.at(-1);}
 await page.goto(url);await login("writer");await ready("list_client");
 // Unknown result after commit: generated ID and request key are reused exactly.
 assert.equal(await val("id_client"),"");
 await input("v_client_name","Автоматический клиент");
 lose="/domain-client-create";await load("create_client","error");
 const first=last(),client=first.body.id;assert.match(client,uuid);assert.equal(client,"g-"+first.key);
 assert.equal(await val("id_client"),"");
 const n=writes.length;
 await input("v_client_name","Изменённый черновик");await load("create_client","error");assert.equal(writes.length,n);
 await input("v_client_name","Автоматический клиент");await load("create_client");assert.deepEqual(last(),first);
 await row("list_client",client);assert.equal(await remote("list_client").locator("article").count(),1);
 // A subsequent confirmed create uses a distinct key, explicit IDs still work.
 await input("v_client_name","Второй клиент");await load("create_client");const second=last();assert.match(second.body.id,uuid);assert.notEqual(second.body.id,client);
 await row("list_client",second.body.id);
 await input("id_client","manual-client");await input("v_client_name","Явный ID");await load("create_client");assert.equal(last().body.id,"manual-client");
 await pick("list_client",client,"id:v_site_client");await ready("list_site");
 assert.equal(await val("v_site_client"),client);assert.equal(await val("id_site"),"");
 await input("v_site_name","Объект");await input("v_site_address","Адрес");await load("create_site");const site=last().body.id;assert.match(site,uuid);
 await pick("list_site",site,"id:v_asset_site");await ready("list_asset");
 await input("v_asset_name","Контроллер");await load("create_asset");const asset=last().body.id;assert.match(asset,uuid);
 await pick("list_asset",asset,"id:v_ticket_asset");await ready("list_ticket");
 await input("v_ticket_issue","Проверка");await input("ev_day","2026-11-28");await load("create_ticket");const ticket=last().body.id;assert.match(ticket,uuid);
 await pick("list_ticket",ticket,"id:wf_selected w_revision:wf_expected");assert.equal(await val("wf_expected"),ticket);
 await load("vread_totals");await totals([ticket,"1","0","0"]);await load("wf_history");
 assert.equal(await val("wf_event"),"");
 await input("wf_note","Работа");await input("ev_minutes",45);await input("ev_cost",1500);
 lose="/workflow-work";await load("wf_work","error");const work=last();assert.match(work.body.event,uuid);
 await load("wf_work");assert.deepEqual(last(),work);await totals([ticket,"2","45","1500"]);
 await ready("list_ticket");await pick("list_ticket",ticket,"id:wf_selected w_revision:wf_expected");assert.equal(await val("wf_expected"),work.body.event);
 await input("wf_note","Закрытие");await load("wf_close");const close=last();assert.match(close.body.event,uuid);assert.notEqual(close.body.event,work.body.event);
 await totals([ticket,"3","45","1500"]);await ready("wf_history");
 assert.equal(await remote("wf_history").locator("article").count(),3);
 await logout();assert.equal(await val("wf_selected"),"");assert.equal(await page.evaluate(()=>localStorage.length+sessionStorage.length),0);
 await login("reader");await ready("list_client");await input("v_client_name","Запрещено");await load("create_client","error");assert.match(await remote("create_client").textContent(),/403/);
 assert.deepEqual(errors,[]);
 console.log("PASS A40b Chromium: auto IDs across four entities, explicit ID, stable replay of create/work, changed draft refusal, FK selection, totals 45/1500, reader denial, logout; requests",paths.length,"writes",writes.length);
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
