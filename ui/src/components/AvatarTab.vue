<script setup lang="ts">
import { computed } from 'vue'
import { state, set, send } from '../useBridge'
import Dial from './Dial.vue'
import Switch from './Switch.vue'
const a=computed(()=>state.avatar!),p=computed(()=>state.preset!)
</script>
<template>
<section>
  <h2>表情</h2>
  <div class="wrap expressions" v-if="a.expressions.length">
    <button :class="{active:!p.active_expr_id}" @click="send('expression')">自动</button>
    <button v-for="e in a.expressions" :key="e.id" :class="{active:p.active_expr_id===e.id}" @click="send('expression',{id:e.id===p.active_expr_id?'':e.id})">{{e.label}}</button>
  </div>
  <p v-else>此模型没有预设表情。</p>
</section>
<section v-if="a.toggles.length"><h2>模型部件</h2>
  <Switch v-for="t in a.toggles" :key="t.id" :label="t.label" :value="p.toggle_states[t.id]" @change="send('toggle',{id:t.id,value:$event})"/>
</section>
<section><h2>自动动作</h2>
  <Switch label="待机动画" hint="启用模型绑定的呼吸、眨眼和轻微摆动" :value="p.idle_enabled" @change="set('idle_enabled',$event)"/>
  <Switch label="视线跟随鼠标" hint="收到外部姿态时自动让出控制权" :value="p.cursor_follow" @change="set('cursor_follow',$event)"/>
</section>
<section>
  <header><h2>自动眨眼</h2>
    <button class="link" @click="set('blink_rate',13);set('blink_ms',160);set('blink_jitter',25)">恢复默认</button>
  </header>
  <Dial label="每分钟次数" :value="p.blink_rate" :min="0" :max="60" :step="1" :digits="0" unit=" 次" @change="set('blink_rate',$event)"/>
  <Dial label="单次时长" :value="p.blink_ms" :min="80" :max="500" :step="5" :digits="0" unit=" ms" @change="set('blink_ms',$event)"/>
  <Dial label="间隔变化" :value="p.blink_jitter" :min="0" :max="45" :step="1" :digits="0" unit="%" @change="set('blink_jitter',$event)"/>
  <small>{{!p.idle_enabled?'待机动画已关闭。':!p.blink_rate?'自动眨眼已关闭。':'平均每 '+(60/p.blink_rate).toFixed(1)+' 秒眨眼一次，间隔随机浮动 ±'+p.blink_jitter+'%。'}}接收外部姿态时暂停自动眨眼。</small>
</section>
</template>
