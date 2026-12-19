<script setup lang="ts">
import { computed } from 'vue'
import { connections, handColors, type PreviewHand } from './hands'

const props=defineProps<{ hands:PreviewHand[], aspect:number, mirror:boolean }>()
const views=computed(()=>(['left','right'] as const).map(side=>{
  const hand=props.hands.find(h=>h.side===side)
  const points=hand?.points
  if(!points?.length) return {side}
  // Use square pixels even on portrait cameras. Fit each hand independently
  // so a distant hand is still easy to inspect next to the other one.
  const xs=points.map(p=>p[0]),ys=points.map(p=>p[1]*props.aspect)
  const x0=Math.min(...xs),x1=Math.max(...xs),y0=Math.min(...ys),y1=Math.max(...ys)
  const scale=Math.min(84/Math.max(x1-x0,.001),58/Math.max(y1-y0,.001))
  const dots=xs.map((x,i)=>[48+(x-(x1+x0)/2)*scale,35+(ys[i]-(y1+y0)/2)*scale])
  const path=connections.map(([a,b])=>'M'+dots[a]+'L'+dots[b]).join('')
  const z=hand?.facing
  const facing=z===undefined?'':z>.42?'掌心朝镜头':z<-.42?'手背朝镜头':'手掌侧向'
  return {side,dots,path,facing,estimated:hand?.estimated}
}))
</script>

<template>
<div class="hands">
  <figure v-for="{side,dots,path,facing,estimated} in views" :key="side" :style="{color:dots?handColors[side]:undefined}">
    <figcaption>{{side==='left'?'左手':'右手'}}</figcaption>
    <svg v-if="dots" viewBox="0 0 96 70" :class="{mirror}" aria-hidden="true">
      <path :d="path" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>
      <circle v-for="([x,y],i) in dots" :key="i" :cx="x" :cy="y" r="1.8" fill="#fff"/>
    </svg>
    <small v-else>未识别</small>
    <span v-if="facing">{{facing}}</span>
    <span v-if="estimated" class="estimate">手臂位置为估算</span>
  </figure>
</div>
</template>

<style scoped>
.hands{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:6px;margin:5px 0}
figure{display:grid;grid-template-rows:auto 70px;place-items:center;margin:0;padding-top:5px;border-radius:8px;background:#111b22;font-size:12px;color:var(--muted)}
svg{width:100%;height:70px}
figure span{font-size:11px;color:#d5e4eb;padding-bottom:5px}
.estimate{color:var(--muted)}
.mirror{transform:scaleX(-1)}
</style>
