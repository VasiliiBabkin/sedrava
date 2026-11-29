"use strict";
const assert=require("node:assert/strict");
const {chromium}=require("playwright");
(async()=>{
 const browser=await chromium.launch({headless:true});
 try {
  const page=await browser.newPage(),errors=[],requests=[];
  page.on("pageerror",e=>errors.push(e.message));
  page.on("request",r=>{if(r.method()==="POST")requests.push(new URL(r.url()).pathname);});
  const q=s=>page.locator(s),remote=n=>q('[data-remote="'+n+'"]');
  async function ready(n,s="success"){await page.waitForFunction(([n,s])=>document.querySelector('[data-remote="'+n+'"]').dataset.status===s,[n,s]);}
  async function go(n){await q('[data-action="go_'+n+'"]').click();await ready("list_"+n);}
  async function input(n,v){await q('[data-input="'+n+'"]').fill(String(v));}
  async function load(n,s="success"){await q('[data-request="'+n+'"]').click();await ready(n,s);}
  async function pick(n,id,binding){await remote("list_"+n).locator("article").filter({hasText:id}).first().locator('[data-remote-pick^="'+binding+'"]').click();}
  await page.goto(process.env.A43_URL);
  await q("[data-session-key]").fill(process.env.A43_WRITER);await q("[data-session-login]").click();await ready("list_client");
  // Edit all three directories with their original parent bindings.
  for(const [n,id] of [["client","c01"],["site","s01"],["asset","a01"]]){
   if(n!=="client")await go(n);
   await pick(n,id,"id:eid_"+n+" ");await input("ed_"+n+"_name","Новая подпись "+n);
   await load("edit_"+n);await ready("list_"+n);assert.match(await remote("list_"+n).textContent(),/Новая подпись/);
   await pick(n,id,"id:did_"+n+" ");await q('[data-check="dc_'+n+'"]').check();
   await load("delete_"+n,"error");assert.match(await remote("delete_"+n).textContent(),/409/);
   await q('[data-action="canceldelete_'+n+'"]').click();await load("list_"+n);
  }
  await go("ticket");await pick("ticket","t01","id:wf_selected ");
  await ready("wf_history");await ready("vread_totals");
  await input("ev_day","2026-11-29");await input("ev_minutes",15);await input("ev_cost",500);await input("wf_note","Продолжение");await load("wf_work");
  await page.waitForFunction(()=>{const r=document.querySelector('[data-remote="vread_totals"]');return r.dataset.status==="success" && [...r.querySelectorAll("[data-row-field]")].map(x=>x.textContent).join(",")==="t01,5,60,2000";});
  assert.equal(await q('[data-request="delete_ticket"]').count(),0);
  for(const width of [390,1366]){
   await page.setViewportSize({width,height:850});
   for(const n of ["client","site","asset","ticket"]){
    await go(n);
    const dims=await page.evaluate(()=>({w:document.documentElement.clientWidth,s:document.documentElement.scrollWidth}));
    assert.ok(dims.s<=dims.w,JSON.stringify({n,width,dims}));
   }
  }
  await q("[data-session-logout]").click();await page.waitForFunction(()=>document.querySelector("[data-session-status]").textContent==="Не подключено");
  assert.deepEqual(errors,[]);
  console.log("PASS A43 Chromium: combined directory edit/FK restrict, workflow and totals, 390/1366px layouts, logout; POST requests",requests.length);
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
