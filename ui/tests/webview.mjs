// Windows integration checks against the packaged app. No installed browser,
// personal WebView2 profile or real capture hardware is used.
import { chromium } from 'playwright-core'
import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { createSocket } from 'node:dgram'
import { once } from 'node:events'
import { mkdtempSync, readFileSync, writeFileSync, copyFileSync, mkdirSync, rmdirSync, existsSync, rmSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { resolve, join, dirname } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'

const exe = resolve(process.argv[2] ?? 'release/LumaStage.exe')
const fixtures = process.argv[3] && resolve(process.argv[3])
const python = process.env.TEST_PYTHON || 'python'
assert.equal(process.platform, 'win32', 'Requires Windows with WebView2')
assert(existsSync(exe), 'Specify an EXE next to the three v2 sample packages')
const buttons = page => name => page.getByRole('button', { name, exact: true })
const profile = dir => join(dir, 'LumaStage', 'profiles', 'avatar-nova-motion.json')
const readProfile = dir => JSON.parse(readFileSync(profile(dir), 'utf8'))

const shots=process.env.LUMASTAGE_SHOTS
const consoleSize={width:892,height:652}
const smallConsole={width:720,height:530}
const previewSize={width:800,height:522}
const smallPreview={width:610,height:410}
// A full-screen stage may occlude the console and pause its animation frames.
// The control messages still arrive, so poll them independently of painting.
const checkBody=(page,predicate)=>page.waitForFunction(predicate,undefined,{timeout:18000,polling:100})
async function checkUI(page,name,size) {
  if(size) await page.setViewportSize(size)
  await page.mouse.move(0,0)
  await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve()))))
  const visible=await page.locator('body').innerText()
  assert.doesNotMatch(visible, /11574|39539|127\.0\.0\.1|\b(?:TCP|UDP|VMC|OSC|JSON|IBL|Bloom|WebView2|yaw|pitch|roll|MediaPipe)\b|写入权限|预设|模型包|关节旋转|驱动来源|肢段|物理骨骼|碰撞体|模型单位|渲染分辨率|内部渲染|通道|死区|采样|推理|四元数|[Oo][Ss] error/, name)
  const clipped=await page.evaluate(()=>[...document.querySelectorAll('body,main,aside,nav,section,header,.body,.panels,.preview,.editor,.options,.calibrate,.readouts,.list,.group,.foot,.wrap,.limits,dialog,footer')].filter(el=>el.clientWidth && el.scrollWidth>el.clientWidth+1).map(el=>[el.tagName,el.className,el.clientWidth,el.scrollWidth]))
  if(shots){
    mkdirSync(shots,{recursive:true})
    await page.screenshot({path:join(shots,name+'.png'),animations:'disabled',scale:'css'})
  }
  assert.deepEqual(clipped,[],name+' horizontal overflow')
}
async function getPort() {
  const server = createServer()
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  const port = server.address().port
  server.close()
  await once(server, 'close')
  return port
}

async function run(test, fixture) {
  const video = fixture && join(fixtures, fixture)
  if (video) assert(existsSync(video), 'Missing Y4M fixture ' + video)
  const dir = mkdtempSync(join(tmpdir(), 'LumaStage-e2e-'))
  const port = await getPort()
  const flags = [
    '--remote-debugging-port=' + port,
    '--use-fake-device-for-media-stream',
    '--use-fake-ui-for-media-stream',
    '--enable-unsafe-swiftshader',
  ]
  if (video) flags.push('"--use-file-for-fake-video-capture=' + video + '"')
  const coldStart = test===firstLaunch
  const executable = coldStart ? join(dir,'LumaStage.exe') : exe
  const args=['--settings']
  if (coldStart) {
    copyFileSync(exe,executable)
    const broken=join(dir,'broken.avatar')
    writeFileSync(broken,'invalid data')
    args.push('--model',broken)
  }
  const app = spawn(executable, args, {
    windowsHide: true, stdio: 'inherit',
    env: { ...process.env, LOCALAPPDATA: dir, LUMASTAGE_ISOLATED_INPUT: "1", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: flags.join(' ') },
  })
  const exited = once(app, 'exit')
  // A wedged WebView must not leave the isolated full-screen instance open.
  const watchdog=setTimeout(()=>{ if(app.exitCode===null) app.kill() },test===glassesAndFit && !process.env.LUMASTAGE_STRESS?60000:180000)
  let browser, page
  try {
    for (let i = 0; i < 80; i++) {
      assert.equal(app.exitCode, null, 'App quit during startup')
      try {
        browser = await chromium.connectOverCDP('http://127.0.0.1:' + port, { timeout: 1200 })
        break
      } catch { await delay(250) }
    }
    assert(browser, 'Could not open WebView2')
    const context = browser.contexts()[0]
    context.setDefaultTimeout(10000)
    const errors = []
    const observe = p => p.on('pageerror', err => errors.push(err.message))
    context.on('page', observe)
    context.pages().forEach(observe)
    page = context.pages()[0] ?? await context.waitForEvent('page')
    await page.getByText(coldStart?'添加你的第一个角色':'直播舞台', { exact: true }).waitFor({ timeout: 30000 })
    assert.equal(new URL(page.url()).hostname, 'lumastage.localhost')
    await page.evaluate(()=>{
      const sync=window.__stageSync
      window.testState={}
      window.__stageSync=patch=>{
        Object.assign(window.testState,patch)
        sync(patch)
      }
    })
    if (coldStart) await page.waitForFunction(()=>window.testState.notice && !window.testState.loading)
    else await page.waitForFunction(()=>window.testState.preset)
    assert.equal(await page.getByRole('switch',{name:'启用面捕'}).count(),1)
    const log = readFileSync(join(dir, 'LumaStage', 'LumaStage.log'), 'utf8')
    const controlPort = Number(log.match(/^Isolated input UDP (\d+)$/m)?.[1])
    assert(controlPort > 0 && controlPort <= 65535, 'No isolated loopback input on the test instance')
    assert.equal(await page.evaluate(()=>window.testState.connection_issue), false)
    await test({ page, context, app, dir, fixture, controlPort })
    assert.deepEqual(errors, [])
    console.log(test.name, 'passed')
  } catch (error) {
    if(test===glassesAndFit) console.error('Last first-person state',await page?.evaluate(()=>window.testState?.glasses).catch(()=>null))
    console.error(await page?.locator('body').innerText().catch(() => ''))
    throw error
  } finally {
    await page?.evaluate(() => window.ipc?.postMessage(JSON.stringify({ type: 'quit' }))).catch(() => {})
    if (app.exitCode === null) await Promise.race([exited, delay(2000)])
    if (app.exitCode === null) { app.kill(); await exited }
    clearTimeout(watchdog)
    await browser?.close().catch(() => {})
    rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 })
  }
}

