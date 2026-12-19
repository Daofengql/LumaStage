<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, useId } from 'vue'
import { Check, ChevronDown } from 'lucide-vue-next'
type Choice={key:string,label:string,group?:string}
const props=defineProps<{label:string,value:string,options:Choice[],fallback:string}>()
const emit=defineEmits<{select:[key:string]}>()
const button=ref<HTMLButtonElement>()
const menu=ref<HTMLElement>()
const highlighted=ref(-1)
const expanded=ref(false)
const menuId=useId()
const chosen=computed(()=>props.options.find(o=>o.key===props.value))
const position=ref<Record<string,string>>({})
function close(){expanded.value=false}
function outside(event:Event){
  const t=event.target as Node
  if(!menu.value?.contains(t)&&!button.value?.contains(t))close()
}
function reveal(){
  menu.value?.querySelectorAll('[role=option]')[highlighted.value]?.scrollIntoView({block:'nearest'})
}
function open(){
  if(!button.value)return
  const b=button.value.getBoundingClientRect()
  const up=b.top>innerHeight-b.bottom
  const max=Math.min(310,(up?b.top:innerHeight-b.bottom)-16)
  position.value={left:b.left+'px',width:b.width+'px',maxHeight:max+'px',
    [up?'bottom':'top']:(up?innerHeight-b.top+5:b.bottom+5)+'px'}
  highlighted.value=Math.max(0,props.options.findIndex(o=>o.key===props.value))
  expanded.value=true
  nextTick(reveal)
}
function select(i:number){
  if(!props.options[i])return
  close()
  button.value?.focus({preventScroll:true})
  emit('select',props.options[i].key)
}
function keydown(e:KeyboardEvent){
  if(e.key==='Escape'||e.key==='Tab'){close();return}
  if(!['ArrowUp','ArrowDown','Home','End','Enter',' '].includes(e.key))return
  e.preventDefault()
  if(!expanded.value){open();return}
  const end=props.options.length-1
  if(e.key==='Enter'||e.key===' '){select(highlighted.value);return}
  highlighted.value=({Home:0,End:end,ArrowUp:Math.max(0,highlighted.value-1),ArrowDown:Math.min(end,highlighted.value+1)})[e.key]!
  reveal()
}
onMounted(()=>{
  window.addEventListener('pointerdown',outside,true)
  window.addEventListener('scroll',outside,true)
  window.addEventListener('resize',close)
  window.addEventListener('blur',close)
})
onUnmounted(()=>{
  window.removeEventListener('pointerdown',outside,true)
  window.removeEventListener('scroll',outside,true)
  window.removeEventListener('resize',close)
  window.removeEventListener('blur',close)
})
</script>
<template>
<button ref="button" class="picker" role="combobox" :aria-label="label" :aria-controls="menuId"
  :aria-expanded="expanded" :aria-activedescendant="expanded?menuId+'-'+highlighted:undefined"
  @click="expanded?close():open()" @keydown="keydown">
  <span :title="chosen?.label??fallback">{{chosen?.label??fallback}}</span><ChevronDown :class="{up:expanded}"/>
</button>
<Teleport to="body">
  <div v-if="expanded" :id="menuId" role="listbox" ref="menu" :aria-label="label" :style="position" class="choices">
    <template v-for="(item,i) in options" :key="item.key">
      <small v-if="item.group && options[i-1]?.group!==item.group">{{item.group}}</small>
      <div :id="menuId+'-'+i" role="option" :aria-selected="item.key===value" :class="{hover:i===highlighted}"
        @pointermove="highlighted=i" @mousedown.prevent @click="select(i)">
        <span :title="item.label">{{item.label}}</span><Check v-if="item.key===value"/>
      </div>
    </template>
  </div>
</Teleport>
</template>
<style scoped>
.picker{min-height:36px;justify-content:space-between;font-variant-numeric:tabular-nums;width:222px;max-width:100%}
.picker span,[role=option] span{white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.picker[aria-expanded=true]{border-color:var(--accent)}
.picker svg{color:var(--muted)}.up{transform:rotate(180deg)}
.choices{position:fixed;z-index:10;box-sizing:border-box;overflow:auto;overscroll-behavior:contain;
  background:#202930;color:#d7e1e6;border:1px solid #3a4951;border-radius:10px;padding:5px;box-shadow:0 10px 26px #0008}
.choices small{padding:3px 10px 6px;font-size:11px}
[role=option]{border-radius:6px;display:flex;align-items:center;justify-content:space-between;cursor:pointer;height:32px;padding:0 10px;font-variant-numeric:tabular-nums}
[role=option].hover{background:#34424c}
[role=option][aria-selected=true]{color:var(--accent);background:#1b403a}
</style>
