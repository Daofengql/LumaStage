<script setup lang="ts">
import { computed, ref } from 'vue'
const props=defineProps<{label:string,value:number,min:number,max:number,step:number,unit?:string,digits?:number,log?:boolean}>()
const emit=defineEmits<{change:[value:number]}>()
const drag=ref<number|null>(null)
const v=computed(()=>drag.value??props.value)
const progress=computed(()=>{
  const ratio=props.log?Math.log(v.value/props.min)/Math.log(props.max/props.min):(v.value-props.min)/(props.max-props.min)
  return Math.max(0,Math.min(100,ratio*100))
})
function change(x:number){
  const n=Number((props.min+Math.round((x-props.min)/props.step)*props.step).toFixed(3))
  const value=Math.min(props.max,Math.max(props.min,n))
  emit('change',value)
  return value
}
function move(e:PointerEvent){
  const el=e.currentTarget as HTMLElement
  if(!el.hasPointerCapture(e.pointerId))return
  const box=el.getBoundingClientRect()
  const ratio=Math.max(0,Math.min(1,(e.clientX-box.left)/box.width))
  drag.value=change(props.log?props.min*(props.max/props.min)**ratio:props.min+ratio*(props.max-props.min))
}
function down(e:PointerEvent){
  if(e.button!==0)return
  const el=e.currentTarget as HTMLElement
  el.focus()
  el.setPointerCapture(e.pointerId)
  move(e)
}
function key(e:KeyboardEvent){
  const k:Record<string,number>={ArrowLeft:v.value-props.step,ArrowDown:v.value-props.step,ArrowRight:v.value+props.step,ArrowUp:v.value+props.step,Home:props.min,End:props.max}
  if(e.key in k){e.preventDefault();change(k[e.key])}
}
</script>
<template>
  <div class="dial">
    <span>{{label}}</span>
    <div class="slider" tabindex="0" role="slider" :aria-label="label" :aria-valuenow="v" :aria-valuemin="min" :aria-valuemax="max"
      @keydown="key" @pointerdown.prevent="down" @pointermove="move" @lostpointercapture="drag=null">
      <div class="rail"><div :style="{width:progress+'%'}"></div></div>
    </div>
    <output>{{v.toFixed(digits??2)}}{{unit}}</output>
  </div>
</template>
<style scoped>
.dial{display:grid;grid-template-columns:104px minmax(100px,1fr) 76px;align-items:center;gap:18px;height:46px}
.slider{touch-action:none;cursor:pointer;padding:12px 0}
.rail,.rail div{height:4px;background:#364149;border-radius:4px;position:relative}
.rail div{background:var(--accent)}
.rail div:after{content:'';display:block;position:absolute;right:-6px;top:-4px;width:12px;height:12px;border-radius:50%;background:#e3fff7;box-shadow:0 1px 5px #0008;transition:.12s}
.slider:hover .rail div:after,.slider:active .rail div:after{box-shadow:0 0 0 5px #58e2c02a;transform:scale(1.15)}
output{text-align:center;font:12px Consolas,monospace;padding:5px 0;color:#cbe7e5;background:#11171c;border-radius:5px}
</style>