async function firstLaunch({page,dir}) {
  const button=buttons(page)
  await page.getByText('无法打开角色，请确认文件完整且适用于当前版本。',{exact:true}).waitFor()
  assert(!await button('舞台').isEnabled())
  assert(await button('导入角色').isEnabled())
  assert(!await page.locator('.foot .save').count())
  await checkUI(page,'broken-file',smallConsole)
  await button('关闭提示').click()
  await page.locator('.notice').waitFor({state:'hidden'})
  await checkUI(page,'empty-library',consoleSize)
  const toggle=page.getByRole('switch',{name:'启用面捕'})
  assert.equal(await toggle.getAttribute('aria-checked'),'false')
  await button('追踪设置').click()
  await checkUI(page,'tracking-no-character',smallConsole)
  await button('角色库').click()
  const models=join(dir,'LumaStage','models')
  const bundled=join(dirname(exe),'models','orbit-step.avatar')
  copyFileSync(existsSync(bundled)?bundled:resolve('release/models/orbit-step.avatar'),join(models,'舞步.avatar'))
  await button('刷新角色库').click()
  await page.locator('.entry').filter({hasText:'小轨'}).click()
  await page.locator('.identity h2').filter({hasText:'小轨'}).waitFor({timeout:20000})
  assert.equal(await toggle.getAttribute('aria-checked'),'false')
  assert.equal(await button('灯光').count(),1)
  assert.equal(await button('自然摆动').count(),0)
  await button('隐藏角色').click()
  await button('显示角色').click()
  await button('蓝幕').click()
  await page.keyboard.press('Control+s')
  await page.locator('.foot small').filter({hasText:'已保存'}).waitFor()
  const saved=join(dir,'LumaStage','profiles','avatar-orbit-step.json')
  assert.equal(JSON.parse(readFileSync(saved)).bg_mode,'blue_screen')
}

async function stageAndSaves({ page, dir, controlPort }) {
  const button = buttons(page)
  const status = page.locator('.foot small')
  await checkUI(page,'stage',consoleSize)
  await checkUI(page,'stage-small',smallConsole)
  await button('调整镜头').click()
  await button('远近等大').click()
  await page.getByRole('slider',{name:'取景高度'}).waitFor()
  await button('近大远小').click()
  await page.getByRole('slider',{name:'视角大小'}).waitFor()
  await button('收起镜头设置').click()
  for (const [title,name] of [['灯光','lighting'],['自然摆动','sway'],['画面设置','video'],['表情与动作','actions'],['追踪设置','tracking'],['角色库','library']]){
    await button(title).click()
    await checkUI(page,name+'-small',smallConsole)
    await checkUI(page,name,consoleSize)
  }
  await button('全身取景').click()
  assert.equal(await page.locator('.entry').count(),2)
  await button('胸像取景').click()
  assert.equal(await page.locator('.entry').count(),3)
  const search=page.getByRole('textbox',{name:'搜索角色'})
  await search.fill('胸像')
  assert.equal(await page.locator('.entry').count(),1)
  await search.fill('not-a-character')
  await button('显示全部角色').click()
  assert.equal(await page.locator('.entry').count(),3)
  await button('舞台').click()
  assert.equal(await button('全身').getAttribute('aria-pressed'),'true')
  await button('胸像').click()
  await page.locator('button.active').filter({hasText:'胸像'}).waitFor()
  await button('绿幕').click()
  await button('锁定').click()
  await button('桌宠').click()
  await page.locator('.active').filter({hasText:'300 × 400'}).waitFor()
  await checkUI(page,'pet',consoleSize)
  await button('自定义大小').click()
  const sizePicker = page.getByRole('combobox',{name:'窗口大小'})
  await sizePicker.click()
  await page.getByRole('option',{name:/自定义宽高/}).click()
  await page.getByLabel('宽',{exact:true}).fill('159')
  assert(!await button('应用').isEnabled())
  await page.getByLabel('宽',{exact:true}).fill('1540')
  assert(!await button('应用').isEnabled())
  await page.getByLabel('宽',{exact:true}).fill('180')
  await page.getByLabel('高',{exact:true}).fill('240')
  await button('应用').click()
  await button('舞台').click()
  await page.locator('.active').filter({hasText:'180 × 240'}).waitFor()
  const save = page.locator('.foot button.save')
  await page.keyboard.press('Control+s')
  await status.filter({ hasText: '已保存' }).waitFor()
  const saved = readProfile(dir)
  assert.equal(saved.win_w, 720)
  assert.equal(saved.pet_size[0], 180)
  assert.equal(saved.cam_distance, 1.95)
  assert.equal(saved.bg_mode, 'green_screen')
  assert(saved.presentation && saved.pet_mode)
  await button('直播舞台').click()
  await page.getByText(/720 × 960/).waitFor()
  await page.getByText(/已锁定/).waitFor()
  await button('编辑').click()
  await button('透明').click()
  await button('全身').click()
  await button('桌宠').click()
  await page.locator('.active').filter({hasText:'180 × 240'}).waitFor()
  await button('直播舞台').click()
  await button('表情与动作').click()
  const idle = page.getByRole('switch', {name:'待机动画'})
  const motion = page.getByRole('slider', {name:'身体摆幅'})
  const hands = page.getByRole('switch', {name:'放松手势'})
  assert.equal(await motion.getAttribute('aria-valuenow'), '100')
  assert.equal(await hands.getAttribute('aria-checked'), 'true')
  await motion.press('Home')
  await page.waitForFunction(()=>window.testState.preset.idle_motion===0)
  assert.equal(await hands.getAttribute('aria-checked'), 'true')
  await motion.press('End')
  await page.waitForFunction(()=>window.testState.preset.idle_motion===150)
  await motion.press('ArrowLeft')
  await hands.click()
  await page.waitForFunction(()=>window.testState.preset.idle_motion===145 && !window.testState.preset.relax_hands)
  await idle.click()
  await motion.waitFor({state:'hidden'})
  assert.equal(await hands.count(),0)
  await idle.click()
  await hands.waitFor()
  assert.equal(await motion.getAttribute('aria-valuenow'), '145')
  assert.equal(await hands.getAttribute('aria-checked'), 'false')
  await checkUI(page,'idle-controls',smallConsole)
  await button('挥手').click()
  await button('停止动作').click()
  await button('打招呼').click()
  await button('停止动作').waitFor()
  await button('停止动作').waitFor({ state: 'hidden' })
  await status.filter({ hasText: '有未保存' }).waitFor()
  // Obstruct the temporary file in this isolated profile, then retry.
  const blocked = profile(dir) + '.tmp'
  mkdirSync(blocked)
  try {
    for (let i = 0; i < 2; i++) {
      await save.click()
      await status.filter({ hasText: '保存失败' }).waitFor()
      assert(await save.isEnabled())
      assert.deepEqual(readProfile(dir), saved)
    }
    await checkUI(page,'save-error')
    await button('角色库').click()
    await page.locator('.entry').filter({hasText:'星芽 · 胸像'}).click()
    const dialog=page.getByRole('dialog')
    await dialog.getByText('不保存并切换').waitFor()
    assert.equal(await page.evaluate(()=>window.testState.avatar.name),'星芽 · 动捕')
    await checkUI(page,'save-before-switch')
    await dialog.getByRole('button',{name:'重试保存'}).click()
    await dialog.getByRole('button',{name:'取消'}).click()
    await dialog.waitFor({state:'hidden'})
    await button('退出程序').click()
    await dialog.getByText('不保存并退出').waitFor()
    await page.keyboard.press('Escape')
    await dialog.waitFor({state:'hidden'})
    assert.deepEqual(readProfile(dir),saved)
    await button('舞台').click()
  } finally { rmdirSync(blocked) }
  await save.click()
  await status.filter({ hasText: '已保存' }).waitFor()
  assert(!readProfile(dir).pet_mode)
  assert.equal(readProfile(dir).cam_distance, 3.45)
  assert.equal(readProfile(dir).idle_motion,145)
  assert.equal(readProfile(dir).relax_hands,false)
  await button('角色库').click()
  await page.locator('.entry').filter({ hasText: '星芽 · 胸像' }).click()
  await page.locator('.identity h2').filter({hasText:'星芽 · 胸像'}).waitFor()
  assert.equal(await button('自然摆动').count(),0)
  assert.equal(await button('全身').count(),0)
  await button('表情与动作').click()
  assert.equal(await button('挥手').count(), 0)
  assert.equal(await motion.count(),0)
  assert.equal(await hands.count(),0)
  assert.equal(await idle.getAttribute('aria-checked'), 'true')
  await button('点头').click()
  await button('停止动作').click()
  await button('追踪设置').click()
  const calibrate = button('校准当前朝向')
  await calibrate.click()
  await page.getByText(/还没有识别到头部朝向/).waitFor()
  assert.equal(await page.locator('.error').count(), 0, 'Unexpected error on the tracking page')
  const udp = createSocket('udp4')
  const timer = setInterval(() => udp.send(JSON.stringify({ yaw: 0.2, smile: 0.35 }), controlPort, '127.0.0.1'), 60)
  try {
    await page.getByText(/已连接外接面捕设备/).waitFor()
    await calibrate.click()
    await page.getByText(/已按外接设备的当前朝向居中/).waitFor()
  } finally { clearInterval(timer); udp.close() }
  await button('角色库').click()
  await page.locator('.entry').filter({ hasText: '星芽 · 动捕' }).click()
  await page.locator('.identity h2').filter({hasText:'星芽 · 动捕'}).waitFor()
  await button('表情与动作').click()
  assert.equal(await motion.getAttribute('aria-valuenow'), '145')
  assert.equal(await hands.getAttribute('aria-checked'), 'false')
}

