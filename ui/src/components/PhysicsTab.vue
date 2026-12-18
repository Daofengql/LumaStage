<script setup lang="ts">
import {state,set,send} from '../useBridge'
import Dial from './Dial.vue'
import Switch from './Switch.vue'
</script>
<template>
<section v-if="state.avatar">
  <header><h2>物理解算</h2><button class="link" @click="send('reset_physics')">重置模拟</button></header>
  <div class="stats"><div v-for="(label,i) in ['物理骨骼','碰撞体','约束']" :key="label"><b>{{state.avatar.stats[i]}}</b>{{label}}</div></div>
  <template v-if="state.preset && state.avatar.stats.some(n=>n>0)">
    <Switch label="实时物理" :value="state.preset.physics_enabled" @change="set('physics_enabled',$event)"/>
    <Dial label="环境微风" :min="0" :max="3" :step="0.05" :value="state.preset.wind_strength" @change="set('wind_strength',$event)"/>
  </template>
  <p v-else>当前模型包没有可用的物理配置。</p>
</section>
</template>
