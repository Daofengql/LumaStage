<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { Video, RefreshCw, ScanFace, SlidersHorizontal, PersonStanding, LocateFixed, ShieldCheck, ChevronDown } from 'lucide-vue-next'
import { state, set } from '../useBridge'
import { cameraActive, cameraError, cameraStatus, centerHead, deviceId, cameraOptions,
  refreshDevices, selectCamera, currentDevice, deviceNotice, deviceError, centerNotice, bodyMode,
  centerWarning, centerSaveFailed, saveCenter, deviceSaveFailed, saveChoices,
  bodyStatus, setBody, handTracking, handStatus, setHandTracking, centerHips, hipOrigin, currentHip, openPreview } from '../faceCamera'
import Picker from './Picker.vue'
import Dial from './Dial.vue'
import Switch from './Switch.vue'

const sources=[['auto','自动'],['camera','摄像头'],['device','外接设备'],['off','关闭']] as const
const ranges=[['off','仅面部'],['torso','上半身'],['full','全身']] as const
const source=computed(()=>state.preset?.body_source)
const usesCamera=computed(()=>source.value==='auto' || source.value==='camera')
const deviceLive=computed(()=>state.body_input && state.body_input.source!=='MediaPipe')
const bodyLabel=computed(()=>{
  if(source.value==='off') return '已关闭'
  if(deviceLive.value) return '正在使用外接设备'
  if(source.value==='device') return '等待外接设备连接'
  if(state.body_input) return '正在使用摄像头'
  if(!cameraActive.value) return source.value==='auto'?'等待开启面捕或连接设备':'面捕已关闭'
  if(bodyMode.value==='off') return '当前只追踪面部'
  return '等待身体进入画面'
})
const canMove=computed(()=>state.avatar?.capabilities.position)
const hint=computed(()=>{
  if(bodyMode.value==='off') return '只跟随头部和表情。'
  if(cameraActive.value && bodyStatus.value) return bodyStatus.value
  return bodyMode.value==='full'?'请让头部、双手和双脚都进入画面。':'让双肩进入画面，方便识别侧倾和转身。'
})
const notice=ref('')
onMounted(refreshDevices)
async function license() {
  if(notice.value) return
  try {
    const files=await Promise.all(['LICENSE','NOTICE'].map(async file=>{
      const response=await fetch('/mediapipe/'+file+'.txt')
      if(!response.ok) throw new Error()
      return response.text()
    }))
    notice.value=files.join('\n')
  } catch { notice.value='暂时无法打开许可声明。' }
}
</script>
<template>
<section>
  <header>
    <h2><Video/>摄像头</h2>
    <small class="status" :class="{live:cameraActive}"><i class="dot" :class="{live:cameraActive}"/>{{cameraError?'摄像头不可用':cameraActive?cameraStatus:'面捕已关闭'}}</small>
  </header>
  <div class="row device">
    <span>选择设备</span>
    <Picker label="摄像头设备" :value="deviceId" :options="[{key:'',label:'系统默认'},...cameraOptions]"
      fallback="请重新选择摄像头" @select="selectCamera"/>
    <button @click="refreshDevices"><RefreshCw/>刷新</button>
  </div>
  <small v-if="deviceError" class="error">{{deviceError}}</small>
  <small v-else-if="!deviceId && currentDevice" class="indent device-name">当前使用 {{currentDevice}}</small>
  <small v-else-if="!cameraOptions.length && !cameraError" class="indent">首次开启面捕并允许访问后，即可选择摄像头。</small>
  <p v-if="cameraError" role="alert" class="error">{{cameraStatus}}</p>
  <div class="row">
    <span>追踪范围</span>
    <div class="group">
      <button v-for="[key,label] in ranges" :key="key" :class="{active:bodyMode===key}"
        :aria-pressed="bodyMode===key" @click="setBody(key)">{{label}}</button>
    </div>
  </div>
  <small class="indent">{{hint}}</small>
  <template v-if="bodyMode==='full'">
    <Switch label="手部追踪" :value="handTracking" @change="setHandTracking"
      :hint="handTracking ? (handStatus || '识别翻掌和手指动作。手臂被挡住时，可根据手的位置补全动作。') : '关闭后仍可追踪手臂，能减少电脑负担。'"/>
    <small v-if="handTracking && state.preset && (!usesCamera || deviceLive)">
      {{deviceLive || source==='device'?'使用外接设备时，摄像头识别的手势只在预览里显示。':'身体动作已关闭，手势只在预览里显示。'}}
    </small>
    <small v-else-if="handTracking && state.avatar && !state.avatar.capabilities.fingers">
      {{state.avatar.capabilities.wrists?'这个角色可以转动手腕，手指保持原来的姿势。':'这个角色无法跟随手部动作，仍可在预览中查看。'}}
    </small>
  </template>
  <div v-if="bodyMode==='full' && usesCamera && canMove" class="row move">
    <span>位置跟随</span>
    <div class="wrap">
      <button :disabled="!currentHip" @click="centerHips"><LocateFixed/>{{hipOrigin?'重新居中':'从当前位置开始跟随'}}</button>
      <button v-if="hipOrigin" @click="hipOrigin=undefined">固定位置</button>
      <small v-else-if="!currentHip">请让肩膀和腰部进入画面</small>
    </div>
  </div>
  <small v-if="hipOrigin && bodyMode==='full' && usesCamera && canMove" class="indent">
    {{deviceLive?'使用外接设备时暂停跟随。':'角色跟着你在画面里左右、上下移动。关闭面捕后恢复固定位置。'}}
  </small>
  <small role="status" class="feedback" :class="{error:deviceSaveFailed}" v-if="deviceNotice">{{deviceNotice}}
    <button v-if="deviceSaveFailed" class="link" @click="saveChoices">重试保存</button>
  </small>
