<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { Check, Monitor, Gauge, Image } from 'lucide-vue-next'
import Picker from './Picker.vue'
import { state, send } from '../useBridge'
const p=computed(()=>state.preset!)
const sizes=[[480,640],[720,960],[900,1200],[1080,1920],[1280,720],[1920,1080],[2560,1440],[3840,2160]]
const pixels=sizes.map(([w,h])=>({key:w+'x'+h,label:w+' × '+h,group:w>h?'横屏':'竖屏'}))
const customSize={key:'custom',label:'自定义宽高…',group:'自定义'}
const presets=[...pixels,customSize]
const windowOptions=computed(()=>p.value.pet_mode
  ? [[180,240],[300,400],[480,640],[720,960]].map(([w,h])=>({key:w+'x'+h,label:w+' × '+h,group:'桌宠'})).concat(customSize)
  : presets)
const renderOptions=[...[100,50,75,125,150,200].map(n=>({
  key:'s'+n,label:n===100?'跟随窗口 · 100%':'窗口的 '+n+'%',group:'随窗口缩放'
})),...presets]
const renderKey=computed(()=>{
  const r=p.value.resolution
  return r.mode==='fixed'?r.width+'x'+r.height:'s'+(r.mode==='scale'?r.percent:100)
})
const renderLabel=computed(()=>{
  const r=p.value.resolution
  return r.mode==='fixed'?r.width+' × '+r.height+' · 自定义':r.mode==='scale'?'窗口的 '+r.percent+'%':'跟随窗口'
})
function select(target:'window'|'fixed',key:string){
  if(key==='custom')return edit(target)
  if(key.startsWith('s'))return scale(+key.slice(1))
  const [w,h]=key.split('x').map(Number)
  apply(target,w,h)
}
const custom=ref<'window'|'fixed'|null>(null)
const width=ref(''),height=ref('')
const min=computed(()=>custom.value==='fixed'||p.value.pet_mode?160:320)
const max=computed(()=>custom.value==='window' && p.value.pet_mode?1536:3840)
const valid=computed(()=>[width.value,height.value].every(n=>/^\d{3,4}$/.test(n)&&+n>=min.value&&+n<=max.value))
function edit(target:'window'|'fixed'){
  custom.value=target
  const r=p.value.resolution
  const [w,h]=target==='window'?[p.value.win_w,p.value.win_h]:r.mode==='fixed'?[r.width,r.height]:state.render_size
  width.value=String(w)
  height.value=String(h)
}
function apply(target:'window'|'fixed',w:number,h:number){
  if(target==='window') send('resize',{w,h})
  else send('resolution',{value:{mode:'fixed',width:w,height:h}})
  custom.value=null
}
function scale(percent:number){
  send('resolution',{value:percent===100?{mode:'window'}:{mode:'scale',percent}})
  custom.value=null
}
watch([()=>state.avatar?.id,()=>p.value.pet_mode],()=>custom.value=null)
</script>
<template>
<section>
  <div class="options" v-for="target in (['window','fixed'] as const)" :key="target">
    <header>
      <h2 v-if="target==='window'"><Monitor/>{{p.pet_mode?'桌宠大小':'窗口大小'}}</h2>
      <h2 v-else><Image/>画面清晰度</h2>
      <Picker v-if="target==='window'" label="窗口大小" :value="p.win_w+'x'+p.win_h" :options="windowOptions"
        :fallback="p.win_w+' × '+p.win_h+' · 自定义'" @select="select(target,$event)"/>
      <Picker v-else label="画面清晰度" :value="renderKey" :options="renderOptions"
        :fallback="renderLabel" @select="select(target,$event)"/>
    </header>
    <form v-if="custom===target" @submit.prevent="valid&&apply(target,+width,+height)">
      <input v-model.trim="width" aria-label="宽" maxlength="4" inputmode="numeric">×
      <input v-model.trim="height" aria-label="高" maxlength="4" inputmode="numeric">
      <button class="primary" :disabled="!valid"><Check/>应用</button><button type="button" class="link" @click="custom=null">取消</button><small>{{min}} – {{max}} 像素</small>
    </form>
    <small v-if="target==='window'">{{p.pet_mode?'桌宠和直播舞台的大小分开保存。':'使用 OBS 采集时，画面大小由舞台窗口决定。'}}</small>
    <small v-else>当前 {{state.render_size.join(' × ')}}。画面卡顿时，可以适当降低清晰度。</small>
  </div>
</section>
<section>
  <header><h2><Gauge/>帧率上限</h2><small v-if="state.visible && state.fps">当前 {{state.fps}} 帧/秒</small></header>
  <div class="limits">
    <button v-for="rate in [24,30,50,60,120,240,0]" :key="rate" :class="{active:p.fps_limit===rate}"
      :aria-pressed="p.fps_limit===rate" @click="send('fps_limit',{value:rate})">{{rate||'不限'}}</button>
  </div>
  <small>{{p.fps_limit?'帧率越高，动作越流畅，也更耗电。':'不限帧率会增加耗电和发热。'}}</small>
</section>
</template>
<style scoped>
.limits{display:grid;grid-template-columns:repeat(7,1fr);gap:6px;margin:14px 0 10px}
.options{padding:0 0 13px}
.options+.options{border-top:1px solid var(--line);padding:13px 0 0}
.limits button{padding:0 8px}
form{display:flex;align-items:center;gap:9px;flex-wrap:wrap;margin:10px 0 0}
input{appearance:none;border:1px solid #43535c;background:#10171b;color:#fff;text-align:center;width:74px;border-radius:6px;font:13px Consolas;padding:7px}
</style>
