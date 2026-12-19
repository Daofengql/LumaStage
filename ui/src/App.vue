<script setup lang="ts">
import { computed, ref, onMounted, onUnmounted, watch } from 'vue'
import { Monitor, Boxes, Smile, Sun, Activity, ScanFace, Save, Power, Eye, EyeOff, X, Check,
  Gauge, Glasses, Minimize, Video, VideoOff, LoaderCircle, CircleAlert, RotateCw, Radio, SquareArrowOutUpRight } from 'lucide-vue-next'
import { init, send, state } from './useBridge'
import { cameraActive, cameraError, cameraStatus, toggleCamera, openPreview, bodyMode } from './faceCamera'
import LibraryTab from './components/LibraryTab.vue'
import VideoTab from './components/VideoTab.vue'
import WindowTab from './components/WindowTab.vue'
import GlassesTab from './components/GlassesTab.vue'
import AvatarTab from './components/AvatarTab.vue'
import LightingTab from './components/LightingTab.vue'
import PhysicsTab from './components/PhysicsTab.vue'
import TrackingTab from './components/TrackingTab.vue'

const panels = {
  stage: { name:'舞台', icon:Monitor, component:WindowTab },
  glasses: { name:'第一视角', icon:Glasses, component:GlassesTab },
  library: { name:'角色库', icon:Boxes, component:LibraryTab },
  tracking: { name:'追踪设置', icon:ScanFace, component:TrackingTab },
  actions: { name:'表情与动作', icon:Smile, component:AvatarTab },
  video: { name:'画面设置', icon:Gauge, component:VideoTab },
  lights: { name:'灯光', icon:Sun, component:LightingTab },
  physics: { name:'自然摆动', icon:Activity, component:PhysicsTab },
}
type Panel = keyof typeof panels
const groups = [
  { name:'工作区', keys:['stage','library','tracking','actions','glasses'] },
  { name:'画面与效果', keys:['video','lights','physics'] },
] as const
const tab = ref<Panel>('library')
const fromGlasses=ref(false)
const body = ref<HTMLElement>()
const saving = ref(false)
const confirm=ref<HTMLDialogElement>()
watch(()=>state.pending_change,value=>{
  if(value && !confirm.value?.open) confirm.value?.showModal()
  else if(!value) confirm.value?.close()
},{flush:'post'})
const saved = ref(false)
let flashTimer:number
const inGlasses=computed(()=>!!state.glasses?.display)
watch(inGlasses,active=>{ if(active) tab.value='glasses' })
function canOpen(key:Panel) {
  if(inGlasses.value && key!=='glasses') return false
  if(key==='glasses') return !!state.glasses && !!state.avatar
  return key==='library' || key==='tracking' || !!state.avatar
}
function applicable(key:Panel) {
  if(key==='actions' && state.avatar) {
    const a=state.avatar
    return !!(a.actions.length || a.expressions.length || a.toggles.length || a.capabilities.idle || a.capabilities.follow_cursor)
  }
  if(key==='lights') return !!state.avatar
  if(key==='physics') return state.avatar?.capabilities.sway
  return true
}
function go(key:Panel) {
  if(canOpen(key) && applicable(key)) {
    fromGlasses.value=tab.value==='glasses' && key==='library'
    tab.value=key
  }
}
function showTracking(){
  go('tracking')
  body.value?.scrollTo(0,0)
}
function savePreset() {
  if(!state.avatar || saving.value || inGlasses.value) return
  saved.value=false
  saving.value=true
  send('save')
}
function keyboard(e:KeyboardEvent) {
  if(e.key==='Escape' && inGlasses.value && !e.defaultPrevented && !e.repeat) {
    e.preventDefault()
    send('exitGlasses')
    return
  }
  if(e.ctrlKey && !e.altKey && e.key.toLowerCase()==='s'){
    e.preventDefault()
    if(!e.repeat) savePreset()
  }
}
watch(()=>state.save_revision,()=>{
  if(saving.value && !state.save_error && !state.pending_change && state.saved_at) {
    saved.value=true
    clearTimeout(flashTimer)
    flashTimer=window.setTimeout(()=>saved.value=false,1900)
  }
  saving.value=false
})
const dirty = computed(()=>state.preset_dirty || !state.saved_at)
const saveLabel = computed(()=>{
  if (saving.value) return '正在保存…'
  if (state.save_error) return '保存失败，请重试'
  if (state.preset_dirty) return '有未保存的更改'
  if (!state.saved_at) return '正在使用默认设置'
  const last=new Date(state.saved_at)
  const time=last.toDateString()===new Date().toDateString()
    ? last.toLocaleTimeString('zh-CN',{hour12:false}) : last.toLocaleDateString('zh-CN')
  return '已保存 · '+time
})
const scope = computed(()=>bodyMode.value==='full'?'全身':bodyMode.value==='off'?'仅面部':'上半身')
watch(cameraError,failed=>{if(failed) showTracking()})
watch(()=>state.avatar?.id,id=>{
  saved.value=false
  if(id && tab.value!=='tracking') go(fromGlasses.value && state.avatar?.capabilities.first_person?'glasses':'stage')
})
watch(()=>state.loading,(busy,was)=>{
  if(!busy && was && state.avatar && tab.value==='library' && !state.pending_change && !state.notice) go('stage')
})
watch(tab,()=>body.value?.scrollTo(0,0))
onMounted(()=>{
  init()
  window.addEventListener('show-tracking',showTracking)
  window.addEventListener('keydown',keyboard)
})
onUnmounted(()=>{
  clearTimeout(flashTimer)
  window.removeEventListener('show-tracking',showTracking)
  window.removeEventListener('keydown',keyboard)
})
</script>
<template>
<div class="console">
  <aside>
    <div class="brand"><img src="./logo.png" alt="">LumaStage</div>
    <nav aria-label="控制台">
      <div v-for="group in groups" :key="group.name" class="nav-group">
        <small>{{group.name}}</small>
        <template v-for="key in group.keys" :key="key">
          <button v-if="applicable(key)" :disabled="!canOpen(key)" :aria-current="tab===key?'page':undefined"
            :class="{selected:tab===key}" :title="canOpen(key)?'':inGlasses?'请先退出第一视角':'请先选择角色'" @click="go(key)">
            <component :is="panels[key].icon"/>{{panels[key].name}}
            <i class="dot live" v-if="key==='tracking' && cameraActive"/>
          </button>
        </template>
      </div>
    </nav>
    <div class="foot">
      <template v-if="state.avatar && !inGlasses">
        <button class="save" :class="{pending:state.preset_dirty,failed:state.save_error,confirmed:saved&&!dirty&&!state.save_error}"
          :disabled="saving" title="保存这个角色的设置 (Ctrl+S)" @click="savePreset">
          <LoaderCircle v-if="saving" class="spin"/><RotateCw v-else-if="state.save_error"/>
          <Check v-else-if="saved&&!dirty"/><Save v-else/>
          {{saving?'正在保存':state.save_error?'重试保存':saved&&!dirty?'保存成功':'保存角色设置'}}
          <kbd aria-hidden="true">Ctrl+S</kbd>
        </button>
        <small role="status" :class="{error:!!state.save_error,edited:state.preset_dirty && !state.save_error}">{{saveLabel}}</small>
      </template>
      <button v-if="inGlasses" class="primary leave" aria-keyshortcuts="Escape" @click="send('exitGlasses')">
        <Minimize/>退出第一视角<kbd aria-hidden="true">Esc</kbd>
      </button>
      <button v-else class="quit" @click="send('quit')"><Power/>退出程序</button>
    </div>
  </aside>
  <main>
    <header class="top">
      <h1>{{panels[tab].name}}</h1>
      <div class="global-tools">
        <button class="preview-link" @click="openPreview()"><SquareArrowOutUpRight/>面捕预览</button>
        <button role="switch" aria-label="启用面捕" :aria-checked="cameraActive" class="camera-switch"
          :title="cameraActive?'关闭面捕和摄像头追踪':'启用面捕和摄像头追踪'" @click="toggleCamera">
          <component :is="cameraActive?Video:VideoOff"/>面捕<i></i>
        </button>
      </div>
    </header>
    <div class="notice" v-if="state.loading||state.notice" role="status">
      <LoaderCircle class="spin" v-if="state.loading"/><CircleAlert v-else/>
      <span>{{state.loading?'正在打开角色…':state.notice}}</span>
      <button aria-label="关闭提示" v-if="!state.loading" class="link" @click="send('dismiss')"><X/></button>
    </div>
    <div v-if="state.save_error && !state.pending_change" class="notice failed" role="alert">
      <CircleAlert/><span>{{state.save_error}}</span><button :disabled="saving" @click="savePreset">重试</button>
    </div>
    <div class="body" ref="body" :data-panel="tab">
      <LibraryTab v-if="tab==='library'" :from-glasses="fromGlasses"/>
      <component :is="panels[tab].component" v-else-if="canOpen(tab)" @navigate="go"/>
    </div>
    <footer>
      <template v-if="tab==='glasses' && state.glasses">
        <small role="status" :class="{error:state.glasses.save_failed}">{{state.glasses.message || '身体尺寸和眼镜视野会自动保存在本机'}}</small>
        <button class="link" v-if="state.glasses.save_failed" @click="send('calibrateGlasses',{action:'retry'})">重试保存</button>
        <small v-else-if="inGlasses && state.fps">{{state.fps}} 帧/秒</small>
      </template>
      <template v-else>
      <button class="stage-visibility" v-if="state.avatar" :aria-label="state.visible?'隐藏角色':'显示角色'"
        :title="state.visible?'隐藏角色':'显示角色'" @click="send('visibility')">
        <component :is="state.visible?Eye:EyeOff"/>
        <span>{{state.visible?state.avatar.name:'显示已隐藏的角色'}}</span>
      </button>
      <span v-else>请先导入或选择角色</span>
      <button class="tracking-state" @click="showTracking">
        <template v-if="state.device_face"><i class="dot live"/>正在追踪面部 · 外接设备</template>
        <template v-else-if="cameraActive"><i class="dot live"/>{{scope}} · {{cameraStatus}}</template>
        <template v-else-if="cameraError"><CircleAlert/>摄像头不可用</template>
        <template v-else><Radio/>面捕已关闭</template>
        <template v-if="!state.device_face && state.body_input && state.body_input.source!=='MediaPipe'"> · 身体跟随外接设备</template>
      </button>
      </template>
    </footer>
  </main>
  <dialog ref="confirm" aria-labelledby="save-title" aria-describedby="save-message" @cancel.prevent="send('cancelChange')">
    <h2 id="save-title">{{state.pending_change==='quit' && state.glasses?.save_failed?'第一视角的更改还没保存':'当前角色的更改还没保存'}}</h2>
    <p id="save-message">{{state.save_error}}如果现在{{state.pending_change==='quit'?'退出':'切换角色'}}，本次更改会丢失。</p>
    <div class="wrap">
      <button @click="send('cancelChange')" autofocus>取消</button>
      <button class="skip" @click="send('discardChange')">{{state.pending_change==='quit'?'不保存并退出':'不保存并切换'}}</button>
      <button class="primary" :disabled="saving" @click="send('save')">重试保存</button>
    </div>
  </dialog>
</div>
</template>
