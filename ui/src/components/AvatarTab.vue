<script setup lang="ts">
import { computed } from 'vue'
import { Smile, Play, Shirt, ChevronDown, Eye, Sparkles } from 'lucide-vue-next'
import { state, set, send } from '../useBridge'
import Dial from './Dial.vue'
import Switch from './Switch.vue'
import ActionButtons from './ActionButtons.vue'
const a=computed(()=>state.avatar!),p=computed(()=>state.preset!)
</script>
<template>
<section v-if="a.actions.length">
  <header><h2><Play/>小动作</h2><small>点击播放一次</small></header>
  <ActionButtons/>
</section>
<section v-if="a.expressions.length">
  <header><h2><Smile/>表情</h2></header>
  <div class="wrap">
    <button :class="{active:!p.active_expr_id}" :aria-pressed="!p.active_expr_id" @click="send('expression')">自动</button>
    <button v-for="e in a.expressions" :key="e.id" :class="{active:p.active_expr_id===e.id}" :aria-pressed="p.active_expr_id===e.id"
      @click="send('expression',{id:e.id===p.active_expr_id?'':e.id})">{{e.label}}</button>
  </div>
</section>
<section v-if="a.toggles.length">
  <header><h2><Shirt/>外观</h2></header>
  <Switch v-for="t in a.toggles" :key="t.id" :label="t.label" :value="p.toggle_states[t.id]" @change="send('toggle',{id:t.id,value:$event})"/>
</section>
<section v-if="(a.capabilities.idle || (p.pet_mode && a.pet.idle_actions.length)) || a.capabilities.follow_cursor">
  <header><h2><Sparkles/>自动动作</h2></header>
  <Switch v-if="(a.capabilities.idle || (p.pet_mode && a.pet.idle_actions.length))" label="待机动画" :value="p.idle_enabled" @change="set('idle_enabled',$event)"/>
  <template v-if="p.idle_enabled">
    <Dial v-if="a.capabilities.idle_stance || a.capabilities.idle_arms" :label="a.capabilities.idle_stance?'身体摆幅':'手臂摆幅'"
      :min="0" :max="150" :step="5" :digits="0" unit="%" :value="p.idle_motion" @change="set('idle_motion',$event)"/>
    <Switch v-if="a.capabilities.relax_arms || a.capabilities.idle_fingers"
      :label="a.capabilities.relax_arms?'放松手势':'放松手指'"
      :hint="a.capabilities.relax_arms?'自然垂手，手肘微弯。追踪时跟随你的动作。':'手指轻轻弯曲。追踪时跟随你的动作。'"
      :value="p.relax_hands" @change="set('relax_hands',$event)"/>
  </template>
  <Switch v-if="a.capabilities.follow_cursor" label="视线跟随鼠标" hint="追踪到面部时会自动暂停。" :value="p.cursor_follow" @change="set('cursor_follow',$event)"/>
</section>
<details v-if="a.capabilities.blink && p.idle_enabled" class="fold">
  <summary><span><Eye/>自动眨眼</span><small>{{p.blink_rate?'每分钟 '+p.blink_rate+' 次':'已关闭'}}</small><ChevronDown/></summary>
  <div class="content">
    <Dial label="每分钟次数" :value="p.blink_rate" :min="0" :max="60" :step="1" :digits="0" unit=" 次" @change="set('blink_rate',$event)"/>
    <template v-if="p.blink_rate">
      <Dial label="眨眼时长" :value="p.blink_ms" :min="80" :max="500" :step="5" :digits="0" unit=" 毫秒" @change="set('blink_ms',$event)"/>
      <Dial label="间隔变化" :value="p.blink_jitter" :min="0" :max="45" :step="1" :digits="0" unit="%" @change="set('blink_jitter',$event)"/>
    </template>
    <header><small>追踪到眨眼时会自动暂停。</small>
      <button class="link" @click="set('blink_rate',13);set('blink_ms',160);set('blink_jitter',25)">恢复默认</button>
    </header>
  </div>
</details>
</template>
