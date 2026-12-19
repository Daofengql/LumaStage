<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { Glasses, ScanLine, ChevronDown, Ruler, Maximize, Minimize, Crosshair, RotateCcw, ArrowLeftRight } from 'lucide-vue-next'
import { state, send } from '../useBridge'
import type { Wearer } from '../types'
import Picker from './Picker.vue'
import Dial from './Dial.vue'
const emit=defineEmits<{navigate:[key:'library']}>()
const g=computed(()=>state.glasses!)
const body=computed(()=>g.value.calibration.body)
const lens=computed(()=>g.value.calibration.lens)
const active=computed(()=>!!g.value.display)
const supported=computed(()=>!!state.avatar?.capabilities.first_person)
const screen=ref('')
const height=ref(String(body.value.height))
const editing=ref('')
const draft=ref('')
const error=ref('')
watch(()=>g.value.screens,items=>{
  if(g.value.display) screen.value=g.value.display
  if(!items.some(m=>m.key===screen.value)) screen.value=items.length===1 ? items[0].key : ''
},{immediate:true})
watch(()=>body.value.height,n=>height.value=String(n))
const validHeight=computed(()=>Number(height.value)>=90 && Number(height.value)<=240)
const pendingHeight=computed(()=>Number(height.value)!==body.value.height)
const measured=computed(()=>g.value.signal==='position')
const targets=[['eyes','眼位'],['hands','双手'],['feet','双脚']] as const
const live=computed(()=>g.value.signal!=='none' && !g.value.invalid)
const status=computed(()=>{
  if(g.value.invalid) return '位置异常，请检查动捕设备'
  if(!live.value) return '等待 3D 动捕'
  return measured.value?'已收到位置和转动':'仅收到转动'
})
function configure(action:string,value?:number,key?:string) {
  error.value=''
  send('calibrateGlasses',{action,value,key})
}
const dimensions: [keyof Wearer,string,number,number][] = [
  ['eye_height','眼睛离地',60,240],['shoulder_height','肩膀离地',45,225],
  ['hip_height','胯部离地',27,180],['ankle_height','脚踝离地',0,25],
  ['shoulder_width','肩宽',8,85],['hip_width','两侧髋间距',5,60],
  ['upper_arm','上臂长',5,90],['forearm','前臂长',5,90],
  ['thigh','大腿长',5,90],['shin','小腿长',5,90],
  ['eye_forward','眼睛向前',0,25],['eye_rise','眼睛向上',-15,20],
]
function commit(key:keyof Wearer,min:number,max:number) {
  if(editing.value!==key) return
  editing.value=''
  const n=Number(draft.value)
  if(!draft.value.trim() || !Number.isFinite(n) || n<min || n>max) {
    error.value='请填写 '+min+' 至 '+max+' 厘米之间的数值。'
    return
  }
  if(Math.abs(n-body.value[key])>0.001) configure('edit',Math.round(n*10)/10,key)
}
function blur(e:Event){(e.target as HTMLInputElement).blur()}
</script>
<template>
<section class="output">
  <header>
    <h2><Glasses/>{{active?'正在全屏显示':'从角色眼中看世界'}}</h2>
    <small class="status" :class="{on:live}" v-if="supported"><i class="dot" :class="{live}"/>{{status}}</small>
  </header>
  <template v-if="!supported">
    <p>「{{state.avatar?.name}}」不支持第一视角。请选择支持第一视角的全身角色。</p>
    <button @click="emit('navigate','library')"><ArrowLeftRight/>切换角色</button>
  </template>
  <template v-else>
    <p v-if="active && !live">追踪中断，画面已变黑。恢复追踪后会自动显示。</p>
    <p v-else-if="!live">请连接能追踪头部的 3D 动捕设备。摄像头面捕和二维追踪不能用于第一视角。</p>
    <template v-else>
      <div class="targets">
        <span v-for="[key,label] in targets" :key="key" :class="{on:g.measured[key]}">
          {{label}} · {{g.measured[key]?'实测':'估算'}}
        </span>
      </div>
      <p>{{measured?'缺少的位置按身体尺寸估算。':'位置按身体尺寸估算，手脚可能有偏差。'}}平视时可能只看到黑色。</p>
    </template>
    <div class="output-row">
      <Picker v-if="!active" label="显示屏幕" :options="g.screens" :value="screen" @select="screen=$event" fallback="选择眼镜所在的屏幕"/>
      <span v-else>{{g.screens.find(m=>m.key===screen)?.label}}</span>
      <button class="primary" v-if="!active" :disabled="!screen || !live || pendingHeight || state.loading" @click="send('enterGlasses',{screen})"><Maximize/>全屏进入</button>
      <button v-else @click="send('exitGlasses')"><Minimize/>退出全屏</button>
    </div>
    <div class="exit-help">
      <span><kbd>Esc</kbd> 或右键单击画面退出</span>
      <span v-if="!active || g.shortcut">切到其他窗口后按 <kbd>Shift</kbd> + <kbd>Esc</kbd></span>
      <span v-else class="pending">快捷键已被占用，可从托盘退出</span>
    </div>
    <small v-if="!active">黑底全屏，不显示控件。初次使用请先坐稳或站稳。</small>
  </template>
