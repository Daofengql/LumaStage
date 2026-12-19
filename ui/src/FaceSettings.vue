<script setup lang="ts">
import { computed, onUnmounted, ref, shallowRef, watch } from 'vue'
import { RotateCcw, ScanFace, Save, FolderOpen, ChevronDown } from 'lucide-vue-next'
import Dial from './components/Dial.vue'
import Switch from './components/Switch.vue'
import { groups, keys, labels, angle, signed, unit, scale, format, loadProfile, freshProfile, defaults,
  parseProfile, storageKey, backupKey, NeutralSample, type Key, type Values } from './faceTuning'

const props = defineProps<{ page:string, raw:Values|null, output:Values|null, hasShoulders:boolean }>()
const profile = ref(loadProfile())
const selected = ref<Key>('eye_blink_l')
const tuning = computed(()=>profile.value.tuning[selected.value])
const message = ref('')
const error = ref('')
const backupText = ref('')
const backupError = ref('')
const autoStatus = ref('更改会自动保存')
const backupStatus = ref('')
const backupMatches = computed(()=>backupText.value===JSON.stringify(profile.value))
const clock = ()=>new Date().toLocaleTimeString('zh-CN',{hour12:false})
const collecting = shallowRef<NeutralSample>()
const progress = ref(0)
const linked = computed(()=>selected.value==='eye_blink_r' && profile.value.syncEyes ||
  selected.value.startsWith('brow_') && selected.value.endsWith('_r') && profile.value.syncBrows)
const range = computed(()=>angle(selected.value) ? 90 : 100)
const lower = computed(()=>signed(selected.value) ? -range.value : 0)
const low = computed(()=>Math.round(tuning.value.min*scale(selected.value)))
const high = computed(()=>Math.round(tuning.value.max*scale(selected.value)))
const percent = (n:number)=>100*(n-lower.value)/(range.value-lower.value)
const rawPosition = computed(()=>percent(Math.min(range.value,Math.max(lower.value,
  ((props.raw?.[selected.value]??0) - (signed(selected.value)?profile.value.neutral[selected.value]:0))*scale(selected.value)))))
function bound(e:Event, side:'min'|'max') {
  const el = e.target as HTMLInputElement
  const value = side==='min' ? Math.min(el.valueAsNumber,signed(selected.value)?-1:high.value-1)
    : Math.max(el.valueAsNumber,signed(selected.value)?1:low.value+1)
  el.value = String(value)
  tuning.value[side] = value/scale(selected.value)
}
const unsaved = ref(false)
defineExpose({unsaved,saveProfile})
try {
  const backup = localStorage.getItem(backupKey)
  if (backup) backupText.value=JSON.stringify(parseProfile(backup))
} catch { backupError.value='无法读取备份，可以重新保存一份。' }
try {
  const last=localStorage.getItem(storageKey)
  if (last) {
    parseProfile(last)
    autoStatus.value='已载入上次的设置'
  }
} catch { error.value='无法读取上次的设置，已使用默认值。' }

function saveProfile() {
  try {
    const text=JSON.stringify(profile.value)
    parseProfile(text)
    if (localStorage.getItem(storageKey)!==text) localStorage.setItem(storageKey,text)
    autoStatus.value='已自动保存 · '+clock()
    error.value=''
    unsaved.value=false
  } catch {
    unsaved.value=true
    error.value='未能保存，调整尚未生效。'
  }
}
watch(profile, ()=>{
  backupStatus.value=''
  saveProfile()
}, {deep:true,flush:'sync'})
function reload(e:StorageEvent) {
  if (e.key === storageKey && !unsaved.value) {
    profile.value = loadProfile()
    message.value='校准已更新'
  }
}
window.addEventListener('storage',reload)
function backup() {
  try {
    const text=JSON.stringify(profile.value)
    parseProfile(text)
    localStorage.setItem(backupKey,text)
    backupText.value=text
    backupStatus.value='备份已保存 · '+clock()
    backupError.value=''
  } catch { backupError.value='备份保存失败，请重试' }
}
function restore() {
  try {
    profile.value=parseProfile(localStorage.getItem(backupKey)??'')
    backupText.value=JSON.stringify(profile.value)
    backupError.value=''
    if (!unsaved.value) backupStatus.value='已恢复备份 · '+clock()
    message.value=''
  } catch { backupError.value='备份不可用，已保留当前设置。' }
}

