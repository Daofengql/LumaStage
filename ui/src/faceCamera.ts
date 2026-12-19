import { ref, watch } from 'vue'
import { hipOffset, type HipOrigin } from './shoulders'
import { BodyTracker } from './bodyTracker'
import { palmFacing } from './hands'
import { previewLines } from './armRecovery'
import FaceWorker from './faceWorker?worker&inline'
import { CameraFilter, loadProfile, storageKey, rigFrame, type Values } from './faceTuning'
import { send, state, previewChannel } from './useBridge'

declare global {
  interface Window {
    MediaStreamTrackProcessor: new (init: { track: MediaStreamTrack }) => {
      readable: ReadableStream<VideoFrame>
    }
  }
}

export const cameraActive = ref(false)
export const cameraStatus = ref('已关闭')
export const cameraError = ref(false)

const deviceKey='lumastage.camera'
const bodyKey='lumastage.body'
const handsKey='lumastage.hands'
function readChoice(key:string) {
  try { return localStorage.getItem(key)??'' } catch { return '' }
}
export const deviceId=ref(readChoice(deviceKey))
const initial=readChoice(bodyKey)
export const bodyMode=ref(initial==='off'||initial==='full'?initial:'torso')
export const handTracking=ref(readChoice(handsKey)!=='off')
export const handStatus=ref('')
export function setHandTracking(value:boolean) {
  handTracking.value=value
  remember(handsKey,value?'on':'off')
}
export const hipOrigin=ref<HipOrigin>()
export const currentHip=ref<HipOrigin>()
export function centerHips() { hipOrigin.value=currentHip.value }
export const bodyStatus=ref('')
export const cameraOptions=ref<{key:string,label:string}[]>([])
export const deviceNotice=ref('')
export const deviceSaveFailed=ref(false)
export const centerSaveFailed=ref(false)
export const centerWarning=ref(false)
const pendingChoices = new Map<string,string>()
export const currentDevice=ref('')
export const centerNotice=ref('')
export const deviceError=ref('')
export async function refreshDevices() {
  try {
    const devices=await navigator.mediaDevices.enumerateDevices()
    deviceError.value=''
    cameraOptions.value=devices.filter(d=>d.kind==='videoinput' && d.deviceId)
      .map((d,i)=>({key:d.deviceId,label:d.label||'摄像头 '+(i+1)}))
  } catch { deviceError.value='无法读取设备列表，请检查摄像头权限' }
}
function remember(key:string,value:string) {
  pendingChoices.set(key,value)
  saveChoices()
}
export function saveChoices() {
  const label=pendingChoices.size>1?'追踪设置':pendingChoices.has(deviceKey)?'摄像头选择':
    pendingChoices.has(handsKey)?'手部追踪':'追踪范围'
  for(const [key,value] of pendingChoices) {
    try {
      localStorage.setItem(key,value)
      pendingChoices.delete(key)
    } catch { /* A retry also includes earlier choices which are still unsaved. */ }
  }
  deviceSaveFailed.value=!!pendingChoices.size
  deviceNotice.value=deviceSaveFailed.value ? '本次选择尚未保存，退出程序后会失效。'
    : label+'已保存 · '+new Date().toLocaleTimeString('zh-CN',{hour12:false})
}
export function selectCamera(id:string) {
  if (deviceId.value===id) return
  deviceId.value=id
  if (cameraError.value) {
    cameraError.value=false
    cameraStatus.value='已关闭'
  }
  remember(deviceKey,id)
  if (cameraActive.value) {
    stopCamera()
    void startCamera()
  }
}
export function setBody(mode:string) {
  if(mode!=='full'&&mode!=='torso'&&mode!=='off') return
  if (mode===bodyMode.value) return
  bodyMode.value=mode
  hipOrigin.value=currentHip.value=undefined
  remember(bodyKey,mode)
}
export function toggleCamera() {
  if (cameraActive.value) stopCamera()
  else void startCamera()
}

// One session per console. A late permission grant must never revive a stopped session.
const preview = new URLSearchParams(location.search).has('preview')
  ? null : new BroadcastChannel(previewChannel)
let sessionId=0
function publishStatus() {
  preview?.postMessage({ status: cameraStatus.value, active: cameraActive.value, sessionId })
}
export type PreviewPanel = '追踪预览' | '校准设置' | '参数微调'
let requestedPanel:PreviewPanel | undefined
let previewReady=false
watch(()=>state.previewOpen,open=>{ if(!open) previewReady=false })
export function openPreview(panel:PreviewPanel='追踪预览') {
  requestedPanel=panel
  send('openPreview')
  if (state.previewOpen && previewReady) {
    preview?.postMessage({panel})
    requestedPanel=undefined
  }
}
if (preview) {
  preview.onmessage = () => {
    previewReady=true
    publishStatus()
    if (requestedPanel) preview.postMessage({panel:requestedPanel})
    requestedPanel=undefined
  }
  Object.assign(window,{__toggleCamera:toggleCamera})
  navigator.mediaDevices?.addEventListener('devicechange',refreshDevices)
  watch([cameraActive,cameraError],()=>send('cameraState',{active:cameraActive.value,error:cameraError.value}),{flush:'sync'})
}
watch([cameraStatus, cameraActive], publishStatus)

