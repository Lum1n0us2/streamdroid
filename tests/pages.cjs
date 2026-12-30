// Run the phone UI with a recording bridge. No PC connection or pairing is needed.
const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const path=require('node:path');
const {pathToFileURL}=require('node:url');
const deck=require('../desktop/default.json');

(async()=>{
  const browser=await chromium.launch({channel:'msedge',headless:true});
  try{
    const p=await browser.newPage({locale:'es-ES',viewport:{width:859,height:419},hasTouch:true,reducedMotion:'reduce'});
    const errors=[];
    p.on('pageerror',e=>errors.push(e.message));
    const folder=process.argv[2]||path.join(__dirname,'../web');
    await p.goto(pathToFileURL(path.resolve(folder,'phone.html')).href);
    await p.evaluate(d=>{
      window.presses=[];
      window.Phone={screen(){},press(...args){window.presses.push(args)}};
      receive(JSON.stringify({type:'deck',rev:7,deck:d}));
    },deck);
    const tiles=p.locator('#pad .tile');
    assert.equal(await tiles.count(),31);
    const tabs=p.locator('.page-strip button');
    assert.deepEqual(await tabs.allTextContents(),['New 1','New 2','New 3']);
    const swipe=async dx=>p.evaluate(delta=>{
      const target=document.querySelector('#pad');
      for(const [type,x] of [['touchstart',420],['touchend',420+delta]]){
        const point=new Touch({identifier:1,target,clientX:x,clientY:150});
        target.dispatchEvent(new TouchEvent(type,{cancelable:true,touches:type==='touchstart'?[point]:[],changedTouches:[point]}));
      }
    },dx);
    await tabs.nth(1).tap();
    assert.equal(await tiles.count(),0);
    assert.match(await p.innerText('#note'),/New 2/);
    await swipe(-200);
    assert.equal(await tiles.count(),0);
    assert.match(await p.innerText('#note'),/New 3/);
    await swipe(-200);
    assert.equal(await tiles.count(),31);
    assert(await p.isHidden('#note'));
    await tabs.nth(2).tap();
    await p.waitForSelector('#note',{state:'hidden',timeout:4000});
    assert.equal(await p.locator('#pad > *').count(),0);
    await swipe(200);
    await swipe(200);
    await p.locator('.tile[data-kind=button]').getByText('Reproducir / Pausar',{exact:true}).tap();
    const play=deck.pages[0].items.find(t=>t.action?.key==='play_pause');
    assert.deepEqual(await p.evaluate(()=>window.presses),[[play.id,'',7]]);
    assert.deepEqual(errors,[]);
    console.log('PASS phone tabs, empty pages, temporary hint, swipes in both directions and play button');
  }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