let timer:number
function cancel(reason:string) {
  clearTimeout(timer)
  collecting.value=undefined
  message.value=reason
}
function center() {
  if (!props.raw) return
  const {yaw,pitch,roll} = props.raw
  profile.value.neutral={...profile.value.neutral,yaw,pitch,roll}
  message.value='已按当前朝向居中'
}
function calibrate() {
  progress.value=0
  message.value=''
  collecting.value=new NeutralSample()
  timer=window.setTimeout(()=>cancel('校准超时，请保持正脸再试一次。'),2500)
}
watch(()=>props.raw, raw=>{
  const sample=collecting.value
  if (!sample) return
  if (!raw) return cancel('没有看到你的脸，请回到画面中重试。')
  try {
    const now=performance.now()
    const result=sample.add(raw,now,props.hasShoulders,profile.value.neutral)
    progress.value=Math.min(100,Math.round((now-sample.start)/10))
    if (result) {
      profile.value.neutral=result
      cancel(sample.bodyCalibrated?'面部和肩膀校准完成。':'面部校准完成，肩膀沿用上次的设置。')
    }
  } catch { cancel('校准未完成，请保持正脸再试一次。') }
})
onUnmounted(()=>{
  clearTimeout(timer)
  window.removeEventListener('storage',reload)
})
</script>
<template>
<div v-show="page==='参数微调'" class="adjust">
  <div class="list">
    <div v-for="(items,group) in groups" :key="group">
      <small>{{group}}</small>
      <button v-for="(label,k) in items" :key="k" :class="{active:selected===k}" @click="selected=k">
        {{label}}<span>{{output ? format(k,output[k]) : '—'}}</span>
      </button>
    </div>
  </div>
  <div class="editor">
    <header>
      <h2>{{labels[selected]}}</h2>
      <button class="link" @click="profile.tuning[selected]=defaults(selected)" :disabled="linked"><RotateCcw/>恢复此项默认值</button>
    </header>
    <div class="meters">
      <div>识别结果 <b>{{raw ? format(selected,raw[selected]) : '—'}}</b></div>
      <div>自然状态 <b>{{format(selected,profile.neutral[selected])}}</b></div>
      <div>调整后 <b>{{output ? format(selected,output[selected]) : '—'}}</b></div>
    </div>
    <p v-if="linked">左右已同步。如果要单独调整右侧，请在「校准设置」中关闭同步。</p>
    <fieldset :disabled="linked" :inert="linked">
      <div class="toggles">
        <Switch label="启用" :value="tuning.enabled" @change="tuning.enabled=$event"/>
        <Switch label="反转" :value="tuning.invert" @change="tuning.invert=$event"/>
      </div>
      <header class="bounds">{{signed(selected)?'相对自然姿势的范围':'识别范围'}}
        <b>{{low}}{{unit(selected)}} 至 {{high}}{{unit(selected)}}</b>
      </header>
      <div class="range">
        <div class="rail"><div :style="{left:percent(low)+'%',right:(100-percent(high))+'%'}"/>
          <i v-if="raw" :style="{left:rawPosition+'%'}"/>
        </div>
        <input aria-label="识别下限" type="range" :min="lower" :max="range" :value="low" @input="bound($event,'min')"/>
        <input aria-label="识别上限" type="range" :min="lower" :max="range" :value="high" @input="bound($event,'max')"/>
      </div>
      <small v-if="!signed(selected) && profile.neutral[selected]>=tuning.max" class="error">请调高上限，或重新校准自然表情。</small>
      <small v-else-if="!signed(selected) && profile.neutral[selected]>tuning.min">从自然表情 {{format(selected,profile.neutral[selected])}} 开始响应。</small>
      <Dial label="灵敏度" :min="0" :max="3" :step=".05" unit="×" :value="tuning.gain" @change="tuning.gain=$event"/>
      <Dial label="忽略小动作" :min="0" :max="50" :step="1" :digits="0" unit="%" :value="tuning.dead*100" @change="tuning.dead=$event/100"/>
      <Dial label="平滑程度" :min="0" :max="500" :step="5" :digits="0" unit=" 毫秒" :value="tuning.smooth" @change="tuning.smooth=$event"/>
    </fieldset>
  </div>
</div>
<div v-show="page==='校准设置'" class="config">
  <div class="calibrate">
    <h2><ScanFace/> 自然姿势校准</h2>
    <p>正对镜头，自然睁眼、闭嘴，放松肩膀并保持 1 秒。</p>
    <div class="wrap">
      <button class="primary" :disabled="!raw||!!collecting" @click="calibrate">{{collecting?'校准中 '+progress+'%':'开始校准'}}</button>
      <button :disabled="!raw||!!collecting" @click="center">仅头部居中</button>
      <button class="link" :disabled="!!collecting" @click="profile.neutral=freshProfile().neutral; message='已清除校准'">清除校准</button>
    </div>
    <p role="status">{{unsaved?'请在下方重试保存。':message || (raw?'已检测到人脸':'请先开启面捕，并让脸进入画面。')}}</p>
    <details class="values"><summary>查看自然姿势<ChevronDown/></summary>
    <div class="baseline">
      <div v-for="k in keys" :key="k">{{labels[k]}}<b>{{format(k,profile.neutral[k])}}</b></div>
    </div>
    </details>
  </div>
  <div class="options">
    <h2>左右同步</h2>
    <Switch label="左右眼同步" :value="profile.syncEyes" @change="profile.syncEyes=$event"/>
    <Switch label="左右眉同步" :value="profile.syncBrows" @change="profile.syncBrows=$event"/>
    <small>开启后，右侧会跟随左侧一起动。</small>
    <h2 class="personal">面捕设置与备份</h2>
    <p>所有角色共用，备份只保留最近一次。</p>
    <div class="wrap">
      <button :disabled="!!collecting" @click="backup"><Save/>保存备份</button>
      <button :disabled="!backupText||!!collecting" @click="restore"><FolderOpen/>恢复备份</button>
      <button class="link" :disabled="!!collecting" @click="profile=freshProfile(); message='已恢复默认设置，备份保留'"><RotateCcw/>恢复默认</button>
    </div>
    <small role="status" :class="{error:backupError}">{{backupError || backupStatus ||
      (!backupText?'尚未创建备份':backupMatches?'与备份一致':'当前设置与备份不同')}}</small>
  </div>
