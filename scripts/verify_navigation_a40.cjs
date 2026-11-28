"use strict";
const assert=require("node:assert/strict");
const {chromium}=require("playwright");
const url=process.env.A40_URL;
(async()=>{
 const browser=await chromium.launch({headless:true});
 try{
 const page=await browser.newPage(), errors=[], reads=[];
 page.on("pageerror",e=>errors.push(e.message));
 page.on("request",r=>{const p=new URL(r.url()).pathname;if(r.method()==="POST")reads.push({path:p,body:r.postDataJSON()});});
 const q=s=>page.locator(s),remote=n=>q('[data-remote="'+n+'"]');
 const count=p=>reads.filter(x=>x.path===p).length;
 const rows=n=>remote(n).locator("[data-remote-results] article");
 async function ready(n){await page.waitForFunction(n=>document.querySelector('[data-remote="'+n+'"]').dataset.status==="success",n);}
 async function input(n,v){await q('[data-input="'+n+'"]').fill(v);}
 async function val(n){return q('[data-input="'+n+'"]').inputValue();}
 async function load(n){await q('[data-request="'+n+'"]').click();await ready(n);}
 async function nav(n,k){await remote(n).locator('[data-page="'+k+'"]').click();await ready(n);}
 async function pick(n,id){await rows(n).filter({hasText:id}).first().locator('[data-remote-pick="id:wf_selected w_revision:wf_expected"]').click();}
 async function totals(v){await page.waitForFunction(e=>{const p=document.querySelector('[data-remote="vread_totals"]');return p.dataset.status==="success"&&JSON.stringify([...p.querySelectorAll("[data-row-field]")].map(x=>x.textContent))===JSON.stringify(e)},v);}
 await page.goto(url);
 await q("[data-session-key]").fill(process.env.A40_WRITER);await q("[data-session-login]").click();
 await ready("list_client");await q('[data-action="go_ticket"]').click();await ready("list_ticket");
 assert.equal(await rows("list_ticket").count(),20);
 assert.equal(await remote("list_ticket").locator('[data-page="first"]').isDisabled(),true);
 await nav("list_ticket","next");assert.equal(await val("after_ticket"),"t20");assert.equal(await rows("list_ticket").count(),20);
 await nav("list_ticket","next");assert.equal(await rows("list_ticket").count(),0);assert.equal(await remote("list_ticket").locator('[data-page="next"]').isDisabled(),true);
 await nav("list_ticket","first");assert.equal(await val("after_ticket"),"");assert.equal(await rows("list_ticket").count(),20);
 assert.equal(count("/workflow-history"),0);assert.equal(count("/view-totals"),0);
 await pick("list_ticket","t01");await ready("wf_history");await totals(["t01","23","44","66"]);
 assert.equal(count("/workflow-history"),1);assert.equal(count("/view-totals"),1);
 await nav("wf_history","next");assert.equal(await rows("wf_history").count(),3);assert.notEqual(await val("wf_after"),"");
 await pick("list_ticket","t02");await ready("wf_history");await totals(["t02","1","0","0"]);
 assert.equal(await val("wf_after"),"");assert.equal(await rows("wf_history").count(),1);
 assert.equal(count("/workflow-history"),3);assert.equal(count("/view-totals"),2);
 await input("wf_selected","t03");await page.waitForTimeout(120);
 assert.equal(count("/workflow-history"),3);assert.equal(count("/view-totals"),2);
 assert.equal(await rows("wf_history").count(),0);
 await input("vf_tickets","open");await load("vread_tickets");
 assert.equal(await rows("vread_tickets").count(),20);await nav("vread_tickets","next");assert.equal(await val("va_tickets"),"t20");
 await nav("vread_tickets","first");assert.equal(await val("va_tickets"),"");
 await q("[data-session-logout]").click();await page.waitForFunction(()=>document.querySelector("[data-session-status]").textContent==="Не подключено");
 assert.equal(await rows("wf_history").count(),0);assert.equal(await remote("wf_history").locator('[data-page="next"]').isDisabled(),true);
 assert.deepEqual(errors,[]);
 console.log("PASS A40c Chromium: 40 tickets, exact-full last page and empty recovery, filtered paging, 23-event history, automatic history/totals on selection, reset cursor, no typed-ID fetch, logout; POST requests",reads.length);
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
