<script setup lang="ts">
import { ref, onMounted, onUnmounted, shallowRef, watch } from 'vue'
import { ScanFace, Video, FlipHorizontal2, CameraOff } from 'lucide-vue-next'

import { send, previewChannel } from './useBridge'
import FaceSettings from './FaceSettings.vue'
import type { Values } from './faceTuning'
import { connections, handColors, type Hand } from './hands'
import HandDetail from './HandDetail.vue'
const page = ref('追踪预览')
const settings = ref<InstanceType<typeof FaceSettings>>()
const raw = shallowRef<Values|null>(null)
const output = shallowRef<Values|null>(null)
const canvas = ref<HTMLCanvasElement>()
const video = ref(true), landmarks = ref(true), mirror = ref(true)
const active = ref(false), status = ref('已关闭'), fps = ref(0)
const bodyStatus=ref(''), handStatus=ref('')
const showHands=ref(false), aspect=ref(1)
const handPoints=shallowRef<Pick<Hand,'points'|'side'>[]>([])
const hasShoulders=ref(false)
const bodyFrame=shallowRef<Record<string,number>|null>(null)
const frame = shallowRef<Record<string, number> | null>(null)
const rotation = [['yaw','转头'], ['pitch','抬头低头'], ['roll','侧倾']]
const channels = [['eye_blink_l','左眼闭合'], ['eye_blink_r','右眼闭合'], ['jaw_open','张嘴'],
  ['smile','微笑'], ['brow_up','抬眉'], ['brow_angry','皱眉'], ['snarl','皱鼻']]