</div>
<div v-show="page!=='追踪预览'" class="autosave" role="status" :class="{error}">
  <Save/>{{error || autoStatus}}
  <button v-if="unsaved" @click="saveProfile">重试保存</button>
</div>
</template>
<style scoped>
.autosave{grid-row:3;display:flex;font-size:12px;align-items:center;justify-content:flex-end;gap:7px}
.autosave:not(.error){color:var(--accent)}
.autosave svg{width:14px}
.adjust,.config{display:grid;grid-row:2;min-height:0;gap:14px;grid-template-columns:minmax(155px,26%) minmax(0,1fr)}
.config{grid-template-columns:1.3fr 1fr}
.adjust>div,.config>div{background:var(--surface);border-radius:12px;border:1px solid var(--line);padding:17px 20px;overflow:auto}
.adjust>.list{padding:0 9px 10px}
.list small{padding:8px 9px 5px}
.list button{justify-content:space-between;width:100%;padding:0 9px;min-height:29px;border-color:transparent}
.list button:not(.active){background:none}
.list button:hover{background:#27373a}
.list span,b{font-variant-numeric:tabular-nums;font-weight:500;color:var(--accent)}
.meters,.baseline{display:grid;gap:12px;border-radius:8px;background:#10161a;padding:12px;margin:10px 0 4px}
.meters{grid-template-columns:repeat(3,1fr)}.meters div{padding:0 7px}.meters div+div{padding-left:16px;border-left:1px solid var(--line)}
.baseline{grid-template-columns:1fr 1fr;gap:9px 22px}
.meters div,.baseline div,.toggles{display:flex;align-items:center;justify-content:space-between;gap:6px;color:var(--muted);font-size:12px}
.toggles{gap:38px}
.toggles :deep(button){border:0}
fieldset{border:0;min-width:0;margin:0;padding:0}
fieldset:disabled{opacity:.5}
.bounds{border-top:1px solid var(--line);padding:12px 0 4px}
.range{height:36px;position:relative}
.rail{position:absolute;left:7px;right:7px;top:16px;height:4px;border-radius:4px;background:#35434b}
.rail div,.rail i{position:absolute;height:100%;background:var(--accent)}
.rail i{width:2px;top:-6px;height:16px;background:#ffcf83}
input{pointer-events:none;position:absolute;appearance:none;inset:0;width:100%;background:none;margin:0}
input::-webkit-slider-thumb{pointer-events:auto;appearance:none;width:14px;height:14px;border-radius:50%;background:#edfff9;box-shadow:0 0 0 1px #1d3c39;cursor:ew-resize}
input:focus-visible{z-index:1}
h2{display:flex;align-items:center;gap:8px}
.values summary{padding:11px 0;border-top:1px solid var(--line);color:var(--muted)}
.values summary:hover{color:var(--accent)}
.personal{margin-top:20px;border-top:1px solid var(--line);padding-top:15px}
@media(max-width:700px){.adjust>div:not(.list),.config>div{padding:12px}.meters{gap:7px}.meters div,.meters div+div{padding:0 4px}.list button{padding:0 5px}}
@media(max-height:470px){
  .adjust>div:not(.list),.config>div{padding-block:9px}
  .meters{padding:7px;margin:6px 0 0}
  .bounds{padding:6px 0 0}
  .range{height:32px}
  .editor :deep(.dial){height:35px;gap:14px;grid-template-columns:94px 1fr 74px}
  .editor :deep(.switch),.options :deep(.switch){padding:4px 0;min-height:34px}
  .personal{margin-top:8px;padding-top:8px}
  .options .wrap{gap:4px}
  .options .wrap button{padding:0 7px;font-size:12px;gap:5px}
  .options p{margin:5px 0}
  .options .link{min-height:23px}
}
</style>