async function libraryAndRecovery({ page, dir, app, context, controlPort }) {
  const button = buttons(page)
  const dialog = page.getByRole('dialog')
  const current = name => page.locator('.identity h2').filter({hasText:name}).waitFor({timeout:20000})
  const choose = async name => {
    await button('角色库').click()
    await page.locator('.entry').filter({hasText:name}).click()
  }
  // Only stage this temporary package in the isolated user library.
  const models = join(dir, 'LumaStage','models')
  mkdirSync(models,{recursive:true})
  const bundled=join(dirname(exe),'models','nova-studio.avatar')
  execFileSync(python, ['-c', `import sys, json, zipfile
m=dict(schema_version=2,kind="glb",id="display",version="1.0.0",name="Display",model="model.glb")
with zipfile.ZipFile(sys.argv[1]) as src, zipfile.ZipFile(sys.argv[2],"w") as out:
    out.writestr("model.glb",src.read("model.glb"))
    out.writestr("manifest.json",json.dumps(m))
`, existsSync(bundled)?bundled:resolve('release/models/nova-studio.avatar'), join(models,'display.avatar')])
  await button('角色库').click()
  await button('刷新角色库').click()
  await page.locator('.entry').filter({hasText:'Display'}).waitFor()
  await button('舞台').click()
  await button('蓝幕').click()
  await button('保存角色设置').click()
  await page.locator('.foot small').filter({hasText:'已保存'}).waitFor()
  await button('绿幕').click()
  const blocked=profile(dir)+'.tmp'
  mkdirSync(blocked)
  try {
    await choose('Display')
    await dialog.getByText('不保存并切换').waitFor()
    assert.equal(readProfile(dir).bg_mode,'blue_screen')
  } finally { rmdirSync(blocked) }
  await dialog.getByRole('button',{name:'重试保存'}).click()
  await current('Display')
  assert.equal(readProfile(dir).bg_mode,'green_screen')
  assert.equal(await button('表情与动作').count(),0)
  assert.equal(await button('自然摆动').count(),0)
  await button('追踪设置').click()
  await page.getByText(/这个角色无法跟随你的动作/).waitFor()
  assert.equal(await page.getByText('身体动作来源',{exact:true}).count(),0)
  assert.equal(await page.getByRole('slider',{name:'动作平滑程度'}).count(),0)
  await checkUI(page,'static-character',smallConsole)
  // First open should land on the requested page even if the preview didn't exist.
  const opened = context.waitForEvent('page')
  await button('校准设置').click()
  const preview = await opened
  await preview.getByText('自然姿势校准',{exact:true}).waitFor()
  await preview.evaluate(()=>{
    const old=Storage.prototype.setItem
    Storage.prototype.setItem=function(k,v) {
      if (k==='lumastage.face.v1' && window.blockSaving) throw new DOMException('quota','QuotaExceededError')
      return old.call(this,k,v)
    }
    window.blockSaving=true
  })
  await preview.getByRole('switch',{name:'左右眼同步'}).click()
  await preview.locator('.autosave').filter({hasText:'未能保存'}).waitFor()
  await checkUI(preview,'calibration-retry',smallPreview)
  await buttons(preview)('追踪预览').click()
  await preview.getByText(/面捕设置未保存/).waitFor()
  await buttons(preview)('校准设置').click()
  await preview.evaluate(()=>window.blockSaving=false)
  await buttons(preview)('重试保存').click()
  await preview.locator('.autosave').filter({hasText:'已自动保存'}).waitFor()
  assert.equal(await page.evaluate(()=>JSON.parse(localStorage.getItem('lumastage.face.v1')).syncEyes),true)
  const closed=preview.waitForEvent('close')
  closeWindow(app.pid,'面捕预览')
  await closed
  await choose('星芽 · 动捕')
  await current('星芽 · 动捕')
  await button('追踪设置').click()
  await page.evaluate(()=>{
    const old=Storage.prototype.setItem
    Storage.prototype.setItem=function(k,v) {
      if (k==='lumastage.body' && window.blockSaving) throw new DOMException('quota','QuotaExceededError')
      return old.call(this,k,v)
    }
    window.blockSaving=true
  })
  await button('全身').click()
  await page.getByText(/本次选择尚未保存/).waitFor()
  await page.evaluate(()=>window.blockSaving=false)
  await page.locator('.feedback').getByRole('button',{name:'重试保存'}).click()
  await page.getByText(/追踪范围已保存/).waitFor()
  assert.equal(await page.evaluate(()=>localStorage.getItem('lumastage.body')),'full')
  await button('仅面部').click()
  // The built-in fake camera shows color bars. External head centering must still work.
  const toggle = page.getByRole('switch',{name:'启用面捕'})
  await page.evaluate(()=>{
    const get=navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices)
    navigator.mediaDevices.getUserMedia=async options=>{
      navigator.mediaDevices.getUserMedia=get
      throw new DOMException('technical error: hresult=0x01','NotAllowedError')
    }
  })
  await toggle.click()
  await page.getByRole('alert').filter({hasText:'请允许摄像头访问'}).waitFor()
  await checkUI(page,'camera-denied',smallConsole)
  assert(!await page.getByText(/technical error/).count())
  assert.equal(await toggle.getAttribute('aria-checked'),'false')
  await toggle.click()
  await page.locator('.status').filter({hasText:'请让人脸进入画面'}).waitFor({timeout:30000})
  const udp=createSocket('udp4')
  const timer=setInterval(()=>udp.send(JSON.stringify({yaw:0.2}),controlPort,'127.0.0.1'),60)
  try {
    await page.getByText('已连接外接面捕设备').waitFor()
    await button('校准当前朝向').click()
    await page.getByText(/已按外接设备的当前朝向居中/).waitFor()
  } finally { clearInterval(timer); udp.close() }
  await toggle.click()
  await button('舞台').click()
  await button('透明').click()
  mkdirSync(blocked)
  try {
    await choose('Display')
    await dialog.getByRole('button',{name:'不保存并切换'}).click()
    await current('Display')
    assert.equal(readProfile(dir).bg_mode,'green_screen')
    await choose('星芽 · 动捕')
    await current('星芽 · 动捕')
    assert.equal(await button('绿幕').getAttribute('aria-pressed'),'true')
    await button('深色').click()
    await button('退出程序').click()
    const exit=once(app,'exit')
    await dialog.getByRole('button',{name:'不保存并退出'}).click()
    await Promise.race([exit,delay(5000)])
    assert.equal(app.exitCode,0)
    assert.equal(readProfile(dir).bg_mode,'green_screen')
  } finally { rmdirSync(blocked) }
}