let profile = loadProfile()
const filter = new CameraFilter()
const torsoFilter = new CameraFilter()
let latest: Values | null = null
let lastTime = 0
window.addEventListener('storage', e => {
  if (e.key !== storageKey) return
  centerNotice.value=''
  centerSaveFailed.value=centerWarning.value=false
  profile = loadProfile()
  filter.previous = torsoFilter.previous = undefined
})

watch(()=>state.centerReply,reply=>{
  if (!reply) return
  centerWarning.value=!reply.ok
  centerNotice.value=reply.ok?'已按外接设备的当前朝向居中，本次连接有效。':
    '还没有识别到头部朝向。请开启面捕，或检查外接设备是否正在追踪头部。'
})
watch(()=>state.device_face,connected=>{
  if(!centerSaveFailed.value && (!connected || centerWarning.value)) centerNotice.value=''
})
export function centerHead() {
  centerNotice.value=''
  centerWarning.value=centerSaveFailed.value=false
  if (!latest || performance.now()-lastTime > 500) {
    if (cameraActive.value && !state.device_face) {
      centerWarning.value=true
      centerNotice.value='请先让人脸进入画面'
    } else send('calibrate')
    return
  }
  const {yaw, pitch, roll} = latest
  Object.assign(profile.neutral, {yaw, pitch, roll})
  filter.previous = torsoFilter.previous = undefined
  saveCenter()
}
export function saveCenter() {
  try {
    localStorage.setItem(storageKey, JSON.stringify(profile))
    centerSaveFailed.value=centerWarning.value=false
    centerNotice.value='头部居中已保存 · '+new Date().toLocaleTimeString('zh-CN',{hour12:false})
  } catch {
    centerWarning.value=centerSaveFailed.value=true
    centerNotice.value='已居中，但还没有保存。'
  }
}

let current: AbortController | undefined
export function stopCamera(reason = '') {
  latest = null
  filter.previous = torsoFilter.previous = undefined
  if (!centerSaveFailed.value) centerNotice.value=''
  currentDevice.value=''
  bodyStatus.value=handStatus.value=''
  hipOrigin.value=currentHip.value=undefined
  current?.abort()
  current = undefined
  cameraActive.value = false
  cameraError.value = !!reason
  cameraStatus.value = reason || '已关闭'
}
window.addEventListener('pagehide', () => stopCamera())

async function asset(name: string, signal: AbortSignal) {
  const response = await fetch('/mediapipe/' + name, { signal })
  if (!response.ok) throw new Error(name)
  return response.blob()
}

