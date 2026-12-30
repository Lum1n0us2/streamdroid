// Use a separate, disposable --dry-run --test-instance data folder.
// Pass a directory containing demo.png, demo.gif, demo.webp, demo.mp4 and demo.webm.
const {chromium} = require('playwright');
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const assert = require('node:assert/strict');
(async () => {
  const dir = process.argv[2];
  const browser = await chromium.launch({channel:'msedge',headless:true});
  try {
    const page = await browser.newPage({locale:'es-ES',viewport:{width:1440,height:900}});
    const errors = [];
    page.on('pageerror',e=>errors.push(e.message));
    page.setDefaultTimeout(12000);
    await page.goto('http://127.0.0.1:49355/');
    await page.waitForSelector('.tile');
    assert(await page.locator('#dry').isVisible(), 'requires --dry-run');
    const formats = ['png','gif','webp','mp4','webm'];
    await page.evaluate(() => {
      const t=page.items.find(t=>t.kind==='photo');
      page.items=['png','gif','webp','mp4','webm'].map((label,i)=>({
        ...t,id:'demo'+i,label,x:i%3*330,y:Math.floor(i/3)*300,w:330,h:300,image:''
      }));
      selected=null;draw();
    });
    for (let i=0;i<formats.length;i++){
      const ext=formats[i],file=path.join(dir,'demo.'+ext);
      const id=crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex')+'.'+ext;
      const tile=page.locator('.tile[data-id="demo'+i+'"]');
      await tile.click();
      const chosen=page.waitForEvent('filechooser');
      await page.click('#pickMedia');
      await (await chosen).setFiles(file);
      await page.waitForFunction(({i,id})=>page.items[i].image==='asset:'+id,{i,id});
      await tile.locator('.cover').waitFor();
      await page.waitForFunction(i=>{
        const n=document.querySelector('[data-id="demo'+i+'"] .cover');
        return n && (n.tagName==='IMG'?n.naturalWidth>0:n.muted&&n.loop&&n.currentTime>0);
      },i);
      console.log('PASS upload, identity and render',ext);
    }
    await page.click('#save');
    await page.waitForFunction(()=>document.querySelector('#saved').textContent==='Guardado');
    await page.reload();await page.waitForSelector('video.cover');
    await page.waitForFunction(()=>[...document.querySelectorAll('video.cover')].every(v=>v.currentTime>0));
    await page.click('#options');
    const download=page.waitForEvent('download');
    await page.getByText('Exportar copia de seguridad').click();
    const backup=await download;
    assert.equal(backup.suggestedFilename(),'backup.streamdroid');
    const before=await page.evaluate(()=>JSON.stringify(deck));
    page.once('dialog',d=>d.accept());
    await page.locator('#load').setInputFiles(await backup.path());
    await page.waitForFunction(()=>!document.querySelector('#modal').open);
    assert.equal(await page.evaluate(()=>JSON.stringify(deck)),before);
    assert.deepEqual(errors,[]);
    console.log('PASS save, reload and backup round trip');
  } finally {await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