async function selectCamera({ page, context, fixture }, full) {
  const button = buttons(page)
  const waiting = context.waitForEvent('page')
  await button('面捕预览').click()
  const preview = await waiting
  await preview.getByText('面捕未开启', { exact: true }).waitFor()
  await checkUI(preview,'preview-off-small',smallPreview)
  await checkUI(preview,'preview-off',previewSize)
  assert.equal(await preview.getByRole('switch',{name:'启用面捕'}).count(),0)
  await buttons(preview)('打开追踪设置').click()
  await page.getByRole('heading',{name:'追踪设置',exact:true}).waitFor()
  await button('校准设置').click()
  await preview.getByText('自然姿势校准',{exact:true}).waitFor()
  await checkUI(preview,'calibrate-small',smallPreview)
  await checkUI(preview,'calibrate',previewSize)
  await button('参数微调').click()
  await preview.getByText('忽略小动作',{exact:true}).waitFor()
  await checkUI(preview,'tune-small',smallPreview)
  await checkUI(preview,'tune',previewSize)
  await button('面捕预览').click()
  await preview.getByText('面捕未开启', { exact: true }).waitFor()
  const devices = await page.evaluate(async () =>
    (await navigator.mediaDevices.enumerateDevices()).filter(d => d.kind === 'videoinput').map(d => d.label))
  assert.equal(devices.length, 1)
  assert(devices[0].includes(fixture), 'The test requires a virtual camera')
  await page.evaluate(() => {
    const postMessage = Worker.prototype.postMessage
    window.framesSent = 0
    Worker.prototype.postMessage = function (...args) {
      if (args[0].image) window.framesSent++
      return postMessage.apply(this, args)
    }
  })
  const picker = page.getByRole('combobox', { name: '摄像头设备' })
  await picker.click()
  await page.getByRole('option', { name: devices[0] }).click()
  await page.getByText(/摄像头选择已保存/).waitFor()
  if (full) await button('全身').click()
  const toggle = page.getByRole('switch', { name: /启用面捕/ })
  await toggle.click()
  return { preview, picker, toggle }
}

