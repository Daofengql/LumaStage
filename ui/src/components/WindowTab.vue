<script setup lang="ts">
import { computed, ref } from 'vue'
import { LocateFixed, Maximize, RotateCcw, Move, LockKeyhole, Box, ArrowLeftRight,
  Scan, Monitor, ChevronRight, SlidersHorizontal, PawPrint, Clapperboard } from 'lucide-vue-next'
import Dial from './Dial.vue'
import Switch from './Switch.vue'
import ActionButtons from './ActionButtons.vue'
import { state, set, send } from '../useBridge'
defineEmits<{navigate:[key:'library'|'video'|'tracking'|'actions']}>()
const adjust=ref(false)
const p=computed(()=>state.preset!)
const a=computed(()=>state.avatar!)
const entry=computed(()=>state.catalog.find(e=>e.id===a.value.id))
const colors=[['transparent','透明'],['studio','深色'],['green','绿幕'],['blue','蓝幕']]
const sizes=[[180,240,'小'],[300,400,'中'],[480,640,'大']] as const
const tap=computed(()=>a.value.actions.find(action=>action.id===a.value.pet.tap_action)??a.value.actions[0])
const views=computed(()=>{
  const {bust,full_body}=a.value.views
  const names=new Map<string,string>()
  if(bust) names.set(bust,'胸像')
  if(full_body && full_body!==bust) names.set(full_body,'全身')
  for(const c of a.value.cameras) if(!names.has(c.id)) names.set(c.id,c.label)
  return names
})
const currentView=computed(()=>{
  const v=p.value
  const close=(x:number,y:number)=>Math.abs(x-y)<1e-5
  return a.value.cameras.find(c=>close(c.distance,v.cam_distance) && close(c.yaw,v.cam_yaw)
    && close(c.pitch,v.cam_pitch) && close(c.fov_y_deg,v.cam_fov)
    && c.target.every((n,i)=>close(n,v.cam_target[i])))?.id
})
</script>
<template>
<section class="hero">
  <img v-if="entry?.preview" :src="'data:image/png;base64,'+entry.preview" alt="">
  <div class="blank" v-else><Box/></div>
  <div class="identity">
    <h2 :title="a.name">{{a.name}}</h2>
    <button class="link" @click="$emit('navigate','library')"><ArrowLeftRight/>切换角色</button>
  </div>
  <div class="group">
    <button :class="{active:!p.pet_mode}" :aria-pressed="!p.pet_mode" @click="set('pet_mode',false)"><Clapperboard/>直播舞台</button>
    <button :class="{active:p.pet_mode}" :aria-pressed="p.pet_mode" @click="set('pet_mode',true)"><PawPrint/>桌宠</button>
  </div>
</section>
<template v-if="p.pet_mode">
  <section>
    <header><h2><PawPrint/>桌宠大小</h2><button class="link" @click="send('center')"><LocateFixed/>窗口居中</button></header>
    <div class="wrap">
      <button v-for="[w,h,name] in sizes" :key="w" :class="{active:p.win_w===w && p.win_h===h}"
        :aria-pressed="p.win_w===w && p.win_h===h" @click="send('resize',{w,h})">{{name}} · {{w}} × {{h}}</button>
      <button class="link" @click="$emit('navigate','video')">自定义大小<ChevronRight/></button>
    </div>
    <p>按住角色拖动位置。<template v-if="tap">轻点角色播放「{{tap.label}}」。</template>按 Esc 返回直播舞台。</p>
  </section>
  <section v-if="a.actions.length">
    <header><h2>小动作</h2><button class="link" @click="$emit('navigate','actions')">更多设置<ChevronRight/></button></header>
    <ActionButtons/>
    <Switch v-if="a.pet.idle_actions.length" label="待机动画" :hint="'空闲约 '+a.pet.interval_s+' 秒后，桌宠会自己做小动作。'"
      :value="p.idle_enabled" @change="set('idle_enabled',$event)"/>
  </section>
