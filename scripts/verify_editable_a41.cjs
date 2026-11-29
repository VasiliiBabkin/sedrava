"use strict";
const assert=require("node:assert/strict");
const {chromium}=require("playwright");
(async()=>{
 const browser=await chromium.launch({headless:true});
 try{
 const page=await browser.newPage(),writes=[],errors=[];
 let lose=true;
 page.on("pageerror",e=>errors.push(e.message));
 await page.route("**/domain-product-edit",async route=>{
    const req=route.request();writes.push({body:req.postDataJSON(),key:req.headers()["idempotency-key"]});
    if(lose){lose=false;const res=await route.fetch();assert.equal(res.status(),200);await route.abort("failed");return;}
    await route.continue();
 });
 const q=s=>page.locator(s),remote=n=>q('[data-remote="'+n+'"]');
 async function ready(n,s="success"){await page.waitForFunction(([n,s])=>document.querySelector('[data-remote="'+n+'"]').dataset.status===s,[n,s]);}
 async function login(role){await q("[data-session-key]").fill(process.env["A41_"+role.toUpperCase()]);await q("[data-session-login]").click();await page.waitForFunction(r=>document.querySelector("[data-session-status]").textContent.includes("Подключено: "+r),role);}
 async function input(n,v){await q('[data-input="'+n+'"]').fill(String(v));}
 async function val(n){return q('[data-input="'+n+'"]').inputValue();}
 async function load(n,s="success"){await q('[data-request="'+n+'"]').click();await ready(n,s);}
 async function pick(){await remote("list_product").locator('[data-remote-pick^="id:eid_product "]').click();}
 await page.goto(process.env.A41_URL);await login("writer");await ready("list_category");
 await q('[data-action="go_product"]').click();await ready("list_product");await pick();
 assert.equal(await val("ed_product_name"),"Товар");assert.equal(await val("ed_product_quantity"),"5");
 assert.equal(await q('[data-check="ed_product_active"]').isChecked(),true);
 await input("ed_product_name","Исправлено в браузере");await input("ed_product_quantity",11);await input("ed_product_category","c02");
 await q('[data-check="ed_product_active"]').uncheck();
 await load("edit_product","error");
 assert.equal(writes[0].body.expected,2);assert.equal(writes[0].body.next,3);
 await input("ed_product_name","Другой черновик");await load("edit_product","error");assert.equal(writes.length,1);
 await input("ed_product_name","Исправлено в браузере");await load("edit_product");
 assert.deepEqual(writes[0],writes[1]);
 await ready("list_product");assert.match(await remote("list_product").textContent(),/Исправлено в браузере/);
 await pick();assert.equal(await val("ed_product_quantity"),"11");
 await q("[data-session-logout]").click();await page.waitForFunction(()=>document.querySelector("[data-session-status]").textContent==="Не подключено");
 await login("reader");await q('[data-action="go_product"]').click();await ready("list_product");await pick();
 await input("ed_product_name","Запрещено");await load("edit_product","error");assert.match(await remote("edit_product").textContent(),/403/);
 assert.deepEqual(errors,[]);
 console.log("PASS A41 Chromium: typed row selection, edit form, exact lost-response replay, changed draft refusal, refreshed list and reader rejection; writes",writes.length);
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