function closeWindow(pid, title) {
  // Match PID and title to avoid touching any other running instance.
  execFileSync(python, ['-c', `import ctypes as c, sys
from ctypes import wintypes as w
u = c.windll.user32
def visit(h, _):
    pid = w.DWORD()
    u.GetWindowThreadProcessId(w.HWND(h), c.byref(pid))
    title = c.create_unicode_buffer(256)
    u.GetWindowTextW(w.HWND(h), title, len(title))
    if pid.value == int(sys.argv[1]) and title.value == sys.argv[2]:
        found.append(h)
    return True
found = []
u.EnumWindows(c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)(visit), 0)
assert len(found) == 1
assert u.PostMessageW(w.HWND(found[0]), 16, 0, 0)`, String(pid), 'LumaStage · ' + title])
}

async function bustAndPreview(test) {
  const { page, app, context, controlPort } = test
  const button = buttons(page)
  const { preview, picker } = await selectCamera(test, false)
  const tracked = preview.getByText('正在追踪面部', { exact: true })
  const shoulders = preview.getByText('正在追踪上半身', { exact: true })
  await tracked.waitFor({ timeout: 30000 })
  await shoulders.waitFor()
  await preview.waitForFunction(() => {
    const values = [...document.querySelectorAll('.angles strong')].map(node => parseInt(node.textContent))
    return Math.abs(values[3]) >= 4 && values[2] * values[3] > 0
  })
  await button('仅面部').click()
  await preview.locator('.readouts').getByText('已关闭', { exact: true }).waitFor()
  await tracked.waitFor()
  await button('上半身').click()
  await shoulders.waitFor()
  await button('全身').click()
  await preview.getByText(/请让(肩膀和双脚|双臂和双脚|双臂|双脚)进入画面|正在追踪全身/).waitFor()
  assert.equal(await page.locator('.error').count(), 0, 'Unexpected error on the tracking page')
  const udp = createSocket('udp4')
  const timer = setInterval(() => udp.send(JSON.stringify({ pose: { joints: { left_hand: [0, 0, 0, 1] } } }), controlPort, '127.0.0.1'), 60)
  try {
    await page.getByText('正在使用外接设备',{exact:true}).waitFor()
    await checkBody(page,()=>window.testState.body_input?.joints===1)
    await tracked.waitFor()
    await button('摄像头').click()
    await page.getByText('正在使用摄像头',{exact:true}).waitFor()
    await checkBody(page,()=>window.testState.body_input?.joints===0)
    await button('自动').click()
    await page.getByText('正在使用外接设备',{exact:true}).waitFor()
    await checkBody(page,()=>window.testState.body_input?.joints===1)
  } finally { clearInterval(timer); udp.close() }
  await page.getByText('正在使用摄像头',{exact:true}).waitFor()
  await checkBody(page,()=>window.testState.body_input?.joints===0)
  await button('上半身').click()
  // Delay the new camera to observe the handoff. No image or reading may survive it.
  await page.evaluate(()=>{
    const get=navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices)
    navigator.mediaDevices.getUserMedia=async options=>{
      navigator.mediaDevices.getUserMedia=get
      await new Promise(resolve=>window.connectCamera=resolve)
      return get(options)
    }
  })
  await picker.click()
  await page.getByRole('option', { name: /系统默认/ }).click()
  await picker.filter({hasText:'系统默认'}).waitFor()
  await preview.getByText('等待摄像头画面',{exact:true}).waitFor()
  assert(await preview.evaluate(()=>[...document.querySelectorAll('.angles strong')].every(el=>el.textContent==='—')))
  await preview.getByText('画面', { exact: true }).click()
  await page.evaluate(()=>window.connectCamera())
  await tracked.waitFor({timeout:30000})
  await shoulders.waitFor()
  await preview.waitForFunction(()=>{
    const c=document.querySelector('canvas')
    const pixels=c.getContext('2d').getImageData(0,0,c.width,c.height).data
    return pixels[3]===0 && pixels.some((n,i)=>i%4===3 && n>0)
  })
  await checkUI(preview,'preview-points-small',smallPreview)
  await checkUI(preview,'preview-points',previewSize)
  await buttons(preview)('追踪标记').click()
  await preview.getByText('画面和追踪标记都已隐藏',{exact:true}).waitFor()
  await buttons(preview)('追踪标记').click()
  await tracked.waitFor()
  const click = name => buttons(preview)(name).click()
  await click('校准设置')
  await click('恢复默认')
  await click('仅头部居中')
  await preview.locator('.autosave').filter({hasText:'已自动保存'}).waitFor()
  await click('开始校准')
  await preview.getByText(/校准完成/).waitFor()
  await click('保存备份')
  await preview.getByText(/备份已保存/).waitFor()
  await click('恢复默认')
  await preview.getByText(/当前设置与备份不同/).waitFor()
  await click('恢复备份')
  await preview.getByText(/已恢复备份/).waitFor()
  await click('参数微调')
  await preview.getByRole('slider', { name: '识别下限' }).press('ArrowRight')
  await preview.getByRole('slider', { name: '识别上限' }).press('ArrowLeft')
  await preview.getByRole('switch', { name: '反转' }).click()
  await preview.locator('.meters').filter({ hasText: '100%' }).waitFor()
  await click('校准设置')
  for (const name of ['左右眼同步', '左右眉同步']) await preview.getByRole('switch', { name }).click()
  await click('追踪预览')
  const closed = preview.waitForEvent('close')
  closeWindow(app.pid, '面捕预览')
  await closed
  closeWindow(app.pid, '控制台')
  await delay(500)
  const before = await page.evaluate(() => window.framesSent)
  await delay(2800)
  assert((await page.evaluate(() => window.framesSent)) - before > 10, 'Camera stopped while hidden')
  const opened = context.waitForEvent('page')
  await page.evaluate(() => window.ipc.postMessage(JSON.stringify({ type: 'openPreview' })))
  const again = await opened
  await again.getByText('正在追踪面部', { exact: true }).waitFor()
  await page.evaluate(() => window.__toggleCamera())
  await again.getByText('面捕已关闭', { exact: true }).waitFor()
}