</template>
<template v-else>
  <section>
    <header><h2><Scan/>舞台画面</h2>
      <button class="link" :aria-expanded="adjust" aria-controls="lens" @click="adjust=!adjust"><SlidersHorizontal/>{{adjust?'收起镜头设置':'调整镜头'}}</button>
    </header>
    <div class="row"><span>取景</span><div class="wrap">
      <button v-for="[id,label] in views" :key="id" :class="{active:currentView===id}"
        :aria-pressed="currentView===id" @click="send('camera',{id})">{{label}}</button>
      <button @click="send('camera',{id:'@fit'})"><Maximize/>适应窗口</button>
      <button class="link" v-if="views.size" @click="send('camera')"><RotateCcw/>恢复默认</button>
    </div></div>
    <div class="row"><span>背景</span><div class="wrap">
      <button v-for="[id,label] in colors" :key="id" :class="{active:p.bg_mode===id}"
        :aria-pressed="p.bg_mode===id" @click="set('bg_mode',id)"><i :class="id"/>{{label}}</button>
    </div></div>
    <div class="content" v-if="adjust" id="lens">
      <div class="group">
        <button :class="{active:!p.orthographic}" :aria-pressed="!p.orthographic" @click="set('orthographic',false)">近大远小</button>
        <button :class="{active:p.orthographic}" :aria-pressed="p.orthographic" @click="set('orthographic',true)">远近等大</button>
      </div>
      <Dial v-if="p.orthographic" label="取景高度" :value="p.ortho_height" :min="0.01" :max="10000" :step="0.01" log @change="set('ortho_height',$event)"/>
      <Dial v-else label="视角大小" :value="p.cam_fov" :min="1" :max="150" :step="0.5" :digits="1" unit="°" @change="set('cam_fov',$event)"/>
    </div>
  </section>
  <section>
    <header><h2><Monitor/>舞台窗口</h2>
      <div class="wrap">
        <button class="link" title="调整窗口大小和清晰度" @click="$emit('navigate','video')">{{p.win_w}} × {{p.win_h}}<ChevronRight/></button>
        <button class="link" @click="send('center')"><LocateFixed/>窗口居中</button>
      </div>
    </header>
    <div class="row"><span>鼠标操作</span><div class="group">
      <button :class="{active:!p.presentation}" :aria-pressed="!p.presentation" @click="set('presentation',false)"><Move/>编辑</button>
      <button :class="{active:p.presentation}" :aria-pressed="p.presentation" @click="set('presentation',true)"><LockKeyhole/>锁定</button>
    </div></div>
    <p v-if="p.presentation">已锁定。鼠标可点击舞台后面的窗口。选择「编辑」即可解锁。</p>
    <p v-else>左键拖动画面，右键拖动旋转，滚轮缩放。拖动舞台顶部的 <Move/> 移动窗口。</p>
    <div class="window-options">
    <Switch label="舞台置顶" :value="p.always_on_top" @change="set('always_on_top',$event)"/>
    <Switch v-if="!p.presentation && p.bg_mode==='transparent'" label="允许点击空白处后面的窗口"
      :value="p.smart_click_through" @change="set('smart_click_through',$event)"/>
    </div>
  </section>

</template>
</template>
<style scoped>
.hero{display:flex;align-items:center;gap:15px;padding:12px 17px 12px 12px;background:linear-gradient(100deg,#203839,#19242c 68%);border-color:#304444}
.hero img,.blank{width:64px;height:64px;display:grid;place-items:center;object-fit:cover;border-radius:10px;background:var(--well)}
.identity{flex:1;min-width:0}
.identity h2{font-size:17px;text-overflow:ellipsis;overflow:hidden;white-space:nowrap}
.identity .link{padding-left:0;color:#a0d7cb}
.identity svg{width:14px}
.hero .group button{min-height:33px}
.row+.row{margin-top:3px}
.wrap i{width:13px;height:13px;border-radius:4px;box-shadow:inset 0 0 0 1px #ffffff20}
.transparent{background:repeating-conic-gradient(#56626a 0 25%,#cad6dc 0 50%) 0 0/8px 8px}
.studio{background:#10131b}.green{background:#41e177}.blue{background:#4c77fa}
p{margin:5px 0 9px;padding-bottom:10px;border-bottom:1px solid var(--line)}
p:last-child{margin:11px 0 0;padding:0;border:0}
p svg{width:14px;vertical-align:middle}
.content{padding-top:12px;margin-top:12px;border-top:1px solid var(--line)}
.content .group{width:fit-content}
section:last-child{margin-bottom:0}
.window-options{display:flex;align-items:center}
.window-options :deep(.switch){min-height:30px;padding:4px 0}
.window-options :deep(.switch:first-child){flex:0 1 39%}
.window-options :deep(.switch+.switch){border-top:0;border-left:1px solid var(--line);margin-left:22px;padding-left:22px;border-radius:0}
@media(max-width:800px){.hero{padding:10px;gap:12px}.hero img,.blank{width:54px;height:54px}.identity h2{font-size:15px}.hero .group button{padding:0 10px}}
</style>
