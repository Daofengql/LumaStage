<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ArrowRight, Check, Monitor, Layers } from 'lucide-vue-next'
import Picker from './Picker.vue'
import { state, send } from '../useBridge'
const p=computed(()=>state.preset!)
const sizes=[[480,640],[720,960],[900,1200],[1080,1920],[1280,720],[1920,1080],[2560,1440],[3840,2160]]
const pixels=sizes.map(([w,h])=>({key:w+'x'+h,label:w+' × '+h,group:w>h?'横屏':'竖屏'}))
const presets=[...pixels,{key:'custom',label:'自定义宽高…',group:'自定义'}]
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
const min=computed(()=>custom.value==='fixed'?160:320)
const valid=computed(()=>[width.value,height.value].every(n=>/^\d{3,4}$/.test(n)&&+n>=min.value&&+n<=3840))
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
watch(()=>state.avatar?.id,()=>custom.value=null)
</script>
<template>
<section>
  <header><h2>渲染帧率上限</h2><span class="read">{{state.fps}} FPS</span></header>
  <div class="limits">
    <button v-for="rate in [24,30,50,60,120,240,0]" :key="rate" :class="{active:p.fps_limit===rate}" @click="send('fps_limit',{value:rate})">{{rate||'无限'}}</button>
  </div>
  <small>{{p.fps_limit?'实际帧率取决于场景复杂度、显卡与系统合成。':'解除软件限速，可能增加显卡功耗。'}}</small>
</section>
<section>
  <div class="pipeline">
    <div><Layers/>内部渲染<b>{{state.render_size.join(' × ')}}</b></div><ArrowRight/>
    <div><Monitor/>窗口输出<b>{{p.win_w}} × {{p.win_h}}</b></div>
  </div>
  <div class="options" v-for="target in (['window','fixed'] as const)" :key="target">
    <header>
      <h2>{{target==='window'?'窗口分辨率':'渲染分辨率'}}</h2>
      <Picker v-if="target==='window'" label="窗口分辨率" :value="p.win_w+'x'+p.win_h" :options="presets"
        :fallback="p.win_w+' × '+p.win_h+' · 自定义'" @select="select(target,$event)"/>
      <Picker v-else label="渲染分辨率" :value="renderKey" :options="renderOptions"
        :fallback="renderLabel" @select="select(target,$event)"/>
    </header>
    <form v-if="custom===target" @submit.prevent="valid&&apply(target,+width,+height)">
      <input v-model.trim="width" aria-label="宽" maxlength="4" inputmode="numeric">×
      <input v-model.trim="height" aria-label="高" maxlength="4" inputmode="numeric">
      <button class="primary" :disabled="!valid"><Check/>应用</button><button type="button" class="link" @click="custom=null">取消</button><small>{{min}} – 3840 px</small>
    </form>
  </div>
  <small>比例随窗口缩放，固定像素独立生效。内部渲染最高约 830 万像素，超出时等比缩小。OBS 采集尺寸由窗口决定。</small>
</section>
</template>
<style scoped>
.limits{display:grid;grid-template-columns:repeat(7,1fr);gap:6px;margin:14px 0 10px}
.read{color:var(--accent);font:13px Consolas}
.pipeline,.pipeline div,form{display:flex;align-items:center;gap:9px}
.pipeline{justify-content:space-evenly;background:#10171b;border-radius:8px;padding:13px 6px;color:var(--muted);font-size:12px}
.pipeline b{color:var(--accent);font:14px Consolas}
.options{padding:12px 0}
.options+.options{border-top:1px solid var(--line)}
.limits button{padding:0 10px;min-height:30px;font-size:12px}
form{flex-wrap:wrap;margin:10px 0 0}
input{appearance:none;border:1px solid #43535c;background:#10171b;color:#fff;text-align:center;width:74px;border-radius:6px;font:13px Consolas;padding:7px}
small{line-height:1.6}
@media(max-width:800px){.pipeline div{gap:5px}.pipeline b{font-size:12px}}
</style>