async function palmRecovery(test) {
  const { page, app } = test
  const button=buttons(page)
  await button('角色库').click()
  await page.locator('.entry').filter({ hasText: '小轨 · 舞步' }).click()
  await checkBody(page,()=>window.testState.avatar?.capabilities?.palm_rotation &&
    window.testState.avatar.capabilities.arm_ik && window.testState.avatar.capabilities.face_hand)
  await button('舞台').click()
  const { preview, toggle } = await selectCamera(test,true)
  await preview.getByText('正在追踪面部',{exact:true}).waitFor({timeout:30000})
  await buttons(preview)('放大双手').click()
  await preview.waitForFunction(()=>document.querySelectorAll('figure circle').length===42 &&
    [...document.querySelectorAll('figure')].every(el=>el.textContent.includes('掌心朝镜头')) &&
    document.querySelectorAll('figure')[1].textContent.includes('手臂位置为估算'),undefined,{timeout:30000})
  await checkBody(page,()=>window.testState.body_input?.hands===2)
  await checkUI(preview,'face-and-hands',previewSize)
  await checkUI(preview,'face-and-hands-small',smallPreview)
  const closed = preview.waitForEvent('close')
  closeWindow(app.pid,'面捕预览')
  await closed
  const before=await page.evaluate(()=>window.framesSent)
  await delay(1200)
  assert((await page.evaluate(()=>window.framesSent))>before+3)
  await checkBody(page,()=>window.testState.body_input?.hands===2)
  const hands=page.getByRole('switch',{name:'手部追踪'})
  await hands.click()
  await checkBody(page,()=>!window.testState.body_input?.hands)
  assert.equal(await toggle.getAttribute('aria-checked'),'true')
  await hands.click()
  await checkBody(page,()=>window.testState.body_input?.hands===2)
  await toggle.click()
  await checkBody(page,()=>!window.testState.body_input)
}

async function fullBody(test) {
  const { page } = test
  const button = buttons(page)
  await button('角色库').click()
  await page.locator('.entry').filter({ hasText: '小轨' }).click()
  await page.locator('.identity h2').filter({hasText:'小轨'}).waitFor({timeout:20000})
  assert(!(await page.evaluate(()=>window.testState.preset.orthographic)))
  assert.equal(await button('灯光').count(),1)
  assert.equal(await button('自然摆动').count(),0)
  await button('斜侧面').click()
  await page.waitForFunction(()=>window.testState.preset.cam_yaw > .8)
  await checkUI(page,'stage-angled',consoleSize)
  await button('桌宠').click()
  await page.locator('.active').filter({hasText:'300 × 400'}).waitFor()
  await button('直播舞台').click()
  await button('表情与动作').click()
  await button('挥手').click()
  await button('停止动作').waitFor()
  const { preview, toggle } = await selectCamera(test, true)
  await preview.getByText('正在追踪全身').waitFor({ timeout: 30000 })
  await buttons(preview)('画面').click()
  await preview.waitForFunction(()=>{
    const c=document.querySelector('canvas')
    const pixels=c.getContext('2d').getImageData(0,0,c.width,c.height).data
    return pixels[3]===0 && pixels.some((n,i)=>i%4===3 && n>0)
  })
  await checkUI(preview,'preview-full',previewSize)
  // The camera must keep working under the system switch, even though
  // first person may only consume motion from the 3D device.
  await button('第一视角').click()
  const enter=button('全屏进入')
  await checkBody(page,()=>window.testState.glasses.signal==='none')
  assert(!await enter.isEnabled())
  const udp=createSocket('udp4')
  const timer=setInterval(()=>udp.send(JSON.stringify({pose:{joints:{head:[0,0,0,1]}}}),test.controlPort,'127.0.0.1'),35)
  try {
    await checkBody(page,()=>window.testState.glasses.signal==='rotation')
    await page.getByRole('combobox',{name:'显示屏幕'}).click()
    await page.getByRole('option',{name:/主屏/}).click()
    await enter.click()
    await checkBody(page,()=>window.testState.glasses.display)
  } finally {clearInterval(timer);udp.close()}
  await checkBody(page,()=>window.testState.glasses.signal==='none' && window.testState.body_input?.source==='MediaPipe')
  await page.getByText(/追踪中断/).waitFor()
  const n=await page.evaluate(()=>window.framesSent)
  await page.waitForFunction(before=>window.framesSent > before+4,n)
  await page.getByLabel('身高',{exact:true}).press('Escape')
  await checkBody(page,()=>!window.testState.glasses.display)
  assert.equal(await toggle.getAttribute('aria-checked'),'true')
  await preview.getByText('正在追踪全身').waitFor()
  await button('追踪设置').click()
  await button('从当前位置开始跟随').click()
  await checkBody(page,()=>window.testState.body_input?.segments>=6 && window.testState.body_input.root)
  await button('舞台').click()
  await button('调整镜头').click()
  for (const [mode,ortho] of [['远近等大',true],['近大远小',false]]) {
    await button(mode).click()
    await page.waitForFunction(v=>window.testState.preset.orthographic===v,ortho)
    await checkBody(page,()=>window.testState.body_input?.segments>=6 && window.testState.body_input.root)
    assert.equal(await button('斜侧面').getAttribute('aria-pressed'),'true')
  }
  await button('追踪设置').click()
  await button('固定位置').click()
  await checkBody(page,()=>window.testState.body_input && !window.testState.body_input.root)
  await button('仅面部').click()
  await checkBody(page,()=>!window.testState.body_input)
  await button('全身').click()
  await checkBody(page,()=>window.testState.body_input?.segments>=6)
  await toggle.click()
  await checkBody(page,()=>!window.testState.body_input)
  await preview.getByText('面捕未开启').waitFor()
}