const bus = new BroadcastChannel(previewChannel)
let sessionId=-1
const hasImage=ref(false)
let start = 0, count = 0
let timeout: number
function clearCanvas() {
  const c = canvas.value
  c?.getContext('2d')?.clearRect(0, 0, c.width, c.height)
}
watch([video,landmarks],clearCanvas)
function clear() {
  hasImage.value=false
  clearCanvas()
  raw.value = output.value = null
  hasShoulders.value=false
  bodyFrame.value=null
  bodyStatus.value=handStatus.value=''
  handPoints.value=[]
  frame.value = null
  start = count = fps.value = 0
}
onMounted(() => {
  bus.onmessage = ({ data }) => {
    if (data.panel) {
      page.value=data.panel
      return
    }
    if (!data.image) {
      active.value = data.active
      status.value = data.status
      if (!active.value || data.sessionId !== sessionId) {
        sessionId=data.sessionId
        clearTimeout(timeout)
        clear()
      }
      return
    }
    hasImage.value=true
    const image: ImageBitmap = data.image
    const c = canvas.value!
    const ctx = c.getContext('2d')!
    if (c.width !== image.width || c.height !== image.height) {
      c.width = image.width
      c.height = image.height
    }
    ctx.clearRect(0, 0, c.width, c.height)
    if (video.value) ctx.drawImage(image, 0, 0)
    image.close()
    if (landmarks.value && data.points) {
      ctx.fillStyle = '#80ffda'
      ctx.shadowColor = '#002d21'
      ctx.shadowBlur = 2
      ctx.beginPath()
      for (const [x, y] of data.points) {
        const px = x * c.width, py = y * c.height
        ctx.moveTo(px + 1.4, py)
        ctx.arc(px, py, 1.4, 0, Math.PI * 2)
      }
      ctx.fill()
      ctx.shadowBlur = 0
    }
    bodyFrame.value=data.bodyFrame
    if (landmarks.value && data.lines?.length) {
      ctx.strokeStyle='#77cafa'
      ctx.fillStyle='#ebfaff'
      ctx.lineWidth=3
      for (const [a,b] of data.lines) {
        ctx.beginPath()
        ctx.moveTo(a[0]*c.width,a[1]*c.height)
        ctx.lineTo(b[0]*c.width,b[1]*c.height)
        ctx.stroke()
        for(const [x,y] of [a,b]){
          ctx.beginPath()
          ctx.arc(x*c.width,y*c.height,3.3,0,Math.PI*2)
          ctx.fill()
        }
      }
    }
    handStatus.value=data.handStatus??''
    handPoints.value=data.hands??[]
    aspect.value=c.height/c.width
    if(landmarks.value && handPoints.value.length) {
      ctx.save()
      ctx.lineWidth=1.7
      ctx.lineCap='round'
      ctx.shadowColor='#081a23'
      ctx.shadowBlur=2
      for(const {side,points} of handPoints.value) {
        ctx.strokeStyle=handColors[side]
        ctx.beginPath()
        for(const [a,b] of connections){
          ctx.moveTo(points[a][0]*c.width,points[a][1]*c.height)
          ctx.lineTo(points[b][0]*c.width,points[b][1]*c.height)
        }
        ctx.stroke()
        ctx.fillStyle='#fff'
        ctx.beginPath()
        for(const [x,y] of points){
          ctx.moveTo(x*c.width+1.6,y*c.height)
          ctx.arc(x*c.width,y*c.height,1.6,0,Math.PI*2)
        }
        ctx.fill()
      }
      ctx.restore()
    }
    hasShoulders.value=!!data.shoulders
    bodyStatus.value=data.bodyStatus
    if (landmarks.value && data.shoulders) {
      const [[x1,y1],[x2,y2]]=data.shoulders
      ctx.strokeStyle='#ffcb83'
      ctx.lineWidth=3
      ctx.beginPath()
      ctx.moveTo(x1*c.width,y1*c.height)
      ctx.lineTo(x2*c.width,y2*c.height)
      if (data.axis) {
        const [[sx,sy],[hx,hy]]=data.axis
        ctx.moveTo(sx*c.width,sy*c.height)
        ctx.lineTo(hx*c.width,hy*c.height)
      }
      ctx.stroke()
    }
    raw.value = data.raw ?? null
    output.value = data.output ?? null
    frame.value = data.frame
    active.value = true
    status.value = data.status
    const now = performance.now()
    if (!start) start = now
    else count++
    if (now - start >= 1000) {
      fps.value = Math.round(count * 1000 / (now - start))
      start = now
      count = 0
    }
    clearTimeout(timeout)
    timeout = window.setTimeout(() => { clear(); status.value = '等待画面' }, 2000)
  }
  bus.postMessage('status')
})
onUnmounted(() => { clearTimeout(timeout); bus.close() })
</script>
<template>
<div class="preview" :class="{settings:page!=='追踪预览'}">
  <header>
    <div class="group">
      <button v-for="name in ['追踪预览','校准设置','参数微调']" :key="name" :class="{active:page===name}" :aria-pressed="page===name" @click="page=name">{{name}}</button>
    </div>
    <button v-if="!active && page!=='追踪预览'" class="link settings-link" @click="send('openTracking')">打开追踪设置</button>
    <span v-else class="status" :class="{live:frame||bodyFrame}">{{active?status:'面捕已关闭'}}</span>
    <span class="fps" v-if="active && fps">{{fps}} 帧/秒</span>
  </header>
  <FaceSettings ref="settings" :page="page" :raw="raw" :output="output" :hasShoulders="hasShoulders"/>
  <div v-show="page==='追踪预览'" class="panels" :class="{empty:!active}">
    <div class="viewport">
      <canvas ref="canvas" :class="{mirror}"/>
      <div v-if="active && !hasImage" class="placeholder-text">
        <Video/><b>等待摄像头画面</b>
      </div>
      <div v-else-if="active && !video && !landmarks" class="placeholder-text">
        <CameraOff/><b>画面和追踪标记都已隐藏</b><span>点击下方的「画面」或「追踪标记」即可显示。</span>
      </div>
      <div v-else-if="!active" class="placeholder-text">
        <CameraOff/><b>面捕未开启</b>
        <span>在控制台右上角开启面捕，即可查看实时画面。</span>
        <button class="primary" @click="send('openTracking')">打开追踪设置</button>
      </div>
    </div>
    <div class="readouts" v-if="active">
      <h2>头部角度</h2>
      <div class="angles">
        <div v-for="[key,label] in rotation" :key="key">{{label}}
          <strong>{{frame ? Math.round(frame[key]*180/Math.PI)+'°' : '—'}}</strong>
        </div>
      </div>
      <h2>身体追踪</h2>
      <small>{{bodyStatus||'等待追踪'}}</small>
      <div class="angles">
        <div v-for="[key,label] in [['body_roll','侧倾'],['body_yaw','转向']]" :key="key">{{label}}
          <strong>{{bodyFrame && hasShoulders ? Math.round(bodyFrame[key]*180/Math.PI)+'°' : '—'}}</strong>
        </div>
      </div>
      <template v-if="handStatus">
        <div class="hand-row">
          <small class="hand-status">{{handStatus}}</small>
          <button v-if="landmarks && (showHands || handPoints.length)" class="link"
            :aria-expanded="showHands" @click="showHands=!showHands">{{showHands?'收起':'放大双手'}}</button>
        </div>
        <HandDetail v-if="showHands && landmarks" :hands="handPoints" :aspect="aspect" :mirror="mirror"/>
      </template>
      <h2>表情变化</h2>
      <div class="metric" v-for="[key,label] in channels" :key="key">
        {{label}}<div class="bar"><div :style="{width:100*(frame?.[key]??0)+'%'}"/></div>
        <span>{{frame ? Math.round(frame[key]*100)+'%' : '—'}}</span>
      </div>
    </div>
  </div>
  <div v-show="page==='追踪预览'" class="tools">
    <template v-if="active">
    <button :class="{active:video}" :aria-pressed="video" @click="video=!video"><Video/>画面</button>
    <button :class="{active:landmarks}" :aria-pressed="landmarks" @click="landmarks=!landmarks"><ScanFace/>追踪标记</button>
    <button :class="{active:mirror}" :aria-pressed="mirror" @click="mirror=!mirror"><FlipHorizontal2/>镜像</button>
    </template>
    <button v-if="settings?.unsaved" class="retry" @click="settings.saveProfile()">面捕设置未保存，点此重试</button>
    <small v-else>{{active?'关闭预览不影响面捕':'只有开启面捕后才会使用摄像头'}}</small>
  </div>