</section>
<template v-if="supported">
  <section>
    <header><h2><Ruler/>我的身体尺寸</h2><small>所有角色共用</small></header>
    <form class="wrap" @submit.prevent="validHeight && configure('height',Number(height))">
      <label>身高 <input type="number" :value="height" @input="height=($event.target as HTMLInputElement).value" aria-label="身高" min="90" max="240" step="0.1"> 厘米</label>
      <button :disabled="!validHeight" title="按这个身高重新估算下方尺寸">按身高估算</button>
      <button type="button" :disabled="!g.can_measure || pendingHeight" @click="configure('measure')"><ScanLine/>站直测量</button>
    </form>
    <small v-if="!validHeight" class="error">请输入 90 至 240 厘米之间的身高。</small>
    <small class="pending" v-else-if="pendingHeight">新身高尚未应用。按身高估算会重设下方尺寸。<button type="button" class="link" @click="height=String(body.height)">撤销</button></small>
    <small v-else-if="g.can_measure">站直，目视前方，双手自然下垂。点「站直测量」更新设备能测到的尺寸。</small>
    <small v-else>按身高估算会重设下方尺寸。设备能追踪双肩和胯部时，站直并平视半秒即可测量。</small>
    <p v-if="error" role="alert" class="error">{{error}}</p>
    <details class="dimensions">
      <summary><span>手动调整尺寸</span><small>厘米</small><ChevronDown/></summary>
      <div class="grid">
        <label v-for="[key,title,min,max] in dimensions" :key="key">
          {{title}}
          <input :aria-label="title" type="number" :min="min" :max="max" step="0.1"
            :value="editing===key?draft:+body[key].toFixed(1)"
            @focus="editing=key;draft=String(+body[key].toFixed(1))"
            @input="draft=($event.target as HTMLInputElement).value" @blur="commit(key,min,max)"
            @keydown.enter="blur" @keydown.esc="editing='';blur($event)">
        </label>
      </div>
      <Dial label="身体厚度" :value="body.depth_percent" :min="40" :max="150" :step="1" :digits="0" unit="%" @change="configure('edit',$event,'depth_percent')"/>
      <small>上臂量肩到肘，前臂量肘到腕。大腿量髋到膝，小腿量膝到踝。眼睛的位置从头部转动中心量起。脚踝离地高度用于站直测量。实测位置优先。</small>
    </details>
  </section>
  <section>
    <header><h2><Crosshair/>眼镜视野</h2><button class="link" @click="configure('resetLens')"><RotateCcw/>恢复默认</button></header>
    <Dial label="对角视场角" :value="lens.diagonal_deg" :min="20" :max="140" :step="0.5" :digits="1" unit="°" @change="configure('edit',$event,'diagonal_deg')"/>
    <small>先调到眼镜标注的对角视场角。抬起双手，若角色的双手看起来离得太远，就调大这个角度。</small>
    <details>
      <summary><span>微调画面位置</span><ChevronDown/></summary>
      <Dial label="左右移动" :value="lens.right_deg" :min="-15" :max="15" :step="0.1" :digits="1" unit="°" @change="configure('edit',$event,'right_deg')"/>
      <Dial label="上下移动" :value="lens.up_deg" :min="-15" :max="15" :step="0.1" :digits="1" unit="°" @change="configure('edit',$event,'up_deg')"/>
      <small>正值向右、向上。低头和伸手各检查一次。若感到眩晕或重影，请退出休息。</small>
    </details>
  </section>
</template>
</template>
<style scoped>
.output{background:linear-gradient(110deg,#1c3434,#19242c 75%);border-color:#304444}
.output-row,.status,label{display:flex;align-items:center;gap:9px}
.output-row{justify-content:space-between;flex-wrap:wrap;margin:14px 0 9px}
.exit-help{display:flex;flex-wrap:wrap;gap:6px 17px;margin:14px 0 6px;font-size:12px;color:#c4d2d9}
.exit-help kbd{border:1px solid #415755;background:#122021;border-radius:4px;font:12px Consolas;padding:2px 5px;color:#e2fffa}
.targets{display:flex;gap:8px;flex-wrap:wrap;margin:12px 0 8px}
.targets span{font-size:12px;background:#101b21;border:1px solid #31434c;padding:4px 10px;border-radius:7px}
.pending{color:#ffcf86}
.status{font-size:12px}.on{color:var(--accent)}
label{font-size:13px;color:#c4d2d9}
input{appearance:textfield;border:1px solid #43535c;background:#10171b;color:#fff;text-align:center;width:72px;border-radius:6px;font:14px Consolas;padding:8px 6px}
input::-webkit-inner-spin-button{appearance:none}
form{margin:12px 0}
details{border-top:1px solid var(--line);margin-top:13px}
summary{padding:13px 0 0}
summary span{font-size:13px;color:#bde9de}
details[open] summary{padding-bottom:10px}
.grid{display:grid;grid-template-columns:1fr 1fr;column-gap:7%;row-gap:8px;margin:4px 0 14px}
.grid label{justify-content:space-between}
@media(max-width:800px){.wrap button{padding:0 9px}.grid{column-gap:18px}.output-row :deep(.picker){width:228px}}
</style>