// Interact only with the test process, including when other copies are running.
function checkDisplay(pid, action='check') {
  execFileSync(python, ['-c', `import ctypes as c, sys
from ctypes import wintypes as w
u = c.windll.user32
u.SetThreadDpiAwarenessContext(c.c_void_p(-4))
class Monitor(c.Structure):
    _fields_ = [('size', w.DWORD), ('screen', w.RECT), ('work', w.RECT), ('flags', w.DWORD)]
def visit(h, _):
    pid = w.DWORD()
    u.GetWindowThreadProcessId(w.HWND(h), c.byref(pid))
    if pid.value == int(sys.argv[1]) and u.IsWindowVisible(w.HWND(h)):
        title = c.create_unicode_buffer(256)
        u.GetWindowTextW(w.HWND(h), title, len(title))
        found[title.value] = w.HWND(h)
    return True
found = {}
u.EnumWindows(c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)(visit), 0)
assert "LumaStage · 舞台" not in found, found
h = found["LumaStage · 第一视角"]
u.MonitorFromWindow.restype = w.HANDLE
screen = u.MonitorFromWindow(h, 2)
info = Monitor()
info.size = c.sizeof(info)
assert u.GetMonitorInfoW(w.HANDLE(screen), c.byref(info))
r = w.RECT()
assert u.GetWindowRect(h, c.byref(r))
def rect(r):
    return r.left, r.top, r.right, r.bottom
assert rect(r) == rect(info.screen), (rect(r), rect(info.screen))
assert not u.GetWindowLongW(h, -16) & 0x00C40000, "caption or resize border visible"
assert not u.GetWindowLongW(h, -20) & 0x00080000, "layered glass surface"
if sys.argv[2] == "escape":
    assert u.PostMessageW(h, 0x100, 27, 0x00010001)
    u.PostMessageW(h, 0x101, 27, 0xC0010001)
elif sys.argv[2] == "right":
    assert u.PostMessageW(h, 0x204, 2, 0x00320032)
    assert u.PostMessageW(h, 0x205, 0, 0x00320032)
elif sys.argv[2] == "shortcut":
    # Deliver the registered notification to this HWND only. Do not inject
    # keystrokes into a different foreground application.
    assert not u.RegisterHotKey(None, 1, 4, 27), "shortcut is not registered"
    assert u.PostMessageW(h, 0x312, 0x4c53, 0x001B0004)
`, String(pid), action])
}

function shortcutAvailable() {
  return execFileSync(python,['-c',`import ctypes as c
u = c.windll.user32
ok = u.RegisterHotKey(None, 1, 4, 27)
if ok:
    assert u.UnregisterHotKey(None, 1)
print(ok)`],{encoding:'utf8'}).trim()==='1'
}

