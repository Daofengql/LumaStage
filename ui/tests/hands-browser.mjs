// Test the bundled Vue UI, inline workers and optional local MediaPipe test
// photos. Never launch the Windows application or request camera permissions.
import { chromium } from 'playwright-core'
import assert from 'node:assert/strict'
import { resolve, basename, dirname, join } from 'node:path'
import { readFileSync, existsSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const dist=resolve(dirname(fileURLToPath(import.meta.url)), '../dist')
const fixtures=process.argv[2]
const settings=readFileSync(resolve(dist,'../../crates/stage-app/src/settings_window.rs'),'utf8')
const policy=settings.match(/"Content-Security-Policy",\s*"([^"]+)"/)?.[1]
assert.ok(policy,'missing embedded document policy')
const browser=await chromium.launch({
  executablePath:process.env.HEADLESS_SHELL,
  headless:true, args:['--use-angle=swiftshader','--enable-unsafe-swiftshader','--disable-background-timer-throttling']
})
try {
  const context=await browser.newContext({viewport:{width:720,height:530},permissions:[],serviceWorkers:'block'})
  const origin='https://lumastage.test'
  const assets=[]
  let failHandModel=false
  await context.route('**/*',route=>{
    const url=new URL(route.request().url())
    if(url.origin!==origin) return route.abort()
    if(url.pathname==='/') return route.fulfill({
      path:join(dist,'index.html'), headers:{'Content-Security-Policy':policy}
    })
    if(url.pathname.startsWith('/mediapipe/')){
      assets.push(basename(url.pathname))
      if(failHandModel && url.pathname.endsWith('hand_landmarker.task'))
        return route.fulfill({status:404,body:''})
      return route.fulfill({path:join(dist,'mediapipe',basename(url.pathname))})
    }
    return route.abort()
  })
  const errors=[]
  context.on('weberror',e=>{ errors.push(String(e.error())); console.error(e.error()) })
  const page=await context.newPage()
  page.setDefaultTimeout(12000)
  page.on('console',msg=>{if(msg.type()==='error' && !msg.text().startsWith('INFO:') && !failHandModel) console.error(msg.text().slice(0,400))})
  await page.addInitScript(()=>{
    const canvas=document.createElement('canvas')
    const ctx=canvas.getContext('2d')
    window.changeImage=async(src,w=0,h=0,fraction=1)=>{
      const img=new Image()
      img.src=src
      await img.decode()
      canvas.width=w||img.width
      canvas.height=h||img.height
      ctx.fillStyle='#aaaaaa'
      ctx.fillRect(0,0,canvas.width,canvas.height)
      const scale=Math.min(canvas.width/img.width,canvas.height/img.height)*fraction
      const a=img.width*scale,b=img.height*scale
      ctx.drawImage(img,(canvas.width-a)/2,(canvas.height-b)/2,a,b)
    }
    // Never request a camera or microphone, even if the test environment grants access.
    Object.defineProperty(navigator,'mediaDevices',{value:{
      enumerateDevices:async()=>[],addEventListener(){},
      getUserMedia:async()=>{
        const stream=canvas.captureStream(14)
        const timer=setInterval(()=>ctx.drawImage(canvas,0,0),65)
        const track=stream.getVideoTracks()[0]
        Object.defineProperty(track,'label',{value:'本地测试画面'})
        const stop=track.stop.bind(track)
        track.stop=()=>{ clearInterval(timer); stop() }
        return stream
      }
    }})
    window.messages=[]
    window.ipc={postMessage(text){
      const msg=JSON.parse(text)
      if(msg.type==='cameraFrame') window.messages.push(msg)
    }}
    window.stoppedWorkers=0
    const OriginalWorker=window.Worker
    window.Worker=class extends OriginalWorker{
      terminate(){ window.stoppedWorkers++; super.terminate() }
    }
  })
  await page.goto(origin+'/')
  const button=name=>page.getByRole('button',{name,exact:true})
  const hands=page.getByRole('switch',{name:'手部追踪'})
  const camera=page.getByRole('switch',{name:'启用面捕'})
  await button('追踪设置').click()
  assert.equal(await hands.count(),0)
  await button('全身').click()
  assert.equal(await hands.getAttribute('aria-checked'),'true')
  await page.evaluate(()=>{
    const write=Storage.prototype.setItem
    Storage.prototype.setItem=function(key,value){
      if(key==='lumastage.hands'){
        Storage.prototype.setItem=write
        throw new DOMException('quota','QuotaExceededError')
      }
      write.call(this,key,value)
    }
  })
  await hands.click()
  await page.getByText(/本次选择尚未保存/).waitFor()
  await page.locator('.feedback').getByRole('button',{name:'重试保存'}).click()
  await page.getByText(/手部追踪已保存/).waitFor()
  assert.equal(await page.evaluate(()=>localStorage.getItem('lumastage.hands')),'off')
  await page.reload()
  await button('追踪设置').click()
  assert.equal(await hands.getAttribute('aria-checked'),'false')
  await hands.click()
  await button('上半身').click()
  assert.equal(await hands.count(),0)
  await button('全身').click()
  const patch=async caps=>page.evaluate(capabilities=>window.__stageSync({
    preset:{body_source:'camera',tracking_smoothing:1},
    avatar:{name:'A',id:'x',actions:[],expressions:[],toggles:[],capabilities:{body:true,face:true,...capabilities}},
  }),caps)
  await patch({wrists:true,fingers:false})
  await page.getByText(/这个角色可以转动手腕/).waitFor()
  await patch({wrists:false,fingers:false})
  await page.getByText(/这个角色无法跟随手部动作/).waitFor()
  await patch({wrists:true,fingers:true})
  assert.equal(await page.getByText(/这个角色可以转动手腕|这个角色无法跟随手部动作/).count(),0)
  await button('外接设备').click()
  await page.getByText(/手势只在预览里显示/).waitFor()
  await button('摄像头').click()
  assert.deepEqual(assets,[])
  console.log('control visibility, persistence, capability hints OK')
  if(fixtures){
    const change=(name,w,h,size)=>page.evaluate(args=>window.changeImage(...args),[
      'data:image/jpeg;base64,'+readFileSync(join(fixtures,name+'.jpg')).toString('base64'),w,h,size
    ])
    const count=()=>page.evaluate(()=>window.messages.length)
    const waitForFrames=async n=>page.waitForFunction(limit=>window.messages.length>=limit,await count()+n)
    const getHands=async n=>page.waitForFunction(want=>{
      const hands=window.messages.at(-1)?.body?.pose?.hands
      return Object.keys(hands??{}).length===want
    },n,{timeout:20000})
    const shot=async (p,name)=>{
      if(process.env.LUMASTAGE_SHOTS) await p.screenshot({path:join(process.env.LUMASTAGE_SHOTS,name+'.png')})
    }
    await change('woman_hands',640,480,.42)
    await page.evaluate(()=>window.__stageSync({previewOpen:true}))
    const preview=await context.newPage()
    await preview.setViewportSize({width:800,height:522})
    await preview.goto(origin+'/?preview')
    await button('上半身').click()
    await camera.click()
    await waitForFrames(4)
    const loads=()=>assets.filter(x=>x==='hand_landmarker.task').length
    assert.equal(loads(),0)
    await button('全身').click()
    await getHands(2)
    await preview.getByRole('button',{name:'放大双手'}).click()
    await preview.waitForFunction(()=>document.querySelectorAll('figure circle').length===42)
    assert.deepEqual(await preview.locator('figure figcaption').allTextContents(),['左手','右手'])
    assert.equal(loads(),1)
    await shot(preview,'hands-preview')
    await shot(page,'hands-full')
    await preview.getByRole('button',{name:'镜像'}).click()
    assert.equal(await preview.locator('figure svg.mirror').count(),0)
    await getHands(2)
    await preview.getByRole('button',{name:'追踪标记'}).click()
    assert.equal(await preview.locator('figure').count(),0)
    await preview.getByRole('button',{name:'追踪标记'}).click()
    await preview.setViewportSize({width:610,height:410})
    await preview.waitForFunction(()=>document.querySelectorAll('figure circle').length===42)
    for(const p of [preview,page]){
      assert.equal(await p.evaluate(()=>[...document.querySelectorAll('body,.tools,.readouts,.hand-row,.body,section,figure')].some(el=>el.scrollWidth>el.clientWidth+2)),false)
    }
    await waitForFrames(2)
    await shot(preview,'hands-small')
    // In this photo the subject's right palm crosses the forehead. Shoulders
    // are unreliable. At the original scale the face and both palms resolve.
    const atForehead=()=>page.waitForFunction(()=>{
      const m=window.messages.at(-1), hands=m?.body?.pose?.hands
      const target=hands?.right?.target
      return m?.frame && target?.anchor==='face' &&
        Math.abs(target.offset[0])<.7 && target.offset[1]>.45 &&
        ['left','right'].every(side=>{
          const q=hands[side]?.palm
          return q && Math.abs(Math.hypot(...q)-1)<.001 && 1-2*(q[0]**2+q[1]**2)>.42
        }) && m
    },undefined,{timeout:20000})
    await preview.setViewportSize({width:800,height:522})
    await change('woman_hands',640,960,1)
    await atForehead()
    await preview.waitForFunction(()=>[...document.querySelectorAll('figure')].every(el=>el.textContent.includes('掌心朝镜头')) &&
      document.querySelectorAll('figure')[1]?.textContent.includes('手臂位置为估算'))
    await shot(preview,'forehead')
    console.log('both palms face the camera and the right palm is positioned above the eyes')
    if(existsSync(join(fixtures,'male_full_height_hands.jpg'))){
      // Wide landscape framing leaves few original pixels on each hand.
      await change('male_full_height_hands',1280,720,1)
      await waitForFrames(6)
      await page.waitForFunction(()=>{
        const pose=window.messages.at(-1)?.body?.pose
        return pose?.directions.left_lower_leg && pose.directions.right_lower_leg &&
          pose.directions.left_lower_arm && pose.directions.right_lower_arm &&
          pose.hands?.left && pose.hands.right
      },undefined,{timeout:20000})
      await preview.setViewportSize({width:800,height:522})
      await preview.waitForFunction(()=>document.querySelectorAll('figure circle').length===42)
      await shot(preview,'hands-full-body')
      console.log('wide full-body still: both arms, both legs and both hands OK')
    }
    await change('pointing_up')
    await page.waitForFunction(()=>{
      const pose=window.messages.at(-1)?.body?.pose
      const hands=pose?.hands
      if(!hands?.right || hands.left || Object.keys(pose.directions).length) return false
      const b=hands.right.bend
      return b[1][1]<.5 && b[2][1]>1 && b[4][1]>1
    },undefined,{timeout:20000})
    await preview.getByText('仅追踪到手部',{exact:true}).waitFor()
    await preview.waitForFunction(()=>document.querySelectorAll('figure circle').length===21)
    await shot(preview,'hands-pointing')
    await preview.close()
    await page.evaluate(()=>window.__stageSync({previewOpen:false}))
    await change('woman_hands',640,960,1)
    await waitForFrames(6)
    const frame=await (await atForehead()).jsonValue()
    if(process.env.LUMASTAGE_SHOTS)
      writeFileSync(join(process.env.LUMASTAGE_SHOTS,'forehead.json'),JSON.stringify(frame))
    console.log('reacquired face and hands with preview closed')
    await change('fist')
    await page.waitForFunction(()=>{
      const hand=window.messages.at(-1)?.body?.pose?.hands?.right
      return hand && !hand.target && hand.bend.slice(1).every(finger=>finger[1]>1)
    },undefined,{timeout:20000})
    assert.equal(await camera.getAttribute('aria-checked'),'true')
    const stops=()=>page.evaluate(()=>window.stoppedWorkers)
    const initial=await stops()
    await hands.click()
    await waitForFrames(3)
    await getHands(0)
    assert.equal(await stops(),initial+1)
    assert.equal(await camera.getAttribute('aria-checked'),'true')
    failHandModel=true
    await hands.click()
    await page.getByText(/手部追踪未启动/).waitFor()
    await waitForFrames(3)
    assert.equal(await camera.getAttribute('aria-checked'),'true')
    failHandModel=false
    await hands.click()
    await hands.click()
    await getHands(1)
    await button('上半身').click()
    await waitForFrames(3)
    await getHands(0)
    assert.equal(await stops(),initial+3)
    await button('仅面部').click()
    await waitForFrames(3)
    assert.equal(await stops(),initial+4)
    await camera.click()
    assert.equal(await stops(),initial+5)
    assert.equal(await camera.getAttribute('aria-checked'),'false')
    assert.equal(loads(),3)
    assert.equal(assets.filter(x=>x==='pose_landmarker_lite.task').length,1)
    assert.equal(assets.filter(x=>x==='face_landmarker.task').length,1)
    console.log('offline hand, pose and face workers, 42/21 points, pointing, fist, mirror, preview close, failure recovery and teardown OK')
  }
  assert.deepEqual(errors,[])
} finally {await browser.close()}