</div>
</template>
<style scoped>
.preview{width:100%;display:grid;grid-template-rows:56px minmax(0,1fr) 62px;padding:0 17px}
.preview.settings{grid-template-rows:56px minmax(0,1fr) 44px}
.panels.empty{grid-template-columns:1fr;gap:0}
header{min-width:0}
.settings-link{margin-left:auto}
h2,.tools{display:flex;align-items:center;gap:8px}
h2 svg{color:var(--accent);width:20px;height:20px}
.status{margin-left:auto;color:var(--muted);overflow:hidden;white-space:nowrap;text-overflow:ellipsis}
.live,strong{color:var(--accent)}
.fps,.metric span,strong{font-variant-numeric:tabular-nums}
.fps{padding-left:12px;border-left:1px solid var(--line)}
.panels{display:grid;grid-template-columns:minmax(0,1fr) clamp(202px,29%,280px);min-height:0;gap:14px}
.viewport,.readouts{border:1px solid var(--line);border-radius:12px;overflow:hidden}
.viewport{background:radial-gradient(#27353a 1px,transparent 1px) 50% 50% / 16px 16px,#0b1014;position:relative}
canvas,.placeholder-text{position:absolute;inset:0;width:100%;height:100%;object-fit:contain}
.mirror{transform:scaleX(-1)}
.placeholder-text{display:flex;flex-direction:column;align-items:center;justify-content:center;color:#afbfcb;background:#0e1419aa}
.placeholder-text{padding:18px;gap:10px;text-align:center}
.placeholder-text b{font-size:16px;color:#edf7f7}
.placeholder-text span{line-height:1.6;max-width:270px;font-size:12px}
.placeholder-text button{margin-top:5px}
.placeholder-text svg{height:32px;width:32px;color:var(--muted)}
.readouts small{margin:4px 0 0}
.hand-row{display:flex;align-items:center;justify-content:space-between;gap:4px;min-height:25px;margin-bottom:4px}
.hand-row .hand-status{margin:0}
.hand-row button{flex:none;font-size:12px;min-height:24px;padding:0}
.readouts{display:flex;flex-direction:column;padding:13px 15px;background:var(--surface);overflow:auto}
.readouts h2{font-size:13px}
.angles{display:flex;justify-content:space-between;text-align:center;margin:7px 0;padding-bottom:8px;border-bottom:1px solid var(--line);font-size:12px;color:var(--muted)}
strong{display:block;font-size:18px;margin-top:4px;font-weight:500}
.metric{display:grid;grid-template-columns:53px 1fr 35px;gap:5px;align-items:center;flex:1;min-height:20px;font-size:12px}
.metric span{text-align:right;color:var(--muted)}
.bar,.bar div{height:5px;border-radius:4px;background:#303d46}
.bar div{background:var(--accent)}
.tools small,.retry{margin:0 0 0 auto}
.retry{color:var(--warn);font-size:12px}
@media(max-height:460px){
  .preview,.preview.settings{grid-template-rows:48px minmax(0,1fr) 44px}
  .panels{gap:10px}
  .readouts{padding:8px 11px}
  .angles{margin:3px 0;padding-bottom:4px}
  strong{font-size:15px;margin-top:1px}
  .metric{min-height:18px}
  .readouts small{margin:1px 0 0}
  .tools button{min-height:29px}
}
</style>