async function glassesAndFit({page,app,dir,controlPort}) {
  const button=buttons(page)
  const enter=button('全屏进入')
  const measure=button('站直测量')
  const latest=()=>page.evaluate(()=>window.testState.glasses)
  const calibration=join(dir,'LumaStage','glasses.json')
  const saved=()=>JSON.parse(readFileSync(calibration,'utf8'))
  await button('角色库').click()
  await button('支持第一视角').click()
  assert.equal(await page.locator('.entry').count(),2)
  await button('全部').click()
  await page.locator('.entry').filter({hasText:'星芽 · 胸像'}).click()
  await page.locator('.identity h2').filter({hasText:'星芽 · 胸像'}).waitFor()
  await button('第一视角').click()
  await page.getByText(/不支持第一视角/).waitFor()
  assert.equal(await enter.count(),0)
  await button('切换角色').click()
  assert.equal(await button('支持第一视角').getAttribute('aria-pressed'),'true')
  await page.locator('.entry').filter({hasText:'星芽 · 动捕'}).click()
  await enter.waitFor({timeout:20000})
  assert(!await enter.isEnabled() && !await measure.isEnabled())
  await checkUI(page,'glasses-no-signal',smallConsole)
  const h=page.getByLabel('身高',{exact:true})
  await h.fill('20')
  assert(!await button('按身高估算').isEnabled())
  await h.fill('182')
  await page.getByText(/新身高尚未应用/).waitFor()
  await button('按身高估算').click()
  await page.getByText('已按身高估算并保存').waitFor()
  assert.equal(saved().body.height,182)
  await page.getByText('手动调整尺寸').click()
  const arm=page.getByLabel('前臂长',{exact:true})
  await arm.fill('26.5')
  await arm.press('Enter')
  await checkBody(page,()=>window.testState.glasses.calibration.body.forearm===26.5)
  assert.equal(saved().body.forearm,26.5)
  await arm.fill('100')
  await arm.press('Enter')
  await page.locator('.error').filter({hasText:/请填写/}).waitFor()
  assert.equal(saved().body.forearm,26.5)
  const dial=name=>page.getByRole('slider',{name,exact:true})
  await dial('身体厚度').press('ArrowRight')
  await page.getByText('已保存到本机',{exact:true}).waitFor()
  assert.equal(saved().body.depth_percent,81)
  await checkUI(page,'glasses-measurements',smallConsole)
  const blocked=calibration+'.'+app.pid+'.tmp'
  mkdirSync(blocked)
  try {
    await dial('对角视场角').press('ArrowRight')
    await page.getByText(/本次更改已生效，但没有保存/).waitFor()
    assert.equal(saved().lens.diagonal_deg,46)
    assert.equal((await latest()).calibration.lens.diagonal_deg,46.5)
    await button('退出程序').click()
    const dialog=page.getByRole('dialog')
    await dialog.getByText(/第一视角的更改还没保存/).waitFor()
    await dialog.getByRole('button',{name:'取消'}).click()
    await dialog.waitFor({state:'hidden'})
  } finally {rmdirSync(blocked)}
  await button('重试保存').click()
  await page.getByText('已保存到本机',{exact:true}).waitFor()
  assert.equal(saved().lens.diagonal_deg,46.5)
  await page.getByText('微调画面位置').click()
  await dial('上下移动').press('ArrowDown')
  await dial('左右移动').press('ArrowRight')
  await checkBody(page,()=>window.testState.glasses.calibration.lens.right_deg>0 && window.testState.glasses.calibration.lens.up_deg<0)
  await checkUI(page,'glasses-lens',consoleSize)
  await button('恢复默认').click()
  await checkBody(page,()=>window.testState.glasses.calibration.lens.right_deg===0)
  assert.deepEqual(saved().lens,{diagonal_deg:46,right_deg:0,up_deg:0})
  await page.getByText('手动调整尺寸').click()
  await page.getByText('微调画面位置').click()
  await h.fill('170')
  await button('按身高估算').click()
  await checkBody(page,()=>window.testState.glasses.calibration.body.height===170)
  const [standing,hands,floor]=JSON.parse(execFileSync(python,['-c',
    'import sys,json;sys.path.insert(0,"scripts");from send_pose import eyes_pose;print(json.dumps([eyes_pose(t) for t in [0,4,9]]))'],{encoding:'utf8'}))
  const udp=createSocket('udp4')
  let pose={directions:{left_upper_arm:[1,0]}}
  const timer=setInterval(()=>{if(pose)udp.send(JSON.stringify({pose}),controlPort,'127.0.0.1')},35)
  try {
    await checkBody(page,()=>window.testState.body_input?.segments===1)
    assert(!await enter.isEnabled())
    pose={joints:{head:standing.joints.head}}
    await checkBody(page,()=>window.testState.glasses.signal==='rotation')
    assert(!await measure.isEnabled())
    pose=standing
    await checkBody(page,()=>window.testState.glasses.can_measure)
    await measure.click()
    await page.getByText(/已保存能测到的尺寸/).waitFor()
    assert(Math.abs(saved().body.shoulder_width-38)<.001)
    assert(Math.abs(saved().body.upper_arm-31)<.001)
    assert(Math.abs(saved().body.forearm-25)<.001)
    assert(Math.abs(saved().body.eye_forward-9)<.001)
    assert.deepEqual((await latest()).measured,{eyes:true,hands:true,feet:true})
    await page.getByRole('combobox',{name:'显示屏幕'}).click()
    await page.getByRole('option',{name:/主屏/}).click()
    await page.locator('.body').evaluate(el=>el.scrollTo(0,0))
    await checkUI(page,'glasses-ready',consoleSize)
    await checkUI(page,'glasses-small',smallConsole)
    const original=await page.evaluate(()=>window.testState.preset)
    const available=shortcutAvailable()
    pose=hands
    await checkBody(page,()=>!window.testState.glasses.can_measure)
    await enter.click()
    await checkBody(page,()=>window.testState.glasses.display && window.testState.fps>0)
    await checkUI(page,'glasses-active',consoleSize)
    checkDisplay(app.pid)
    assert(!await button('舞台').isEnabled())
    assert.equal(await button('退出程序').count(),0)
    assert(await button('退出全屏').isVisible())
    pose={...hands,positions:{...hands.positions,left_hand:[9,9,9]}}
    await checkBody(page,()=>window.testState.glasses.invalid)
    pose=null
    await checkBody(page,()=>window.testState.glasses.signal==='none')
    await page.getByText(/追踪中断/).waitFor()
    assert((await latest()).display)
    pose=floor
    await checkBody(page,()=>window.testState.glasses.signal==='position' && !window.testState.glasses.invalid)
    checkDisplay(app.pid,'escape')
    await checkBody(page,()=>!window.testState.glasses.display)
    assert.deepEqual(await page.evaluate(()=>window.testState.preset),original)
    assert(await button('舞台').isEnabled())
    const actions=available?['shortcut','right','close','console']:['right','close','console']
    for(const action of process.env.LUMASTAGE_STRESS ? [...actions,...actions,...actions] : actions){
      if(available)assert(shortcutAvailable(),'Shift+Esc still captured after exit')
      const started=Date.now()
      pose=hands
      await enter.click()
      await checkBody(page,()=>window.testState.glasses.display)
      assert.equal((await latest()).shortcut,available)
      if(action==='shortcut'){
        pose=null
        await checkBody(page,()=>window.testState.glasses.signal==='none')
        checkDisplay(app.pid,'shortcut')
        pose=floor
      }else if(action==='console'){
        await page.locator('.body').evaluate(el=>el.scrollTo(0,el.scrollHeight))
        await checkUI(page,'glasses-exit-small',smallConsole)
        const leave=button('退出第一视角')
        const box=await leave.boundingBox()
        assert(box && box.y>=0 && box.y+box.height<=smallConsole.height)
        await leave.click()
      }else if(action==='close')closeWindow(app.pid,'第一视角')
      else checkDisplay(app.pid,action)
      await checkBody(page,()=>!window.testState.glasses.display && window.testState.glasses.signal==='position')
      await checkBody(page,()=>window.testState.fps>0)
      assert.deepEqual(await page.evaluate(()=>window.testState.preset),original)
      console.log('Recovered from first person via', action,Date.now()-started,'ms')
    }
    if(available){
      assert(shortcutAvailable())
      // Exercise the occupied-shortcut fallback without sending a global key.
      const holder=spawn(python,['-c',`import ctypes as c, sys
u = c.windll.user32
assert u.RegisterHotKey(None,1,4,27)
print('ready',flush=True)
sys.stdin.readline()
assert u.UnregisterHotKey(None,1)`],{windowsHide:true,timeout:12000})
      const done=once(holder,'exit')
      try {
        await Promise.race([once(holder.stdout,'data'),done])
        assert.equal(holder.exitCode,null)
        await enter.click()
        await checkBody(page,()=>window.testState.glasses.display && !window.testState.glasses.shortcut)
        await page.getByText(/快捷键已被占用/).waitFor()
        checkDisplay(app.pid,'right')
        await checkBody(page,()=>!window.testState.glasses.display)
        assert(!shortcutAvailable(),'did not preserve the existing registration')
      }finally{holder.stdin.end();await done}
      assert(shortcutAvailable())
    }
    await button('舞台').click()
    await page.locator('.identity h2').filter({hasText:'星芽 · 动捕'}).waitFor()
    await button('桌宠').click()
    await checkBody(page,()=>window.testState.preset.pet_mode)
    const pet=await page.evaluate(()=>window.testState.preset)
    await button('第一视角').click()
    await page.getByRole('combobox',{name:'显示屏幕'}).click()
    await page.getByRole('option',{name:/主屏/}).click()
    await enter.click()
    await checkBody(page,()=>window.testState.glasses.display)
    await button('退出全屏').click()
    await checkBody(page,()=>!window.testState.glasses.display && window.testState.fps>0)
    assert.deepEqual(await page.evaluate(()=>window.testState.preset),pet)
  } finally {clearInterval(timer);udp.close()}
}

// A desktop without Explorer can exercise full-screen transitions, but a
// real tray is needed to test hiding the console without closing the app.
const checks = [[glassesAndFit], [firstLaunch], [stageAndSaves]]
if (fixtures) checks.push([libraryAndRecovery], [bustAndPreview, 'tilt-camera.y4m'], [fullBody, 'full-camera.y4m'])
if (fixtures && existsSync(join(fixtures,'hand-camera.y4m'))) checks.push([palmRecovery,'hand-camera.y4m'])
const selected = process.argv.slice(4)
for (const name of selected) assert(checks.some(([test])=>test.name===name), 'Unknown or unavailable test: '+name)
for (const [test,fixture] of checks) {
  if (!selected.length || selected.includes(test.name)) await run(test,fixture)
}