export async function startCamera() {
  if (current) return
  sessionId++
  const session = current = new AbortController()
  const { signal } = session
  cameraError.value = false
  cameraActive.value = true
  cameraStatus.value = '等待摄像头授权…'
  publishStatus()
  let reader: ReadableStreamDefaultReader<VideoFrame> | undefined
  let stream: MediaStream | undefined
  let worker: Worker | undefined
  let body: BodyTracker | undefined
  let timer: number | undefined
  const urls: string[] = []
  const release = () => urls.splice(0).forEach(url => URL.revokeObjectURL(url))
  signal.onabort = () => {
    clearTimeout(timer)
    worker?.terminate()
    body?.stop()
    release()
    stream?.getTracks().forEach(track => track.stop())
    void reader?.cancel().catch(() => {})
    send('cameraStop')
  }
  function fail(message: string) {
    if (!signal.aborted) stopCamera(message)
  }
  const inferenceError = () => fail('面捕暂时不可用，请重新开启面捕或重启程序。')
  if (!navigator.mediaDevices?.getUserMedia) return fail('当前环境无法访问摄像头')
  try {
    stream = await navigator.mediaDevices.getUserMedia({
      video: { ...(deviceId.value ? {deviceId:{exact:deviceId.value}} : {}), width: { ideal: 640 }, height: { ideal: 480 }, frameRate: { ideal: 30, max: 30 } },
      audio: false,
    })
    if (signal.aborted) {
      stream.getTracks().forEach(track => track.stop())
      return
    }
    currentDevice.value=stream.getVideoTracks()[0].label
    void refreshDevices()
    stream.getVideoTracks()[0].onended = () => fail('摄像头已断开，请重新连接后开启面捕。')
    // Track reads continue while the console is hidden. Video element callbacks would pause.
    if (!window.MediaStreamTrackProcessor) return fail('当前系统无法读取摄像头，请先更新系统。')
    reader = new window.MediaStreamTrackProcessor({ track: stream.getVideoTracks()[0] }).readable.getReader()
  } catch (error) {
    const name = (error as DOMException).name
    return fail(name === 'NotAllowedError' ? '请允许摄像头访问，并检查 Windows 隐私设置'
      : (name === 'NotFoundError' || name === 'OverconstrainedError') ? '所选摄像头不可用，请重新选择' : '摄像头无法启动，请检查是否被占用')
  }
  if (signal.aborted) return
  cameraStatus.value = '正在开启面捕…'
  timer = window.setTimeout(inferenceError, 30000)
  try {
    // Load through the WebView document so the worker never depends on a network server.
    const [loader, binary, model] = await Promise.all([
      asset('vision_wasm_module_internal.js', signal),
      asset('vision_wasm_module_internal.wasm', signal),
      asset('face_landmarker.task', signal).then(blob => blob.arrayBuffer()),
    ])
    if (signal.aborted) return
    urls.push(URL.createObjectURL(loader), URL.createObjectURL(binary))
    const wasm={wasmLoaderPath:urls[0],wasmBinaryPath:urls[1]}
    body=new BodyTracker(wasm)
    const stopWatch=watch([bodyMode,handTracking],([mode,enabled])=>{
      handStatus.value=''
      if(mode==='off') body!.stop()
      else body!.enableHands(mode==='full' && enabled)
    },{flush:'sync'})
    signal.addEventListener('abort',stopWatch,{once:true})
    worker = new FaceWorker()
    worker.onerror = inferenceError
    worker.onmessage = async ({ data }) => {
      if (signal.aborted) return data.image?.close()
      clearTimeout(timer)
      if (data.error) return inferenceError()
      const now=performance.now()
      const full=bodyMode.value==='full'
      const {pose,limbs,status,hands,handStatus:statusHands,directions,recovered}=
        body!.sample(now,full,handTracking.value,data.face)
      handStatus.value=statusHands
      data.handStatus=statusHands
      if(data.image) data.hands=hands.map(({side,points,pose})=>({
        side,points,facing:palmFacing(pose.palm),estimated:!!recovered[side]
      }))
      const torso=bodyMode.value==='off' ? null : pose
      bodyStatus.value=bodyMode.value==='off' ? '已关闭' : status
      data.bodyStatus=bodyStatus.value
      data.shoulders=torso?.line
      data.axis=torso?.axis
      if(data.image) data.lines=previewLines(limbs,hands,recovered)
      currentHip.value=limbs?.center
      const angles = { body_roll: torso?.body_roll ?? profile.neutral.body_roll,
        body_yaw: torso?.body_yaw ?? profile.neutral.body_yaw }
      const tuned=torsoFilter.process({...profile.neutral,...angles},profile,now)
      const root=hipOffset(hipOrigin.value,currentHip.value)
      const hasDirections=Object.keys(directions).length>0
      const bodyFrame=torso || hasDirections || root || hands.length ? {
        body_roll:tuned.body_roll,body_yaw:tuned.body_yaw,
        pose:{directions,screen_root:root,
          hands:hands.length?Object.fromEntries(hands.map(hand=>[hand.side,hand.pose])):undefined}
      } : null
      data.bodyFrame=bodyFrame
      cameraStatus.value = data.ready ? '正在寻找人脸…' : data.frame ? '正在追踪面部'
        : torso || hasDirections || root ? (hands.length ? '正在追踪身体和手部' : '仅追踪到身体')
        : hands.length ? '仅追踪到手部' : '请让人脸进入画面'
      data.status=cameraStatus.value
      latest = data.frame ? {...data.frame,...angles} : null
      if(latest && centerWarning.value && !centerSaveFailed.value) centerNotice.value=''
      let frame
      if (latest) {
        lastTime = now
        const output = filter.process(latest, profile, now)
        output.body_roll=tuned.body_roll
        output.body_yaw=tuned.body_yaw
        frame = rigFrame(output)
        if (data.image) Object.assign(data, { raw: latest, output, frame })
      }
      // Body observations remain valid if the face is hidden or out of frame.
      if (!data.ready) send('cameraFrame', { frame, body:bodyFrame })
      if (data.image) {
        try {
          if (state.previewOpen) preview?.postMessage(data)
        } finally {
          data.image.close()
        }
      }
      // At most one inference in flight. The processor drops old frames during slow inference.
      try {
        timer=window.setTimeout(()=>fail('摄像头没有画面，请检查连接后重新开启面捕。'),10000)
        const { value, done } = await reader!.read()
        if (done || !value) return fail('摄像头已断开，请重新连接后开启面捕。')
        try {
          const image = await createImageBitmap(value)
          if (signal.aborted) return image.close()
          clearTimeout(timer)
          timer = window.setTimeout(inferenceError, 10000)
          const time=performance.now()
          if (bodyMode.value!=='off') body!.update(image,time,bodyMode.value==='full',handTracking.value)
          else body!.stop()
          worker!.postMessage({ image, time, hands:bodyMode.value==='full' && handTracking.value,
            preview: !!state.previewOpen }, [image])
        } finally {
          value.close()
        }
      } catch {
        fail('无法读取摄像头画面，请重新开启面捕。')
      }
    }
    worker.postMessage({
      wasm,
      model: new Uint8Array(model),
    }, [model])
  } catch {
    inferenceError()
  }
}
