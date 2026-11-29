"use strict";
const assert=require("node:assert/strict");
const {chromium}=require("playwright");
(async()=>{
 const browser=await chromium.launch({headless:true});
 try{
 const page=await browser.newPage(),writes=[],errors=[];
 let lose=true;
 page.on("pageerror",e=>errors.push(e.message));
 await page.route("**/domain-*-delete",async route=>{
    const req=route.request(),path=new URL(req.url()).pathname;
    writes.push({path,body:req.postDataJSON(),key:req.headers()["idempotency-key"]});
    if(lose&&path==="/domain-product-delete"){lose=false;const res=await route.fetch();assert.equal(res.status(),200);await route.abort("failed");return;}
    await route.continue();
 });
 const q=s=>page.locator(s),remote=n=>q('[data-remote="'+n+'"]');
 async function ready(n,s="success"){await page.waitForFunction(([n,s])=>document.querySelector('[data-remote="'+n+'"]').dataset.status===s,[n,s]);}
 async function login(role){await q("[data-session-key]").fill(process.env["A42_"+role.toUpperCase()]);await q("[data-session-login]").click();await page.waitForFunction(r=>document.querySelector("[data-session-status]").textContent.includes("Подключено: "+r),role);}
 async function load(n,s="success"){await q('[data-request="'+n+'"]').click();await ready(n,s);}
 async function pick(n,id){await remote("list_"+n).locator("article").filter({hasText:id}).first().locator('[data-remote-pick^="id:did_'+n+' "]').click();}
 const check=n=>q('[data-check="dc_'+n+'"]'),del=n=>q('[data-request="delete_'+n+'"]');
 await page.goto(process.env.A42_URL);await login("writer");await ready("list_category");
 assert.equal(await del("category").isVisible(),false);
 await pick("category","c01");assert.equal(await del("category").isVisible(),false);
 await check("category").check();assert.equal(await del("category").isVisible(),true);
 await pick("category","c02");assert.equal(await check("category").isChecked(),false);
 assert.equal(await del("category").isVisible(),false);assert.equal(writes.length,0);
 await pick("category","c01");await check("category").check();await load("delete_category","error");
 assert.match(await remote("delete_category").textContent(),/409/);
 await q('[data-action="go_product"]').click();await ready("list_product");
 await q('[data-input="vf_products"]').fill("c01");await load("vread_products");await load("vread_activity");
 assert.equal(await remote("vread_products").locator("article").count(),1);
 assert.equal(await remote("vread_activity").locator("article").count(),1);
 await pick("product","p02");await check("product").check();
 await load("delete_product","error");const lost=writes.at(-1);
 await load("list_product");await pick("product","p03");
 assert.match(await q("#sedrava-error").textContent(),/незавершённого удаления/);
 assert.equal(await q('[data-state="did_product"]').textContent(),"p02");
 await q('[data-action="canceldelete_product"]').click();
 assert.equal(await del("product").isVisible(),false);
 await check("product").check();await load("delete_product");assert.deepEqual(writes.at(-1),lost);
 await ready("list_product");await ready("vread_products");await ready("vread_activity");
 assert.equal(await del("product").isVisible(),false);
 assert.equal(await remote("list_product").locator("article").count(),1);
 assert.equal(await remote("vread_products").locator("article").count(),0);
 assert.match(await remote("vread_activity").textContent(),/1/);
 await pick("product","p03");await check("product").check();await load("delete_product");
 await ready("list_product");await ready("vread_activity");
 for(const n of ["list_product","vread_products","vread_activity"])assert.equal(await remote(n).locator("article").count(),0);
 await q('[data-action="go_category"]').click();await load("list_category");await pick("category","c01");
 await check("category").check();await load("delete_category");await ready("list_category");
 assert.equal(await remote("list_category").locator("article").count(),2);
 await q("[data-session-logout]").click();await page.waitForFunction(()=>document.querySelector("[data-session-status]").textContent==="Не подключено");
 assert.equal(await del("category").isVisible(),false);
 await login("reader");await ready("list_category");await pick("category","c02");await check("category").check();await load("delete_category","error");assert.match(await remote("delete_category").textContent(),/403/);
 assert.deepEqual(errors,[]);
 console.log("PASS A42 Chromium: explicit select/confirm, reset on selection, FK refusal, lost response exact replay, refreshed list/filter/report, parent delete, reader refusal; delete requests",writes.length);
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