</section>
<section>
  <header><h2><ScanFace/>面部校准</h2><small v-if="state.device_face">已连接外接面捕设备</small></header>
  <p v-if="state.avatar && !state.avatar.capabilities.body && !state.avatar.capabilities.face">这个角色无法跟随你的动作。你仍可在预览中校准，供其他角色使用。</p>
  <p v-else-if="state.avatar && !state.avatar.capabilities.face">这个角色不支持面部追踪。你仍可在预览中校准，供其他角色使用。</p>
  <p v-else-if="state.device_face">自然看向屏幕，点击下方按钮让角色朝向正前方。</p>
  <p v-else-if="!cameraActive">打开右上角的面捕，正对屏幕，然后校准朝向。</p>
  <p v-else>自然看向屏幕，校准后角色会朝向正前方。</p>
  <div class="wrap">
    <button class="primary" @click="centerHead"><LocateFixed/>校准当前朝向</button>
    <button @click="openPreview('校准设置')">校准设置</button>
    <button @click="openPreview('参数微调')"><SlidersHorizontal/>参数微调</button>
  </div>
  <small role="status" v-if="centerNotice" class="feedback" :class="{warning:centerWarning}">{{centerNotice}}
    <button v-if="centerSaveFailed" class="link" @click="saveCenter">重试保存</button>
  </small>
</section>
<section v-if="state.preset && state.avatar && (state.avatar.capabilities.body || state.avatar.capabilities.face)">
  <template v-if="state.avatar.capabilities.body">
    <header><h2><PersonStanding/>身体动作来源</h2><small :class="{live:state.body_input}">{{bodyLabel}}</small></header>
    <div class="group sources">
      <button v-for="[key,label] in sources" :key="key" :class="{active:source===key}"
        :aria-pressed="source===key" @click="set('body_source',key)">{{label}}</button>
    </div>
    <small v-if="source==='auto'">优先使用外接设备。断开后自动切回摄像头。</small>
    <small v-else-if="source==='device'">摄像头可以同时追踪面部。</small>
    <small v-else-if="source==='off'">角色的身体不会跟随你的动作。</small>
    <small v-if="usesCamera && bodyMode==='full' && !state.avatar.capabilities.arms && !state.avatar.capabilities.legs">这个角色无法跟随手臂和腿部动作。</small>
    <small v-else-if="usesCamera && bodyMode==='full' && !state.avatar.capabilities.legs">这个角色无法跟随腿部动作。</small>
    <small v-else-if="usesCamera && bodyMode==='full' && !state.avatar.capabilities.arms">这个角色无法跟随手臂动作。</small>
    <small v-if="usesCamera && bodyMode!=='off' && !state.avatar.capabilities.lean">这个角色无法跟随身体侧倾。</small>
    <small v-if="state.connection_issue && !deviceLive && (source==='device' || source==='auto')" class="error">外接设备连接受限。请关闭其他正在使用设备的程序，再重启 LumaStage。</small>
  </template>
  <h2 v-else>动作调整</h2>
  <Dial v-if="state.avatar.capabilities.face || source!=='off'" label="动作平滑程度" :min="0.25" :max="4" :step="0.05" unit="×" :value="state.preset.tracking_smoothing"
    @change="set('tracking_smoothing',$event)"/>
</section>
<div class="privacy"><ShieldCheck/>画面只在本机处理。关闭预览或控制台，面捕仍会继续。</div>
<details @toggle="license">
  <summary>第三方许可声明<ChevronDown/></summary>
  <pre>{{notice}}</pre>
</details>
</template>
<style scoped>
.device :deep(.picker){flex:1;min-width:0}
.device-name{overflow-wrap:anywhere}
.indent{margin:1px 0 5px 83px}
.row+.row,.move{margin-top:5px}
.status,.privacy{display:flex;align-items:center;gap:8px}
.feedback:not(.error):not(.warning),.live{color:var(--accent)}
.feedback{margin-top:9px}
.feedback.warning{color:var(--warn)}
.sources{width:fit-content;margin:12px 0 7px}
.privacy,summary{color:var(--muted);font-size:12px}
.privacy{margin:4px 0;line-height:1.6}
summary{justify-content:flex-start;gap:5px;padding:8px 0 8px 24px}
summary svg{width:13px}
pre{max-height:180px;overflow:auto;white-space:pre-wrap;overflow-wrap:anywhere;user-select:text}
@media(max-width:800px){.indent{margin-left:74px}}
</style>
